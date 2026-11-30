//! The text to be typed.

/// Extra characters a word can hold past its end before input is ignored.
pub const MAX_EXTRA: usize = 12;

/// Longest word zen will hold.
const MAX_OPEN: usize = 200;

/// What ends a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sep {
    Space,
    /// Enter must be pressed (code, commands).
    Newline,
}

/// What a character is part of, for coloring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Class {
    #[default]
    Plain,
    Keyword,
    Str,
    Number,
    Comment,
}

#[derive(Clone, Copy, Debug)]
pub struct Word {
    /// Offset of the first char in [`Target::chars`].
    pub start: u32,
    /// Length in chars, including `indent`.
    pub len: u16,
    /// Leading chars that are filled in automatically.
    pub indent: u16,
    pub sep: Sep,
    /// Offset of this word's slot in the typed buffer.
    pub slot: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Target {
    pub chars: Vec<char>,
    /// Parallel to `chars`, or empty.
    pub classes: Vec<Class>,
    pub words: Vec<Word>,
    slots: usize,
}

impl Target {
    pub fn new() -> Self {
        Self::default()
    }

    /// Prose: whitespace separated words.
    pub fn prose(text: &str) -> Self {
        let mut t = Self::new();
        for w in text.split_whitespace() {
            t.push(w, 0, Sep::Space);
        }
        t
    }

    /// Lines ended with Enter. Leading whitespace becomes automatic indent
    /// when `auto_indent` is set. Blank lines are dropped.
    pub fn lines(text: &str, auto_indent: bool) -> Self {
        let mut t = Self::new();
        for line in text.lines() {
            let body = line.trim();
            if body.is_empty() {
                continue;
            }
            let lead = line[..line.len() - line.trim_start().len()].replace('\t', "    ");
            let count = body.split_whitespace().count();
            for (i, w) in body.split_whitespace().enumerate() {
                let sep = if i + 1 == count { Sep::Newline } else { Sep::Space };
                if i == 0 && !lead.is_empty() {
                    let indent = if auto_indent { lead.chars().count() } else { 0 };
                    t.push(&format!("{lead}{w}"), indent, sep);
                } else {
                    t.push(w, 0, sep);
                }
            }
        }
        t
    }

    /// [`Target::lines`] with a class for every byte of `text`.
    pub fn code(text: &str, auto_indent: bool, classes: &[Class]) -> Self {
        let mut t = Self::lines(text, auto_indent);
        // Every character of the text that is not white space is in the target
        // in the same order; the rest of the target is indent.
        let mut source = text
            .char_indices()
            .filter(|(_, c)| !c.is_whitespace())
            .map(|(i, _)| classes.get(i).copied().unwrap_or_default());
        t.classes = t
            .chars
            .iter()
            .map(|c| if c.is_whitespace() { None } else { source.next() }.unwrap_or_default())
            .collect();
        t
    }

    /// Indent that is still to be typed at `k` in word `i`.
    pub fn indent_left(&self, i: usize, k: usize) -> usize {
        self.word(i).iter().skip(k).take_while(|c| **c == ' ').count()
    }

    pub fn push(&mut self, word: &str, indent: usize, sep: Sep) {
        let start = self.chars.len();
        self.chars.extend(word.chars().take(u16::MAX as usize - MAX_EXTRA));
        let len = self.chars.len() - start;
        if len == 0 {
            return;
        }
        self.words.push(Word {
            start: start as u32,
            len: len as u16,
            indent: indent.min(len) as u16,
            sep,
            slot: self.slots as u32,
        });
        self.slots += len + MAX_EXTRA;
    }

    /// Begin an empty word that grows as it is typed (zen).
    pub fn push_open(&mut self) {
        self.words.push(Word {
            start: self.chars.len() as u32,
            len: 0,
            indent: 0,
            sep: Sep::Space,
            slot: self.slots as u32,
        });
    }

    /// Add to the open word, which is always the last. False when it is full.
    pub fn grow(&mut self, c: char) -> bool {
        let Some(w) = self.words.last_mut() else { return false };
        if w.len as usize >= MAX_OPEN {
            return false;
        }
        w.len += 1;
        self.chars.push(c);
        self.slots += 1;
        true
    }

    pub fn shrink(&mut self) {
        if let Some(w) = self.words.last_mut()
            && w.len > 0
        {
            w.len -= 1;
            self.chars.pop();
            self.slots -= 1;
        }
    }

    /// Drop the open word when it is empty and not the only one.
    pub fn pop_open(&mut self) -> bool {
        if self.words.len() > 1 && self.words.last().is_some_and(|w| w.len == 0) {
            self.words.pop();
            return true;
        }
        false
    }

    /// Total size of the typed buffer this target needs.
    pub fn slots(&self) -> usize {
        self.slots
    }

    pub fn word(&self, i: usize) -> &[char] {
        let w = &self.words[i];
        &self.chars[w.start as usize..w.start as usize + w.len as usize]
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_mark_indent_and_newlines() {
        let t = Target::lines("fn a() {\n\n    b c\n}", true);
        let seps: Vec<_> = t.words.iter().map(|w| w.sep).collect();
        assert_eq!(
            seps,
            [Sep::Space, Sep::Space, Sep::Newline, Sep::Space, Sep::Newline, Sep::Newline]
        );
        assert_eq!(t.words[3].indent, 4);
        assert_eq!(t.word(3).iter().collect::<String>(), "    b");
        assert_eq!(Target::lines("  x", false).words[0].indent, 0);
    }

    #[test]
    fn classes_follow_their_characters() {
        use Class::{Keyword as K, Plain as P, Str as S};
        let t =
            Target::code("\tif x\n\n  \"a b\"", true, &[P, K, K, P, P, P, P, P, P, S, S, S, S, S]);
        let want = [P, P, P, P, K, K, P, P, P, S, S, S, S];
        assert_eq!(t.chars.iter().collect::<String>(), "    ifx  \"ab\"");
        assert_eq!(t.classes, want);
        assert_eq!((t.indent_left(0, 1), t.indent_left(0, 4)), (3, 0));
    }

    #[test]
    fn empty_text_is_empty() {
        assert!(Target::prose(" \n ").is_empty());
    }
}
