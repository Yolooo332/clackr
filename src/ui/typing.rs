//! The text being typed.

use super::theme::Theme;
use crate::config::{Config, Highlight, Tape, Typos};
use crate::engine::{Class, Sep, Session};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthChar;

pub fn cell_width(c: char) -> u16 {
    c.width().unwrap_or(1).max(1) as u16
}

/// Where each word starts. Rebuilt only when something that affects wrapping changes.
#[derive(Default)]
pub struct Layout {
    pos: Vec<(u16, u32)>,
    lines: u32,
    key: (u16, usize, usize, usize),
    hide_extra: bool,
}

impl Layout {
    /// `extras` is how many characters run past the end of their word.
    pub fn update(&mut self, s: &Session, width: u16, extras: usize, hide_extra: bool) {
        let extras = if hide_extra { 0 } else { extras };
        let key = (width.max(2), s.target.len(), s.target.chars.len(), extras);
        if key == self.key && hide_extra == self.hide_extra && !self.pos.is_empty() {
            return;
        }
        self.key = key;
        self.hide_extra = hide_extra;
        self.pos.clear();
        self.pos.reserve(s.target.len());
        let width = key.0;
        let (mut x, mut y) = (0u16, 0u32);
        for i in 0..s.target.len() {
            let tail = || shown_extras(s, i, hide_extra).iter();
            let w: u32 = s.target.word(i).iter().chain(tail()).map(|c| cell_width(*c) as u32).sum();
            // One column stays free for the cursor after the last letter.
            if x > 0 && x as u32 + w >= width as u32 {
                x = 0;
                y += 1;
            }
            self.pos.push((x, y));
            for c in s.target.word(i).iter().chain(tail()) {
                step(&mut x, &mut y, cell_width(*c), width);
            }
            match s.target.words[i].sep {
                // The Enter mark takes the cell before the line break.
                Sep::Newline => {
                    x = 0;
                    y += 1;
                }
                Sep::Space => x += 1,
            }
        }
        self.lines = y + u32::from(x > 0);
    }

    pub fn lines(&self) -> u32 {
        self.lines
    }

    fn line_of(&self, word: usize) -> u32 {
        self.pos.get(word).map_or(0, |p| p.1)
    }
}

/// Advance by one character, wrapping words wider than the line.
fn step(x: &mut u16, y: &mut u32, w: u16, width: u16) -> (u16, u32) {
    if *x + w >= width {
        *x = 0;
        *y += 1;
    }
    let at = (*x, *y);
    *x += w;
    at
}

fn shown_extras(s: &Session, i: usize, hide: bool) -> &[char] {
    if hide { &[] } else { s.typed(i).get(s.target.word(i).len()..).unwrap_or(&[]) }
}

/// Position of the pace caret: a word and a character in it.
pub type Ghost = (usize, usize);

pub struct View<'a> {
    pub session: &'a Session,
    pub layout: &'a Layout,
    pub theme: &'a Theme,
    pub cfg: &'a Config,
    pub ghost: Option<Ghost>,
}

impl View<'_> {
    /// Draw into `area` and return where the cursor belongs.
    pub fn render(&self, area: Rect, buf: &mut Buffer) -> Option<Position> {
        if area.is_empty() || self.session.target.is_empty() {
            return None;
        }
        match self.cfg.tape {
            Tape::Off => self.render_lines(area, buf),
            _ => self.render_tape(area, buf),
        }
    }

    /// What character `k` of word `i` looks like. `k` may be past the end.
    pub fn glyph(&self, i: usize, k: usize) -> (char, Style) {
        let (s, t, cfg) = (self.session, self.theme, self.cfg);
        let word = s.target.word(i);
        let (typed, st) = (s.typed(i), s.state(i));
        let (want, got) = (word.get(k), typed.get(k));
        let c = match (want, got) {
            (Some(w), Some(g))
                if cfg.typos == Typos::Replace
                    && !cfg.blind
                    && !s.matches(*w, *g)
                    && *g != ' '
                    && cell_width(*g) == cell_width(*w) =>
            {
                *g
            }
            (Some(w), _) => *w,
            (None, Some(g)) => *g,
            (None, None) => ' ',
        };
        let at = s.target.words[i].start as usize + k;
        let class = match s.target.classes.get(at) {
            Some(c) if want.is_some() && cfg.syntax => *c,
            _ => Class::Plain,
        };
        let (done, waiting) = t.code(class);
        let right = if cfg.highlight == Highlight::Off { waiting } else { done };
        let mut style = match (want, got) {
            (_, None) if cfg.highlight == Highlight::Word && i == s.current() => done,
            (_, None) => waiting,
            _ if cfg.blind => right,
            (Some(w), Some(g)) if s.matches(*w, *g) => right,
            _ => t.error,
        };
        if want.is_none() && !cfg.blind {
            style = style.add_modifier(Modifier::DIM);
        }
        if st.done && !st.correct && !cfg.blind {
            style = style
                .add_modifier(Modifier::UNDERLINED)
                .underline_color(t.error.fg.unwrap_or_default());
        }
        if self.ghost == Some((i, k)) {
            style = ghost_style(style);
        }
        (c, style)
    }

    pub fn count(&self, i: usize) -> usize {
        let s = self.session;
        s.target.word(i).len() + shown_extras(s, i, self.cfg.hide_extra).len()
    }

    fn render_lines(&self, area: Rect, buf: &mut Buffer) -> Option<Position> {
        let s = self.session;
        let width = self.layout.key.0;
        let cur = s.current();
        // Keep the current line second, so the line just typed stays visible.
        let mut top = self.layout.line_of(cur).saturating_sub(u32::from(area.height > 1));
        top = top.min(self.layout.lines.saturating_sub(area.height as u32));
        top = top.min(self.layout.line_of(cur));
        let bottom = top + area.height as u32;
        let first = self.layout.pos.partition_point(|p| p.1 < top);
        let mut cursor = None;

        for i in first..s.target.len() {
            let (mut x, mut y) = self.layout.pos[i];
            if y >= bottom {
                break;
            }
            let typed = s.typed(i).len();
            for k in 0..self.count(i) {
                let (c, style) = self.glyph(i, k);
                let at = step(&mut x, &mut y, cell_width(c), width);
                if i == cur && k == typed {
                    cursor = Some(at);
                }
                if at.1 < top || at.1 >= bottom {
                    continue;
                }
                if let Some(cell) = buf.cell_mut((area.x + at.0, area.y + (at.1 - top) as u16)) {
                    cell.set_char(c).set_style(style);
                }
            }
            if y >= top
                && y < bottom
                && let Some(cell) = buf.cell_mut((area.x + x, area.y + (y - top) as u16))
                && x < area.width
            {
                if s.target.words[i].sep == Sep::Newline {
                    cell.set_char('↵').set_style(self.theme.dim);
                }
                if self.ghost.is_some_and(|g| g.0 == i && g.1 >= self.count(i)) {
                    cell.set_style(ghost_style(self.theme.dim));
                }
            }
            if i == cur && cursor.is_none() {
                cursor = Some((x, y));
            }
        }
        cursor
            .filter(|c| c.1 >= top && c.1 < bottom)
            .map(|(x, y)| Position::new(area.x + x, area.y + (y - top) as u16))
    }

    fn word_width(&self, i: usize) -> i32 {
        (0..self.count(i)).map(|k| cell_width(self.glyph(i, k).0) as i32).sum()
    }

    /// One line that moves past a caret a third of the way in.
    fn render_tape(&self, area: Rect, buf: &mut Buffer) -> Option<Position> {
        let s = self.session;
        let (cur, w) = (s.current(), area.width as i32);
        let anchor = w / 3;
        let typed = s.typed(cur).len().min(self.count(cur));
        let done: i32 = (0..typed).map(|k| cell_width(self.glyph(cur, k).0) as i32).sum();
        let start = if self.cfg.tape == Tape::Letter { anchor - done } else { anchor };
        let (mut first, mut x) = (cur, start);
        while first > 0 && x > 0 {
            first -= 1;
            x -= self.word_width(first) + 1;
        }
        for (i, word) in s.target.words.iter().enumerate().skip(first) {
            if x >= w {
                break;
            }
            for k in 0..=self.count(i) {
                // The separator cell comes last.
                let (c, style) = if k < self.count(i) {
                    self.glyph(i, k)
                } else {
                    let nl = word.sep == Sep::Newline;
                    let ghost = self.ghost.is_some_and(|g| g.0 == i && g.1 >= k);
                    let style = if ghost { ghost_style(self.theme.dim) } else { self.theme.dim };
                    (if nl { '↵' } else { ' ' }, style)
                };
                let cw = cell_width(c) as i32;
                if x >= 0
                    && x + cw <= w
                    && let Some(cell) = buf.cell_mut((area.x + x as u16, area.y))
                {
                    cell.set_char(c).set_style(style);
                }
                x += cw;
            }
        }
        let at = start + done;
        (at >= 0 && at < w).then(|| Position::new(area.x + at as u16, area.y))
    }
}

fn ghost_style(s: Style) -> Style {
    s.add_modifier(Modifier::REVERSED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Key, Rules, Target};
    use crate::ui::theme::Depth;
    use std::time::Instant;

    fn draw(s: &Session, w: u16, h: u16) -> (Vec<String>, Option<Position>) {
        draw_with(s, w, h, &Config::default(), None)
    }

    fn draw_with(
        s: &Session,
        w: u16,
        h: u16,
        cfg: &Config,
        ghost: Option<Ghost>,
    ) -> (Vec<String>, Option<Position>) {
        let mut l = Layout::default();
        let extras = (0..s.target.len()).map(|i| s.extra(i)).sum();
        l.update(s, w, extras, cfg.hide_extra);
        let theme = Theme::load(&Default::default(), Depth::True).unwrap();
        let area = Rect::new(0, 0, w, h);
        let mut b = Buffer::empty(area);
        let cur = View { session: s, layout: &l, theme: &theme, cfg, ghost }.render(area, &mut b);
        let rows = (0..h)
            .map(|y| (0..w).map(|x| b[(x, y)].symbol()).collect::<String>().trim_end().to_string())
            .collect();
        (rows, cur)
    }

    fn typed(text: &str, keys: &str) -> Session {
        let mut s = Session::new(Target::prose(text), Rules::default(), false);
        for c in keys.chars() {
            s.on_key(Key::Char(c), Instant::now());
        }
        s
    }

    #[test]
    fn wraps_and_scrolls() {
        let text = "aaa bbb ccc ddd eee fff";
        let (rows, cur) = draw(&typed(text, ""), 8, 2);
        assert_eq!(rows, ["aaa bbb", "ccc ddd"]);
        assert_eq!(cur, Some(Position::new(0, 0)));
        let (rows, cur) = draw(&typed(text, "aaa bbb c"), 8, 2);
        assert_eq!(rows, ["aaa bbb", "ccc ddd"]);
        assert_eq!(cur, Some(Position::new(1, 1)));
        let (rows, cur) = draw(&typed(text, "aaa bbb ccc ddd e"), 8, 2);
        assert_eq!(rows, ["ccc ddd", "eee fff"]);
        assert_eq!(cur, Some(Position::new(1, 1)));
    }

    #[test]
    fn extras_push_the_next_word() {
        let (rows, cur) = draw(&typed("ab cd", "abxx"), 12, 1);
        assert_eq!(rows, ["abxx cd"]);
        assert_eq!(cur, Some(Position::new(4, 0)));
    }

    #[test]
    fn cursor_after_a_full_word() {
        assert_eq!(draw(&typed("ab cd", "ab"), 12, 1).1, Some(Position::new(2, 0)));
        assert_eq!(draw(&typed("ab cd", "ab "), 12, 1).1, Some(Position::new(3, 0)));
    }

    #[test]
    fn long_words_and_tiny_areas_do_not_panic() {
        for w in 1..12 {
            for h in 1..4 {
                for keys in
                    ["", "abc", "abcdefghijklmnopqrstuvwxyzzzzz", "abcdefghijklmnopqrstuvwxyz x"]
                {
                    draw(&typed("abcdefghijklmnopqrstuvwxyz x 漢字漢字", keys), w, h);
                }
            }
        }
    }

    fn with(set: &[(&str, &str)]) -> Config {
        let mut c = Config::default();
        for (k, v) in set {
            c.set(k, v).unwrap();
        }
        c
    }

    #[test]
    fn hidden_extras_leave_the_text_alone() {
        let c = with(&[("hide_extra", "on")]);
        let (rows, cur) = draw_with(&typed("ab cd", "abxx"), 12, 1, &c, None);
        assert_eq!(rows, ["ab cd"]);
        assert_eq!(cur, Some(Position::new(2, 0)));
    }

    #[test]
    fn typos_can_replace_the_text() {
        let c = with(&[("typos", "replace")]);
        assert_eq!(draw_with(&typed("abc", "axc"), 12, 1, &c, None).0, ["axc"]);
        let c = with(&[("typos", "replace"), ("blind", "on")]);
        assert_eq!(draw_with(&typed("abc", "axc"), 12, 1, &c, None).0, ["abc"]);
    }

    #[test]
    fn tape_holds_the_caret_still() {
        let c = with(&[("tape", "letter")]);
        let s = typed("ab cd ef", "");
        assert_eq!(
            draw_with(&s, 9, 1, &c, None),
            (vec!["   ab cd".into()], Some(Position::new(3, 0)))
        );
        let s = typed("ab cd ef", "ab c");
        assert_eq!(
            draw_with(&s, 9, 1, &c, None),
            (vec!["b cd ef".into()], Some(Position::new(3, 0)))
        );
        let c = with(&[("tape", "word")]);
        let s = typed("ab cd ef", "ab c");
        assert_eq!(
            draw_with(&s, 9, 1, &c, None),
            (vec!["ab cd ef".into()], Some(Position::new(4, 0)))
        );
    }

    #[test]
    fn tape_and_ghost_never_panic() {
        for tape in ["off", "letter", "word"] {
            let c = with(&[("tape", tape)]);
            for w in 1..14 {
                for keys in ["", "ab", "abcdefghijklmnopqrstuvwxyzabc", "ab 漢x "] {
                    for g in [None, Some((0, 0)), Some((1, 99)), Some((50, 0))] {
                        draw_with(&typed("ab 漢字 cdefghijklmnop", keys), w, 1, &c, g);
                    }
                }
            }
        }
    }

    #[test]
    fn zen_draws_what_was_typed() {
        let mut s = Session::zen();
        for c in "hi yo".chars() {
            s.on_key(Key::Char(c), Instant::now());
        }
        let (rows, cur) = draw(&s, 20, 1);
        assert_eq!(rows, ["hi yo"]);
        assert_eq!(cur, Some(Position::new(5, 0)));
    }

    #[test]
    fn code_keeps_lines_and_shows_enter() {
        let s = Session::new(Target::lines("if a:\n    b", true), Rules::default(), false);
        let (rows, _) = draw(&s, 20, 2);
        assert_eq!(rows, ["if a:↵", "    b↵"]);
    }
}
