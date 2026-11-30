//! Where text comes from.

pub mod code;
pub mod missions;
pub mod pack;
pub mod quotes;
pub mod tracks;
pub mod web;
#[cfg(feature = "net")]
pub mod wikipedia;
pub mod words;

use unicode_width::UnicodeWidthChar;

/// Make text typeable: plain quotes and dashes, no invisible characters, and
/// Romanian without its diacritics. Give it whole texts, not single words: the
/// language is judged from all of it.
pub fn clean(text: &str) -> String {
    without_romanian(plain(text))
}

/// Romanian text without its diacritics; any other text as it is.
pub fn without_romanian(text: String) -> String {
    if is_romanian(&text) { text.chars().map(fold_romanian).collect() } else { text }
}

fn fold_romanian(c: char) -> char {
    match c {
        '\u{103}' | '\u{e2}' => 'a',
        '\u{102}' | '\u{c2}' => 'A',
        '\u{ee}' => 'i',
        '\u{ce}' => 'I',
        // With a comma, and the older form with a cedilla.
        '\u{219}' | '\u{15f}' => 's',
        '\u{218}' | '\u{15e}' => 'S',
        '\u{21b}' | '\u{163}' => 't',
        '\u{21a}' | '\u{162}' => 'T',
        c => c,
    }
}

/// Has letters only Romanian uses, or no accents but the ones it uses.
fn is_romanian(text: &str) -> bool {
    let (mut own, mut other, mut vietnamese) = (false, false, false);
    let mut accents = false;
    for c in text.chars().filter(|c| !c.is_ascii() && c.is_alphabetic()) {
        accents = true;
        match c {
            '\u{102}' | '\u{103}' | '\u{218}'..='\u{21b}' | '\u{162}' | '\u{163}' => own = true,
            '\u{110}'
            | '\u{111}'
            | '\u{1a0}'
            | '\u{1a1}'
            | '\u{1af}'
            | '\u{1b0}'
            | '\u{1ea0}'..='\u{1ef9}' => vietnamese = true,
            c if fold_romanian(c) == c => other = true,
            _ => {}
        }
    }
    accents && !vietnamese && (own || !other)
}

/// [`clean`] that keeps every letter.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{2032}' => out.push('\''),
            '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{2033}' => out.push('"'),
            '\u{2010}'..='\u{2015}' | '\u{2212}' => out.push('-'),
            '\u{2026}' => out.push_str("..."),
            '\n' | '\t' => out.push(c),
            c if c.is_whitespace() => out.push(' '),
            c if c.is_control() || c.width().unwrap_or(0) == 0 => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn romanian_has_no_diacritics() {
        let all = "Ăă Ââ Îî Șș Țț Şş Ţţ";
        assert_eq!(clean(all), "Aa Aa Ii Ss Tt Ss Tt");
        assert_eq!(clean("Fără îndoială, știința"), "Fara indoiala, stiinta");
        // Typed as a letter and a separate mark.
        assert_eq!(clean("s\u{326}i a\u{306}"), "si a");
        // No letter here is only Romanian, and a foreign name does not hide it.
        assert_eq!(clean("în câmp"), "in camp");
        assert_eq!(clean("o cafea la Café în oraș"), "o cafea la Café in oras");
    }

    #[test]
    fn other_languages_keep_theirs() {
        for t in ["l'été à l'île, âme", "güneş ışığı", "să không được", "niño", "Größe"]
        {
            assert_eq!(clean(t), t);
        }
        assert_eq!(super::plain("Brâncuși"), "Brâncuși");
    }

    #[test]
    fn cleans() {
        assert_eq!(clean("\u{201c}it\u{2019}s\u{201d}\u{a0}a\u{2014}b\u{2026}"), "\"it's\" a-b...");
        assert_eq!(clean("a\u{200b}b\u{feff}\u{7}c\n\td"), "abc\n\td");
        // A combining mark cannot be typed on its own.
        assert_eq!(clean("e\u{301}"), "e");
    }
}
