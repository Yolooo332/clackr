//! Words on a beat: bundled tracks, the user's own songs, and a metronome.

use crate::audio::synth::{Chord, Music, Synth, Tone};
use crate::audio::{self, Source};
use crate::config::{self, Config, Level};
use crate::content::clean;
use crate::content::words::Generator;
use fastrand::Rng;
use serde::Deserialize;
use std::ops::Range;
use std::path::PathBuf;

macro_rules! bundled {
    ($($n:literal),+ $(,)?) => {
        &[$(($n, include_str!(concat!("../../data/cadence/", $n, ".toml")))),+]
    };
}

const BUNDLED: &[(&str, &str)] =
    bundled!["paper_boats", "slow_lamps", "small_hours", "kiln_light", "noapte_buna"];

/// Words from the list, to a click.
pub const METRONOME: &str = "metronome";

/// Sound files that go with lyrics.
const SOUND: &[&str] = &["mp3", "wav"];

pub fn names() -> Vec<String> {
    let mut v: Vec<String> = BUNDLED.iter().map(|(n, _)| n.to_string()).collect();
    v.push(METRONOME.into());
    v.extend(config::user_files("cadence", "toml"));
    v.extend(config::user_files("songs", "lrc"));
    v
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    /// Seconds into the music.
    pub at: f64,
    /// Place among the words that are typed; the others are only shown.
    pub typed: Option<usize>,
}

pub enum Sound {
    Synth(Box<Music>),
    File(PathBuf),
    None,
}

impl Sound {
    pub fn open(&self) -> Option<Result<Box<dyn Source>, String>> {
        match self {
            Self::Synth(m) => Some(Ok(Box::new(Synth::new((**m).clone())))),
            Self::File(p) => Some(audio::open(p)),
            Self::None => None,
        }
    }
}

pub struct Chart {
    pub title: String,
    pub credit: String,
    pub words: Vec<Word>,
    /// Words of each line that is shown.
    pub lines: Vec<Range<usize>>,
    /// Seconds per beat, if there is one; the first is at 0.
    pub beat: Option<f64>,
    /// Typing speed it takes, in wpm.
    pub speed: f64,
    pub sound: Sound,
}

/// Longest line that is shown.
const LINE: usize = 44;
const MAX_WORDS: usize = 3000;

/// What a level asks for, on music with a tempo.
struct Grid {
    /// Characters per beat, with the space.
    chars: f64,
    /// Smallest step, in beats.
    step: f64,
}

fn grid(l: Level) -> Grid {
    match l {
        Level::Easy => Grid { chars: 2.5, step: 1.0 },
        Level::Normal => Grid { chars: 4.0, step: 1.0 },
        Level::Hard => Grid { chars: 6.0, step: 0.5 },
    }
}

/// Fastest a level gets on music that has its own timing. Hard takes it all.
fn limit(l: Level) -> f64 {
    match l {
        Level::Easy => 30.0,
        Level::Normal => 55.0,
        Level::Hard => f64::INFINITY,
    }
}

/// Time a word takes at a speed in wpm, with its space.
fn needs(text: &str, wpm: f64) -> f64 {
    (text.chars().count() + 1) as f64 * 12.0 / wpm
}

pub fn build(cfg: &Config, rng: &mut Rng) -> Result<Chart, String> {
    let name = cfg.track.as_str();
    let mut chart = if name == METRONOME {
        metronome(cfg, rng)?
    } else if let Some((_, t)) = BUNDLED.iter().find(|(n, _)| *n == name) {
        from_toml(t, cfg.cadence_level).map_err(|e| format!("track `{name}`: {e}"))?
    } else if let Some(t) = config::user_file("cadence", name, "toml") {
        from_toml(&t, cfg.cadence_level).map_err(|e| format!("track `{name}`: {e}"))?
    } else if let Some(t) = config::user_file("songs", name, "lrc") {
        let sound = SOUND.iter().find_map(|e| config::user_path("songs", name, e));
        let mut c = from_lrc(&t, cfg.cadence_level)
            .ok_or_else(|| format!("song `{name}` has no timed lines"))?;
        if c.title.is_empty() {
            c.title = name.into();
        }
        c.sound = sound.map_or(Sound::None, Sound::File);
        c
    } else {
        return Err(format!("no track `{name}`"));
    };
    if chart.words.iter().all(|w| w.typed.is_none()) {
        return Err(format!("track `{name}` has no words"));
    }
    chart.speed = speed(&chart.words);
    Ok(chart)
}

/// The speed that nearly all of it can be typed at.
fn speed(words: &[Word]) -> f64 {
    let typed: Vec<&Word> = words.iter().filter(|w| w.typed.is_some()).collect();
    let mut v: Vec<f64> =
        typed.windows(2).map(|w| needs(&w[0].text, 1.0) / (w[1].at - w[0].at).max(0.05)).collect();
    v.sort_by(f64::total_cmp);
    v.get((v.len() * 9 / 10).min(v.len().saturating_sub(1))).copied().unwrap_or(0.0)
}

/// Lower case without punctuation, except where the level wants it all.
fn plain_word(w: &str, level: Level) -> String {
    if level == Level::Hard {
        return w.into();
    }
    let edge = |c: char| !c.is_alphanumeric();
    w.trim_matches(edge).to_lowercase()
}

// ---- music with a tempo

/// Puts lines of text on the beat, each line from the start of a bar.
struct Writer {
    level: Level,
    beat: f64,
    /// In beats.
    at: f64,
    words: Vec<Word>,
    lines: Vec<Range<usize>>,
}

impl Writer {
    fn new(bpm: f64, level: Level) -> Self {
        // The first bar is the count-in.
        Self { level, beat: 60.0 / bpm, at: 4.0, words: Vec::new(), lines: Vec::new() }
    }

    fn line(&mut self, text: &str) {
        let g = grid(self.level);
        self.at = (self.at / 4.0).ceil() * 4.0;
        let (mut from, mut width) = (self.words.len(), 0);
        for w in text.split_whitespace() {
            let w = plain_word(w, self.level);
            if w.is_empty() || self.words.len() >= MAX_WORDS {
                continue;
            }
            let n = w.chars().count();
            if width > 0 && width + n > LINE {
                self.lines.push(from..self.words.len());
                (from, width) = (self.words.len(), 0);
            }
            width += n + 1;
            let typed = Some(self.words.len());
            let steps = ((n + 1) as f64 / g.chars / g.step).ceil().max(1.0);
            self.words.push(Word { text: w, at: self.at * self.beat, typed });
            self.at += steps * g.step;
        }
        if self.words.len() > from {
            self.lines.push(from..self.words.len());
        }
    }

    /// A chart, and the bars of music it takes after the count-in.
    fn chart(self) -> (Chart, usize) {
        let bars = (self.at / 4.0).ceil() as usize - 1;
        let chart = Chart {
            title: String::new(),
            credit: String::new(),
            words: self.words,
            lines: self.lines,
            beat: Some(self.beat),
            speed: 0.0,
            sound: Sound::None,
        };
        (chart, bars)
    }
}

/// Words in a metronome test.
const CLICKS: usize = 40;

fn metronome(cfg: &Config, rng: &mut Rng) -> Result<Chart, String> {
    let mut list = Generator::new(cfg)?;
    let bpm = (cfg.bpm as f64).clamp(30.0, 240.0);
    let mut w = Writer::new(bpm, cfg.cadence_level);
    let (mut line, mut word) = (String::new(), String::new());
    for i in 1..=CLICKS {
        list.next(rng, &mut word);
        line.push_str(&word);
        line.push(' ');
        if i % 8 == 0 {
            w.line(&line);
            line.clear();
        }
    }
    let (mut c, bars) = w.chart();
    c.title = format!("{bpm:.0} bpm");
    c.sound = Sound::Synth(Box::new(Music { bpm, click: true, bars, ..Music::default() }));
    Ok(c)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    title: String,
    #[serde(default)]
    credit: String,
    bpm: f64,
    text: String,
    #[serde(default)]
    music: Patterns,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Patterns {
    /// One per bar.
    chords: String,
    swing: f32,
    tone: Tone,
    pad: bool,
    kick: Vec<String>,
    snare: Vec<String>,
    hat: Vec<String>,
    bass: Vec<String>,
    arp: Vec<String>,
    lead: Vec<String>,
}

fn from_toml(text: &str, level: Level) -> Result<Chart, String> {
    let t: Track = toml::from_str(text).map_err(|e| e.message().to_string())?;
    if !(30.0..=240.0).contains(&t.bpm) {
        return Err("bpm has to be from 30 to 240".into());
    }
    let mut w = Writer::new(t.bpm, level);
    for line in clean(&t.text).lines() {
        w.line(line);
    }
    let (mut c, bars) = w.chart();
    (c.title, c.credit) = (clean(&t.title), clean(&t.credit));
    let p = t.music;
    let chords = p
        .chords
        .split_whitespace()
        .map(|s| Chord::parse(s).ok_or_else(|| format!("no chord `{s}`")))
        .collect::<Result<_, _>>()?;
    c.sound = Sound::Synth(Box::new(Music {
        bpm: t.bpm,
        swing: p.swing.clamp(0.0, 0.9),
        chords,
        kick: p.kick,
        snare: p.snare,
        hat: p.hat,
        bass: p.bass,
        arp: p.arp,
        lead: p.lead,
        pad: p.pad,
        tone: p.tone,
        click: p.chords.trim().is_empty(),
        bars,
    }));
    Ok(c)
}

// ---- the user's songs

/// "01:02.34" in seconds.
fn stamp(s: &str) -> Option<f64> {
    let (m, s) = s.trim().split_once(':')?;
    let ok = |s: &str| s.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let s = s.replace(':', ".");
    if !ok(m) || !ok(&s) {
        return None;
    }
    let (m, s): (u32, f64) = (m.parse().ok()?, s.parse().ok()?);
    (m < 600).then_some(m as f64 * 60.0 + s)
}

/// A line with its time, and its words with theirs where they are given.
type Lyric = (f64, Vec<(String, Option<f64>)>);

/// Slowest singing that is assumed, in seconds per character.
const SLOW: f64 = 0.14;

fn from_lrc(text: &str, level: Level) -> Option<Chart> {
    let mut lyrics: Vec<Lyric> = Vec::new();
    let (mut title, mut artist, mut offset) = (String::new(), String::new(), 0.0);
    let text = clean(text);
    for line in text.lines() {
        let (mut rest, mut times) = (line.trim(), Vec::new());
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            match (stamp(tag), tag.split_once(':')) {
                (Some(t), _) => times.push(t),
                (None, Some(("ti", v))) => title = v.trim().into(),
                (None, Some(("ar", v))) => artist = v.trim().into(),
                // Sooner when positive.
                (None, Some(("offset", v))) => {
                    offset = v.trim().parse::<f64>().unwrap_or(0.0).clamp(-60e3, 60e3) / 1000.0;
                }
                _ => {}
            }
            rest = after.trim_start();
        }
        for t in &times {
            // Times of words are those of the first time it is sung.
            let shift = t - times[0];
            lyrics.push((*t, timed_words(rest, shift)));
        }
    }
    lyrics.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut words: Vec<Word> = Vec::new();
    let mut lines = Vec::new();
    for (i, (start, list)) in lyrics.iter().enumerate() {
        let list: Vec<(String, Option<f64>)> = list
            .iter()
            .map(|(w, t)| (plain_word(w, level), *t))
            .filter(|(w, _)| !w.is_empty())
            .collect();
        let chars: usize = list.iter().map(|(w, _)| w.chars().count() + 1).sum();
        let next = lyrics.get(i + 1).map_or(f64::INFINITY, |l| l.0);
        let long = (next - start).min(chars as f64 * SLOW + 0.4).max(0.1);
        let (mut from, mut width, mut before) = (words.len(), 0, 0);
        for (w, t) in list {
            let n = w.chars().count();
            if words.len() >= MAX_WORDS {
                break;
            }
            if width > 0 && width + n > LINE {
                lines.push(from..words.len());
                (from, width) = (words.len(), 0);
            }
            // Where no time is given, words take time by their length.
            let guess = start + long * before as f64 / chars as f64;
            let least = words.last().map_or(0.0, |w| w.at + 0.02);
            let at = (t.unwrap_or(guess) - offset).max(least);
            words.push(Word { text: w, at, typed: None });
            width += n + 1;
            before += n + 1;
        }
        if words.len() > from {
            lines.push(from..words.len());
        }
    }
    if words.is_empty() {
        return None;
    }
    thin(&mut words, &lines, limit(level));
    Some(Chart { title, credit: artist, words, lines, beat: None, speed: 0.0, sound: Sound::None })
}

/// Words of a line, with the time before each where there is one: `<00:01.20>`.
fn timed_words(line: &str, shift: f64) -> Vec<(String, Option<f64>)> {
    let mut v = Vec::new();
    let (mut rest, mut time) = (line, None);
    loop {
        let (text, more) = rest.split_once('<').map_or((rest, None), |(a, b)| (a, Some(b)));
        for w in text.split_whitespace() {
            v.push((w.to_string(), time.take()));
        }
        let Some(more) = more else { return v };
        match more.split_once('>').and_then(|(t, after)| Some((stamp(t)?, after))) {
            Some((t, after)) => (time, rest) = (Some(t + shift), after),
            None => rest = more,
        }
    }
}

/// Choose the words to type so that none needs more than `wpm`. The ones that
/// begin a line come first, then long ones.
fn thin(words: &mut [Word], lines: &[Range<usize>], wpm: f64) {
    let mut order: Vec<usize> = (0..words.len()).collect();
    let first: Vec<usize> = lines.iter().map(|l| l.start).collect();
    order.sort_by_key(|&i| {
        (first.binary_search(&i).is_err(), std::cmp::Reverse(words[i].text.chars().count()))
    });
    let mut kept = vec![false; words.len()];
    for i in order {
        let before = (0..i).rev().find(|&k| kept[k]);
        let after = (i + 1..words.len()).find(|&k| kept[k]);
        let fits = |a: usize, b: usize| words[b].at - words[a].at >= needs(&words[a].text, wpm);
        kept[i] = before.is_none_or(|b| fits(b, i)) && after.is_none_or(|a| fits(i, a));
    }
    let mut n = 0;
    for (w, k) in words.iter_mut().zip(kept) {
        w.typed = k.then_some(n);
        n += usize::from(k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(track: &str, level: &str) -> Config {
        let mut c = Config::default();
        c.set("track", track).unwrap();
        c.set("cadence_level", level).unwrap();
        c
    }

    fn chart(track: &str, level: &str) -> Chart {
        build(&cfg(track, level), &mut Rng::with_seed(3)).unwrap()
    }

    #[test]
    fn every_track_is_sound() {
        for (name, _) in BUNDLED.iter().chain([&(METRONOME, "")]) {
            let mut before = 0.0;
            for level in ["easy", "normal", "hard"] {
                let c = chart(name, level);
                let beat = c.beat.unwrap();
                assert!(c.words.len() >= 25, "{name}");
                assert_eq!(c.lines.iter().map(|l| l.len()).sum::<usize>(), c.words.len());
                for (i, w) in c.words.iter().enumerate() {
                    assert!(w.text.bytes().all(|b| (33..127).contains(&b)), "{name} {}", w.text);
                    assert_eq!(w.typed, Some(i));
                    // On a half beat, after the count-in.
                    let on = w.at / beat * 2.0;
                    assert!((on - on.round()).abs() < 1e-6 && w.at >= beat * 4.0 - 1e-9);
                }
                assert!(c.words.windows(2).all(|w| w[0].at < w[1].at), "{name}");
                assert!(c.speed > before, "{name} {level}: {}", c.speed);
                assert!(c.speed < 160.0, "{name} {level}: {}", c.speed);
                before = c.speed;
                let Sound::Synth(m) = &c.sound else { panic!() };
                let end = c.words.last().unwrap().at;
                assert!(60.0 / m.bpm * 4.0 * (m.bars + 1) as f64 > end, "{name} {level}");
            }
        }
    }

    #[test]
    fn bundled_music_is_loud_enough_and_never_too_loud() {
        for (name, _) in BUNDLED {
            let mut s = chart(name, "normal").sound.open().unwrap().unwrap();
            // Past the quiet start.
            let mut v = vec![0i16; 44_100 * 2 * 30];
            assert_eq!(s.fill(&mut v), v.len());
            let late = &v[44_100 * 2 * 15..];
            let rms =
                (late.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / late.len() as f64).sqrt();
            assert!((1500.0..9000.0).contains(&rms), "{name}: {rms:.0}");
            let hot = late.iter().filter(|s| s.unsigned_abs() > 28_000).count();
            assert!(hot < late.len() / 2000, "{name}: {hot}");
        }
    }

    #[test]
    fn lyrics() {
        let text = "[ti:A Song]\n[ar:Someone]\n[00:10.00]One two, three\n[00:20.00][00:40.00]Ană are mere\n[00:30.5]<00:30.50>tick <00:31.00>tock\nno time\n[bad]x\n";
        let c = from_lrc(text, Level::Hard).unwrap();
        assert_eq!((c.title.as_str(), c.credit.as_str()), ("A Song", "Someone"));
        let got: Vec<(&str, f64)> =
            c.words.iter().map(|w| (w.text.as_str(), (w.at * 100.0).round() / 100.0)).collect();
        assert_eq!(got[0], ("One", 10.0));
        assert!(got[1].0 == "two," && got[1].1 > 10.0 && got[2].1 < 13.0);
        assert_eq!(got[3], ("Ana", 20.0));
        assert_eq!(got[6..8], [("tick", 30.5), ("tock", 31.0)]);
        assert_eq!(got[8], ("Ana", 40.0));
        assert!(c.words.iter().all(|w| w.typed.is_some()));
        assert!(from_lrc("nothing here", Level::Easy).is_none());
        let moved = from_lrc("[offset:+500]\n[00:10.00]one", Level::Easy).unwrap();
        assert_eq!(moved.words[0].at, 9.5);
    }

    #[test]
    fn easy_levels_keep_a_line_slow_enough() {
        let text: String = (0..20)
            .map(|i| format!("[00:{:02}.00]somebody sang a very quick line of words\n", i * 2))
            .collect();
        let count = |l| {
            let c = from_lrc(&text, l).unwrap();
            let typed: Vec<&Word> = c.words.iter().filter(|w| w.typed.is_some()).collect();
            for w in typed.windows(2) {
                let wpm = needs(&w[0].text, 1.0) / (w[1].at - w[0].at);
                assert!(wpm <= limit(l) + 1e-6, "{wpm}");
            }
            typed.len()
        };
        let (e, n, h) = (count(Level::Easy), count(Level::Normal), count(Level::Hard));
        assert!(0 < e && e < n && n < h && h == 160, "{e} {n} {h}");
    }

    #[test]
    fn broken_files_never_panic() {
        for t in [
            "",
            "[",
            "[00:01",
            "[00:01.00]<",
            "[99999:00]x",
            "[00:1e9]x",
            "[0:NaN]x",
            "[00:00.00]<00:00.00>",
            "[offset:x]\n[00:01.00]ok",
            "[00:01.00]\u{301}\u{200b}",
        ] {
            for l in [Level::Easy, Level::Hard] {
                if let Some(c) = from_lrc(t, l) {
                    assert!(c.words.iter().all(|w| w.at.is_finite()), "{t}");
                }
            }
        }
        for t in [
            "",
            "title = 1",
            "title='a'\nbpm=0\ntext='x'",
            "title='a'\nbpm=90\ntext='x'\n[music]\nchords='Q'",
        ] {
            assert!(from_toml(t, Level::Easy).is_err(), "{t}");
        }
    }
}
