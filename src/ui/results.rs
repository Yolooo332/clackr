//! What you see after a test.

use super::theme::Theme;
use crate::config::Unit;
use crate::engine::{Fail, Summary};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Chart, Dataset, GraphType, Paragraph};

/// Digits drawn with half blocks, 3 wide and 5 half-rows tall.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// A number as three rows of half blocks.
pub fn big(n: &str) -> [String; 3] {
    let mut rows = [String::new(), String::new(), String::new()];
    for b in n.bytes() {
        if !b.is_ascii_digit() {
            for (row, dot) in rows.iter_mut().zip(["  ", "  ", "▀▀"]) {
                row.push_str(dot);
                row.push_str("  ");
            }
            continue;
        }
        let d = DIGITS[(b - b'0') as usize];
        for (r, row) in rows.iter_mut().enumerate() {
            for bit in [0b100, 0b010, 0b001] {
                let top = d[r * 2] & bit != 0;
                let bottom = d.get(r * 2 + 1).is_some_and(|x| x & bit != 0);
                // Two columns per pixel keeps digits from looking squashed.
                let c = match (top, bottom) {
                    (true, true) => "██",
                    (true, false) => "▀▀",
                    (false, true) => "▄▄",
                    (false, false) => "  ",
                };
                row.push_str(c);
            }
            row.push_str("  ");
        }
    }
    rows
}

pub fn unit_name(u: Unit) -> &'static str {
    match u {
        Unit::Wpm => "wpm",
        Unit::Cpm => "cpm",
        Unit::Wps => "wps",
        Unit::Cps => "cps",
    }
}

fn unit_words(u: Unit) -> &'static str {
    match u {
        Unit::Wpm => "words per minute",
        Unit::Cpm => "characters per minute",
        Unit::Wps => "words per second",
        Unit::Cps => "characters per second",
    }
}

fn fail_text(f: Fail) -> &'static str {
    match f {
        Fail::WrongWord => "failed: wrong word",
        Fail::WrongKey => "failed: wrong key",
        Fail::MinSpeed => "failed: below minimum speed",
        Fail::MinAccuracy => "failed: below minimum accuracy",
        Fail::MinBurst => "failed: a word was too slow",
        Fail::Traced => "traced",
    }
}

fn key_name(c: char) -> String {
    match c {
        ' ' => "space".into(),
        '\n' => "enter".into(),
        c => c.to_string(),
    }
}

/// Everything around the numbers.
#[derive(Default)]
pub struct Notes {
    pub label: String,
    /// Best before this test.
    pub best: Option<f64>,
    pub new_best: bool,
    pub source: Option<String>,
    pub tag: String,
    /// Rows added by the mode.
    pub rows: Vec<(&'static str, String)>,
    /// Why the result was not kept, if it was not.
    pub unsaved: Option<&'static str>,
}

pub fn render(
    f: &mut Frame,
    area: Rect,
    s: &Summary,
    n: &Notes,
    (unit, decimals): (Unit, bool),
    t: &Theme,
) {
    let speed = |v| unit.format(v, decimals);
    if area.height < 6 || area.width < 30 {
        let text = format!("{} {}  {:.0}%", speed(s.wpm), unit_name(unit), s.accuracy);
        f.render_widget(Paragraph::new(text).style(t.accent), area);
        return;
    }
    let stat = |name: &'static str, value: String| {
        Line::from(vec![Span::styled(format!("{name:<12}"), t.dim), Span::styled(value, t.text)])
    };
    let mut left: Vec<Line> = Vec::new();
    for row in big(&unit.format(s.wpm, false)) {
        left.push(Line::styled(row, t.accent.add_modifier(Modifier::BOLD)));
    }
    left.push(Line::styled(unit_words(unit), t.dim));
    left.push(match (s.failed, n.new_best, n.best) {
        (Some(why), ..) => Line::styled(fail_text(why), t.error),
        (_, true, Some(b)) => Line::styled(
            format!("new best, was {}", speed(b)),
            t.accent.add_modifier(Modifier::BOLD),
        ),
        (_, _, Some(b)) => Line::styled(format!("best {}", speed(b)), t.dim),
        _ => Line::default(),
    });
    if decimals {
        left.push(stat("exact", speed(s.wpm)));
    }
    left.push(stat("accuracy", format!("{:.1}%", s.accuracy)));
    left.push(stat("raw", speed(s.raw)));
    left.push(stat("consistency", format!("{:.0}%", s.consistency)));
    left.push(stat("keys", format!("{} ({} wrong)", s.presses, s.errors)));
    left.push(stat("time", format!("{:.1}s", s.elapsed.as_secs_f64())));
    left.push(stat("test", n.label.clone()));
    for (name, value) in &n.rows {
        left.push(stat(name, value.clone()));
    }
    if !n.tag.is_empty() {
        left.push(stat("tag", n.tag.clone()));
    }
    if let Some(why) = n.unsaved {
        left.push(stat("not saved", why.into()));
    }
    if !s.missed_keys.is_empty() {
        let worst: Vec<String> =
            s.missed_keys.iter().take(5).map(|(c, n)| format!("{} {n}", key_name(*c))).collect();
        left.push(stat("missed", worst.join("  ")));
    }

    let below = left.len() as u16;

    let left_w = 34.min(area.width);
    let [l, r] = [
        Rect { width: left_w, ..area },
        Rect { x: area.x + left_w, width: area.width - left_w, ..area },
    ];
    f.render_widget(Paragraph::new(left), l);
    if let Some(src) = &n.source
        && area.height > below
    {
        // Full width: titles and links are long.
        let lines: Vec<Line> = src
            .lines()
            .enumerate()
            .map(|(i, l)| stat(if i == 0 { "from" } else { "" }, l.to_string()))
            .collect();
        let h = (lines.len() as u16).min(area.height - below);
        let y = area.y + below.max(15).min(area.height - h);
        f.render_widget(Paragraph::new(lines), Rect { y, height: h, ..area });
    }
    if r.width >= 20 && s.samples.len() > 1 {
        chart(f, Rect { height: r.height.min(14), ..r }, s, unit, t);
    }
}

fn chart(f: &mut Frame, area: Rect, s: &Summary, unit: Unit, t: &Theme) {
    let at = |i: usize| (i + 1) as f64;
    let raw: Vec<_> = s.samples.iter().enumerate().map(|(i, p)| (at(i), p.raw)).collect();
    let wpm: Vec<_> = s.samples.iter().enumerate().map(|(i, p)| (at(i), p.wpm)).collect();
    let errors: Vec<_> = s
        .samples
        .iter()
        .enumerate()
        .filter(|(_, p)| p.errors > 0)
        .map(|(i, p)| (at(i), p.raw))
        .collect();
    let top = raw.iter().chain(&wpm).map(|p| p.1).fold(20.0, f64::max);
    let top = (top / 20.0).ceil() * 20.0;
    let n = s.samples.len() as f64;
    let line = |data, style| {
        Dataset::default()
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(style)
            .data(data)
    };
    let sets = vec![
        line(&raw, t.dim),
        line(&wpm, t.accent),
        Dataset::default()
            .marker(Marker::Dot)
            .graph_type(GraphType::Scatter)
            .style(t.error)
            .data(&errors),
    ];
    let label = |v: f64| Span::styled(format!("{v:.0}"), t.dim);
    f.render_widget(
        Chart::new(sets)
            .x_axis(Axis::default().style(t.dim).bounds([1.0, n]).labels([label(1.0), label(n)]))
            .y_axis(Axis::default().style(t.dim).bounds([0.0, top]).labels([
                Span::styled(unit.format(0.0, false), t.dim),
                Span::styled(unit.format(top / 2.0, false), t.dim),
                Span::styled(unit.format(top, false), t.dim),
            ])),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_line_up() {
        let rows = big("1234567890");
        let w = rows[0].chars().count();
        assert!(rows.iter().all(|r| r.chars().count() == w));
        assert_eq!(w, 80);
    }
}
