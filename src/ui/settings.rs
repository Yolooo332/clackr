//! Every setting on one screen.

use super::theme::Theme;
use crate::config::{Config, SETTINGS, Setting};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

#[derive(Default)]
pub struct Settings {
    sel: usize,
}

impl Settings {
    pub fn step(&mut self, by: isize) {
        self.sel = (self.sel as isize + by).rem_euclid(SETTINGS.len() as isize) as usize;
    }

    pub fn selected(&self) -> &'static Setting {
        &SETTINGS[self.sel]
    }

    pub fn render(&self, f: &mut Frame, area: Rect, cfg: &Config, t: &Theme) {
        if area.height < 3 || area.width < 10 {
            return;
        }
        let default = Config::default();
        let mut lines: Vec<Line> = Vec::new();
        let mut at = 0;
        let mut group = "";
        for (i, s) in SETTINGS.iter().enumerate() {
            if s.group != group {
                if !group.is_empty() {
                    lines.push(Line::default());
                }
                group = s.group;
                lines.push(Line::styled(group, t.dim));
            }
            let on = i == self.sel;
            if on {
                at = lines.len();
            }
            let value = (s.get)(cfg);
            let changed = value != (s.get)(&default);
            let shown = if value.is_empty() { "none".to_string() } else { value };
            lines.push(Line::from(vec![
                Span::styled(if on { "› " } else { "  " }, t.accent),
                Span::styled(format!("{:<16}", s.key), if on { t.accent } else { t.text }),
                Span::styled(
                    if on { format!("‹ {shown} ›") } else { format!("  {shown}") },
                    if changed { t.accent } else { t.text },
                ),
            ]));
        }
        // Two rows at the bottom explain the selected setting.
        let rows = area.height as usize - 2;
        let top = at.saturating_sub(rows / 2).min(lines.len().saturating_sub(rows));
        for (n, l) in lines.into_iter().skip(top).take(rows).enumerate() {
            f.render_widget(l, Rect { y: area.y + n as u16, height: 1, ..area });
        }
        let help = Line::styled(self.selected().help, t.dim);
        f.render_widget(help, Rect { y: area.y + area.height - 1, height: 1, ..area });
    }
}
