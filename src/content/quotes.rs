//! Bundled public-domain quotes.

use crate::config::QuoteLength;
use fastrand::Rng;

const ENGLISH: &str = include_str!("../../data/quotes/english.tsv");

#[derive(Clone, Copy, Debug)]
pub struct Quote {
    pub author: &'static str,
    pub title: &'static str,
    pub text: &'static str,
}

fn parse(line: &'static str) -> Option<Quote> {
    let mut f = line.split('\t');
    Some(Quote { author: f.next()?, title: f.next()?, text: f.next()? })
}

fn fits(q: &Quote, len: QuoteLength) -> bool {
    let n = q.text.len();
    match len {
        QuoteLength::Any => true,
        QuoteLength::Short => n < 100,
        QuoteLength::Medium => (100..250).contains(&n),
        QuoteLength::Long => (250..450).contains(&n),
        QuoteLength::Huge => n >= 450,
    }
}

pub fn pick(len: QuoteLength, rng: &mut Rng) -> Option<Quote> {
    let all: Vec<Quote> = ENGLISH.lines().filter_map(parse).filter(|q| fits(q, len)).collect();
    (!all.is_empty()).then(|| all[rng.usize(0..all.len())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Value;

    #[test]
    fn every_quote_is_typeable_and_every_length_exists() {
        for line in ENGLISH.lines() {
            let q = parse(line).unwrap();
            assert!(q.text.bytes().all(|b| (32..127).contains(&b)), "{}", q.text);
            assert_eq!(crate::content::clean(q.text), q.text);
        }
        for s in QuoteLength::choices() {
            let len = QuoteLength::parse(s).unwrap();
            assert!(pick(len, &mut Rng::with_seed(1)).is_some());
        }
    }
}
