//! What keys do.

use super::pace::PaceCaret;
use super::{App, Page, Screen, kind_of, options, stepped};
use crate::config::{self, Config, Pace, QuickRestart, SETTINGS};
use crate::content::code;
use crate::engine::{Key, Outcome, Sep};
use crate::modes;
use crate::ui::picker::{Act, Go, Item, Picker};
use crate::ui::settings::Settings;
use crate::ui::theme;
use crate::ui::{history, moves};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::time::Instant;

/// Any value can be typed, not only the listed ones.
fn is_free(key: &str) -> bool {
    matches!(key, "tag" | "favorites")
        || (!config::presets(key).is_empty()
            && config::setting(key).is_some_and(|s| (s.choices)().is_empty()))
}

/// Windows reports AltGr, which types characters such as @ on many layouts, as
/// Ctrl and Alt together.
pub(super) fn alt_gr(k: &mut KeyEvent) {
    let both = KeyModifiers::CONTROL | KeyModifiers::ALT;
    if matches!(k.code, KeyCode::Char(_)) && k.modifiers.contains(both) {
        k.modifiers -= both;
    }
}

impl App {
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
    pub(super) fn types_indent(&self) -> bool {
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
        self.pace = wpm.filter(|w| *w >= 1.0).map(PaceCaret::new);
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
            code => match moves(code) {
                Some(by) => p.step(by),
                None => return,
            },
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
                if matches!(go, Go::New | Go::Repeat | Go::Practice) {
                    self.page = None;
                }
                match go {
                    Go::New => self.restart(false),
                    Go::Repeat => self.restart(true),
                    Go::Practice => self.practice(),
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
        let Some(page) = &mut self.page else { return };
        if let Some(by) = moves(k.code) {
            match page {
                Page::Settings(s) => s.step(by),
                Page::History(h) => h.step(by),
            }
            return;
        }
        match page {
            Page::Settings(s) => match k.code {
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
            Page::History(h) => {
                if k.code == KeyCode::Char('f') {
                    h.only_kind = !h.only_kind;
                }
            }
        }
    }
}
