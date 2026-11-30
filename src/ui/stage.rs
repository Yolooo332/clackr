//! Words on a beat: the line being typed, with a marker that sweeps over it.
//! The text itself never moves.

use super::theme::Theme;
use super::typing::{View, cell_width};
use crate::content::tracks::Chart;
use crate::modes::{Mark, Stage};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

fn width(s: &str) -> u16 {
    s.chars().map(cell_width).sum()
}

/// The line that has typed word `cur`, or the last one.
fn line_of(c: &Chart, cur: usize) -> usize {
    let has = |l: &std::ops::Range<usize>| {
        c.words[l.clone()].iter().any(|w| w.typed.is_some_and(|t| t >= cur))
    };
    c.lines.iter().position(has).unwrap_or(c.lines.len().saturating_sub(1))
}

/// Column of every word in a line, and of its end.
fn columns(c: &Chart, line: usize) -> impl Iterator<Item = (f64, u16)> + '_ {
    let r = c.lines[line].clone();
    let mut x = 0;
    let words = c.words[r.clone()].iter().map(move |w| {
        let at = x;
        x += width(&w.text) + 1;
        (w.at, at)
    });
    let last = &c.words[r.end - 1];
    let len: u16 = c.words[r].iter().map(|w| width(&w.text) + 1).sum();
    // The last word is taken to last as long as it is wide.
    let end = last.at + width(&last.text) as f64 * 0.09;
    words.chain(std::iter::once((end, len - 1)))
}

/// Where the marker is, unless the line has not come yet or is over.
fn marker(c: &Chart, line: usize, t: f64) -> Option<u16> {
    let mut before: Option<(f64, u16)> = None;
    for (at, x) in columns(c, line) {
        if t < at {
            let (from, left) = before?;
            let part = (t - from) / (at - from);
            return Some(left + (part * (x - left) as f64) as u16);
        }
        before = Some((at, x));
    }
    None
}

/// When what is shown will next be different.
pub fn changes_at(c: &Chart, cur: usize, t: f64) -> f64 {
    let mut next = t + 1.0;
    if let Some(b) = c.beat {
        next = next.min(((t / b).floor() + 1.0) * b);
    }
    let mut before: Option<(f64, u16)> = None;
    for (at, x) in columns(c, line_of(c, cur)) {
        if t < at {
            next = next.min(at);
            if let Some((from, left)) = before
                && x > left
            {
                let col = (at - from) / (x - left) as f64;
                next = next.min(from + (((t - from) / col).floor() + 1.0) * col);
            } else if before.is_none() && c.beat.is_none() {
                // Counting down to the line.
                next = next.min(at - (at - t).ceil() + 1.0);
            }
            break;
        }
        before = Some((at, x));
    }
    // A hair late, so that the change has happened.
    next + 0.001
}

fn mark_style(m: Mark, t: &Theme) -> Style {
    match m {
        Mark::Tight => t.accent,
        Mark::Close | Mark::Off => t.text,
        Mark::Missed => t.error,
    }
}

/// Draw into `area`, which has the marker in its first row. Returns where the
/// cursor belongs.
pub fn render(g: &Stage, v: &View, lines: u16, area: Rect, buf: &mut Buffer) -> Option<Position> {
    let (c, t, s) = (g.chart, v.theme, v.session);
    if area.height < 2 || c.lines.is_empty() {
        return None;
    }
    let cur = s.current();
    let here = line_of(c, cur);
    let mut cursor = None;
    for (row, line) in (here..c.lines.len()).take(lines.min(area.height - 1) as usize).enumerate() {
        let y = area.y + 1 + row as u16;
        let mut x = 0u16;
        for w in &c.words[c.lines[line].clone()] {
            let start = x;
            let mut put = |ch: char, style: Style| {
                if x < area.width
                    && let Some(cell) = buf.cell_mut((area.x + x, y))
                {
                    cell.set_char(ch).set_style(style);
                }
                x += cell_width(ch);
            };
            match w.typed {
                // Only sung.
                None => w.text.chars().for_each(|ch| put(ch, t.dim.add_modifier(Modifier::DIM))),
                Some(i) if i < g.marks.len() => {
                    w.text.chars().for_each(|ch| put(ch, mark_style(g.marks[i], t)));
                }
                Some(i) => {
                    // Extra letters would push the rest along, so they are not shown.
                    let n = w.text.chars().count();
                    for k in 0..n {
                        let (ch, style) = v.glyph(i, k);
                        put(ch, style);
                    }
                    if i == cur {
                        let typed: u16 =
                            w.text.chars().take(s.typed(i).len()).map(cell_width).sum();
                        let at = start + typed;
                        if at < area.width {
                            cursor = Some(Position::new(area.x + at, y));
                        }
                    }
                }
            }
            x = start + width(&w.text) + 1;
        }
    }
    let row = Rect { height: 1, ..area };
    let first = c.words[c.lines[here].start].at;
    match g.time {
        None if s.has_started() => Line::styled("…", t.dim).render(row, buf),
        None => {
            let text = format!("{}   about {:.0} wpm   press a key to start", c.title, c.speed);
            Line::styled(text, t.dim).render(row, buf);
        }
        Some(now) => {
            if let Some(x) = marker(c, here, now) {
                if x < area.width
                    && let Some(cell) = buf.cell_mut((area.x + x, area.y))
                {
                    cell.set_char('▼').set_style(t.accent);
                }
            } else if now < first {
                // Beats left, or seconds where there is no beat.
                let left = ((first - now) / c.beat.unwrap_or(1.0)).ceil();
                Line::styled(format!("{left:.0}"), t.dim).render(row, buf);
            }
        }
    }
    cursor
}

/// The beat, the streak and how the last word went.
pub fn status(g: &Stage, t: &Theme) -> Line<'static> {
    let mut v = Vec::with_capacity(8);
    if let Some((m, late)) = g.last {
        let text = match (m, late) {
            (Mark::Tight, _) => "tight".into(),
            (Mark::Missed, _) | (_, None) => "missed".to_string(),
            (_, Some(ms)) if ms < 0 => format!("early {}", -ms),
            (_, Some(ms)) => format!("late {ms}"),
        };
        v.push(Span::styled(text, mark_style(m, t)));
    }
    if g.streak > 1 {
        v.push(Span::styled(format!("   x{}", g.streak), t.accent));
    }
    if let (Some(now), Some(b)) = (g.time, g.chart.beat) {
        let beat = (now / b).floor().rem_euclid(4.0) as usize;
        v.push(Span::styled("   ", t.dim));
        for i in 0..4 {
            let (dot, style) = if i == beat { ("● ", t.accent) } else { ("· ", t.dim) };
            v.push(Span::styled(dot, style));
        }
    }
    Line::from(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::tracks::{Sound, Word};

    fn chart() -> Chart {
        let w = |text: &str, at, typed| Word { text: text.into(), at, typed };
        Chart {
            title: "t".into(),
            credit: String::new(),
            words: vec![
                w("one", 2.0, Some(0)),
                w("and", 3.0, None),
                w("two", 4.0, Some(1)),
                w("three", 6.0, Some(2)),
            ],
            lines: vec![0..3, 3..4],
            beat: Some(0.5),
            speed: 1.0,
            sound: Sound::None,
        }
    }

    #[test]
    fn the_marker_is_at_each_word_when_it_is_due() {
        let c = chart();
        assert_eq!(marker(&c, 0, 1.9), None);
        assert_eq!(marker(&c, 0, 2.0), Some(0));
        assert_eq!(marker(&c, 0, 2.5), Some(2));
        assert_eq!(marker(&c, 0, 3.0), Some(4));
        assert_eq!(marker(&c, 0, 4.0), Some(8));
        assert_eq!(marker(&c, 0, 5.0), None);
        assert_eq!((line_of(&c, 1), line_of(&c, 2), line_of(&c, 9)), (0, 1, 1));
    }

    #[test]
    fn changes_are_found_in_time() {
        let c = chart();
        let mut t = 0.0;
        while t < 5.0 {
            let next = changes_at(&c, 0, t);
            assert!(next > t && next <= t + 1.01);
            // Nothing happens in between.
            let mid = t + (next - 0.002 - t).max(0.0) * 0.99;
            assert_eq!(marker(&c, 0, t), marker(&c, 0, mid), "{t} {mid}");
            t = next;
        }
    }
}
