//! Paragraphs from the introductions of Wikipedia's featured articles.
//!
//! Follows https://www.mediawiki.org/wiki/API:Etiquette: one request at a time,
//! many articles per request, gzip, maxlag, and waiting when told to.

use super::plain;
use super::web::{FetchError, Passage, Source, usable};
use crate::config::Topic;
use serde::Deserialize;
use std::time::Duration;

pub struct Wikipedia;

const API: &str = "https://en.wikipedia.org/w/api.php";
const QUERY: &[(&str, &str)] = &[
    ("action", "query"),
    ("format", "json"),
    ("formatversion", "2"),
    ("generator", "search"),
    ("gsrsort", "random"),
    ("gsrnamespace", "0"),
    ("gsrlimit", "20"),
    ("prop", "extracts|info"),
    ("exintro", "1"),
    ("explaintext", "1"),
    ("exlimit", "20"),
    ("inprop", "url"),
    ("maxlag", "5"),
];

fn search(t: Topic) -> String {
    let topic = match t {
        Topic::Random => return "incategory:Featured_articles".into(),
        Topic::Tech => "computing|technology",
        Topic::Biology => "biology",
        Topic::Space => "space",
        Topic::Physics => "physics",
        Topic::Chemistry => "chemistry",
        Topic::Math => "mathematics",
        Topic::Medicine => "medicine-and-health",
        Topic::Engineering => "engineering",
        Topic::Nature => "earth-and-environment",
        Topic::History => "history",
        Topic::Philosophy => "philosophy-and-religion",
        Topic::Books => "literature",
        Topic::Art => "visual-arts",
        Topic::Music => "music",
        Topic::Film => "films",
        Topic::Games => "video-games",
        Topic::Sports => "sports",
        Topic::Food => "food-and-drink",
    };
    // Some topics have few featured articles, so good ones count too.
    format!("articletopic:{topic} incategory:\"Featured articles|Good articles\"")
}

/// Wait this long when the server is busy but does not say for how long.
const BUSY: Duration = Duration::from_secs(60);
const MAX_BODY: u64 = 1 << 20;
const PER_ARTICLE: usize = 2;

/// Names the program and, once it has one, its public page.
fn user_agent() -> String {
    let about = match env!("CARGO_PKG_REPOSITORY") {
        "" => "open-source terminal typing trainer",
        url => url,
    };
    format!("clackr/{} ({about})", crate::VERSION)
}

impl Source for Wikipedia {
    fn fetch(&self, topic: Topic) -> Result<Vec<Passage>, FetchError> {
        let fail = |e: ureq::Error| {
            FetchError::Failed(match e {
                ureq::Error::HostNotFound | ureq::Error::Io(_) => "no connection".into(),
                ureq::Error::Timeout(_) => "timed out".into(),
                e => plain(&e.to_string()),
            })
        };
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // Topic searches have taken 9 seconds. Nothing waits for this thread.
            .timeout_global(Some(Duration::from_secs(25)))
            .https_only(true)
            .max_redirects(3)
            .http_status_as_error(false)
            .user_agent(user_agent())
            .build()
            .into();
        let mut res = agent
            .get(API)
            .query_pairs(QUERY.iter().copied())
            .query("gsrsearch", search(topic))
            .call()
            .map_err(fail)?;
        let status = res.status().as_u16();
        let retry = res
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok())
            .map(Duration::from_secs);
        match status {
            200 => {}
            429 | 503 => return Err(FetchError::Wait(retry.unwrap_or(BUSY))),
            s => return Err(FetchError::Failed(format!("server answered {s}"))),
        }
        let body = res.body_mut().with_config().limit(MAX_BODY).read_to_string().map_err(fail)?;
        parse(&body, retry)
    }
}

#[derive(Deserialize)]
struct Reply {
    error: Option<Problem>,
    query: Option<Query>,
}
#[derive(Deserialize)]
struct Problem {
    code: String,
}
#[derive(Deserialize)]
struct Query {
    #[serde(default)]
    pages: Vec<Page>,
}
#[derive(Deserialize)]
struct Page {
    title: String,
    #[serde(default)]
    extract: String,
    #[serde(default)]
    fullurl: String,
}

fn parse(body: &str, retry: Option<Duration>) -> Result<Vec<Passage>, FetchError> {
    let r: Reply =
        serde_json::from_str(body).map_err(|_| FetchError::Failed("unexpected answer".into()))?;
    match r.error {
        Some(p) if p.code == "maxlag" => return Err(FetchError::Wait(retry.unwrap_or(BUSY))),
        Some(p) => return Err(FetchError::Failed(plain(&p.code))),
        None => {}
    }
    let pages = r.query.map(|q| q.pages).unwrap_or_default();
    Ok(pages.iter().flat_map(passages).collect())
}

fn passages(p: &Page) -> Vec<Passage> {
    // Only a plain link to the article itself is ever shown.
    let link_ok = p.fullurl.starts_with("https://en.wikipedia.org/wiki/")
        && p.fullurl.bytes().all(|b| b.is_ascii_graphic());
    if !link_ok {
        return Vec::new();
    }
    let credit = format!(
        "Wikipedia, \"{}\"\n{}\nCC BY-SA 4.0, adapted: creativecommons.org/licenses/by-sa/4.0",
        plain(&p.title).replace(['\n', '\t'], " "),
        p.fullurl
    );
    p.extract
        .lines()
        .map(paragraph)
        .filter(|t| usable(t) && t.ends_with(['.', '!', '?']) && !garbled(t) && !grim(t))
        .take(PER_ARTICLE)
        .map(|text| Passage { text, credit: credit.clone(), topic: Topic::Random })
        .collect()
}

/// Plain punctuation, single spaces, and no asides in other scripts.
fn paragraph(line: &str) -> String {
    let text = drop_asides(&plain(line));
    text.split_whitespace().collect::<Vec<_>>().join(" ").replace(" ,", ",").replace(" .", ".")
}

/// Remove bracketed text that has characters outside ASCII, such as pronunciations.
fn drop_asides(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let mut depth = 0;
        let close = rest[open..].char_indices().find_map(|(i, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(open + i + 1)
        });
        let Some(close) = close else { break };
        out.push_str(&rest[..open]);
        if rest[open..close].is_ascii() {
            out.push_str(&rest[open..close]);
        }
        rest = &rest[close..];
    }
    out.push_str(rest);
    out
}

/// Left over from formulas and templates.
fn garbled(t: &str) -> bool {
    ["{", "\\", "displaystyle", "( ", "()", "(;", "(,", "may refer to"]
        .iter()
        .any(|b| t.contains(b))
}

/// Subjects nobody wants to meet by surprise in a typing test.
fn grim(t: &str) -> bool {
    const STEMS: &[&str] = &[
        "rape",
        "rapist",
        "murder",
        "genocid",
        "massacr",
        "suicid",
        "sexual",
        "nazi",
        "holocaust",
        "lynch",
        "tortur",
        "slave",
        "executed",
        "execution",
        "terroris",
        "concentration",
        "corpse",
        "pedophil",
        "porn",
        "atrocit",
        "ethnic",
        "killed",
        "killing",
        "waffen",
    ];
    t.split(|c: char| !c.is_ascii_alphabetic())
        .any(|w| STEMS.iter().any(|s| w.len() >= s.len() && w[..s.len()].eq_ignore_ascii_case(s)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(extract: &str, url: &str) -> String {
        serde_json::json!({"batchcomplete": true, "query": {"pages": [
            {"pageid": 1, "title": "A Thing", "extract": extract, "fullurl": url}
        ]}})
        .to_string()
    }

    const URL: &str = "https://en.wikipedia.org/wiki/A_Thing";

    fn long(s: &str) -> String {
        format!("{s} {}", "It is known for being quite long and easy to type. ".repeat(3).trim())
    }

    #[test]
    fn paragraphs_become_passages_with_credit() {
        let text = format!(
            "{}\n{}",
            long("Kyoto (京都, Ky\u{14d}to) is a city \u{2013} \u{201c}old\u{201d} (very)."),
            "Too short."
        );
        let got = parse(&body(&text, URL), None).unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].text.starts_with("Kyoto is a city - \"old\" (very). It is known"));
        assert!(got[0].credit.contains("A Thing") && got[0].credit.contains(URL));
        assert!(got[0].credit.contains("CC BY-SA 4.0"));
    }

    #[test]
    fn unusable_text_is_dropped() {
        for bad in [
            long("Caf\u{e9} culture."),
            long("The value {\\displaystyle x} is."),
            long("He was murdered."),
            long("A name ( ) with a hole."),
            "x".repeat(5000),
            String::new(),
        ] {
            assert_eq!(parse(&body(&bad, URL), None).unwrap(), []);
        }
    }

    #[test]
    fn links_elsewhere_and_escape_codes_are_refused() {
        let t = long("Fine.");
        for url in [
            "https://evil.example/",
            "http://en.wikipedia.org/wiki/X",
            "https://en.wikipedia.org/wiki/\u{1b}[2J",
            "",
        ] {
            assert_eq!(parse(&body(&t, url), None).unwrap(), []);
        }
        let b = body(&long("Hi \u{1b}]0;x\u{7} there."), URL);
        assert!(parse(&b, None).unwrap().iter().all(|p| !p.text.contains('\u{1b}')));
    }

    #[test]
    fn bad_answers_are_errors() {
        let lag = r#"{"error":{"code":"maxlag","info":"x"}}"#;
        assert_eq!(
            parse(lag, Some(Duration::from_secs(7))),
            Err(FetchError::Wait(Duration::from_secs(7)))
        );
        assert_eq!(parse(lag, None), Err(FetchError::Wait(BUSY)));
        for bad in
            ["", "<html>", "[]", r#"{"query":{"pages":[{}]}}"#, r#"{"error":{"code":"nope"}}"#]
        {
            assert!(matches!(parse(bad, None), Err(FetchError::Failed(_))), "{bad}");
        }
        assert_eq!(parse("{}", None), Ok(vec![]));
    }

    #[test]
    fn asides() {
        assert_eq!(drop_asides("a (b (\u{e9}) c) d (e)"), "a  d (e)");
        assert_eq!(drop_asides("a (b"), "a (b");
    }

    #[test]
    fn grim_matches_word_starts_only() {
        assert!(grim("The Murders of 1900"));
        assert!(!grim("grapes and skilled drapery in an enslaved-free tale"));
    }

    /// CLACKR_TOPIC=space cargo test -- --ignored live
    #[test]
    #[ignore = "uses the network"]
    fn live() {
        use crate::config::Value;
        let topic = std::env::var("CLACKR_TOPIC").ok().and_then(|t| Topic::parse(&t));
        let got = Wikipedia.fetch(topic.unwrap_or_default()).unwrap();
        assert!(got.len() > 5, "{}", got.len());
        for p in got {
            println!("[{}] {}\n{}\n", p.text.len(), p.text, p.credit);
        }
    }
}
