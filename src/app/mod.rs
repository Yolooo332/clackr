//! Screens, keys and the event loop.

mod draw;
mod input;
mod pace;

use crate::config::{self, Config, Persist, RandomTheme};
use crate::content::web::{Pool, Want};
use crate::content::{code, missions, tracks, words};
use crate::engine::{Session, Summary};
use crate::modes::{self, Ctx, Mode};
use crate::store::{self, History, Loader, Record};
use crate::ui::history;
use crate::ui::picker::Picker;
use crate::ui::results::Notes;
use crate::ui::settings::Settings;
use crate::ui::term::{self, Terminal};
use crate::ui::theme::{self, Depth, Theme};
use crate::ui::typing::Layout;
use pace::PaceCaret;
use ratatui::crossterm::event;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[allow(clippy::large_enum_variant)]
enum Screen {
    Typing,
    Results(Summary, Notes),
}

/// Drawn instead of the screen.
enum Page {
    Settings(Settings),
    History(history::Page),
}

pub struct App {
    pub cfg: Config,
    pub persist: Option<Persist>,
    depth: Depth,
    theme: Theme,
    mode: Box<dyn Mode>,
    info: &'static modes::Info,
    session: Session,
    source: Option<String>,
    /// Why there is nothing to type.
    empty: Option<String>,
    /// Text for custom and practice.
    text: Option<String>,
    seed: u64,
    rng: fastrand::Rng,
    screen: Screen,
    page: Option<Page>,
    picker: Option<Picker>,
    /// Settings as they were before a page or picker opened.
    before: Option<Config>,
    history: Loader,
    web: Pool,
    pace: Option<PaceCaret>,
    /// Speed of the run being repeated.
    repeat_wpm: Option<f64>,
    layout: Layout,
    extras: usize,
    notice: Option<String>,
    /// The terminal's colors or cursor must be set again.
    restyle: bool,
    dirty: bool,
    quit: bool,
}

/// Short enough to read out to someone.
fn new_seed() -> u64 {
    fastrand::u32(..).into()
}

/// How often to look for a passage that is being waited for.
const WEB_POLL: Duration = Duration::from_millis(100);

/// Values a setting can be stepped through.
pub fn options(key: &str) -> Vec<String> {
    match key {
        "theme" => theme::names(),
        "language" => words::PACK.names(),
        "code_language" => code::PACK.names(),
        "mission" => missions::names(),
        "track" => tracks::names(),
        "mode" => modes::REGISTRY.iter().map(|m| m.id.to_string()).collect(),
        _ => {
            let fixed = config::setting(key).map_or(&[][..], |s| (s.choices)());
            let list = if fixed.is_empty() { config::presets(key) } else { fixed };
            list.iter().map(|s| s.to_string()).collect()
        }
    }
}

/// The neighbour of `now` in `list`. Numbers not in the list go to the nearest one.
fn stepped(list: &[String], now: &str, up: bool) -> Option<String> {
    let n = list.len();
    if n == 0 {
        return None;
    }
    if let Some(i) = list.iter().position(|v| v == now) {
        return Some(list[(i + if up { 1 } else { n - 1 }) % n].clone());
    }
    let num = |s: &str| s.parse::<u32>().ok();
    let here = num(now);
    let found = if up {
        list.iter().find(|v| num(v) > here)
    } else {
        list.iter().rev().find(|v| num(v).is_some() && num(v) < here)
    };
    found.or(list.first()).cloned()
}

/// e.g. "time 30"
fn label_of(info: &modes::Info, cfg: &Config) -> String {
    let mut s = info.id.to_string();
    for (i, key) in info.amounts.iter().enumerate() {
        let v = cfg.get(key);
        if i == 0 || !matches!(v.as_str(), "any" | "1" | "random") {
            s.push(' ');
            s.push_str(&v);
        }
    }
    s
}

/// Results with the same kind can be compared.
fn kind_of(info: &modes::Info, cfg: &Config) -> String {
    let mut k = label_of(info, cfg);
    if matches!(info.id, "time" | "words") {
        k.push(' ');
        k.push_str(&cfg.language);
        if cfg.punctuation {
            k.push_str(" punctuation");
        }
        if cfg.numbers {
            k.push_str(" numbers");
        }
    }
    if info.id == "code" && !cfg.auto_indent {
        k.push_str(" own indent");
    }
    k
}

impl App {
    /// Never touches the disk, except to read a theme or word list by name.
    pub fn new(mut cfg: Config, depth: Depth, seed: Option<u64>) -> Self {
        let mut notice = None;
        let theme = Theme::load(&cfg, depth).unwrap_or_else(|e| {
            notice = Some(e);
            cfg.theme = Config::default().theme;
            Theme::load(&cfg, depth).expect("bundled theme")
        });
        let info = modes::find(&cfg.mode).unwrap_or_else(|| {
            notice = Some(format!("no mode `{}`", cfg.mode));
            cfg.mode = modes::REGISTRY[0].id.into();
            &modes::REGISTRY[0]
        });
        let seed = seed.unwrap_or_else(new_seed);
        Self {
            depth,
            theme,
            mode: (info.make)(),
            info,
            session: Session::new(Default::default(), cfg.rules(), false),
            source: None,
            empty: None,
            text: None,
            seed,
            rng: fastrand::Rng::new(),
            screen: Screen::Typing,
            page: None,
            picker: None,
            before: None,
            history: Loader::Ready(History::default()),
            web: Pool::default(),
            pace: None,
            repeat_wpm: None,
            layout: Layout::default(),
            extras: 0,
            notice,
            restyle: true,
            dirty: true,
            quit: false,
            persist: None,
            cfg,
        }
        .begun(seed)
    }

    fn begun(mut self, seed: u64) -> Self {
        self.begin(seed);
        self
    }

    /// Start reading saved results. Call after the first frame.
    pub fn load_history(&mut self, path: PathBuf) {
        self.history = Loader::start(path);
    }

    /// Where web passages come from. Nothing is fetched until web mode is used.
    pub fn set_web(&mut self, web: Pool) {
        self.web = web;
        if self.info.id == "web" {
            self.begin(self.seed);
        }
    }

    /// Text for custom mode.
    pub fn set_text(&mut self, text: String) {
        self.text = Some(text);
        self.begin(self.seed);
    }

    pub fn warn(&mut self, text: String) {
        self.notice = Some(text);
    }

    fn begin(&mut self, seed: u64) {
        self.seed = seed;
        self.rng = fastrand::Rng::with_seed(seed);
        self.mode = (self.info.make)();
        let ctx = Ctx {
            cfg: &self.cfg,
            rng: &mut self.rng,
            text: self.text.as_deref(),
            seed,
            web: &mut self.web,
        };
        match self.mode.start(ctx) {
            Ok(start) => {
                self.session = start.session;
                self.source = start.source;
                self.empty = None;
            }
            Err(e) => {
                self.session = Session::new(Default::default(), self.cfg.rules(), false);
                self.source = None;
                self.empty = Some(e);
            }
        }
        self.layout = Layout::default();
        self.extras = 0;
        self.pace = None;
        self.screen = Screen::Typing;
        self.dirty = true;
    }

    fn restart(&mut self, same: bool) {
        self.repeat_wpm = match &self.screen {
            Screen::Results(s, _) if same => Some(s.wpm),
            _ => None,
        };
        // Practice is left by asking for a new test.
        if !same && modes::find(self.info.id).is_none() {
            self.info = modes::find(&self.cfg.mode).unwrap_or(&modes::REGISTRY[0]);
            self.text = None;
        }
        if !same {
            self.random_theme();
        }
        self.begin(if same { self.seed } else { new_seed() });
    }

    fn practice(&mut self) {
        let Screen::Results(s, _) = &self.screen else { return };
        let words: Vec<String> = s
            .missed_words
            .iter()
            .filter(|i| **i < self.session.target.len())
            .map(|&i| self.session.target.word(i))
            .map(|w| w.iter().collect::<String>().trim().to_string())
            .collect();
        if words.is_empty() {
            self.notice = Some("no missed words".into());
            self.dirty = true;
            return;
        }
        self.text = Some(words.join(" "));
        self.info = &modes::practice::INFO;
        self.repeat_wpm = None;
        self.begin(new_seed());
    }

    fn random_theme(&mut self) {
        let names: Vec<String> = match self.cfg.random_theme {
            RandomTheme::Off => return,
            RandomTheme::All => theme::names(),
            RandomTheme::Favorites => {
                self.cfg.favorites().into_iter().map(str::to_string).collect()
            }
        };
        let others: Vec<&String> = names.iter().filter(|n| **n != self.theme.name).collect();
        if !others.is_empty() {
            // The saved theme stays as it is.
            let name = others[fastrand::usize(..others.len())].clone();
            self.show_theme(&name);
        }
    }

    fn show_theme(&mut self, name: &str) {
        let cfg = Config { theme: name.into(), ..self.cfg.clone() };
        match Theme::load(&cfg, self.depth) {
            Ok(t) => self.theme = t,
            Err(e) => self.notice = Some(e),
        }
        self.restyle = true;
        self.dirty = true;
    }

    fn running(&self) -> bool {
        matches!(self.screen, Screen::Typing) && self.session.is_running()
    }

    fn covered(&self) -> bool {
        self.page.is_some() || self.picker.is_some()
    }

    /// Time until something changes without a key press.
    fn next_tick(&self, now: Instant) -> Option<Duration> {
        if self.wants_web() {
            if self.web.is_fetching() {
                return Some(WEB_POLL);
            }
            let wait = self.web.retry_in(Want::of(&self.cfg), now)?;
            return Some(wait.max(WEB_POLL));
        }
        if !self.running() {
            return None;
        }
        let at = self.session.elapsed(now);
        // Whole seconds, so the counter changes on time and nothing wakes in between.
        let mut wait = Duration::from_secs(at.as_secs() + 1) - at;
        if let Some(l) = self.mode.limit() {
            wait = wait.min(l.saturating_sub(at));
        }
        if let Some(w) = self.mode.wake(&self.session, now) {
            wait = wait.min(w.max(Duration::from_millis(1)));
        }
        if let Some(p) = &self.pace {
            wait = wait.min(p.next(at));
        }
        Some(wait)
    }

    /// Apply anything that is due by `now`. Runs before every key, so keys
    /// pressed after time is up never count.
    fn advance(&mut self, now: Instant) {
        if !self.running() {
            return;
        }
        if let (Some(limit), Some(t0)) = (self.mode.limit(), self.session.started_at())
            && now >= t0 + limit
        {
            self.session.finish(t0 + limit);
            self.show_results(now);
            return;
        }
        self.mode.on_tick(&mut self.session, now);
        if self.session.is_over() {
            self.show_results(now);
        } else if let Some(why) = self.session.below_minimum(now) {
            self.session.fail(why, now);
            self.show_results(now);
        }
    }

    /// A passage would replace what is shown.
    fn wants_web(&self) -> bool {
        self.mode.wants_web()
            && !self.cfg.offline
            && matches!(self.screen, Screen::Typing)
            && !self.session.has_started()
    }

    pub fn on_tick(&mut self, now: Instant) {
        if self.wants_web() {
            if !self.web.is_fetching() {
                if self.web.retry_in(Want::of(&self.cfg), now) == Some(Duration::ZERO) {
                    self.web.refill(Want::of(&self.cfg), now);
                }
            } else if self.web.poll(now) {
                // If something is open over this test it is replaced later.
                if !self.covered() {
                    self.begin(self.seed);
                }
            } else if !self.web.is_fetching() {
                self.notice = self.web.problem.as_ref().map(|why| format!("web: {why}"));
                self.dirty = true;
            }
            return;
        }
        self.advance(now);
        self.dirty = true;
    }

    fn show_results(&mut self, now: Instant) {
        self.mode.on_end();
        let s = self.session.summary(now);
        let kind = kind_of(self.info, &self.cfg);
        let mut n = Notes {
            label: label_of(self.info, &self.cfg),
            source: self.source.clone(),
            rows: self.mode.verdict(&s, self.seed),
            tag: self.cfg.tag.clone(),
            unsaved: self.unsaved(&s),
            ..Notes::default()
        };
        if self.info.ranked {
            n.best = self.history.get().best(&kind);
            n.new_best = n.unsaved.is_none() && n.best.is_none_or(|b| s.wpm > b);
        }
        if n.unsaved.is_none() {
            let r = Record {
                at: store::now(),
                kind,
                wpm: s.wpm,
                raw: s.raw,
                accuracy: s.accuracy,
                consistency: s.consistency,
                secs: s.elapsed.as_secs_f64(),
                tag: self.cfg.tag.clone(),
            };
            if let Err(e) = self.history.get().add(r) {
                self.notice = Some(format!("could not save the result: {e}"));
            }
        }
        self.screen = Screen::Results(s, n);
        self.dirty = true;
    }

    fn unsaved(&self, s: &Summary) -> Option<&'static str> {
        if !self.cfg.save_results {
            Some("saving is off")
        } else if s.failed.is_some() {
            Some("failed")
        } else if modes::find(self.info.id).is_none() {
            Some("practice")
        } else if s.elapsed < Duration::from_secs(1) {
            Some("too short")
        } else if s.wpm < 1.0 {
            Some("too slow")
        } else {
            None
        }
    }

    // ---- running

    /// Draw if anything changed.
    pub fn flush<W: Write>(&mut self, t: &mut Terminal<W>) -> io::Result<()> {
        if std::mem::take(&mut self.restyle) {
            term::apply(t, &self.theme, self.cfg.caret)?;
        }
        if std::mem::take(&mut self.dirty) {
            term::draw(t, |f| self.draw(f))?;
        }
        Ok(())
    }

    pub fn run<W: Write>(
        &mut self,
        t: &mut Terminal<W>,
        history: Option<PathBuf>,
    ) -> io::Result<()> {
        self.flush(t)?;
        if let Some(path) = history {
            self.load_history(path);
        }
        loop {
            self.flush(t)?;
            // Lets tools/e2e.sh check that a crash leaves the terminal usable.
            assert!(std::env::var_os("CLACKR_PANIC").is_none(), "requested by CLACKR_PANIC");
            if let Some(wait) = self.next_tick(Instant::now())
                && !event::poll(wait)?
            {
                self.on_tick(Instant::now());
                continue;
            }
            // Handle everything already waiting, then draw once.
            loop {
                let ev = event::read()?;
                self.on_event(ev, Instant::now());
                if self.quit {
                    return Ok(());
                }
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
