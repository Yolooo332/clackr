//! What each screen looks like.

use super::{App, Page, Screen, kind_of, options};
use crate::config::{Caret, QuickRestart, Tape, Timer, Value};
use crate::modes::{self, Console, Scene, Stage};
use crate::ui::typing::{Ghost, View};
use crate::ui::{console, results, rows, stage};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::time::{Duration, Instant};

impl App {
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
        let row = |y, h| rows(col, y, h);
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
                f.render_widget(
                    Paragraph::new(n.as_str()).style(t.error).right_aligned(),
                    row(1, 1),
                );
            }
        }
        let body = row(3, area.height.saturating_sub(5));
        let tips = match (&mut self.page, &self.screen) {
            (Some(Page::Settings(s)), _) => {
                s.render(f, body, &self.cfg, t);
                "↑↓ move   ←→ change   enter choose   esc back".into()
            }
            (Some(Page::History(h)), _) => {
                let kind = kind_of(self.info, &self.cfg);
                h.render(f, body, self.history.get(), &kind, &self.cfg, t);
                "↑↓ scroll   f this test only   esc back".into()
            }
            (None, Screen::Results(s, n)) => {
                results::render(f, body, s, n, (self.cfg.unit, self.cfg.decimals), t);
                "enter next   r repeat   p practice   ctrl+p commands   esc quit".into()
            }
            (None, Screen::Typing) => {
                self.draw_test(f, col, now);
                if quiet { String::new() } else { self.tips(width) }
            }
        };
        let t = &self.theme;
        if self.cfg.key_tips && tall {
            f.render_widget(Paragraph::new(tips).style(t.dim).centered(), row(area.height - 2, 1));
        }
        if let Some(p) = &self.picker {
            p.render(f, t);
        }
    }

    /// What keys do before a test. The last ones give way if there is no room.
    fn tips(&self, width: u16) -> String {
        let (new, quit) = match self.cfg.quick_restart {
            QuickRestart::Tab => ("tab new", "esc quit"),
            QuickRestart::Esc => ("esc new", "ctrl+c quit"),
            QuickRestart::Enter => ("enter new", "esc quit"),
        };
        let mut parts: Vec<String> = self
            .info
            .amounts
            .iter()
            .zip(["←→", "shift+←→"])
            .map(|(key, arrows)| {
                let noun = match *key {
                    "time" | "words" => "length",
                    key => key.rsplit('_').next().unwrap_or(key),
                };
                format!("{arrows} {noun}")
            })
            .collect();
        parts.push("↑↓ mode".into());
        let rest: &[&str] = if self.mode.esc_finishes() {
            &["just type", "esc finish", "ctrl+p commands"]
        } else if self.types_indent() {
            &["tab indent", "ctrl+p commands", quit]
        } else {
            &[new, "ctrl+p commands", quit]
        };
        let mut line = parts.join("   ");
        for part in rest {
            if Line::raw(&line).width() + 3 + part.len() > width as usize {
                break;
            }
            line.push_str("   ");
            line.push_str(part);
        }
        line
    }

    fn draw_test(&mut self, f: &mut Frame, col: Rect, now: Instant) {
        let at = self.session.elapsed(now);
        let ghost = match &mut self.pace {
            Some(p) if self.session.is_running() => Some(p.advance(&self.session, at)),
            _ => None,
        };
        let cursor = match self.mode.scene(&self.session, now) {
            Scene::Console(c, trace) => self.draw_console(f, col, (c, trace), ghost, now),
            Scene::Stage(g) => self.draw_stage(f, col, &g, now),
            Scene::Text => self.draw_text(f, col, ghost, now),
        };
        if let Some(p) = cursor
            && self.cfg.caret != Caret::Off
            && !self.covered()
        {
            f.set_cursor_position(p);
        }
    }

    fn view(&self, ghost: Option<Ghost>) -> View<'_> {
        View {
            session: &self.session,
            layout: &self.layout,
            theme: &self.theme,
            cfg: &self.cfg,
            ghost,
        }
    }

    /// Lines of text that are wanted.
    fn wanted_lines(&self) -> u16 {
        self.cfg.lines.clamp(1, 50) as u16
    }

    fn draw_text(
        &mut self,
        f: &mut Frame,
        col: Rect,
        ghost: Option<Ghost>,
        now: Instant,
    ) -> Option<Position> {
        let height = col.height;
        let tape = self.cfg.tape != Tape::Off;
        let lines = self.wanted_lines().max(self.mode.lines().min(height.saturating_sub(8)));
        let lines = if tape { 1 } else { lines }.min(height);
        let top = (height - lines) / 2;
        if !tape {
            self.layout.update(&self.session, col.width, self.extras, self.cfg.hide_extra);
        }
        let t = &self.theme;
        if let Some(why) = &self.empty {
            f.render_widget(
                Paragraph::new(why.as_str()).style(t.dim).centered(),
                rows(col, top, 1),
            );
        }
        let cursor = self.view(ghost).render(rows(col, top, lines), f.buffer_mut());
        // Credit, below the text and out of the way once typing starts.
        if let Some(src) = &self.source
            && self.info.id == "web"
            && !self.session.has_started()
            && top + lines + 5 <= height
        {
            for (l, y) in src.lines().take(3).zip(top + lines + 1..height - 3) {
                f.render_widget(Line::styled(l, t.dim), rows(col, y, 1));
            }
        }
        self.draw_above(f, col, top, now);
        cursor
    }

    /// The menu or, while typing, how it goes: above text that begins in row `top`.
    fn draw_above(&self, f: &mut Frame, col: Rect, top: u16, now: Instant) {
        if top < 2 {
            return;
        }
        if !self.session.has_started() {
            // The header is in row 1. Two rows stand apart if there is room.
            let (modes, rest) = self.menu(col.width, if top >= 4 { 2 } else { 1 });
            match modes {
                Some(m) => {
                    let (first, second) = if top >= 6 { (4, 2) } else { (2, 1) };
                    f.render_widget(m, rows(col, top - first, 1));
                    f.render_widget(rest, rows(col, top - second, 1));
                }
                None => f.render_widget(rest, rows(col, top - 2, 1)),
            }
            return;
        }
        if self.cfg.timer == Timer::Bar && top >= 4 {
            let full = col.width as usize;
            let progress = self.mode.hud(&self.session, now).progress.clamp(0.0, 1.0);
            let done = (progress * full as f64).round() as usize;
            let bar = Line::from(vec![
                Span::styled("━".repeat(done), self.theme.accent),
                Span::styled("─".repeat(full - done), self.theme.dim),
            ]);
            f.render_widget(bar, rows(col, top - 4, 1));
        }
        self.draw_hud(f, rows(col, top - 2, 1), Vec::new(), now);
    }

    fn draw_console(
        &self,
        f: &mut Frame,
        col: Rect,
        (c, trace): (&Console, f64),
        ghost: Option<Ghost>,
        now: Instant,
    ) -> Option<Position> {
        let t = &self.theme;
        let begun = self.session.has_started();
        // Small terminals keep only the shell and the meter.
        let (hud, goal, shell) = match col.height {
            0..=3 => (None, None, col),
            4..=11 => (Some(rows(col, 0, 1)), None, rows(col, 1, col.height - 1)),
            h => (Some(rows(col, 3, 1)), Some(rows(col, 5, 1)), rows(col, 7, h - 10)),
        };
        match hud {
            Some(r) if begun => self.draw_hud(f, r, console::meter(trace, t), now),
            Some(r) => {
                let (modes, rest) = self.menu(r.width, if goal.is_some() { 2 } else { 1 });
                let below = u16::from(modes.is_some());
                if let Some(m) = modes {
                    f.render_widget(m, r);
                }
                f.render_widget(rest, Rect { y: r.y + below, ..r });
            }
            None => {}
        }
        if let Some(r) = goal {
            let stage = if begun { &c.stage } else { &c.title };
            let line = Line::from(vec![
                Span::styled(format!("{stage}   "), t.dim),
                Span::styled(c.goal.as_str(), t.text),
            ]);
            f.render_widget(line, r);
        }
        console::render(c, &self.view(ghost), shell, f.buffer_mut())
    }

    fn draw_stage(&self, f: &mut Frame, col: Rect, g: &Stage, now: Instant) -> Option<Position> {
        let t = &self.theme;
        // The marker's row, and the lines.
        let lines = self.wanted_lines().min(col.height.saturating_sub(1)).max(1);
        let top = col.height.saturating_sub(lines + 1) / 2;
        let text = rows(col, top, lines + 1);
        let cursor = stage::render(g, &self.view(None), lines, text, f.buffer_mut());
        let below = top + lines + 2;
        let note = match g.problem {
            Some(why) => Some((format!("no sound: {why}"), t.error)),
            None if !self.session.has_started() => Some((g.chart.credit.clone(), t.dim)),
            None => None,
        };
        if let Some((text, style)) = note
            && below + 3 < col.height
        {
            f.render_widget(Line::styled(text, style), rows(col, below, 1));
        }
        self.draw_above(f, col, top, now);
        if top >= 2 && self.session.has_started() {
            f.render_widget(stage::status(g, t).right_aligned(), rows(col, top - 2, 1));
        }
        cursor
    }

    /// Progress and speed, after `spans`.
    fn draw_hud(&self, f: &mut Frame, r: Rect, mut spans: Vec<Span>, now: Instant) {
        let (t, c) = (&self.theme, &self.cfg);
        if c.timer == Timer::Text {
            spans.push(Span::styled(
                format!("{}   ", self.mode.hud(&self.session, now).text),
                t.accent,
            ));
        }
        if c.live_wpm
            && self.session.presses() > 0
            && self.session.elapsed(now) >= Duration::from_secs(1)
        {
            let v = c.unit.format(self.session.wpm(now), false);
            spans.push(Span::styled(format!("{v} {}   ", c.unit.show()), t.dim));
        }
        if c.live_accuracy {
            spans.push(Span::styled(format!("{:.0}%   ", self.session.accuracy()), t.dim));
        }
        if c.live_burst && self.session.burst() > 0.0 {
            let v = c.unit.format(self.session.burst(), false);
            spans.push(Span::styled(format!("burst {v}"), t.dim));
        }
        f.render_widget(Line::from(spans), r);
        if c.caps_warning && self.session.caps_suspected() {
            f.render_widget(Paragraph::new("caps lock?").style(t.error).right_aligned(), r);
        }
    }

    /// Modes, and the settings of this one: in one line, or the modes in a line
    /// of their own. Lists that do not fit shrink to their current value.
    pub(super) fn menu(&self, width: u16, rows: u16) -> (Option<Line<'static>>, Line<'static>) {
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
}
