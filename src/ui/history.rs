//! Past results.

use super::theme::Theme;
use crate::config::Config;
use crate::store::{self, History, Record};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Chart, Dataset, GraphType, Paragraph};

#[derive(Default)]
pub struct Page {
    scroll: usize,
    /// Only results of the current kind of test.
    pub only_kind: bool,
}

fn ago(at: u64, now: u64) -> String {
    let s = now.saturating_sub(at);
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{}m ago", s / 60),
        3600..86_400 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86_400),
    }
}

fn length(secs: f64) -> String {
    if secs < 60.0 {
        return format!("{secs:.0}s");
    }
    let m = (secs / 60.0).round() as u64;
    if m < 60 { format!("{m}m") } else { format!("{}h {}m", m / 60, m % 60) }
}

impl Page {
    pub fn step(&mut self, by: isize) {
        self.scroll = self.scroll.saturating_add_signed(by);
    }

    pub fn render(
        &mut self,
        f: &mut Frame,
        area: Rect,
        h: &History,
        kind: &str,
        cfg: &Config,
        t: &Theme,
    ) {
        let list: Vec<&Record> =
            h.records.iter().filter(|r| !self.only_kind || r.kind == kind).collect();
        if area.height < 4 || area.width < 20 {
            return;
        }
        let what = if self.only_kind { kind } else { "all tests" };
        if list.is_empty() {
            let p = Paragraph::new(format!("{what}: no results yet")).style(t.dim);
            f.render_widget(p, area);
            return;
        }
        let speed = |v: f64| cfg.unit.format(v, cfg.decimals);
        let best = list.iter().map(|r| r.wpm).fold(0.0, f64::max);
        let recent: Vec<f64> = list.iter().rev().take(10).map(|r| r.wpm).collect();
        let avg = recent.iter().sum::<f64>() / recent.len() as f64;
        let mut x = vec![Span::styled(format!("{what}   "), t.accent)];
        for (name, v) in [
            ("tests", list.len().to_string()),
            ("time", length(list.iter().map(|r| r.secs).sum())),
            ("best", speed(best)),
            ("last 10", speed(avg)),
        ] {
            x.push(Span::styled(format!("{name} "), t.dim));
            x.push(Span::styled(format!("{v}   "), t.text));
        }
        f.render_widget(Line::from(x), Rect { height: 1, ..area });

        let mut y = 2;
        if area.height >= 18 && list.len() > 1 {
            let r = Rect { y: area.y + y, height: 8, ..area };
            self.chart(f, r, &list, t);
            y += 9;
        }
        let rows = (area.height - y) as usize;
        self.scroll = self.scroll.min(list.len().saturating_sub(rows));
        let now = store::now();
        for (n, r) in list.iter().rev().skip(self.scroll).take(rows).enumerate() {
            let mut spans = vec![
                Span::styled(format!("{:>7} {} ", speed(r.wpm), cfg.get("unit")), t.text),
                Span::styled(format!("{:>6.1}%  ", r.accuracy), t.text),
                Span::styled(format!("{:>9}  ", ago(r.at, now)), t.dim),
                Span::styled(r.kind.as_str(), t.dim),
            ];
            if !r.tag.is_empty() {
                spans.push(Span::styled(format!("  #{}", r.tag), t.accent));
            }
            let r = Rect { y: area.y + y + n as u16, height: 1, ..area };
            f.render_widget(Line::from(spans), r);
        }
    }

    fn chart(&self, f: &mut Frame, area: Rect, list: &[&Record], t: &Theme) {
        let last = &list[list.len().saturating_sub(100)..];
        let data: Vec<(f64, f64)> =
            last.iter().enumerate().map(|(i, r)| (i as f64, r.wpm)).collect();
        let hi = data.iter().map(|p| p.1).fold(0.0, f64::max);
        let lo = data.iter().map(|p| p.1).fold(hi, f64::min);
        let (lo, hi) = ((lo / 10.0).floor() * 10.0, ((hi + 1.0) / 10.0).ceil() * 10.0);
        let label = |v: f64| Span::styled(format!("{v:.0}"), t.dim);
        let set = Dataset::default()
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(t.accent)
            .data(&data);
        f.render_widget(
            Chart::new(vec![set])
                .x_axis(Axis::default().style(t.dim).bounds([0.0, (data.len() - 1) as f64]))
                .y_axis(
                    Axis::default().style(t.dim).bounds([lo, hi]).labels([label(lo), label(hi)]),
                ),
            area,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(ago(100, 130), "just now");
        assert_eq!(ago(0, 7200), "2h ago");
        assert_eq!(ago(0, 200_000), "2d ago");
        // A clock that moved backwards is not an error.
        assert_eq!(ago(500, 100), "just now");
        assert_eq!(length(5400.0), "1h 30m");
    }
}
