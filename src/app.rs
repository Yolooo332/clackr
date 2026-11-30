//! Screens, keys and the event loop.

use crate::config::{self, Caret, Config, Pace, QuickRestart, RandomTheme, SETTINGS, Timer};
use crate::content::web::{Pool, Want};
use crate::content::{code, missions, tracks, words};
use crate::engine::{Key, Outcome, Sep, Session, Summary};
use crate::modes::{self, Ctx, Mode};
use crate::store::{self, History, Loader, Record};
use crate::ui::picker::{Act, Go, Item, Picker};
use crate::ui::results::{self, Notes};
use crate::ui::settings::Settings;
use crate::ui::term::{self, Terminal};
use crate::ui::theme::{self, Depth, Theme};
use crate::ui::typing::{Ghost, Layout, View};
use crate::ui::{console, history, stage};
use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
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

/// The second caret.
struct PaceCaret {
    wpm: f64,
    word: usize,
    /// Characters before `word`, counting one per separator.
    before: usize,
}

impl PaceCaret {
    /// Characters the pace has covered.
    fn chars(&self, at: Duration) -> usize {
        (self.wpm * at.as_secs_f64() / 12.0) as usize
    }

    fn advance(&mut self, s: &Session, at: Duration) -> Ghost {
        let n = self.chars(at);
        while self.word + 1 < s.target.len()
            && n > self.before + s.target.words[self.word].len as usize
        {
            self.before += s.target.words[self.word].len as usize + 1;
            self.word += 1;
        }
        (self.word, n - self.before.min(n))
    }

    /// Time until it moves again.
    fn next(&self, at: Duration) -> Duration {
        let due = (self.chars(at) + 1) as f64 * 12.0 / self.wpm;
        Duration::from_secs_f64((due - at.as_secs_f64()).max(0.001))
    }
}

/// Writes settings changed inside the app, but not this run's options.
pub struct Persist {
    /// What is in the file.
    pub saved: Config,
    /// What the app started with.
    pub started: Config,
}

impl Persist {
    fn save(&mut self, now: &Config) -> io::Result<()> {
        let mut next = self.saved.clone();
        for s in SETTINGS {
            let v = (s.get)(now);
            if v != (s.get)(&self.started) {
                (s.set)(&mut next, &v);
            }
        }
        if next != self.saved {
            next.save()?;
            self.saved = next;
            self.started = now.clone();
        }
        Ok(())
    }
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
        "language" => words::names(),
        "code_language" => code::names(),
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

/// Any value can be typed, not only the listed ones.
fn is_free(key: &str) -> bool {
    matches!(key, "tag" | "favorites")
        || (!config::presets(key).is_empty()
            && config::setting(key).is_some_and(|s| (s.choices)().is_empty()))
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

/// Windows reports AltGr, which types characters such as @ on many layouts, as
/// Ctrl and Alt together.
fn alt_gr(k: &mut KeyEvent) {
    let both = KeyModifiers::CONTROL | KeyModifiers::ALT;
    if matches!(k.code, KeyCode::Char(_)) && k.modifiers.contains(both) {
        k.modifiers -= both;
    }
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

    pub fn on_event(&mut self, ev: Event, now: Instant) {
        match ev {
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                self.advance(now);
                self.on_key(k, now);
            }
            Event::Resize(..) => self.dirty = true,
            // Pasting is not typing, but it can supply the text for custom mode.
            Event::Paste(p) if self.info.id == "custom" && !self.covered() && !self.running() => {
                self.set_text(p.replace('\r', "\n"));
            }
            _ => {}
        }
    }

    fn on_key(&mut self, mut k: KeyEvent, now: Instant) {
        if cfg!(windows) {
            alt_gr(&mut k);
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(k.code, KeyCode::Char('c' | 'q')) {
            self.quit = true;
            return;
        }
        if self.picker.is_some() {
            return self.picker_key(k, ctrl);
        }
        match k.code {
            KeyCode::Char('p') if ctrl => return self.open_palette(),
            KeyCode::Char('s') if ctrl => return self.open_settings(),
            KeyCode::Char('r') if ctrl => return self.open_history(),
            KeyCode::Char('t') if ctrl => return self.next_theme(),
            _ => {}
        }
        if self.page.is_some() {
            return self.page_key(k);
        }
        if k.code == KeyCode::Tab && matches!(self.screen, Screen::Typing) && self.types_indent() {
            return self.type_indent(now);
        }
        if self.is_restart(k.code) {
            return self.restart(false);
        }
        match self.screen {
            Screen::Results(..) => self.results_key(k),
            Screen::Typing => self.typing_key(k, ctrl, now),
        }
    }

    fn is_restart(&self, code: KeyCode) -> bool {
        match self.cfg.quick_restart {
            QuickRestart::Tab => code == KeyCode::Tab,
            QuickRestart::Esc => {
                code == KeyCode::Esc && self.session.has_started() && !self.mode.esc_finishes()
            }
            // Enter is still a key to type where the text has line breaks.
            QuickRestart::Enter => {
                let s = &self.session;
                code == KeyCode::Enter
                    && (matches!(self.screen, Screen::Results(..))
                        || !s.is_zen() && s.target.words.iter().all(|w| w.sep == Sep::Space))
            }
        }
    }

    /// Indentation is typed by hand, so Tab belongs to the text.
    fn types_indent(&self) -> bool {
        self.info.id == "code" && !self.cfg.auto_indent && self.empty.is_none()
    }

    /// Spaces up to the next stop, as an editor would put them.
    fn type_indent(&mut self, now: Instant) {
        let s = &self.session;
        let (i, k) = (s.current(), s.typed(s.current()).len());
        let width = code::tab_width(&self.cfg.code_language);
        let left = s.target.indent_left(i, k);
        for _ in 0..left.min(width - k % width) {
            self.type_key(Key::Char(' '), now);
        }
    }

    /// The key that continues the text without a mistake.
    pub(crate) fn right_key(&self) -> Option<KeyCode> {
        if !matches!(self.screen, Screen::Typing) || self.session.target.is_empty() {
            return None;
        }
        let s = &self.session;
        let (i, k) = (s.current(), s.typed(s.current()).len());
        Some(match s.target.word(i).get(k) {
            Some(' ') if self.types_indent() => KeyCode::Tab,
            Some(c) => KeyCode::Char(*c),
            None if s.target.words[i].sep == Sep::Newline => KeyCode::Enter,
            None => KeyCode::Char(' '),
        })
    }

    fn results_key(&mut self, k: KeyEvent) {
        let plain = !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match k.code {
            KeyCode::Enter | KeyCode::Tab => self.restart(false),
            KeyCode::Char('r') if plain => self.restart(true),
            KeyCode::Char('p') if plain => self.practice(),
            KeyCode::Char('o') if plain => {
                if let Some(ms) = self.mode.offset_hint() {
                    self.cfg.audio_offset = config::Millis(ms);
                    self.save();
                    self.notice = Some(format!("audio offset is now {ms} ms"));
                    self.dirty = true;
                }
            }
            KeyCode::Char('q') if plain => self.quit = true,
            KeyCode::Esc => self.quit = true,
            _ => {}
        }
    }

    fn typing_key(&mut self, k: KeyEvent, ctrl: bool, now: Instant) {
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        let fresh = !self.session.has_started();
        let key = match k.code {
            KeyCode::Esc if self.session.is_running() => {
                if self.mode.esc_finishes() {
                    self.session.finish(now);
                    self.show_results(now);
                } else {
                    self.restart(false);
                }
                return;
            }
            KeyCode::Esc => {
                self.quit = true;
                return;
            }
            KeyCode::Left | KeyCode::Right if fresh => {
                let second = usize::from(k.modifiers.contains(KeyModifiers::SHIFT));
                return self.change_amount(second, k.code == KeyCode::Right);
            }
            KeyCode::Up | KeyCode::Down if fresh => {
                return self.change_mode(k.code == KeyCode::Down);
            }
            KeyCode::Backspace if ctrl || alt => Key::DeleteWord,
            // What Ctrl+Backspace sends without the kitty protocol.
            KeyCode::Char('h' | 'w') if ctrl => Key::DeleteWord,
            KeyCode::Backspace => Key::Backspace,
            KeyCode::Enter => Key::Enter,
            KeyCode::Char(c) if !ctrl && !alt => Key::Char(c),
            _ => return,
        };
        self.type_key(key, now);
    }

    fn type_key(&mut self, key: Key, now: Instant) {
        if self.session.target.is_empty() {
            return;
        }
        if self.mode.on_key(key, &mut self.session, now) {
            self.notice = None;
            self.dirty = true;
            if self.session.is_over() {
                self.show_results(now);
            }
            return;
        }
        let fresh = !self.session.has_started();
        let before = (self.session.current(), self.session.extra(self.session.current()));
        let o = self.session.on_key(key, now);
        if o == Outcome::Ignored {
            return;
        }
        self.dirty = true;
        self.notice = None;
        if fresh {
            self.start_pace();
        }
        self.mode.on_outcome(o, &mut self.session, &mut self.rng, now);
        if !self.session.is_zen() {
            // Only the current word can gain or lose extras, except when deleting
            // back into an earlier word.
            let after = self.session.extra(before.0);
            self.extras = self.extras + after - before.1;
            let cur = self.session.current();
            if cur < before.0 && key == Key::DeleteWord {
                self.extras = (0..self.session.target.len().min(cur + 1))
                    .map(|i| self.session.extra(i))
                    .sum();
            }
        }
        if self.session.is_over() {
            self.show_results(now);
        }
    }

    fn start_pace(&mut self) {
        if self.session.is_zen() {
            return;
        }
        let wpm = match (self.repeat_wpm.filter(|_| self.cfg.repeat_pace), self.cfg.pace) {
            (Some(w), _) => Some(w),
            (_, Pace::Off) => None,
            (_, Pace::Custom) => Some(self.cfg.pace_wpm as f64),
            (_, p) => {
                let kind = kind_of(self.info, &self.cfg);
                let h = self.history.get();
                match p {
                    Pace::Best => h.best(&kind),
                    Pace::Last => h.last(&kind),
                    _ => h.average(&kind),
                }
            }
        };
        self.pace = wpm.filter(|w| *w >= 1.0).map(|wpm| PaceCaret { wpm, word: 0, before: 0 });
    }

    fn change_mode(&mut self, down: bool) {
        let n = modes::REGISTRY.len();
        let i = modes::REGISTRY.iter().position(|m| m.id == self.info.id).unwrap_or(0);
        self.info = &modes::REGISTRY[(i + if down { 1 } else { n - 1 }) % n];
        self.cfg.mode = self.info.id.into();
        self.restart(false);
    }

    fn change_amount(&mut self, which: usize, up: bool) {
        let Some(key) = self.info.amounts.get(which) else { return };
        if let Some(v) = stepped(&options(key), &self.cfg.get(key), up) {
            let _ = self.cfg.set(key, &v);
            self.restart(false);
        }
    }

    fn next_theme(&mut self) {
        if let Some(v) = stepped(&theme::names(), &self.theme.name.clone(), true) {
            self.cfg.theme = v.clone();
            self.show_theme(&v);
        }
    }

    // ---- pages and pickers

    /// A test cannot be paused, so opening anything over one abandons it.
    fn cover(&mut self) {
        if self.running() {
            self.restart(false);
        }
        if self.before.is_none() {
            self.before = Some(self.cfg.clone());
        }
        self.dirty = true;
    }

    /// Called when a page or picker closes. Applies and saves what changed.
    fn uncover(&mut self) {
        self.dirty = true;
        if self.covered() {
            return;
        }
        let Some(old) = self.before.take() else { return };
        self.save();
        let look = |c: &Config| (c.theme.clone(), c.background, c.caret);
        if look(&old) != look(&self.cfg) {
            self.show_theme(&self.cfg.theme.clone());
        }
        if old == self.cfg && !self.wants_web() {
            return;
        }
        if old.mode != self.cfg.mode {
            match modes::find(&self.cfg.mode) {
                Some(m) => self.info = m,
                None => self.notice = Some(format!("no mode `{}`", self.cfg.mode)),
            }
            self.screen = Screen::Typing;
        }
        if matches!(self.screen, Screen::Typing) {
            self.begin(self.seed);
        }
    }

    /// Write settings changed in the app.
    pub fn save(&mut self) {
        if let Some(p) = &mut self.persist
            && let Err(e) = p.save(&self.cfg)
        {
            self.notice = Some(format!("could not save settings: {e}"));
        }
    }

    fn open_settings(&mut self) {
        self.cover();
        self.page = Some(Page::Settings(Settings::default()));
    }

    fn open_history(&mut self) {
        self.cover();
        self.page = Some(Page::History(history::Page::default()));
    }

    fn open_palette(&mut self) {
        self.cover();
        let go = |label: &str, detail: &str, go| Item {
            label: label.into(),
            detail: detail.into(),
            act: Act::Go(go),
        };
        let mut items = vec![go("new test", "", Go::New), go("repeat test", "", Go::Repeat)];
        if matches!(&self.screen, Screen::Results(s, _) if !s.missed_words.is_empty()) {
            items.push(go("practice missed words", "", Go::Practice));
        }
        items.push(go("settings", "ctrl+s", Go::Settings));
        items.push(go("history", "ctrl+r", Go::History));
        items.extend(SETTINGS.iter().map(|s| Item {
            label: s.key.replace('_', " "),
            detail: (s.get)(&self.cfg),
            act: Act::Choose(s.key),
        }));
        items.push(go("quit", "ctrl+c", Go::Quit));
        self.picker = Some(Picker::new("commands", items));
    }

    fn choose(&mut self, key: &'static str) {
        self.cover();
        let mut p = Picker::choose(key, options(key), &self.cfg.get(key), is_free(key));
        if key == "theme" {
            for name in self.cfg.favorites() {
                p.detail(name, "favorite");
            }
            p.title = "theme   ctrl+f favorite".into();
        }
        self.picker = Some(p);
    }

    fn picker_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(p) = &mut self.picker else { return };
        self.dirty = true;
        let choosing_theme = p.key == Some("theme");
        match k.code {
            KeyCode::Esc => {
                self.picker = None;
                if choosing_theme {
                    // Undo the preview.
                    self.show_theme(&self.cfg.theme.clone());
                }
                return self.uncover();
            }
            KeyCode::Down | KeyCode::Tab => p.step(1),
            KeyCode::Up | KeyCode::BackTab => p.step(-1),
            KeyCode::PageDown => p.step(8),
            KeyCode::PageUp => p.step(-8),
            KeyCode::Char('n') if ctrl => p.step(1),
            KeyCode::Char('p') if ctrl => p.step(-1),
            KeyCode::Char('f') if ctrl && choosing_theme => {
                if let Some(name) = p.selected().map(|i| i.label.clone()) {
                    self.cfg.toggle_favorite(&name);
                    let on = self.cfg.favorites().contains(&name.as_str());
                    p.detail(&name, if on { "favorite" } else { "" });
                }
                return;
            }
            KeyCode::Backspace => p.backspace(),
            KeyCode::Char(c) if !ctrl => p.type_char(c),
            KeyCode::Enter => {
                let Some(act) = p.selected().map(|i| i.act.clone()) else { return };
                return self.act(act);
            }
            _ => return,
        }
        if choosing_theme && let Some(name) = self.picker.as_ref().and_then(Picker::selected) {
            let name = name.label.clone();
            self.show_theme(&name);
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Choose(key) => self.choose(key),
            Act::Set(key, value) => match self.cfg.set(key, &value) {
                Ok(()) => {
                    self.picker = None;
                    self.uncover();
                }
                Err(e) => self.notice = Some(e),
            },
            Act::Go(go) => {
                self.picker = None;
                self.uncover();
                match go {
                    Go::New => {
                        self.page = None;
                        self.restart(false);
                    }
                    Go::Repeat => {
                        self.page = None;
                        self.restart(true);
                    }
                    Go::Practice => {
                        self.page = None;
                        self.practice();
                    }
                    Go::Settings => self.open_settings(),
                    Go::History => self.open_history(),
                    Go::Quit => self.quit = true,
                }
                // A page closed above also has to settle.
                self.uncover();
            }
        }
    }

    fn page_key(&mut self, k: KeyEvent) {
        self.dirty = true;
        if k.code == KeyCode::Esc {
            self.page = None;
            return self.uncover();
        }
        match &mut self.page {
            Some(Page::Settings(s)) => match k.code {
                KeyCode::Down | KeyCode::Tab => s.step(1),
                KeyCode::Up | KeyCode::BackTab => s.step(-1),
                KeyCode::PageDown => s.step(8),
                KeyCode::PageUp => s.step(-8),
                KeyCode::Left | KeyCode::Right => {
                    let key = s.selected().key;
                    let next = stepped(&options(key), &self.cfg.get(key), k.code == KeyCode::Right);
                    if let Some(v) = next {
                        let _ = self.cfg.set(key, &v);
                        if matches!(key, "theme" | "background" | "caret") {
                            self.show_theme(&self.cfg.theme.clone());
                        }
                    }
                }
                KeyCode::Enter => {
                    let key = s.selected().key;
                    self.choose(key);
                }
                _ => {}
            },
            Some(Page::History(h)) => match k.code {
                KeyCode::Down => h.step(1),
                KeyCode::Up => h.step(-1),
                KeyCode::PageDown => h.step(10),
                KeyCode::PageUp => h.step(-10),
                KeyCode::Char('f') => h.only_kind = !h.only_kind,
                _ => {}
            },
            None => {}
        }
    }

    // ---- drawing

    pub fn draw(&mut self, f: &mut Frame) {
        self.draw_at(f, Instant::now());
    }

    pub fn draw_at(&mut self, f: &mut Frame, now: Instant) {
        let area = f.area();
        let t = &self.theme;
        if t.bg != ratatui::style::Color::Reset {
            f.buffer_mut().set_style(area, Style::new().bg(t.bg));
        }
        let width = (self.cfg.width.clamp(10, 400) as u16).min(area.width.saturating_sub(4)).max(1);
        let col = Rect { x: area.x + (area.width - width.min(area.width)) / 2, width, ..area }
            .intersection(area);
        let row = |y: u16, h: u16| Rect { y: area.y + y, height: h, ..col }.intersection(area);
        let quiet = self.running() && !self.covered();
        let tall = area.height >= 9;

        if !quiet && tall {
            let head = Line::from(vec![
                Span::styled("clackr", t.accent),
                Span::styled("  ", t.dim),
                Span::styled(t.name.as_str(), t.dim),
            ]);
            f.render_widget(head, row(1, 1));
            if let Some(n) = &self.notice {
                let p = Paragraph::new(n.as_str()).style(t.error).alignment(Alignment::Right);
                f.render_widget(p, row(1, 1));
            }
        }
        let body = row(3, area.height.saturating_sub(5));
        let mut tips = "";
        match (&mut self.page, &self.screen) {
            (Some(Page::Settings(s)), _) => {
                s.render(f, body, &self.cfg, t);
                tips = "↑↓ move   ←→ change   enter choose   esc back";
            }
            (Some(Page::History(h)), _) => {
                tips = "↑↓ scroll   f this test only   esc back";
                let kind = kind_of(self.info, &self.cfg);
                h.render(f, body, self.history.get(), &kind, &self.cfg, t);
            }
            (None, Screen::Results(s, n)) => {
                results::render(f, body, s, n, (self.cfg.unit, self.cfg.decimals), t);
                tips = "enter next   r repeat   p practice   ctrl+p commands   esc quit";
            }
            (None, Screen::Typing) => {
                self.draw_typing(f, col, now);
                if !quiet {
                    tips = if self.info.id == "zen" {
                        "↑↓ mode   just type   esc finish   ctrl+p commands"
                    } else if self.types_indent() {
                        "←→ language   ↑↓ mode   tab indent   ctrl+p commands   esc quit"
                    } else if self.info.id == "code" {
                        match self.cfg.quick_restart {
                            QuickRestart::Tab => {
                                "←→ language   shift+←→ snippets   ↑↓ mode   tab new   ctrl+p commands"
                            }
                            _ => "←→ language   shift+←→ snippets   ↑↓ mode   ctrl+p commands",
                        }
                    } else if self.info.id == "cadence" {
                        "←→ level   shift+←→ track   ↑↓ mode   ctrl+p commands   esc quit"
                    } else if self.info.id == "breach" {
                        "←→ level   shift+←→ mission   ↑↓ mode   ctrl+p commands   esc quit"
                    } else if self.info.id == "web" {
                        match self.cfg.quick_restart {
                            QuickRestart::Tab => {
                                "←→ topic   shift+←→ length   ↑↓ mode   tab new   ctrl+p commands"
                            }
                            _ => "←→ topic   shift+←→ length   ↑↓ mode   ctrl+p commands",
                        }
                    } else {
                        match self.cfg.quick_restart {
                            QuickRestart::Tab => {
                                "←→ length   ↑↓ mode   tab new   ctrl+p commands   esc quit"
                            }
                            QuickRestart::Esc => {
                                "←→ length   ↑↓ mode   esc new   ctrl+p commands   ctrl+c quit"
                            }
                            QuickRestart::Enter => {
                                "←→ length   ↑↓ mode   enter new   ctrl+p commands   esc quit"
                            }
                        }
                    };
                }
            }
        }
        let t = &self.theme;
        if self.cfg.key_tips && tall {
            let p = Paragraph::new(tips).style(t.dim).alignment(Alignment::Center);
            f.render_widget(p, row(area.height - 2, 1));
        }
        if let Some(p) = &self.picker {
            p.render(f, t);
        }
    }

    fn draw_typing(&mut self, f: &mut Frame, col: Rect, now: Instant) {
        let area = f.area();
        let t = &self.theme;
        let row = |y: u16, h: u16| Rect { y: area.y + y, height: h, ..col }.intersection(area);
        let tape = self.cfg.tape != config::Tape::Off;
        let wanted = (self.cfg.lines.clamp(1, 50) as u16)
            .max(self.mode.lines().min(area.height.saturating_sub(8)));
        let lines = if tape { 1 } else { wanted }.min(area.height);
        let top = (area.height.saturating_sub(lines) / 2).min(area.height - lines);
        if self.mode.console().is_some() {
            return self.draw_console(f, col, now);
        }
        if self.empty.is_none() && self.mode.stage(now).is_some() {
            return self.draw_stage(f, col, now);
        }
        if let Some(why) = &self.empty {
            let p = Paragraph::new(why.as_str()).style(t.dim).alignment(Alignment::Center);
            f.render_widget(p, row(top, 1));
        }
        let at = self.session.elapsed(now);
        let ghost = match &mut self.pace {
            Some(p) if self.session.is_running() => Some(p.advance(&self.session, at)),
            _ => None,
        };
        if !tape {
            self.layout.update(&self.session, col.width, self.extras, self.cfg.hide_extra);
        }
        let view =
            View { session: &self.session, layout: &self.layout, theme: t, cfg: &self.cfg, ghost };
        let cursor = view.render(row(top, lines), f.buffer_mut());
        if let Some(p) = cursor
            && self.cfg.caret != Caret::Off
            && !self.covered()
        {
            f.set_cursor_position(p);
        }
        // Credit, below the text and out of the way once typing starts.
        if let Some(src) = &self.source
            && self.info.id == "web"
            && !self.session.has_started()
            && top + lines + 5 <= area.height
        {
            for (i, l) in src.lines().take(3).enumerate() {
                let p = Paragraph::new(l).style(t.dim);
                let y = top + lines + 1 + i as u16;
                if y + 3 < area.height {
                    f.render_widget(p, row(y, 1));
                }
            }
        }
        if top < 2 {
            return;
        }
        let hud = row(top - 2, 1);
        if !self.session.has_started() {
            self.draw_menu(f, col, top);
            return;
        }
        let h = self.mode.hud(&self.session, now);
        if self.cfg.timer == Timer::Bar && top >= 4 {
            let full = hud.width as usize;
            let done = (h.progress.clamp(0.0, 1.0) * full as f64).round() as usize;
            let bar = Line::from(vec![
                Span::styled("━".repeat(done), t.accent),
                Span::styled("─".repeat(full - done), t.dim),
            ]);
            f.render_widget(bar, row(top - 4, 1));
        }
        f.render_widget(self.hud_line(&h.text, now), hud);
        if self.cfg.caps_warning && self.session.caps_suspected() {
            let p = Paragraph::new("caps lock?").style(t.error).alignment(Alignment::Right);
            f.render_widget(p, hud);
        }
    }

    fn draw_console(&mut self, f: &mut Frame, col: Rect, now: Instant) {
        let area = f.area();
        let at = self.session.elapsed(now);
        let ghost = match &mut self.pace {
            Some(p) if self.session.is_running() => Some(p.advance(&self.session, at)),
            _ => None,
        };
        let Some(c) = self.mode.console() else { return };
        let t = &self.theme;
        let row = |y: u16, h: u16| Rect { y: area.y + y, height: h, ..col }.intersection(area);
        let view =
            View { session: &self.session, layout: &self.layout, theme: t, cfg: &self.cfg, ghost };
        // Small terminals keep only the shell and the meter.
        let (hud, goal, shell) = match area.height {
            0..=3 => (None, None, row(0, area.height)),
            4..=11 => (Some(row(0, 1)), None, row(1, area.height - 1)),
            h => (Some(row(3, 1)), Some(row(5, 1)), row(7, h - 10)),
        };
        if let Some(r) = hud {
            if self.session.has_started() {
                let mut spans = console::meter(self.mode.trace_at(&self.session, now), t);
                let h = self.mode.hud(&self.session, now);
                spans.extend(self.hud_line(&h.text, now).spans);
                f.render_widget(Line::from(spans), r);
                if self.cfg.caps_warning && self.session.caps_suspected() {
                    let p = Paragraph::new("caps lock?").style(t.error);
                    f.render_widget(p.alignment(Alignment::Right), r);
                }
            } else {
                let (modes, rest) = self.menu(r.width, if goal.is_some() { 2 } else { 1 });
                let below = u16::from(modes.is_some());
                if let Some(m) = modes {
                    f.render_widget(m, r);
                }
                f.render_widget(rest, Rect { y: r.y + below, ..r });
            }
        }
        if let Some(r) = goal {
            let stage = if self.session.has_started() { &c.stage } else { &c.title };
            let line = Line::from(vec![
                Span::styled(format!("{stage}   "), t.dim),
                Span::styled(c.goal.as_str(), t.text),
            ]);
            f.render_widget(line, r);
        }
        let cursor = console::render(c, &view, shell, f.buffer_mut());
        if let Some(p) = cursor
            && self.cfg.caret != Caret::Off
            && !self.covered()
        {
            f.set_cursor_position(p);
        }
    }

    /// Above text that begins in row `top`.
    fn draw_menu(&self, f: &mut Frame, col: Rect, top: u16) {
        let area = f.area();
        let row = |y: u16| Rect { y: area.y + y, height: 1, ..col }.intersection(area);
        // The header is in row 1. Two rows stand apart if there is room.
        let (first, second) = if top >= 6 { (top - 4, top - 2) } else { (top - 2, top - 1) };
        let (modes, rest) = self.menu(col.width, if top >= 4 { 2 } else { 1 });
        match modes {
            Some(m) => {
                f.render_widget(m, row(first));
                f.render_widget(rest, row(second));
            }
            None => f.render_widget(rest, row(top - 2)),
        }
    }

    fn draw_stage(&mut self, f: &mut Frame, col: Rect, now: Instant) {
        let area = f.area();
        let Some(g) = self.mode.stage(now) else { return };
        let t = &self.theme;
        let row = |y: u16, h: u16| Rect { y: area.y + y, height: h, ..col }.intersection(area);
        let view = View {
            session: &self.session,
            layout: &self.layout,
            theme: t,
            cfg: &self.cfg,
            ghost: None,
        };
        // The marker's row, and the lines.
        let lines = (self.cfg.lines.clamp(1, 50) as u16).min(area.height.saturating_sub(1)).max(1);
        let top = area.height.saturating_sub(lines + 1) / 2;
        let cursor = stage::render(&g, &view, lines, row(top, lines + 1), f.buffer_mut());
        if let Some(p) = cursor
            && self.cfg.caret != Caret::Off
            && !self.covered()
        {
            f.set_cursor_position(p);
        }
        let below = top + lines + 2;
        let note = match g.problem {
            Some(why) => Some((format!("no sound: {why}"), t.error)),
            None if !self.session.has_started() => Some((g.chart.credit.clone(), t.dim)),
            None => None,
        };
        if let Some((text, style)) = note
            && below + 3 < area.height
        {
            f.render_widget(Paragraph::new(text).style(style), row(below, 1));
        }
        if top < 2 {
            return;
        }
        let hud = row(top - 2, 1);
        if !self.session.has_started() {
            self.draw_menu(f, col, top);
            return;
        }
        let h = self.mode.hud(&self.session, now);
        f.render_widget(self.hud_line(&h.text, now), hud);
        f.render_widget(stage::status(&g, t).right_aligned(), hud);
    }

    fn hud_line(&self, progress: &str, now: Instant) -> Line<'static> {
        let (t, c) = (&self.theme, &self.cfg);
        let unit = results::unit_name(c.unit);
        let mut spans = Vec::with_capacity(4);
        if c.timer == Timer::Text {
            spans.push(Span::styled(format!("{progress}   "), t.accent));
        }
        if c.live_wpm
            && self.session.presses() > 0
            && self.session.elapsed(now) >= Duration::from_secs(1)
        {
            let v = c.unit.format(self.session.wpm(now), false);
            spans.push(Span::styled(format!("{v} {unit}   "), t.dim));
        }
        if c.live_accuracy {
            spans.push(Span::styled(format!("{:.0}%   ", self.session.accuracy()), t.dim));
        }
        if c.live_burst && self.session.burst() > 0.0 {
            let v = c.unit.format(self.session.burst(), false);
            spans.push(Span::styled(format!("burst {v}"), t.dim));
        }
        Line::from(spans)
    }

    /// Modes, and the settings of this one: in one line, or the modes in a line
    /// of their own. Lists that do not fit shrink to their current value.
    fn menu(&self, width: u16, rows: u16) -> (Option<Line<'static>>, Line<'static>) {
        let t = &self.theme;
        let pick = |on: bool| if on { t.accent } else { t.dim };
        let all: Vec<Span> = modes::REGISTRY
            .iter()
            // Practice is shown only while it is on.
            .chain(modes::find(self.info.id).is_none().then_some(self.info))
            .map(|m| Span::styled(format!("{}  ", m.id), pick(m.id == self.info.id)))
            .collect();
        let only = vec![Span::styled(format!("‹ {} ›  ", self.info.id), t.accent)];
        // Each list in full, and as its current value.
        let lists: Vec<[Vec<Span>; 2]> = self
            .info
            .amounts
            .iter()
            .map(|key| {
                let now = self.cfg.get(key);
                let mut list = options(key);
                if !list.contains(&now) {
                    list.insert(0, now.clone());
                }
                let full = list.iter().map(|v| Span::styled(format!("{v}  "), pick(*v == now)));
                let mut open = full.collect::<Vec<_>>();
                open.push(Span::styled("  ", t.dim));
                [open, vec![Span::styled(format!("‹ {now} ›  "), t.accent)]]
            })
            .collect();
        // The first `n` in full.
        let amounts = |n: usize| -> Vec<Span<'static>> {
            lists.iter().enumerate().flat_map(|(i, l)| l[usize::from(i >= n)].clone()).collect()
        };
        let fits = |l: &Line| {
            let text: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
            Line::raw(text.trim_end()).width() <= width as usize
        };
        let gap = vec![Span::styled("  ", t.dim)];
        let one = Line::from([all.clone(), gap.clone(), amounts(lists.len())].concat());
        if fits(&one) {
            return (None, one);
        }
        let modes = Line::from(all.clone());
        if rows > 1 && fits(&modes) {
            let best = (1..=lists.len()).rev().map(|n| Line::from(amounts(n))).find(fits);
            return (Some(modes), best.unwrap_or_else(|| amounts(0).into()));
        }
        let both = Line::from([all, gap.clone(), amounts(0)].concat());
        if fits(&both) {
            return (None, both);
        }
        (None, Line::from([only, gap, amounts(0)].concat()))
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
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    fn app(set: &[(&str, &str)]) -> App {
        let mut c = Config::default();
        for (k, v) in set {
            c.set(k, v).unwrap();
        }
        App::new(c, Depth::True, Some(42))
    }

    fn press(a: &mut App, code: KeyCode, at: Instant) {
        a.on_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), at);
    }

    fn type_words(a: &mut App, n: usize, t0: Instant, gap: u64) -> Instant {
        let text: String = (0..n)
            .flat_map(|i| a.session.target.word(i).iter().copied().chain([' ']).collect::<Vec<_>>())
            .collect();
        let mut now = t0;
        for c in text.trim_end().chars() {
            press(a, KeyCode::Char(c), now);
            now += Duration::from_millis(gap);
        }
        now
    }

    fn screen(a: &mut App, w: u16, h: u16, now: Instant) -> String {
        let mut t = ratatui::Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| a.draw_at(f, now)).unwrap();
        t.backend().to_string()
    }

    #[test]
    fn start_screen() {
        insta::assert_snapshot!(screen(&mut app(&[]), 84, 16, Instant::now()));
    }

    #[test]
    fn mid_test_screen() {
        let mut a = app(&[("mode", "words"), ("words", "50")]);
        let t0 = Instant::now();
        let now = type_words(&mut a, 18, t0, 100);
        insta::assert_snapshot!(screen(&mut a, 84, 16, now));
    }

    #[test]
    fn results_screen() {
        let mut a = app(&[("mode", "words"), ("words", "10")]);
        let now = type_words(&mut a, 10, Instant::now(), 110);
        assert!(matches!(a.screen, Screen::Results(..)));
        insta::assert_snapshot!(screen(&mut a, 84, 20, now));
    }

    #[test]
    fn any_size_draws() {
        for w in [1, 2, 5, 20, 40, 200] {
            for h in [1, 2, 3, 8, 9, 60] {
                let mut a = app(&[("mode", "words"), ("words", "10")]);
                let t0 = Instant::now();
                screen(&mut a, w, h, t0);
                let now = type_words(&mut a, 4, t0, 100);
                screen(&mut a, w, h, now);
                a.session.finish(now);
                a.show_results(now);
                screen(&mut a, w, h, now);
            }
        }
    }

    #[test]
    fn keys_after_time_is_up_do_not_count() {
        let mut a = app(&[("time", "15")]);
        let t0 = Instant::now();
        type_words(&mut a, 2, t0, 100);
        let presses = a.session.presses();
        press(&mut a, KeyCode::Char('x'), t0 + Duration::from_secs(16));
        let Screen::Results(s, _) = &a.screen else { panic!("still typing") };
        assert_eq!(s.presses, presses);
        assert_eq!(s.elapsed, Duration::from_secs(15));
    }

    #[test]
    fn idle_never_wakes() {
        let mut a = app(&[("mode", "words"), ("words", "10")]);
        let t0 = Instant::now();
        assert_eq!(a.next_tick(t0), None);
        press(&mut a, KeyCode::Char('x'), t0);
        assert_eq!(a.next_tick(t0), Some(Duration::from_secs(1)));
        a.session.finish(t0);
        a.show_results(t0);
        assert_eq!(a.next_tick(t0), None);
    }

    #[test]
    fn last_tick_lands_on_the_limit() {
        let mut a = app(&[("time", "15")]);
        let t0 = Instant::now();
        press(&mut a, KeyCode::Char('x'), t0);
        let late = t0 + Duration::from_millis(14_600);
        assert_eq!(a.next_tick(late), Some(Duration::from_millis(400)));
    }

    #[test]
    fn extras_count_matches_the_session() {
        let mut a = app(&[("mode", "words"), ("words", "50"), ("freedom", "on")]);
        let mut rng = fastrand::Rng::with_seed(9);
        let t0 = Instant::now();
        for i in 0..5000 {
            let code = match rng.u8(0..8) {
                0 | 1 => KeyCode::Backspace,
                2 => KeyCode::Char(' '),
                _ => KeyCode::Char('z'),
            };
            if rng.u8(0..30) == 0 {
                let k = KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT);
                a.on_event(Event::Key(k), t0 + Duration::from_millis(i));
            }
            press(&mut a, code, t0 + Duration::from_millis(i));
            if !matches!(a.screen, Screen::Typing) {
                a.restart(false);
            }
            let real: usize = (0..a.session.target.len()).map(|i| a.session.extra(i)).sum();
            assert_eq!(a.extras, real);
        }
    }

    #[test]
    fn repeat_uses_the_same_words() {
        let mut a = app(&[("mode", "words")]);
        let first = a.session.target.chars.clone();
        a.restart(true);
        assert_eq!(a.session.target.chars, first);
        a.restart(false);
        assert_ne!(a.session.target.chars, first);
    }

    #[test]
    fn arrows_change_mode_and_length_before_typing_only() {
        let mut a = app(&[]);
        let t0 = Instant::now();
        press(&mut a, KeyCode::Right, t0);
        assert_eq!(a.cfg.time, 60);
        press(&mut a, KeyCode::Down, t0);
        assert_eq!(a.cfg.mode, "words");
        press(&mut a, KeyCode::Char('x'), t0);
        press(&mut a, KeyCode::Down, t0);
        assert_eq!(a.cfg.mode, "words");
        assert!(a.session.has_started());
    }

    #[test]
    fn time_mode_never_runs_out_of_words() {
        let mut a = app(&[("time", "120")]);
        let t0 = Instant::now();
        for i in 0..20_000u64 {
            let cur = a.session.current();
            let c = a.session.target.word(cur).get(a.session.typed(cur).len()).copied();
            press(&mut a, KeyCode::Char(c.unwrap_or(' ')), t0 + Duration::from_millis(i));
        }
        assert!(a.session.is_running());
        assert_eq!(a.session.accuracy(), 100.0);
    }

    fn ctrl(a: &mut App, c: char, at: Instant) {
        a.on_event(Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)), at);
    }

    fn text(a: &mut App, s: &str, at: Instant) {
        s.chars().for_each(|c| press(a, KeyCode::Char(c), at));
    }

    #[test]
    fn palette_changes_a_setting() {
        let mut a = app(&[]);
        let t0 = Instant::now();
        ctrl(&mut a, 'p', t0);
        text(&mut a, "difficulty", t0);
        insta::assert_snapshot!(screen(&mut a, 84, 20, t0));
        press(&mut a, KeyCode::Enter, t0);
        text(&mut a, "master", t0);
        press(&mut a, KeyCode::Enter, t0);
        assert!(!a.covered());
        assert_eq!(a.cfg.get("difficulty"), "master");
        // The waiting test uses it at once.
        assert_eq!(a.session.rules.difficulty, crate::engine::Difficulty::Master);
    }

    #[test]
    fn typed_values_work_and_bad_ones_are_refused() {
        let mut a = app(&[]);
        let t0 = Instant::now();
        ctrl(&mut a, 'p', t0);
        text(&mut a, "time", t0);
        press(&mut a, KeyCode::Enter, t0);
        text(&mut a, "45", t0);
        press(&mut a, KeyCode::Enter, t0);
        assert_eq!(a.cfg.time, 45);
        ctrl(&mut a, 'p', t0);
        text(&mut a, "time", t0);
        press(&mut a, KeyCode::Enter, t0);
        text(&mut a, "0", t0);
        press(&mut a, KeyCode::Enter, t0);
        assert!(a.covered() && a.notice.is_some());
        assert_eq!(a.cfg.time, 45);
    }

    #[test]
    fn theme_preview_is_undone_by_esc() {
        let mut a = app(&[]);
        let t0 = Instant::now();
        ctrl(&mut a, 'p', t0);
        text(&mut a, "theme", t0);
        press(&mut a, KeyCode::Enter, t0);
        press(&mut a, KeyCode::Down, t0);
        assert_eq!(a.theme.name, "tidepool");
        ctrl(&mut a, 'f', t0);
        assert_eq!(a.cfg.favorites, "tidepool");
        press(&mut a, KeyCode::Esc, t0);
        assert_eq!((a.theme.name.as_str(), a.cfg.theme.as_str()), ("ember", "ember"));
    }

    #[test]
    fn settings_screen() {
        let mut a = app(&[]);
        let t0 = Instant::now();
        ctrl(&mut a, 's', t0);
        insta::assert_snapshot!(screen(&mut a, 84, 24, t0));
        press(&mut a, KeyCode::Down, t0);
        press(&mut a, KeyCode::Right, t0);
        assert_eq!(a.cfg.time, 60);
        press(&mut a, KeyCode::Esc, t0);
        assert!(!a.covered());
    }

    /// Every setting can be stepped and chosen without leaving a broken app.
    #[test]
    fn every_setting_works_from_the_settings_screen() {
        let t0 = Instant::now();
        for i in 0..SETTINGS.len() {
            let mut a = app(&[]);
            ctrl(&mut a, 's', t0);
            for _ in 0..i {
                press(&mut a, KeyCode::Down, t0);
            }
            for _ in 0..8 {
                press(&mut a, KeyCode::Right, t0);
                screen(&mut a, 70, 20, t0);
            }
            press(&mut a, KeyCode::Left, t0);
            press(&mut a, KeyCode::Enter, t0);
            screen(&mut a, 70, 20, t0);
            press(&mut a, KeyCode::Down, t0);
            press(&mut a, KeyCode::Enter, t0);
            press(&mut a, KeyCode::Esc, t0);
            press(&mut a, KeyCode::Esc, t0);
            screen(&mut a, 70, 20, t0);
            let n = a.session.target.len().min(2);
            type_words(&mut a, n, t0, 50);
            screen(&mut a, 70, 20, t0 + Duration::from_secs(1));
        }
    }

    #[test]
    fn opening_settings_mid_test_abandons_it() {
        let mut a = app(&[]);
        let t0 = Instant::now();
        type_words(&mut a, 2, t0, 50);
        ctrl(&mut a, 's', t0);
        assert!(!a.session.has_started());
        assert_eq!(a.next_tick(t0), None);
    }

    #[test]
    fn best_is_tracked_per_kind() {
        let mut a = app(&[("mode", "words"), ("words", "10")]);
        let t0 = Instant::now();
        type_words(&mut a, 10, t0, 100);
        let Screen::Results(s, n) = &a.screen else { panic!() };
        assert!(n.new_best && n.best.is_none());
        let first = s.wpm;
        a.restart(true);
        type_words(&mut a, 10, t0, 80);
        let Screen::Results(_, n) = &a.screen else { panic!() };
        assert_eq!((n.new_best, n.best), (true, Some(first)));
        a.restart(true);
        type_words(&mut a, 10, t0, 200);
        let Screen::Results(_, n) = &a.screen else { panic!() };
        assert!(!n.new_best);
        assert_eq!(a.history.get().records.len(), 3);
        // Another kind starts without a best.
        a.cfg.set("words", "25").unwrap();
        a.restart(false);
        type_words(&mut a, 25, t0, 100);
        let Screen::Results(_, n) = &a.screen else { panic!() };
        assert!(n.best.is_none());
    }

    #[test]
    fn failed_unsaved_and_short_runs_are_not_kept() {
        let t0 = Instant::now();
        let mut a = app(&[("difficulty", "master")]);
        press(&mut a, KeyCode::Char('~'), t0);
        assert!(matches!(&a.screen, Screen::Results(s, _) if s.failed.is_some()));
        let mut b = app(&[("mode", "words"), ("words", "10"), ("save_results", "off")]);
        type_words(&mut b, 10, t0, 100);
        let mut c = app(&[("mode", "words"), ("words", "10")]);
        type_words(&mut c, 10, t0, 1);
        for mut a in [a, b, c] {
            assert!(a.history.get().records.is_empty());
        }
    }

    #[test]
    fn practice_uses_the_missed_words_then_returns() {
        let mut a = app(&[("mode", "words"), ("words", "10")]);
        let t0 = Instant::now();
        let first: String = a.session.target.word(0).iter().collect();
        press(&mut a, KeyCode::Char('~'), t0);
        press(&mut a, KeyCode::Backspace, t0);
        type_words(&mut a, 10, t0, 150);
        press(&mut a, KeyCode::Char('p'), t0);
        assert_eq!(a.info.id, "practice");
        assert_eq!(a.session.target.len(), 4);
        assert_eq!(a.session.target.word(0).iter().collect::<String>(), first);
        press(&mut a, KeyCode::Tab, t0);
        assert_eq!(a.info.id, "words");
    }

    #[test]
    fn custom_text_by_paste() {
        let mut a = app(&[("mode", "custom")]);
        let t0 = Instant::now();
        assert!(a.empty.is_some());
        press(&mut a, KeyCode::Char('x'), t0);
        a.on_event(Event::Paste("one\r\n\u{201c}two\u{201d}".into()), t0);
        assert!(a.empty.is_none());
        assert_eq!(a.session.target.chars.iter().collect::<String>(), "one\"two\"");
        // Pasting during a test does nothing.
        press(&mut a, KeyCode::Char('o'), t0);
        a.on_event(Event::Paste("zzz".into()), t0);
        assert!(a.session.has_started());
    }

    #[test]
    fn zen_ends_with_esc() {
        let mut a = app(&[("mode", "zen")]);
        let t0 = Instant::now();
        for (i, c) in "hello there".chars().enumerate() {
            press(&mut a, KeyCode::Char(c), t0 + Duration::from_millis(i as u64 * 200));
        }
        screen(&mut a, 60, 12, t0 + Duration::from_secs(3));
        press(&mut a, KeyCode::Esc, t0 + Duration::from_secs(3));
        let Screen::Results(s, n) = &a.screen else { panic!() };
        assert_eq!((s.chars, s.accuracy), (11, 100.0));
        assert!(n.best.is_none() && !n.new_best);
    }

    #[test]
    fn pace_caret_moves_at_its_speed() {
        let mut a = app(&[("pace", "custom"), ("pace_wpm", "60"), ("mode", "words")]);
        let t0 = Instant::now();
        type_words(&mut a, 1, t0, 10);
        let p = a.pace.as_mut().unwrap();
        // 60 wpm is five characters a second.
        let (w, k) = p.advance(&a.session, Duration::from_secs(4));
        let before: usize = (0..w).map(|i| a.session.target.word(i).len() + 1).sum();
        assert_eq!(before + k, 20);
        assert!(p.next(Duration::from_millis(100)) <= Duration::from_millis(101));
        // Far past the end it stays on the last word.
        assert_eq!(p.advance(&a.session, Duration::from_secs(9999)).0, 24);
        screen(&mut a, 84, 16, t0 + Duration::from_secs(4));
    }

    #[test]
    fn repeat_can_race_the_last_run() {
        let mut a = app(&[("mode", "words"), ("words", "10"), ("repeat_pace", "on")]);
        let t0 = Instant::now();
        type_words(&mut a, 10, t0, 100);
        let Screen::Results(s, _) = &a.screen else { panic!() };
        let wpm = s.wpm;
        a.restart(true);
        type_words(&mut a, 1, t0, 100);
        assert_eq!(a.pace.as_ref().unwrap().wpm, wpm);
        a.restart(false);
        type_words(&mut a, 1, t0, 100);
        assert!(a.pace.is_none());
    }

    #[test]
    fn minimum_speed_fails_on_a_tick() {
        let mut a = app(&[("min_wpm", "60")]);
        let t0 = Instant::now();
        type_words(&mut a, 1, t0, 10);
        a.on_tick(t0 + Duration::from_secs(4));
        assert!(matches!(&a.screen, Screen::Results(s, _) if s.failed.is_some()));
    }

    #[test]
    fn restart_key_is_configurable() {
        let t0 = Instant::now();
        for (name, code) in
            [("tab", KeyCode::Tab), ("esc", KeyCode::Esc), ("enter", KeyCode::Enter)]
        {
            let mut a = app(&[("quick_restart", name)]);
            type_words(&mut a, 1, t0, 10);
            press(&mut a, code, t0);
            assert!(!a.session.has_started() && !a.quit, "{name}");
        }
    }

    #[test]
    fn history_screen() {
        let mut a = app(&[("mode", "words"), ("words", "10")]);
        let t0 = Instant::now();
        for gap in [120, 110, 100] {
            type_words(&mut a, 10, t0, gap);
            a.restart(true);
        }
        ctrl(&mut a, 'r', t0);
        insta::assert_snapshot!(screen(&mut a, 84, 24, t0));
        press(&mut a, KeyCode::Char('f'), t0);
        press(&mut a, KeyCode::Down, t0);
        for (w, h) in [(1, 1), (30, 8), (84, 40)] {
            screen(&mut a, w, h, t0);
        }
        press(&mut a, KeyCode::Esc, t0);
        assert!(!a.covered());
    }

    #[test]
    fn steps() {
        let l: Vec<String> = ["15", "30", "60"].map(String::from).into();
        assert_eq!(stepped(&l, "30", true).unwrap(), "60");
        assert_eq!(stepped(&l, "60", true).unwrap(), "15");
        assert_eq!(stepped(&l, "45", true).unwrap(), "60");
        assert_eq!(stepped(&l, "45", false).unwrap(), "30");
        assert_eq!(stepped(&[], "x", true), None);
    }

    struct Fixed(&'static str);
    impl crate::content::web::Source for Fixed {
        fn fetch(
            &self,
            _: config::Topic,
        ) -> Result<Vec<crate::content::web::Passage>, crate::content::web::FetchError> {
            if self.0.is_empty() {
                return Err(crate::content::web::FetchError::Failed("no connection".into()));
            }
            Ok(vec![crate::content::web::Passage {
                text: self.0.repeat(20).trim().into(),
                credit: "Wikipedia, \"Thing\"\nhttps://en.wikipedia.org/wiki/Thing\nCC BY-SA"
                    .into(),
                topic: config::Topic::Random,
            }])
        }
    }

    fn web_app(text: &'static str, set: &[(&str, &str)]) -> App {
        let mut a = app(&[&[("mode", "web")], set].concat());
        a.set_web(Pool::open(None, Some(std::sync::Arc::new(Fixed(text)))));
        a
    }

    fn until_fetched(a: &mut App) {
        for _ in 0..500 {
            if !a.web.is_fetching() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
            a.on_tick(Instant::now());
        }
        panic!("never fetched");
    }

    #[test]
    fn web_passage_replaces_the_stand_in_before_typing() {
        let mut a = web_app("wide open ", &[]);
        assert!(!a.session.target.is_empty());
        assert_eq!(a.next_tick(Instant::now()), Some(WEB_POLL));
        until_fetched(&mut a);
        assert_eq!(a.session.target.word(0), ['w', 'i', 'd', 'e']);
        let shown = screen(&mut a, 84, 24, Instant::now());
        assert!(shown.contains("Thing") && shown.contains("CC BY-SA"));
        // Nothing left to wait for.
        a.web = Pool::default();
        assert_eq!(a.next_tick(Instant::now()), None);
        // A repeat is the same text.
        let first = a.session.target.chars.clone();
        a.begin(a.seed);
        assert!(!first.is_empty());
    }

    #[test]
    fn a_passage_never_replaces_a_test_in_progress() {
        let mut a = web_app("wide open ", &[]);
        let t0 = Instant::now();
        let c = a.session.target.chars[0];
        press(&mut a, KeyCode::Char(c), t0);
        let before = a.session.target.chars.clone();
        std::thread::sleep(Duration::from_millis(30));
        a.on_tick(Instant::now());
        assert_eq!(a.session.target.chars, before);
        press(&mut a, KeyCode::Tab, t0);
        assert_eq!(a.session.target.word(0), ['w', 'i', 'd', 'e']);
    }

    #[test]
    fn no_connection_is_a_notice_and_still_playable() {
        let mut a = web_app("", &[]);
        until_fetched(&mut a);
        assert_eq!(a.notice.as_deref(), Some("web: no connection"));
        assert!(!a.session.target.is_empty());
        assert_eq!(a.next_tick(Instant::now()), None);
    }

    #[test]
    fn offline_and_other_modes_never_fetch() {
        let a = web_app("wide open ", &[("offline", "on")]);
        assert!(!a.web.is_fetching());
        let mut b = app(&[]);
        b.set_web(Pool::open(None, Some(std::sync::Arc::new(Fixed("wide open ")))));
        b.restart(false);
        assert!(!b.web.is_fetching());
    }

    #[test]
    fn web_repeat_keeps_the_text() {
        let mut a = web_app("wide open ", &[]);
        until_fetched(&mut a);
        let first = a.session.target.chars.clone();
        let n = a.session.target.len();
        type_words(&mut a, n, Instant::now(), 60);
        let Screen::Results(_, notes) = &a.screen else { panic!() };
        assert!(notes.source.as_ref().unwrap().contains("Wikipedia"));
        a.restart(true);
        assert_eq!(a.session.target.chars, first);
    }

    fn target_text(a: &App) -> String {
        (0..a.session.target.len())
            .map(|i| a.session.target.word(i).iter().collect::<String>())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Type everything exactly, pressing Enter at line ends.
    fn type_code(a: &mut App, t0: Instant) {
        for n in 0..50_000 {
            let Some(key) = a.right_key() else { return };
            press(a, key, t0 + Duration::from_millis(60 * n));
        }
        panic!("stuck");
    }

    #[test]
    fn every_language_can_be_typed_to_the_end() {
        for l in code::names() {
            for indent in ["on", "off"] {
                let mut a = app(&[
                    ("mode", "code"),
                    ("code_language", &l),
                    ("code_snippets", "25"),
                    ("auto_indent", indent),
                ]);
                type_code(&mut a, Instant::now());
                let Screen::Results(s, _) = &a.screen else { panic!() };
                assert_eq!((s.accuracy, s.failed), (100.0, None), "{l} {indent}");
            }
        }
    }

    #[test]
    fn tab_is_only_indent_when_indent_is_typed() {
        let mut a = app(&[("mode", "code")]);
        let first = a.seed;
        press(&mut a, KeyCode::Tab, Instant::now());
        assert_ne!(a.seed, first);
        let mut a = app(&[("mode", "code"), ("auto_indent", "off")]);
        let first = a.seed;
        press(&mut a, KeyCode::Tab, Instant::now());
        assert_eq!(a.seed, first);
        assert!(!a.session.has_started());
    }

    #[test]
    fn code_screen() {
        let mut a = app(&[("mode", "code")]);
        insta::assert_snapshot!(screen(&mut a, 84, 24, Instant::now()));
        for (w, h) in [(1, 1), (10, 3), (30, 8), (60, 12), (200, 60)] {
            screen(&mut a, w, h, Instant::now());
        }
    }

    #[test]
    fn unknown_language_is_explained() {
        let a = app(&[("mode", "code"), ("code_language", "nosuch")]);
        assert_eq!(a.empty.as_deref(), Some("no code for `nosuch`"));
        assert!(!a.types_indent());
    }

    #[test]
    fn alt_gr_types() {
        let key = |m| {
            let mut k = KeyEvent::new(KeyCode::Char('@'), m);
            alt_gr(&mut k);
            k.modifiers
        };
        assert_eq!(key(KeyModifiers::CONTROL | KeyModifiers::ALT), KeyModifiers::NONE);
        assert_eq!(key(KeyModifiers::CONTROL), KeyModifiers::CONTROL);
        assert_eq!(key(KeyModifiers::ALT), KeyModifiers::ALT);
    }

    #[test]
    fn shift_arrows_change_the_second_setting() {
        let mut a = app(&[("mode", "web")]);
        press(&mut a, KeyCode::Right, Instant::now());
        assert_eq!((a.cfg.get("topic"), a.cfg.get("web_length")), ("tech".into(), "any".into()));
        let k = KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT);
        a.on_event(Event::Key(k), Instant::now());
        assert_eq!((a.cfg.get("topic"), a.cfg.get("web_length")), ("tech".into(), "short".into()));
        assert_eq!(label_of(a.info, &a.cfg), "web tech short");
        assert!(a.source.as_ref().unwrap().contains("nothing about tech yet"));
    }

    #[test]
    fn the_menu_always_shows_the_current_choice() {
        for m in modes::REGISTRY {
            let a = app(&[("mode", m.id), ("topic", "philosophy"), ("web_length", "medium")]);
            for w in [30, 40, 60, 76, 200] {
                for rows in [1, 2] {
                    let (modes, rest) = a.menu(w, rows);
                    let text = |l: Line| -> String {
                        l.spans.iter().map(|s| s.content.as_ref()).collect::<String>()
                    };
                    let cut = |s: String| s.chars().take(w as usize).collect::<String>();
                    let line = text(rest.clone());
                    let seen = modes.map(|m| cut(text(m))).unwrap_or_default() + &cut(text(rest));
                    assert!(seen.contains(m.id), "{w}: {line}");
                    if let Some(key) = m.amounts.first()
                        && w > 30
                    {
                        assert!(seen.contains(&a.cfg.get(key)), "{w}: {line}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_new_topic_is_fetched_once_the_gap_is_over() {
        let mut a = web_app("wide open ", &[]);
        until_fetched(&mut a);
        assert!(target_text(&a).starts_with("wide open"));
        press(&mut a, KeyCode::Right, Instant::now());
        assert!(!target_text(&a).starts_with("wide open"));
        assert!(!a.web.is_fetching());
        let wait = a.next_tick(Instant::now()).unwrap();
        assert!(wait > Duration::from_secs(8) && wait <= Duration::from_secs(10), "{wait:?}");
        a.on_tick(Instant::now() + wait);
        assert!(a.web.is_fetching());
    }

    fn breach(set: &[(&str, &str)]) -> App {
        app(&[&[("mode", "breach"), ("mission", "paper_lantern")], set].concat())
    }

    #[test]
    fn breach_start_screen() {
        insta::assert_snapshot!(screen(&mut breach(&[]), 84, 24, Instant::now()));
    }

    #[test]
    fn breach_is_won_and_ranked() {
        let mut a = breach(&[("breach_level", "easy")]);
        let t0 = Instant::now();
        let mut mid = String::new();
        for n in 0..5000 {
            let now = t0 + Duration::from_millis(60 * n);
            if n == 150 {
                mid = screen(&mut a, 84, 24, now);
            }
            let Some(key) = a.right_key() else { break };
            press(&mut a, key, now);
        }
        insta::assert_snapshot!(mid);
        let Screen::Results(s, notes) = &a.screen else { panic!() };
        assert_eq!((s.failed, notes.unsaved), (None, None));
        assert!(notes.rows.contains(&("rank", "S".into())));
        assert_eq!(notes.label, "breach easy paper_lantern");
        let shown = screen(&mut a, 84, 30, t0);
        assert!(shown.contains("rank") && shown.contains("seed"));
        // The same seed is the same mission.
        let first = target_text(&a);
        a.restart(true);
        assert_eq!(target_text(&a), first);
    }

    #[test]
    fn breach_ends_by_itself_when_traced() {
        let mut a = breach(&[("breach_level", "hard")]);
        let mut now = Instant::now();
        let key = a.right_key().unwrap();
        press(&mut a, key, now);
        let mut wakes = 0;
        while let Some(wait) = a.next_tick(now) {
            now += wait;
            a.on_tick(now);
            wakes += 1;
            assert!(wakes < 2000);
        }
        let Screen::Results(s, notes) = &a.screen else { panic!() };
        assert_eq!((s.failed, notes.unsaved), (Some(crate::engine::Fail::Traced), Some("failed")));
    }

    #[test]
    fn breach_fits_any_terminal() {
        let mut a = breach(&[("breach_level", "hard")]);
        let t0 = Instant::now();
        for n in 0..400 {
            for (w, h) in [(1, 1), (2, 5), (9, 3), (20, 4), (30, 8), (60, 12), (200, 60)] {
                screen(&mut a, w, h, t0);
            }
            let Some(key) = a.right_key() else { break };
            press(&mut a, if n % 9 == 8 { KeyCode::Char('~') } else { key }, t0);
            if n % 9 == 8 {
                press(&mut a, KeyCode::Backspace, t0);
            }
        }
    }

    #[test]
    fn unknown_mission_is_explained() {
        let a = app(&[("mode", "breach"), ("mission", "nosuch")]);
        assert_eq!(a.empty.as_deref(), Some("no mission `nosuch`"));
    }
}
