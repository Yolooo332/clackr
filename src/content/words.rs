//! Bundled word lists and the generator for random words.

use crate::config::Config;
use crate::content::clean;
use crate::content::pack::{Pack, bundled};
use fastrand::Rng;
use std::borrow::Cow;

/// The user's own have one word per line.
pub static PACK: Pack = Pack {
    what: "word list",
    folder: "words",
    ext: "txt",
    bundled: bundled!("words", "txt", ["english", "english_1k", "english_5k"]),
};

pub struct Generator {
    list: Vec<Cow<'static, str>>,
    punctuation: bool,
    numbers: bool,
    last: usize,
    sentence_start: bool,
}

impl Generator {
    pub fn new(cfg: &Config) -> Result<Self, String> {
        let list: Vec<Cow<'static, str>> = match PACK.get(&cfg.language)? {
            Cow::Borrowed(text) => text.lines().map(Cow::Borrowed).collect(),
            Cow::Owned(text) => {
                clean(&text).split_whitespace().map(|w| Cow::Owned(w.to_string())).collect()
            }
        };
        if list.is_empty() {
            return Err(format!("word list `{}` is empty", cfg.language));
        }
        let (punctuation, numbers) = (cfg.punctuation, cfg.numbers);
        Ok(Self { list, punctuation, numbers, last: usize::MAX, sentence_start: true })
    }

    /// Write the next word into `out`, replacing its contents.
    pub fn next(&mut self, rng: &mut Rng, out: &mut String) {
        out.clear();
        if self.numbers && rng.u8(0..10) == 0 {
            let digits = rng.u32(1..=4);
            let hi = 10u32.pow(digits);
            out.push_str(&rng.u32(hi / 10..hi).to_string());
        } else {
            let mut i = rng.usize(0..self.list.len());
            if i == self.last {
                i = (i + 1) % self.list.len();
            }
            self.last = i;
            out.push_str(&self.list[i]);
        }
        if self.punctuation {
            self.punctuate(rng, out);
        }
    }

    fn punctuate(&mut self, rng: &mut Rng, out: &mut String) {
        if std::mem::take(&mut self.sentence_start)
            && let Some(c) = out.chars().next()
        {
            let upper: String = c.to_uppercase().collect();
            out.replace_range(..c.len_utf8(), &upper);
        }
        match rng.u8(0..100) {
            0..=8 => out.push(','),
            9..=15 => {
                out.push(match rng.u8(0..10) {
                    0 => '!',
                    1 | 2 => '?',
                    _ => '.',
                });
                self.sentence_start = true;
            }
            16..=18 => {
                out.insert(0, '"');
                out.push('"');
            }
            19 | 20 => {
                out.insert(0, '(');
                out.push(')');
            }
            21 => out.push(';'),
            22 => out.push(':'),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_typeable() {
        for ((_, list), n) in PACK.bundled.iter().zip([200, 1000, 5000]) {
            let words: Vec<_> = list.lines().collect();
            assert_eq!(words.len(), n);
            assert!(
                words.iter().all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphabetic()))
            );
        }
    }

    #[test]
    fn seeded_and_never_repeats_back_to_back() {
        let cfg = Config { punctuation: true, numbers: true, ..Config::default() };
        let make = || {
            let (mut g, mut rng) = (Generator::new(&cfg).unwrap(), Rng::with_seed(3));
            let mut w = String::new();
            (0..500)
                .map(|_| {
                    g.next(&mut rng, &mut w);
                    w.clone()
                })
                .collect::<Vec<_>>()
        };
        let a = make();
        assert_eq!(a, make());
        assert!(a.iter().all(|w| !w.is_empty() && !w.contains(char::is_whitespace)));
        let plain = Config::default();
        let (mut g, mut rng, mut w) =
            (Generator::new(&plain).unwrap(), Rng::with_seed(1), String::new());
        let mut prev = String::new();
        for _ in 0..2000 {
            g.next(&mut rng, &mut w);
            assert_ne!(w, prev);
            prev.clone_from(&w);
        }
    }
}
