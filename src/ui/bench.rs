//! Measures the real key-to-frame path without a terminal.

use super::term::{FrameWriter, Terminal};
use super::theme::Depth;
use crate::app::App;
use crate::config::Config;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::{TerminalOptions, Viewport};
use std::io::Write;
use std::time::{Duration, Instant};

pub struct Rig<W: Write> {
    pub app: App,
    pub term: Terminal<W>,
    keys: Vec<char>,
    i: usize,
}

impl<W: Write> Rig<W> {
    pub fn new(w: u16, h: u16, out: W) -> Self {
        let mut cfg = Config::default();
        cfg.set("time", "100000").expect("valid");
        let app = App::new(cfg, Depth::True, Some(1));
        let term = Terminal::with_options(
            CrosstermBackend::new(FrameWriter::new(out)),
            TerminalOptions { viewport: Viewport::Fixed(Rect::new(0, 0, w, h)) },
        )
        .expect("terminal");
        // Mostly letters, some spaces and corrections.
        let keys = "the quick\u{8}k brown foxx\u{8} jumps over ".chars().collect();
        let mut rig = Self { app, term, keys, i: 0 };
        rig.app.flush(&mut rig.term).expect("draw");
        rig
    }

    /// Code or Breach, typed without mistakes.
    pub fn of(mode: &str, w: u16, h: u16, out: W) -> Self {
        let mut rig = Self::new(w, h, out);
        let mut cfg = Config::default();
        for (k, v) in
            [("mode", mode), ("breach_level", "hard"), ("code_snippets", "25"), ("lines", "40")]
        {
            cfg.set(k, v).expect("valid");
        }
        rig.app = App::new(cfg, Depth::True, Some(1));
        rig.app.flush(&mut rig.term).expect("draw");
        rig.keys.clear();
        rig
    }

    /// One key press through to one committed frame.
    pub fn key(&mut self) -> Duration {
        let code = match self.keys.get(self.i % self.keys.len().max(1)) {
            Some('\u{8}') => KeyCode::Backspace,
            Some(c) => KeyCode::Char(*c),
            None => self.app.right_key().unwrap_or(KeyCode::Tab),
        };
        self.i += 1;
        let t = Instant::now();
        self.app.on_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), t);
        self.app.flush(&mut self.term).expect("draw");
        t.elapsed()
    }
}

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

pub fn latency() -> String {
    let mut out = String::new();
    for (what, w, h) in
        [("words", 80, 24), ("words", 200, 60), ("code", 200, 60), ("breach", 200, 60)]
    {
        let sink = std::fs::OpenOptions::new().write(true).open(NULL).expect(NULL);
        let mut rig =
            if what == "words" { Rig::new(w, h, sink) } else { Rig::of(what, w, h, sink) };
        let mut v: Vec<Duration> = (0..5000).map(|_| rig.key()).collect();
        v.sort();
        let at = |p: f64| v[((v.len() - 1) as f64 * p) as usize].as_secs_f64() * 1e6;
        out.push_str(&format!(
            "key to frame, {what} {w}x{h}: p50 {:.0} µs  p99 {:.0} µs  max {:.0} µs (budget p99 1000 µs)\n",
            at(0.5),
            at(0.99),
            at(1.0)
        ));
    }
    out
}
