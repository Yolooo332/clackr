//! Passages from the internet, kept in a cache so a test never waits for one.

use crate::config::{Config, QuoteLength, Topic};
use fastrand::Rng;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Passage {
    pub text: String,
    /// Credit, one fact per line.
    pub credit: String,
    #[serde(default)]
    pub topic: Topic,
}

/// The kind of passage a test asks for.
#[derive(Clone, Copy, Debug)]
pub struct Want {
    pub topic: Topic,
    pub len: QuoteLength,
}

impl Want {
    pub fn of(cfg: &Config) -> Self {
        Self { topic: cfg.topic, len: cfg.web_length }
    }

    fn fits(self, p: &Passage) -> bool {
        p.topic == self.topic && fits(p, self.len)
    }
}

#[derive(Debug, PartialEq)]
pub enum FetchError {
    /// The server asked to be left alone for this long.
    Wait(Duration),
    Failed(String),
}

type Fetched = Result<Vec<Passage>, FetchError>;

/// Somewhere passages come from. Called on a background thread.
pub trait Source: Send + Sync {
    fn fetch(&self, topic: Topic) -> Fetched;
}

/// Fetch more when fewer than this are left of a topic.
const LOW: usize = 20;
/// Fetch more when fewer than this have the length asked for.
const LOW_OF_LENGTH: usize = 2;
/// Most kept of one topic, and in all.
const MAX: usize = 80;
const MAX_ALL: usize = 300;
/// Time between requests, whatever happens.
const GAP: Duration = Duration::from_secs(10);
/// First wait after a failure; doubles each time.
const BACKOFF: Duration = Duration::from_secs(30);
const MAX_BACKOFF: Duration = Duration::from_secs(3600);

#[derive(Default)]
pub struct Pool {
    passages: Vec<Passage>,
    /// What the current test uses, so a repeat gets the same text.
    current: Option<(u64, Passage)>,
    source: Option<Arc<dyn Source>>,
    dir: Option<PathBuf>,
    /// The cache has been read.
    ready: bool,
    fetching: Option<(Topic, Receiver<Fetched>)>,
    not_before: Option<Instant>,
    failures: u32,
    /// Why the last fetch failed.
    pub problem: Option<String>,
}

fn fits(p: &Passage, len: QuoteLength) -> bool {
    let n = p.text.len();
    match len {
        QuoteLength::Any => true,
        QuoteLength::Short => n < 250,
        QuoteLength::Medium => (250..450).contains(&n),
        QuoteLength::Long => (450..700).contains(&n),
        QuoteLength::Huge => n >= 700,
    }
}

impl Pool {
    /// Does nothing until the first passage is asked for.
    pub fn open(dir: Option<PathBuf>, source: Option<Arc<dyn Source>>) -> Self {
        Self { source, dir, ..Self::default() }
    }

    fn load(&mut self) {
        if std::mem::replace(&mut self.ready, true) {
            return;
        }
        let dir = self.dir.clone();
        let read = |name: &str| {
            dir.as_ref()
                .and_then(|d| std::fs::read_to_string(d.join(name)).ok())
                .unwrap_or_default()
        };
        self.passages = read(FILE)
            .lines()
            .filter_map(|l| serde_json::from_str::<Passage>(l).ok())
            .filter(|p| usable(&p.text))
            .take(MAX_ALL)
            .collect();
        // Waiting outlives the process, however often it is started.
        let wait = read(WAIT)
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|t| t.checked_sub(crate::store::now()))
            .map(|s| Duration::from_secs(s).min(MAX_BACKOFF))
            .filter(|d| !d.is_zero());
        self.not_before = wait.map(|w| Instant::now() + w);
    }

    fn count(&self, topic: Topic) -> usize {
        self.passages.iter().filter(|p| p.topic == topic).count()
    }

    /// The passage for this test, if there is one. `seed` names the test.
    pub fn take(&mut self, seed: u64, want: Want, rng: &mut Rng) -> Option<Passage> {
        self.load();
        if let Some((s, p)) = &self.current
            && *s == seed
            && want.fits(p)
        {
            return Some(p.clone());
        }
        let all = |f: &dyn Fn(&Passage) -> bool| -> Vec<usize> {
            (0..self.passages.len()).filter(|&i| f(&self.passages[i])).collect()
        };
        let mut fit = all(&|p| want.fits(p));
        if fit.is_empty() {
            // The wrong length beats nothing.
            fit = all(&|p| p.topic == want.topic);
        }
        if fit.is_empty() {
            return None;
        }
        let i = fit[rng.usize(..fit.len())];
        let p = self.passages.remove(i);
        self.current = Some((seed, p.clone()));
        self.save();
        Some(p)
    }

    pub fn is_fetching(&self) -> bool {
        self.fetching.is_some()
    }

    /// Collect a finished fetch. True when passages arrived.
    pub fn poll(&mut self, now: Instant) -> bool {
        let Some((topic, rx)) = &self.fetching else { return false };
        let topic = *topic;
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(FetchError::Failed("fetch stopped".into())),
            Ok(r) => r,
        };
        self.fetching = None;
        let result = match result {
            Ok(list) if list.is_empty() => Err(FetchError::Failed("nothing usable".into())),
            r => r,
        };
        match result {
            Ok(list) => {
                for p in list {
                    let p = Passage { topic, ..p };
                    if self.count(topic) < MAX
                        && !self.passages.iter().any(|q| q.text == p.text)
                        && self.current.as_ref().is_none_or(|(_, q)| q.text != p.text)
                    {
                        self.passages.push(p);
                    }
                }
                // Make room by forgetting the oldest of other topics.
                while self.passages.len() > MAX_ALL
                    && let Some(i) = self.passages.iter().position(|p| p.topic != topic)
                {
                    self.passages.remove(i);
                }
                self.failures = 0;
                self.problem = None;
                self.save();
                true
            }
            Err(e) => {
                let back = (BACKOFF * 2u32.pow(self.failures.min(7))).min(MAX_BACKOFF);
                self.failures += 1;
                let wait = match e {
                    FetchError::Wait(d) => {
                        self.problem = Some("the server is busy".into());
                        let d = d.max(back).min(MAX_BACKOFF);
                        self.write(WAIT, &(crate::store::now() + d.as_secs()).to_string());
                        d
                    }
                    FetchError::Failed(why) => {
                        self.problem = Some(why);
                        back
                    }
                };
                self.not_before = Some(now + wait);
                false
            }
        }
    }

    /// Begin a fetch if one is needed and allowed.
    pub fn refill(&mut self, want: Want, now: Instant) {
        self.load();
        let have = self.count(want.topic);
        let of_length = self.passages.iter().filter(|p| want.fits(p)).count();
        if !(have < LOW || of_length < LOW_OF_LENGTH)
            || have >= MAX
            || self.fetching.is_some()
            || self.not_before.is_some_and(|t| now < t)
        {
            return;
        }
        let Some(source) = self.source.clone() else { return };
        let (tx, rx) = mpsc::channel();
        let run = move || {
            let _ = tx.send(source.fetch(want.topic));
        };
        if std::thread::Builder::new().name("fetch".into()).spawn(run).is_ok() {
            self.fetching = Some((want.topic, rx));
            self.not_before = Some(now + GAP);
            // Kept for the next run too. Rounded up: the file has whole seconds.
            self.write(WAIT, &(crate::store::now() + GAP.as_secs() + 1).to_string());
        }
    }

    /// Time until a topic with nothing in it may be asked for, unless the last
    /// request failed: then the next test tries again.
    pub fn retry_in(&self, want: Want, now: Instant) -> Option<Duration> {
        let waiting = self.ready
            && self.source.is_some()
            && self.fetching.is_none()
            && self.failures == 0
            && self.count(want.topic) == 0;
        let t = self.not_before.filter(|_| waiting)?;
        Some(t.saturating_duration_since(now))
    }

    fn save(&self) {
        let mut out = String::new();
        for line in self.passages.iter().filter_map(|p| serde_json::to_string(p).ok()) {
            out.push_str(&line);
            out.push('\n');
        }
        self.write(FILE, &out);
    }

    /// The cache can always be fetched again, so failing to write it is not an error.
    fn write(&self, name: &str, text: &str) {
        let Some(dir) = &self.dir else { return };
        let _ = write_in(dir, name, text);
    }
}

const FILE: &str = "web.jsonl";
const WAIT: &str = "web-wait";

fn write_in(dir: &Path, name: &str, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, dir.join(name))
}

/// Everything in it can be typed on any keyboard, and it is a sensible size.
pub fn usable(text: &str) -> bool {
    (100..=1000).contains(&text.len()) && text.bytes().all(|b| (32..127).contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const ANY: Want = Want { topic: Topic::Random, len: QuoteLength::Any };
    const SPACE: Want = Want { topic: Topic::Space, ..ANY };

    fn passage(n: usize) -> Passage {
        let text = format!("passage number {n} ").repeat(8).trim().to_string();
        Passage { text, credit: "somewhere".into(), topic: Topic::Random }
    }

    /// Fails as told, and counts calls.
    struct Fake(AtomicUsize, fn() -> Result<Vec<Passage>, FetchError>);
    impl Source for Fake {
        fn fetch(&self, _: Topic) -> Result<Vec<Passage>, FetchError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            (self.1)()
        }
    }

    fn pool(f: fn() -> Result<Vec<Passage>, FetchError>) -> (Pool, Arc<Fake>) {
        let fake = Arc::new(Fake(AtomicUsize::new(0), f));
        (Pool::open(None, Some(fake.clone())), fake)
    }

    fn settle(p: &mut Pool, now: Instant) {
        for _ in 0..500 {
            p.poll(now);
            if !p.is_fetching() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("fetch never finished");
    }

    fn reopened(dir: &Path) -> usize {
        let mut p = Pool::open(Some(dir.into()), None);
        p.load();
        p.passages.len()
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("clackr-web-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn fills_once_and_then_leaves_the_server_alone() {
        let (mut p, fake) = pool(|| Ok((0..40).map(passage).collect()));
        let t0 = Instant::now();
        let mut rng = Rng::with_seed(1);
        assert!(p.take(1, ANY, &mut rng).is_none());
        p.refill(ANY, t0);
        p.refill(ANY, t0);
        settle(&mut p, t0);
        for i in 0..15 {
            assert!(p.take(i, ANY, &mut rng).is_some());
            p.refill(ANY, t0 + Duration::from_secs(60 * i));
        }
        assert_eq!(fake.0.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn requests_keep_their_distance() {
        // Always too few, so every refill wants more.
        let (mut p, fake) = pool(|| Ok(vec![passage(1)]));
        let t0 = Instant::now();
        for s in 0..30 {
            p.refill(ANY, t0 + Duration::from_secs(s));
            if p.is_fetching() {
                settle(&mut p, t0 + Duration::from_secs(s));
            }
        }
        assert_eq!(fake.0.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn failures_back_off_further_each_time() {
        let (mut p, fake) = pool(|| Err(FetchError::Failed("offline".into())));
        let t0 = Instant::now();
        for s in 0..1000 {
            p.refill(ANY, t0 + Duration::from_secs(s));
            if p.is_fetching() {
                settle(&mut p, t0 + Duration::from_secs(s));
            }
        }
        // 0, 30, 90, 210, 450, 930.
        assert_eq!(fake.0.load(Ordering::SeqCst), 6);
        assert_eq!(p.problem.as_deref(), Some("offline"));
    }

    #[test]
    fn a_busy_server_is_remembered_across_runs() {
        let dir = temp("busy");
        let fake =
            Arc::new(Fake(AtomicUsize::new(0), || Err(FetchError::Wait(Duration::from_secs(600)))));
        for _ in 0..3 {
            let mut p = Pool::open(Some(dir.clone()), Some(fake.clone()));
            let now = Instant::now();
            p.refill(ANY, now);
            if p.is_fetching() {
                settle(&mut p, now);
            }
        }
        assert_eq!(fake.0.load(Ordering::SeqCst), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn quick_restarts_keep_their_distance() {
        let dir = temp("gap");
        let run = || {
            let fake = Arc::new(Fake(AtomicUsize::new(0), || Ok(vec![passage(1)])));
            let mut p = Pool::open(Some(dir.clone()), Some(fake.clone()));
            p.refill(SPACE, Instant::now());
            if p.is_fetching() {
                settle(&mut p, Instant::now());
            }
            let wait = p.retry_in(ANY, Instant::now());
            (fake.0.load(Ordering::SeqCst), wait)
        };
        assert_eq!(run().0, 1);
        let (calls, wait) = run();
        assert_eq!(calls, 0);
        assert!(wait.is_some_and(|w| w > GAP - Duration::from_secs(2)), "{wait:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_panicking_or_empty_source_is_only_a_failure() {
        let (mut p, _) = pool(|| Ok(vec![]));
        p.refill(ANY, Instant::now());
        settle(&mut p, Instant::now());
        assert!(p.problem.is_some());
        let (mut p, _) = pool(|| panic!("boom"));
        p.refill(ANY, Instant::now());
        settle(&mut p, Instant::now());
        assert!(p.problem.is_some());
    }

    #[test]
    fn a_slow_source_never_blocks() {
        let (mut p, _) = pool(|| {
            std::thread::sleep(Duration::from_millis(300));
            Ok(vec![passage(1)])
        });
        let t = Instant::now();
        p.refill(ANY, t);
        assert!(!p.poll(t));
        assert!(p.take(1, ANY, &mut Rng::with_seed(1)).is_none());
        assert!(t.elapsed() < Duration::from_millis(150));
    }

    #[test]
    fn repeats_get_the_same_text_and_the_cache_survives() {
        let dir = temp("cache");
        let fake = Arc::new(Fake(AtomicUsize::new(0), || Ok((0..5).map(passage).collect())));
        let mut p = Pool::open(Some(dir.clone()), Some(fake));
        p.refill(ANY, Instant::now());
        settle(&mut p, Instant::now());
        let mut rng = Rng::with_seed(4);
        let a = p.take(7, ANY, &mut rng).unwrap();
        assert_eq!(p.take(7, ANY, &mut rng), Some(a.clone()));
        assert_ne!(p.take(8, ANY, &mut rng), Some(a));
        assert_eq!(reopened(&dir), 3);
        // Damage costs a line, not the cache. Escape codes never get through.
        let path = dir.join(FILE);
        let mut text = std::fs::read_to_string(&path).unwrap();
        let evil = Passage {
            text: format!("\u{1b}[2J{}", passage(9).text),
            credit: "x".into(),
            topic: Topic::Random,
        };
        text.push_str(&serde_json::to_string(&evil).unwrap());
        text.push_str("\n{broken");
        std::fs::write(&path, text).unwrap();
        assert_eq!(reopened(&dir), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_wrong_length_beats_nothing() {
        let (mut p, _) = pool(|| Ok(vec![passage(1)]));
        p.refill(ANY, Instant::now());
        settle(&mut p, Instant::now());
        assert!(
            p.take(1, Want { len: QuoteLength::Huge, ..ANY }, &mut Rng::with_seed(1)).is_some()
        );
    }

    #[test]
    fn topics_are_kept_apart() {
        let (mut p, fake) = pool(|| Ok((0..30).map(passage).collect()));
        let (t0, mut rng) = (Instant::now(), Rng::with_seed(1));
        p.refill(SPACE, t0);
        settle(&mut p, t0);
        assert!(p.take(1, ANY, &mut rng).is_none());
        assert_eq!(p.take(1, SPACE, &mut rng).unwrap().topic, Topic::Space);
        // The other topic waits its turn, then is fetched too.
        p.refill(ANY, t0);
        assert!(!p.is_fetching());
        assert_eq!(p.retry_in(ANY, t0), Some(GAP));
        assert_eq!(p.retry_in(SPACE, t0), None);
        p.refill(ANY, t0 + GAP);
        settle(&mut p, t0 + GAP);
        assert_eq!(fake.0.load(Ordering::SeqCst), 2);
        // Same texts, so they were already there under the other topic.
        assert_eq!(p.retry_in(ANY, t0 + GAP), Some(GAP));
    }

    #[test]
    fn no_automatic_retry_after_a_failure() {
        let (mut p, _) = pool(|| Err(FetchError::Failed("offline".into())));
        p.refill(ANY, Instant::now());
        settle(&mut p, Instant::now());
        assert_eq!(p.retry_in(ANY, Instant::now()), None);
    }

    #[test]
    fn the_whole_cache_stays_small() {
        let (mut p, _) = pool(|| Ok((1000..1030).map(passage).collect()));
        p.load();
        p.passages = (0..MAX_ALL).map(passage).collect();
        p.refill(SPACE, Instant::now());
        settle(&mut p, Instant::now());
        assert_eq!((p.passages.len(), p.count(Topic::Space)), (MAX_ALL, 30));
    }

    #[test]
    fn caches_from_before_topics_still_load() {
        let old = format!(r#"{{"text":"{}","credit":"x"}}"#, passage(1).text);
        assert_eq!(serde_json::from_str::<Passage>(&old).unwrap().topic, Topic::Random);
    }
}
