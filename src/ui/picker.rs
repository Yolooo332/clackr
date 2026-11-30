//! A searchable list: the command palette and the choices of one setting.

use super::theme::Theme;
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    New,
    Repeat,
    Practice,
    Settings,
    History,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Pick a value for this setting next.
    Choose(&'static str),
    Set(&'static str, String),
    Go(Go),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub detail: String,
    pub act: Act,
}

pub struct Picker {
    pub title: String,
    items: Vec<Item>,
    pub query: String,
    sel: usize,
    /// The setting being chosen.
    pub key: Option<&'static str>,
    /// Any text can be used as a value.
    free: bool,
    shown: Vec<Item>,
}

impl Picker {
    pub fn new(title: impl Into<String>, items: Vec<Item>) -> Self {
        let shown = items.clone();
        let title = title.into();
        Self { title, items, query: String::new(), sel: 0, key: None, free: false, shown }
    }

    /// Choose a value for `key`, starting on the current one.
    pub fn choose(key: &'static str, values: Vec<String>, now: &str, free: bool) -> Self {
        let sel = values.iter().position(|v| v == now).unwrap_or(0);
        let items = values
            .into_iter()
            .map(|v| Item {
                detail: if v == now { "current".into() } else { String::new() },
                label: v.clone(),
                act: Act::Set(key, v),
            })
            .collect();
        Self { key: Some(key), free, sel, ..Self::new(key, items) }
    }

    fn refresh(&mut self) {
        let q = self.query.to_lowercase();
        let mut scored: Vec<(i32, &Item)> = self
            .items
            .iter()
            .filter_map(|i| Some((score(&q, &i.label.to_lowercase())?, i)))
            .collect();
        // Stable, so equal matches keep their order.
        scored.sort_by_key(|(s, _)| -s);
        self.shown = scored.into_iter().map(|(_, i)| i.clone()).collect();
        if let (true, Some(key)) = (self.free, self.key)
            && !self.query.is_empty()
            && !self.shown.iter().any(|i| i.label == self.query)
        {
            let v = self.query.clone();
            self.shown.insert(
                0,
                Item { label: v.clone(), detail: "use this".into(), act: Act::Set(key, v) },
            );
        }
        self.sel = 0;
    }

    pub fn type_char(&mut self, c: char) {
        if self.query.chars().count() < 60 {
            self.query.push(c);
            self.refresh();
        }
    }

    pub fn backspace(&mut self) {
        if self.query.pop().is_some() {
            self.refresh();
        }
    }

    pub fn step(&mut self, by: isize) {
        let n = self.shown.len() as isize;
        if n > 0 {
            self.sel = (self.sel as isize + by).rem_euclid(n) as usize;
        }
    }

    pub fn selected(&self) -> Option<&Item> {
        self.shown.get(self.sel)
    }

    pub fn detail(&mut self, label: &str, detail: &str) {
        for i in self.items.iter_mut().chain(&mut self.shown).filter(|i| i.label == label) {
            i.detail = detail.into();
        }
    }

    pub fn render(&self, f: &mut Frame, t: &Theme) {
        let area = f.area();
        let w = 60.min(area.width);
        let h = (self.shown.len() as u16 + 4).clamp(6, 18).min(area.height);
        let r = Rect {
            x: area.x + (area.width - w) / 2,
            y: area.y + (area.height - h) / 3,
            width: w,
            height: h,
        };
        f.render_widget(Clear, r);
        let block = Block::bordered()
            .border_style(t.dim)
            .title(Span::styled(format!(" {} ", self.title), t.accent))
            .style(Style::new().bg(t.bg));
        let inner = block.inner(r);
        f.render_widget(block, r);
        if inner.width < 4 || inner.height < 2 {
            return;
        }
        let row =
            |y: u16| Rect { y: inner.y + y, height: 1, x: inner.x + 1, width: inner.width - 2 };
        let hint = if self.query.is_empty() { "type to search" } else { "" };
        let line =
            Line::from(vec![Span::styled(self.query.as_str(), t.text), Span::styled(hint, t.dim)]);
        f.render_widget(line, row(0));
        let x = row(0).x + (self.query.chars().count() as u16).min(row(0).width - 1);
        f.set_cursor_position(Position::new(x, row(0).y));

        let rows = inner.height.saturating_sub(2) as usize;
        let top = self.sel.saturating_sub(rows.saturating_sub(1));
        for (n, item) in self.shown.iter().skip(top).take(rows).enumerate() {
            let on = top + n == self.sel;
            let r = row(2 + n as u16);
            let mark = if on { "› " } else { "  " };
            let label = format!("{mark}{}", item.label);
            let gap = (r.width as usize)
                .saturating_sub(label.chars().count() + item.detail.chars().count());
            let line = Line::from(vec![
                Span::styled(label, if on { t.accent } else { t.text }),
                Span::raw(" ".repeat(gap)),
                Span::styled(item.detail.as_str(), t.dim),
            ]);
            f.render_widget(line, r);
        }
        if self.shown.is_empty() {
            f.render_widget(Paragraph::new("  nothing matches").style(t.dim), row(2));
        }
    }
}

/// How well `q` matches as letters in order. Runs and word starts score higher.
fn score(q: &str, text: &str) -> Option<i32> {
    let (mut total, mut run, mut prev) = (0, 0, ' ');
    let mut want = q.chars().filter(|c| !c.is_whitespace()).peekable();
    for c in text.chars() {
        if want.peek() == Some(&c) {
            want.next();
            run += 1;
            total += run + if prev.is_alphanumeric() { 0 } else { 4 };
        } else {
            run = 0;
        }
        prev = c;
    }
    want.peek().is_none().then_some(total * 8 - text.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker(labels: &[&str]) -> Picker {
        let items = labels
            .iter()
            .map(|l| Item { label: l.to_string(), detail: String::new(), act: Act::Go(Go::New) })
            .collect();
        Picker::new("t", items)
    }

    fn search(labels: &[&str], q: &str) -> Vec<String> {
        let mut p = picker(labels);
        q.chars().for_each(|c| p.type_char(c));
        p.shown.iter().map(|i| i.label.clone()).collect()
    }

    #[test]
    fn best_match_first() {
        let l = ["min_wpm", "theme", "live_wpm", "time"];
        assert_eq!(search(&l, "wpm").len(), 2);
        assert_eq!(search(&l, "the"), ["theme"]);
        assert_eq!(search(&l, "lw"), ["live_wpm"]);
        assert!(search(&l, "zzz").is_empty());
        assert_eq!(search(&l, "").len(), 4);
    }

    #[test]
    fn selection_wraps_and_survives_empty_lists() {
        let mut p = picker(&["a", "b"]);
        p.step(-1);
        assert_eq!(p.selected().unwrap().label, "b");
        p.step(1);
        assert_eq!(p.selected().unwrap().label, "a");
        p.type_char('z');
        p.step(1);
        assert!(p.selected().is_none());
        p.backspace();
        assert!(p.selected().is_some());
    }

    #[test]
    fn free_values_can_be_typed() {
        let mut p = Picker::choose("time", vec!["15".into(), "30".into()], "30", true);
        assert_eq!(p.selected().unwrap().label, "30");
        p.type_char('4');
        p.type_char('5');
        assert_eq!(p.selected().unwrap().act, Act::Set("time", "45".into()));
    }
}
