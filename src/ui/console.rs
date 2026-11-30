//! A shell session: what happened so far, and the command being typed.

use super::theme::Theme;
use super::typing::{View, cell_width};
use crate::modes::{Console, Entry};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

/// Where each cell of the current command goes, relative to its first row.
struct Flow {
    x: u16,
    y: u16,
    width: u16,
}

impl Flow {
    fn next(&mut self, w: u16) -> (u16, u16) {
        // One column stays free for the cursor.
        if self.x > 0 && self.x + w >= self.width {
            self.x = 0;
            self.y += 1;
        }
        let at = (self.x, self.y);
        self.x += w;
        at
    }
}

/// Visit every cell of the prompt and the command. Returns the last row and
/// where the cursor belongs.
fn walk(
    c: &Console,
    v: &View,
    width: u16,
    f: &mut dyn FnMut((u16, u16), char, Style),
) -> (u16, Option<(u16, u16)>) {
    let (s, t) = (v.session, v.theme);
    let mut flow = Flow { x: 0, y: 0, width: width.max(2) };
    for ch in c.prompt.chars() {
        f(flow.next(cell_width(ch)), ch, t.accent);
    }
    let mut cursor = None;
    for i in c.words.clone() {
        let typed = s.typed(i).len();
        for k in 0..v.count(i) {
            let (ch, style) = v.glyph(i, k);
            let at = flow.next(cell_width(ch));
            if i == s.current() && k == typed {
                cursor = Some(at);
            }
            f(at, ch, style);
        }
        let at = flow.next(1);
        if i == s.current() && cursor.is_none() {
            cursor = Some(at);
        }
        f(at, if i + 1 == c.words.end { '↵' } else { ' ' }, t.dim);
    }
    (flow.y, cursor)
}

/// Draw into `area` and return where the cursor belongs.
pub fn render(c: &Console, v: &View, area: Rect, buf: &mut Buffer) -> Option<Position> {
    if area.is_empty() {
        return None;
    }
    let (last, cursor) = walk(c, v, area.width, &mut |_, _, _| {});
    // The command stays on screen; older lines give way.
    let room = area.height.saturating_sub(last + 1) as usize;
    let first = c.log.len().saturating_sub(room);
    let mut y = area.y;
    for e in &c.log[first..] {
        line(e, v.theme).render(Rect { y, height: 1, ..area }, buf);
        y += 1;
    }
    // A command taller than the screen shows the part with the cursor.
    let skip = cursor.map_or(0, |c| (c.1 + 1).saturating_sub(area.bottom() - y));
    walk(c, v, area.width, &mut |(x, dy), ch, style| {
        if dy >= skip
            && y + (dy - skip) < area.bottom()
            && x < area.width
            && let Some(cell) = buf.cell_mut((area.x + x, y + (dy - skip)))
        {
            cell.set_char(ch).set_style(style);
        }
    });
    let (x, dy) = cursor?;
    Some(Position::new(area.x + x.min(area.width - 1), y + dy - skip))
}

fn line<'a>(e: &'a Entry, t: &Theme) -> Line<'a> {
    match e {
        Entry::Brief(s) => Line::styled(s.as_str(), t.text),
        Entry::Output(s) => Line::styled(s.as_str(), t.dim),
        Entry::Command(p, c) => {
            Line::from(vec![Span::styled(p.as_str(), t.accent), Span::styled(c.as_str(), t.text)])
        }
    }
}

const METER: usize = 16;

/// The trace, as a bar and a number.
pub fn meter(trace: f64, t: &Theme) -> Vec<Span<'static>> {
    let full = ((trace / 100.0 * METER as f64).ceil() as usize).min(METER);
    let style = match trace {
        x if x >= 75.0 => t.error,
        x if x >= 40.0 => t.accent,
        _ => t.text,
    };
    vec![
        Span::styled("trace ", t.dim),
        Span::styled("━".repeat(full), style),
        Span::styled("─".repeat(METER - full), t.dim),
        Span::styled(format!(" {trace:>2.0}%   ", trace = trace.floor()), style),
    ]
}
