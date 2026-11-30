//! The second caret, to race against.

use crate::engine::Session;
use crate::ui::typing::Ghost;
use std::time::Duration;

pub struct PaceCaret {
    pub wpm: f64,
    word: usize,
    /// Characters before `word`, counting one per separator.
    before: usize,
}

impl PaceCaret {
    pub fn new(wpm: f64) -> Self {
        Self { wpm, word: 0, before: 0 }
    }

    /// Characters the pace has covered.
    fn chars(&self, at: Duration) -> usize {
        (self.wpm * at.as_secs_f64() / 12.0) as usize
    }

    pub fn advance(&mut self, s: &Session, at: Duration) -> Ghost {
        let n = self.chars(at);
        while self.word + 1 < s.target.len() {
            let len = s.target.word(self.word).len();
            if n <= self.before + len {
                break;
            }
            self.before += len + 1;
            self.word += 1;
        }
        (self.word, n - self.before.min(n))
    }

    /// Time until it moves again.
    pub fn next(&self, at: Duration) -> Duration {
        let due = (self.chars(at) + 1) as f64 * 12.0 / self.wpm;
        Duration::from_secs_f64((due - at.as_secs_f64()).max(0.001))
    }
}
