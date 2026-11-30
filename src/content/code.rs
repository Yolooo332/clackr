//! Code snippets and the small lexer that colors them.

use crate::config;
use crate::content::clean;
use crate::engine::Class;
use fastrand::Rng;
use std::borrow::Cow;

struct Lang {
    name: &'static str,
    text: &'static str,
    /// Columns per Tab.
    tab: usize,
    /// Starts a comment that runs to the end of the line.
    comment: &'static str,
    quotes: &'static str,
    keywords: &'static str,
    ignore_case: bool,
}

macro_rules! lang {
    ($name:literal, $tab:literal, $comment:literal, $quotes:literal, $keywords:literal) => {
        Lang {
            name: $name,
            text: include_str!(concat!("../../data/code/", $name, ".txt")),
            tab: $tab,
            comment: $comment,
            quotes: $quotes,
            keywords: $keywords,
            ignore_case: false,
        }
    };
}

static LANGS: &[Lang] = &[
    lang!(
        "rust",
        4,
        "//",
        "\"'",
        "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while"
    ),
    lang!(
        "python",
        4,
        "#",
        "\"'",
        "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield self"
    ),
    lang!(
        "typescript",
        2,
        "//",
        "\"'`",
        "any as async await boolean break case catch class const continue default else enum export extends false finally for function get if implements import in interface is keyof let new null number of private public readonly return set static string super switch this throw true try type typeof undefined unknown void while yield"
    ),
    lang!(
        "go",
        4,
        "//",
        "\"'`",
        "any bool break case chan const continue default defer else error fallthrough false for func go goto if import int interface map nil package range return select string struct switch true type var"
    ),
    lang!(
        "c",
        4,
        "//",
        "\"'",
        "auto bool break case char const continue default do double else enum extern false float for goto if int long return short signed sizeof static struct switch true typedef union unsigned void volatile while define include NULL"
    ),
    lang!(
        "java",
        4,
        "//",
        "\"'",
        "abstract boolean break case catch char class continue default do double else enum extends false final finally float for if implements import instanceof int interface long new null permits private protected public record return sealed static super switch synchronized this throw throws true try void while"
    ),
    lang!(
        "bash",
        4,
        "#",
        "\"'",
        "break case continue declare do done echo elif else esac exit export fi for function if in local read return set shift then trap until while"
    ),
    Lang {
        ignore_case: true,
        ..lang!(
            "sql",
            2,
            "--",
            "'",
            "add all alter and as avg begin between by case check coalesce column commit conflict count create date default delete desc distinct do else end exists from group having in index insert integer into is join key lag left like limit not null numeric on or order over partition primary rank recursive references select set sum table text then union unique update values view when where with"
        )
    },
];

/// Bundled languages, then the user's own (`code/NAME.txt`).
pub fn names() -> Vec<String> {
    let mut v: Vec<String> = LANGS.iter().map(|l| l.name.to_string()).collect();
    v.extend(config::user_files("code", "txt"));
    v
}

fn lang(name: &str) -> Option<&'static Lang> {
    LANGS.iter().find(|l| l.name == name)
}

/// Columns per Tab.
pub fn tab_width(name: &str) -> usize {
    lang(name).map_or(4, |l| l.tab)
}

pub struct Snippet<'a> {
    pub title: &'a str,
    pub code: &'a str,
}

/// Snippets are separated by lines like `=== title`. Text before the first is
/// a snippet of its own, so a plain source file works too.
fn parse(text: &str) -> Vec<Snippet<'_>> {
    let mut out = Vec::new();
    let mut title = "";
    let (mut from, mut at) = (0, 0);
    for line in text.split_inclusive('\n') {
        if let Some(t) = line.strip_prefix("=== ") {
            out.push(Snippet { title, code: &text[from..at] });
            title = t.trim();
            from = at + line.len();
        }
        at += line.len();
    }
    out.push(Snippet { title, code: &text[from..] });
    out.retain(|s| !s.code.trim().is_empty());
    out
}

pub struct Picked {
    pub code: String,
    /// One class per byte of `code`.
    pub classes: Vec<Class>,
    pub titles: String,
}

/// Up to `n` different snippets, in a row.
pub fn pick(name: &str, n: usize, rng: &mut Rng) -> Result<Picked, String> {
    let bundled = lang(name);
    let text: Cow<'static, str> = match bundled {
        Some(l) => Cow::Borrowed(l.text),
        None => Cow::Owned(clean(
            &config::user_file("code", name, "txt")
                .ok_or_else(|| format!("no code for `{name}`"))?,
        )),
    };
    let mut list = parse(&text);
    if list.is_empty() {
        return Err(format!("no code for `{name}`"));
    }
    rng.shuffle(&mut list);
    list.truncate(n.max(1));
    let mut code = String::new();
    for s in &list {
        code.push_str(s.code);
        if !code.ends_with('\n') {
            code.push('\n');
        }
    }
    let titles: Vec<&str> = list.iter().map(|s| s.title).filter(|t| !t.is_empty()).collect();
    let classes = lex(&code, bundled);
    let titles = titles.join(", ");
    Ok(Picked { titles: format!("{name}: {titles}").trim_end_matches(": ").into(), code, classes })
}

/// One class per byte. Good enough to read by; not a parser.
fn lex(text: &str, lang: Option<&Lang>) -> Vec<Class> {
    let (comment, quotes, keywords) =
        lang.map_or(("", "\"'", ""), |l| (l.comment, l.quotes, l.keywords));
    let nocase = lang.is_some_and(|l| l.ignore_case);
    let b = text.as_bytes();
    let mut out = vec![Class::Plain; b.len()];
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0;
    while i < b.len() {
        let from = i;
        let c = b[i];
        let class = if !comment.is_empty()
            && b[i..].starts_with(comment.as_bytes())
            // `$#` and `${#x}` are not comments.
            && (comment != "#" || i == 0 || b[i - 1].is_ascii_whitespace())
        {
            i += b[i..].iter().position(|c| *c == b'\n').unwrap_or(b.len() - i);
            Class::Comment
        } else if quotes.as_bytes().contains(&c) {
            match string_end(b, i, lang) {
                Some(end) => {
                    i = end;
                    Class::Str
                }
                None => {
                    i += 1;
                    Class::Plain
                }
            }
        } else if c.is_ascii_digit() {
            while i < b.len()
                && (ident(b[i]) || (b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)))
            {
                i += 1;
            }
            Class::Number
        } else if ident(c) {
            while i < b.len() && ident(b[i]) {
                i += 1;
            }
            let word = &text[from..i];
            let is = |k: &str| if nocase { k.eq_ignore_ascii_case(word) } else { k == word };
            if keywords.split(' ').any(is) { Class::Keyword } else { Class::Plain }
        } else {
            i += 1;
            Class::Plain
        };
        out[from..i].fill(class);
    }
    out
}

/// Where the string that starts at `i` ends, or None if it is not a string.
fn string_end(b: &[u8], i: usize, lang: Option<&Lang>) -> Option<usize> {
    let q = b[i];
    let name = lang.map_or("", |l| l.name);
    if name == "python" && b[i..].starts_with(&[q; 3]) {
        let end = b[i + 3..].windows(3).position(|w| w == [q; 3])?;
        return Some(i + 3 + end + 3);
    }
    if name == "rust" && q == b'\'' {
        // A lifetime has no closing quote.
        let len = if b.get(i + 1) == Some(&b'\\') { 3 } else { 2 };
        return (b.get(i + len) == Some(&q)).then_some(i + len + 1);
    }
    let mut k = i + 1;
    while k < b.len() {
        match b[k] {
            b'\\' if name != "sql" => k += 1,
            b'\n' if q != b'`' => return None,
            c if c == q => return Some(k + 1),
            _ => {}
        }
        k += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Target;

    #[test]
    fn every_language_is_typeable_and_fits() {
        for l in LANGS {
            let list = parse(l.text);
            assert_eq!(list.len(), 25, "{}", l.name);
            for s in list {
                assert!(!s.title.is_empty());
                let t = s.code.replace('\t', "    ");
                assert!(t.bytes().all(|b| b == b'\n' || (32..127).contains(&b)), "{}", s.title);
                for line in t.lines() {
                    // The default width, less the Enter mark.
                    assert!(line.len() <= 74, "{} {}: {line}", l.name, s.title);
                    assert!(!line.trim().is_empty() && line.trim_end() == line, "{}", s.title);
                    // Inner runs of spaces would be lost.
                    assert!(!line.trim().contains("  "), "{} {}: {line}", l.name, s.title);
                }
                // Typing it back gives the same code.
                let target = Target::lines(s.code, true);
                let n: usize = target.words.iter().map(|w| w.len as usize).sum();
                let want: usize = t.lines().map(|l| l.len() - l.trim().matches(' ').count()).sum();
                assert_eq!(n, want, "{}", s.title);
            }
        }
    }

    fn classes(name: &str, text: &str) -> String {
        lex(text, lang(name))
            .iter()
            .map(|c| match c {
                Class::Plain => '.',
                Class::Keyword => 'k',
                Class::Str => 's',
                Class::Number => 'n',
                Class::Comment => 'c',
            })
            .collect()
    }

    #[test]
    fn lexes() {
        assert_eq!(classes("rust", "fn f<'a>(x: 'b')"), "kk..........sss.");
        assert_eq!(classes("rust", "for i in 0..n"), "kkk...kk.n...");
        assert_eq!(classes("rust", "x = 3.14;"), "....nnnn.");
        assert_eq!(classes("python", "x = \"\"\"a\nb\"\"\" # y"), "....sssssssss.ccc");
        assert_eq!(classes("bash", "echo $# # n"), "kkkk....ccc");
        assert_eq!(classes("bash", "${#a[@]}"), "........");
        assert_eq!(classes("sql", "Select 'it' -- x"), "kkkkkk.ssss.cccc");
        assert_eq!(classes("c", "'\\0' + x1"), "ssss.....");
        assert_eq!(classes("go", "`a\nb`"), "sssss");
        // Unclosed strings and unknown languages are only less colorful.
        assert_eq!(classes("c", "\"ab\nint"), "....kkk");
        assert_eq!(classes("cobol", "x 'y' 1"), "..sss.n");
    }

    #[test]
    fn lexing_never_panics() {
        for l in LANGS {
            let t = format!("{}\u{e9}\u{6f22}'\"`\\", l.text);
            for (i, _) in t.char_indices().step_by(97) {
                assert_eq!(lex(&t[i..], Some(l)).len(), t.len() - i);
                assert_eq!(lex(&t[..i], Some(l)).len(), i);
            }
        }
    }

    #[test]
    fn picks_different_snippets() {
        let p = pick("go", 3, &mut Rng::with_seed(1)).unwrap();
        assert_eq!(p.titles.matches(',').count(), 2);
        assert_eq!(p.code.len(), p.classes.len());
        assert_eq!(
            pick("go", 999, &mut Rng::with_seed(1)).unwrap().titles.matches(',').count(),
            24
        );
        assert!(pick("../x", 1, &mut Rng::with_seed(1)).is_err());
    }

    #[test]
    fn a_plain_file_is_one_snippet() {
        let l = parse("int a;\nint b;\n");
        assert_eq!((l.len(), l[0].code), (1, "int a;\nint b;\n"));
        assert!(parse("=== empty\n\n").is_empty());
    }
}
