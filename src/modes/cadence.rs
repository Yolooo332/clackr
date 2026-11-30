//! Cadence: type words on the beat. A word's first letter is timed; the rest
//! only has to be right, and done before the next word is well on its way.

use super::{Ctx, Hud, Info, Mark, Mode, Stage, Start};
use crate::audio::Player;
use crate::config::Level;
use crate::content::tracks::{self, Chart};
use crate::engine::session::{Confidence, Difficulty, StopOnError};
use crate::engine::{Key, Outcome, Rules, Session, Summary, Target};
use crate::ui::stage;
use fastrand::Rng;
use std::time::{Duration, Instant};

pub const INFO: Info = Info {
    id: "cadence",
    help: "type lyrics and verse on the beat",
    amounts: &["cadence_level", "track"],
    ranked: false,
    make: || Box::new(Cadence::default()),
};

/// Seconds off the beat that still count as tight, and as close.
fn windows(l: Level) -> (f64, f64) {
    match l {
        Level::Easy => (0.090, 0.180),
        Level::Normal => (0.060, 0.120),
        Level::Hard => (0.040, 0.085),
    }
}

/// Keys this long before a word is due are not for it yet.
const TOO_EARLY: f64 = 1.0;
/// How long sound may take to begin.
const PATIENCE: Duration = Duration::from_secs(4);
/// How long the rest of a word that was passed by may still be typed.
const TAIL: f64 = 0.6;
/// Silence before the first word of a song without sound.
const LEAD: f64 = 2.0;

#[derive(Default)]
enum Clock {
    #[default]
    Waiting,
    /// Sound was asked for and has not been heard yet.
    Opening(Player, Instant),
    Sound(Player),
    /// No sound; the music would have begun at this moment.
    Silent(Instant),
    Over,
}

#[derive(Default)]
struct Cadence {
    chart: Option<Chart>,
    clock: Clock,
    /// Index in the chart of each word that is typed.
    due: Vec<f64>,
    tight: f64,
    close: f64,
    /// Seconds that sound and screen are behind.
    offset: f64,
    sound: bool,
    volume: u32,
    /// How late the first letter of each word was.
    late: Vec<Option<f64>>,
    marks: Vec<Mark>,
    streak: u32,
    best_streak: u32,
    points: f64,
    /// What is left of the word just passed by, and since when.
    tail: Vec<char>,
    tail_at: f64,
    problem: Option<String>,
    offset_ms: i32,
}

impl Cadence {
    /// Seconds into the music, as the player hears it.
    fn time(&self, now: Instant) -> Option<f64> {
        let t = match &self.clock {
            Clock::Sound(p) => p.position(now)?,
            Clock::Silent(t0) => match now.checked_duration_since(*t0) {
                Some(d) => d.as_secs_f64(),
                None => -(*t0 - now).as_secs_f64(),
            },
            _ => return None,
        };
        Some(t - self.offset)
    }

    fn play(&mut self, s: &mut Session, now: Instant) {
        let Some(c) = &self.chart else { return };
        s.begin(now);
        self.clock = match self.sound.then(|| c.sound.open()).flatten() {
            Some(Ok(source)) => Clock::Opening(Player::start(source, self.volume), now),
            Some(Err(e)) => {
                self.problem = Some(e);
                self.silent(now)
            }
            None => self.silent(now),
        };
    }

    /// Without sound there is nothing to wait for before the first word.
    fn silent(&self, now: Instant) -> Clock {
        let first = self.due.first().copied().unwrap_or(0.0);
        let skip = match self.chart.as_ref().and_then(|c| c.beat) {
            Some(_) => 0.0,
            None => (first - LEAD).max(0.0),
        };
        Clock::Silent(now.checked_sub(Duration::from_secs_f64(skip)).unwrap_or(now))
    }

    fn opened(&mut self, now: Instant) {
        let Clock::Opening(p, since) = &self.clock else { return };
        let problem = p.problem().or_else(|| {
            (now.saturating_duration_since(*since) > PATIENCE)
                .then(|| "sound takes too long".into())
        });
        if problem.is_some() {
            self.problem = problem;
            self.clock = self.silent(now);
        } else if p.position(now).is_some() {
            let Clock::Opening(p, _) = std::mem::take(&mut self.clock) else { return };
            self.clock = Clock::Sound(p);
        }
    }

    /// When word `i` is given up on.
    fn deadline(&self, i: usize) -> f64 {
        let at = self.due[i];
        match (self.due.get(i + 1), self.due.get(i + 2)) {
            (Some(next), after) => {
                let gap = after.map_or(0.6, |a| a - next);
                next + (gap * 0.5).clamp(0.12, 0.45)
            }
            _ => at + 2.0,
        }
    }

    /// Give marks to words that are done, and pass by those that are due to be.
    fn settle(&mut self, s: &mut Session, now: Instant) {
        self.mark(s);
        let Some(t) = self.time(now) else { return };
        while s.is_running() && self.marks.len() < self.due.len() {
            let i = s.current();
            if t < self.deadline(i) {
                break;
            }
            let n = s.typed(i).len();
            self.tail.clear();
            if n > 0 && !s.is_exact(i) {
                self.tail.extend(s.target.word(i).iter().skip(n));
                self.tail_at = t;
            }
            s.advance(now);
            self.mark(s);
        }
        if s.is_running() && self.marks.len() == self.due.len() {
            s.finish(now);
        }
    }

    fn mark(&mut self, s: &Session) {
        while self.marks.len() < s.words_done().min(self.due.len()) {
            let i = self.marks.len();
            let st = s.state(i);
            let mark = match self.late[i] {
                Some(d) if st.correct => match d.abs() {
                    d if d <= self.tight && !st.missed => Mark::Tight,
                    d if d <= self.close && !st.missed => Mark::Close,
                    _ => Mark::Off,
                },
                None if st.correct => Mark::Off,
                _ => Mark::Missed,
            };
            self.points += match mark {
                Mark::Tight => 1.0,
                Mark::Close => 0.7,
                Mark::Off => 0.3,
                Mark::Missed => 0.0,
            };
            self.streak = match mark {
                Mark::Tight | Mark::Close => self.streak + 1,
                _ => 0,
            };
            self.best_streak = self.best_streak.max(self.streak);
            self.marks.push(mark);
        }
    }

    fn score(&self) -> f64 {
        self.points * 100.0 / self.due.len().max(1) as f64
    }

    /// How late the words that were tried are, in the middle.
    fn middle(&self) -> Option<f64> {
        let mut v: Vec<f64> =
            self.late.iter().flatten().copied().filter(|d| d.abs() < 0.35).collect();
        if v.len() < 8 {
            return None;
        }
        v.sort_by(f64::total_cmp);
        Some(v[v.len() / 2])
    }
}

impl Mode for Cadence {
    fn start(&mut self, Ctx { cfg, rng, .. }: Ctx) -> Result<Start, String> {
        let chart = tracks::build(cfg, rng)?;
        let mut target = Target::new();
        for w in chart.words.iter().filter(|w| w.typed.is_some()) {
            target.push(&w.text, 0, crate::engine::Sep::Space);
            self.due.push(w.at);
        }
        let n = self.due.len();
        (self.tight, self.close) = windows(cfg.cadence_level);
        self.offset_ms = cfg.audio_offset.0;
        self.offset = cfg.audio_offset.0 as f64 / 1000.0;
        (self.sound, self.volume) = (cfg.sound, cfg.volume);
        self.late = vec![None; n];
        self.marks.reserve(n);
        // The music moves on whatever happens, so nothing holds you back.
        let rules = Rules {
            difficulty: Difficulty::Normal,
            stop_on_error: StopOnError::Off,
            confidence: Confidence::On,
            freedom: false,
            strict_space: false,
            quick_end: false,
            min_wpm: 0,
            min_accuracy: 0,
            min_burst: 0,
            ..cfg.rules()
        };
        self.chart = Some(chart);
        // Endless: the last word ends with its time, not with its last letter.
        Ok(Start { session: Session::new(target, rules, true), source: None })
    }

    fn on_key(&mut self, k: Key, s: &mut Session, now: Instant) -> bool {
        if matches!(self.clock, Clock::Waiting) {
            if matches!(k, Key::Char(_) | Key::Enter) {
                self.play(s, now);
            }
            return true;
        }
        self.settle(s, now);
        let Some(t) = self.time(now).filter(|_| s.is_running()) else { return true };
        let mut i = s.current();
        if s.typed(i).is_empty() {
            let first = s.target.word(i)[0];
            let Key::Char(c) = k else { return self.due[i] - t > TOO_EARLY };
            // The end of the word that was just passed by.
            if t - self.tail_at < TAIL
                && let Some(want) = self.tail.first().copied()
                && s.matches(want, c)
                && !s.matches(first, c)
            {
                self.tail.remove(0);
                return true;
            }
            self.tail.clear();
        } else if s.is_exact(i)
            && i + 1 < self.due.len()
            && let Key::Char(c) = k
            && s.matches(s.target.word(i + 1)[0], c)
        {
            // Space between words may be left out.
            s.advance(now);
            self.mark(s);
            i += 1;
        }
        if s.typed(i).is_empty()
            && let Key::Char(c) = k
        {
            if self.due[i] - t > TOO_EARLY {
                return true;
            }
            if s.matches(s.target.word(i)[0], c) && self.late[i].is_none() {
                self.late[i] = Some(t - self.due[i]);
                // Speed is measured from the first letter on.
                s.begin(now);
            }
        }
        false
    }

    fn on_outcome(&mut self, _o: Outcome, s: &mut Session, _rng: &mut Rng, now: Instant) {
        self.settle(s, now);
        // Nothing to wait for after the last word.
        let last = self.due.len().saturating_sub(1);
        if s.is_running() && s.current() == last && s.is_exact(last) {
            s.advance(now);
            self.settle(s, now);
        }
    }

    fn on_tick(&mut self, s: &mut Session, now: Instant) {
        self.opened(now);
        self.settle(s, now);
    }

    fn wake(&self, s: &Session, now: Instant) -> Option<Duration> {
        let soon = Duration::from_millis(8);
        let (Some(t), Some(c)) = (self.time(now), &self.chart) else {
            return matches!(self.clock, Clock::Opening(..)).then_some(soon);
        };
        let mut next = stage::changes_at(c, s.current(), t);
        if self.marks.len() < self.due.len() {
            next = next.min(self.deadline(s.current()));
        }
        Some(Duration::from_secs_f64((next - t).clamp(0.0, 1.0)).max(soon))
    }

    fn stage(&self, now: Instant) -> Option<Stage<'_>> {
        let i = self.marks.len();
        Some(Stage {
            chart: self.chart.as_ref()?,
            marks: &self.marks,
            time: self.time(now),
            last: i
                .checked_sub(1)
                .map(|i| (self.marks[i], self.late[i].map(|d| (d * 1000.0).round() as i32))),
            streak: self.streak,
            problem: self.problem.as_deref(),
        })
    }

    fn on_end(&mut self) {
        // Dropping the player fades it out.
        self.clock = Clock::Over;
    }

    fn offset_hint(&self) -> Option<i32> {
        let ms = self.offset_ms + (self.middle()? * 1000.0).round() as i32;
        (ms != self.offset_ms).then(|| ms.clamp(-500, 500))
    }

    fn verdict(&self, _s: &Summary, _seed: u64) -> Vec<(&'static str, String)> {
        let Some(c) = &self.chart else { return Vec::new() };
        let n = |m| self.marks.iter().filter(|x| **x == m).count();
        // Values have 22 columns.
        let mut v = vec![
            ("track", format!("{}, {:.0} wpm", c.title, c.speed)),
            ("rank", format!("{} ({:.0}%)", rank(self.score()), self.score())),
            ("words", format!("{} tight, {} close", n(Mark::Tight), n(Mark::Close))),
            ("", format!("{} off, {} missed", n(Mark::Off), n(Mark::Missed))),
            ("streak", self.best_streak.to_string()),
            ("beat", self.picture()),
        ];
        if let Some(d) = self.middle() {
            let ms = (d * 1000.0).round() as i32;
            let hint =
                if self.offset_hint().is_some() && ms.abs() >= 15 { ", o fixes" } else { "" };
            v.push((
                "usually",
                match ms {
                    0 => "on the beat".into(),
                    ms if ms > 0 => format!("{ms} ms late{hint}"),
                    ms => format!("{} ms early{hint}", -ms),
                },
            ));
        }
        v
    }

    fn hud(&self, _s: &Session, _now: Instant) -> Hud {
        let (done, all) = (self.marks.len(), self.due.len().max(1));
        Hud { text: format!("{done}/{all}"), progress: done as f64 / all as f64 }
    }
}

/// Columns the picture of a run takes.
const PICTURE: usize = 22;

impl Cadence {
    /// The run from start to end: = on the beat, - early, + late, x missed.
    fn picture(&self) -> String {
        let n = self.marks.len();
        let cols = n.min(PICTURE);
        (0..cols)
            .map(|c| {
                let r = c * n / cols..((c + 1) * n / cols).max(c * n / cols + 1);
                let missed = self.marks[r.clone()].iter().filter(|m| **m == Mark::Missed).count();
                let late: Vec<f64> = self.late[r.clone()].iter().flatten().copied().collect();
                if missed * 2 > r.len() || late.is_empty() {
                    return 'x';
                }
                match late.iter().sum::<f64>() / late.len() as f64 {
                    d if d.abs() <= self.tight => '=',
                    d if d > 0.0 => '+',
                    _ => '-',
                }
            })
            .collect()
    }
}

fn rank(score: f64) -> char {
    match score {
        s if s >= 92.0 => 'S',
        s if s >= 80.0 => 'A',
        s if s >= 65.0 => 'B',
        s if s >= 45.0 => 'C',
        _ => 'D',
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Millis};
    use crate::content::web::Pool;

    fn begin(set: &[(&str, &str)]) -> (Cadence, Session) {
        let mut cfg = Config::default();
        cfg.set("sound", "off").unwrap();
        for (k, v) in set {
            cfg.set(k, v).unwrap();
        }
        let mut c = Cadence::default();
        let (mut rng, mut web) = (Rng::with_seed(5), Pool::default());
        let ctx = Ctx { cfg: &cfg, rng: &mut rng, text: None, seed: 5, web: &mut web };
        let s = c.start(ctx).unwrap().session;
        (c, s)
    }

    fn press(c: &mut Cadence, s: &mut Session, k: Key, now: Instant) {
        if !c.on_key(k, s, now) {
            let o = s.on_key(k, now);
            if o != Outcome::Ignored {
                c.on_outcome(o, s, &mut Rng::with_seed(0), now);
            }
        }
    }

    fn secs(t: f64) -> Duration {
        Duration::from_secs_f64(t)
    }

    /// Type every word, its first letter `late` seconds after it is due.
    fn play(c: &mut Cadence, s: &mut Session, t0: Instant, late: f64, space: bool) -> Instant {
        press(c, s, Key::Char(' '), t0);
        let mut now = t0;
        for i in 0..c.due.len() {
            now = t0 + secs(c.due[i] + late);
            for ch in s.target.word(i).to_vec() {
                press(c, s, Key::Char(ch), now);
                now += Duration::from_millis(20);
            }
            if space {
                press(c, s, Key::Char(' '), now);
            }
        }
        now
    }

    #[test]
    fn on_the_beat_is_perfect_with_and_without_spaces() {
        for track in tracks::names().into_iter().filter(|n| n != "nothing") {
            for level in ["easy", "normal", "hard"] {
                for space in [true, false] {
                    let (mut c, mut s) = begin(&[("track", &track), ("cadence_level", level)]);
                    let t0 = Instant::now();
                    let end = play(&mut c, &mut s, t0, 0.02, space);
                    let bad = c.marks.iter().position(|m| *m != Mark::Tight);
                    assert_eq!((bad, s.is_over()), (None, true), "{track} {level} {space}");
                    assert_eq!(c.best_streak as usize, c.due.len());
                    let v = c.verdict(&s.summary(end), 5);
                    assert_eq!(v[1], ("rank", "S (100%)".into()));
                    assert_eq!(s.accuracy(), 100.0);
                    assert!(v[5].1.chars().all(|c| c == '='));
                }
            }
        }
    }

    #[test]
    fn marks_follow_the_distance_from_the_beat() {
        let first = |late| {
            let (mut c, mut s) = begin(&[]);
            play(&mut c, &mut s, Instant::now(), late, true);
            (c.marks[0], c.marks[1])
        };
        assert_eq!(first(0.05), (Mark::Tight, Mark::Tight));
        assert_eq!(first(-0.05), (Mark::Tight, Mark::Tight));
        assert_eq!(first(0.10), (Mark::Close, Mark::Close));
        assert_eq!(first(0.20), (Mark::Off, Mark::Off));
        assert_eq!(first(-0.20), (Mark::Off, Mark::Off));
    }

    #[test]
    fn the_music_moves_on_without_you() {
        let (mut c, mut s) = begin(&[]);
        let t0 = Instant::now();
        press(&mut c, &mut s, Key::Enter, t0);
        assert!(s.is_running() && c.marks.is_empty());
        c.on_tick(&mut s, t0 + secs(c.deadline(0) - 0.01));
        assert_eq!((s.current(), c.marks.len()), (0, 0));
        c.on_tick(&mut s, t0 + secs(c.deadline(0) + 0.001));
        assert_eq!((s.current(), &c.marks[..]), (1, &[Mark::Missed][..]));
        c.on_tick(&mut s, t0 + Duration::from_secs(600));
        assert!(s.is_over());
        assert!(c.marks.iter().all(|m| *m == Mark::Missed));
        assert_eq!(c.verdict(&s.summary(t0), 1)[1].1, "D (0%)");
        assert_eq!(c.offset_hint(), None);
    }

    #[test]
    fn the_end_of_a_word_passed_by_does_no_harm() {
        let (mut c, mut s) = begin(&[]);
        let (t0, due) = (Instant::now(), c.due[0]);
        press(&mut c, &mut s, Key::Char('x'), t0);
        // "dark brown": too slow with the first.
        assert_eq!(s.target.word(0).iter().collect::<String>(), "dark");
        press(&mut c, &mut s, Key::Char('d'), t0 + secs(due));
        press(&mut c, &mut s, Key::Char('a'), t0 + secs(due + 0.1));
        let now = t0 + secs(c.deadline(0) + 0.01);
        press(&mut c, &mut s, Key::Char('r'), now);
        press(&mut c, &mut s, Key::Char('k'), now);
        press(&mut c, &mut s, Key::Char(' '), now);
        assert_eq!((s.current(), s.typed(1).len(), s.errors()), (1, 0, 0));
        press(&mut c, &mut s, Key::Char('b'), now);
        assert_eq!(s.typed(1), ['b']);
    }

    #[test]
    fn a_finished_word_without_its_space_still_counts() {
        let (mut c, mut s) = begin(&[]);
        let (t0, due) = (Instant::now(), c.due[0]);
        press(&mut c, &mut s, Key::Char('x'), t0);
        for ch in "dark".chars() {
            press(&mut c, &mut s, Key::Char(ch), t0 + secs(due));
        }
        c.on_tick(&mut s, t0 + secs(c.deadline(0) + 0.001));
        assert_eq!((s.current(), c.marks[0]), (1, Mark::Tight));
    }

    #[test]
    fn keys_long_before_a_word_are_not_for_it() {
        let (mut c, mut s) = begin(&[]);
        let (t0, due) = (Instant::now(), c.due[0]);
        press(&mut c, &mut s, Key::Char('d'), t0);
        press(&mut c, &mut s, Key::Char('d'), t0 + secs(0.5));
        assert_eq!((s.typed(0).len(), s.presses()), (0, 0));
        press(&mut c, &mut s, Key::Char('d'), t0 + secs(due - 0.9));
        assert_eq!(s.typed(0), ['d']);
    }

    #[test]
    fn a_fixed_mistake_costs_the_streak_but_not_the_word() {
        let (mut c, mut s) = begin(&[]);
        let t0 = Instant::now();
        press(&mut c, &mut s, Key::Char('x'), t0);
        let at = t0 + secs(c.due[0]);
        for k in [Key::Char('d'), Key::Char('q'), Key::Backspace, Key::Char('a'), Key::Char('r')] {
            press(&mut c, &mut s, k, at);
        }
        press(&mut c, &mut s, Key::Char('k'), at);
        press(&mut c, &mut s, Key::Char(' '), at);
        assert_eq!((c.marks[0], c.streak), (Mark::Off, 0));
    }

    #[test]
    fn being_late_every_time_suggests_an_offset() {
        let (mut c, mut s) = begin(&[("audio_offset", "30")]);
        play(&mut c, &mut s, Instant::now(), 0.07, true);
        // 70 ms after the word, of which 30 were known about.
        assert_eq!(c.offset_hint(), Some(70));
        let v = c.verdict(&s.summary(Instant::now()), 1);
        assert!(v[6].1.starts_with("40 ms late"), "{}", v[6].1);
        let (mut c, mut s) = begin(&[("audio_offset", "70")]);
        play(&mut c, &mut s, Instant::now(), 0.07, true);
        assert_eq!(c.offset_hint(), None);
    }

    #[test]
    fn wakes_for_what_is_next_and_not_all_the_time() {
        let (mut c, mut s) = begin(&[]);
        let t0 = Instant::now();
        assert_eq!(c.wake(&s, t0), None);
        press(&mut c, &mut s, Key::Char('x'), t0);
        let (mut now, mut n) = (t0, 0);
        while now < t0 + Duration::from_secs(20) {
            now += c.wake(&s, now).unwrap();
            c.on_tick(&mut s, now);
            n += 1;
        }
        assert!((40..800).contains(&n), "{n}");
    }

    #[test]
    fn offsets_fit_their_setting() {
        assert_eq!(<Millis as crate::config::Value>::parse("-500"), Some(Millis(-500)));
        assert_eq!(<Millis as crate::config::Value>::parse("501"), None);
    }
}
