//! Test modes. A new mode is one file and one line in [`REGISTRY`].

mod breach;
mod cadence;
mod code;
mod custom;
pub mod practice;
mod quote;
mod time;
mod web;
mod words;
mod zen;

use crate::config::Config;
use crate::content::tracks::Chart;
use crate::content::web::Pool;
use crate::engine::{Key, Outcome, Session, Summary};
use fastrand::Rng;
use std::ops::Range;
use std::time::{Duration, Instant};

/// What a mode has to work with.
pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub rng: &'a mut Rng,
    /// Text from a file, stdin or a paste.
    pub text: Option<&'a str>,
    /// Names this test; a repeat has the same one.
    pub seed: u64,
    pub web: &'a mut Pool,
}

/// What a mode hands over to begin a test.
pub struct Start {
    pub session: Session,
    /// Where the text came from, shown with the result.
    pub source: Option<String>,
}

impl Start {
    fn new(session: Session) -> Self {
        Self { session, source: None }
    }
}

/// Progress shown above the text.
pub struct Hud {
    pub text: String,
    /// 0 to 1.
    pub progress: f64,
}

impl Hud {
    fn of(done: usize, all: usize) -> Self {
        Self { text: format!("{done}/{all}"), progress: done as f64 / all.max(1) as f64 }
    }
}

pub enum Entry {
    Brief(String),
    /// A prompt and what was entered at it.
    Command(String, String),
    Output(String),
}

/// A shell to type in, shown instead of the usual text.
#[derive(Default)]
pub struct Console {
    pub title: String,
    pub log: Vec<Entry>,
    pub prompt: String,
    pub stage: String,
    pub goal: String,
    /// Words of the target that are the current command.
    pub words: Range<usize>,
}

/// How well a word was on the beat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Tight,
    Close,
    Off,
    Missed,
}

/// Words on a beat, shown instead of the usual text.
pub struct Stage<'a> {
    pub chart: &'a Chart,
    /// One for every word that is done.
    pub marks: &'a [Mark],
    /// Seconds into the music, once it plays.
    pub time: Option<f64>,
    /// The last word's mark, and how late it was in milliseconds.
    pub last: Option<(Mark, Option<i32>)>,
    pub streak: u32,
    /// Why there is no sound.
    pub problem: Option<&'a str>,
}

pub enum Scene<'a> {
    Text,
    /// With how close you are to being caught, in percent.
    Console(&'a Console, f64),
    Stage(Stage<'a>),
}

pub trait Mode {
    fn start(&mut self, ctx: Ctx) -> Result<Start, String>;

    /// After every key. May append words or end the test.
    fn on_outcome(&mut self, _o: Outcome, _s: &mut Session, _rng: &mut Rng, _now: Instant) {}

    /// Time has passed. May end the test.
    fn on_tick(&mut self, _s: &mut Session, _now: Instant) {}

    /// Time until the mode itself has something new to show.
    fn wake(&self, _s: &Session, _now: Instant) -> Option<Duration> {
        None
    }

    /// What is on screen instead of plain text.
    fn scene(&self, _s: &Session, _now: Instant) -> Scene<'_> {
        Scene::Text
    }

    /// Before a key counts as typing. True when that was all it was for.
    fn on_key(&mut self, _k: Key, _s: &mut Session, _now: Instant) -> bool {
        false
    }

    /// The test is over or left.
    fn on_end(&mut self) {}

    /// A better value for `audio_offset`, from how late the keys were.
    fn offset_hint(&self) -> Option<i32> {
        None
    }

    /// Rows for the results, as name and value.
    fn verdict(&self, _s: &Summary, _seed: u64) -> Vec<(&'static str, String)> {
        Vec::new()
    }

    /// The test ends by itself after this long.
    fn limit(&self) -> Option<Duration> {
        None
    }

    /// Esc ends the test with a result instead of abandoning it.
    fn esc_finishes(&self) -> bool {
        false
    }

    /// Would start over if a passage arrived before typing begins.
    fn wants_web(&self) -> bool {
        false
    }

    /// Show at least this many lines when there is room.
    fn lines(&self) -> u16 {
        0
    }

    fn hud(&self, s: &Session, _now: Instant) -> Hud {
        Hud::of(s.words_done(), s.target.len())
    }
}

pub struct Info {
    pub id: &'static str,
    pub help: &'static str,
    /// Settings that shape this test, most important first.
    pub amounts: &'static [&'static str],
    /// Results from this mode can be compared, so it has personal bests.
    pub ranked: bool,
    pub make: fn() -> Box<dyn Mode>,
}

pub static REGISTRY: &[Info] = &[
    time::INFO,
    words::INFO,
    quote::INFO,
    web::INFO,
    code::INFO,
    breach::INFO,
    cadence::INFO,
    zen::INFO,
    custom::INFO,
];

pub fn find(id: &str) -> Option<&'static Info> {
    REGISTRY.iter().find(|m| m.id == id)
}

/// Grade a score. `at` is what S, A, B and C take.
fn rank(score: f64, at: [f64; 4]) -> char {
    at.iter().zip("SABC".chars()).find(|(least, _)| score >= **least).map_or('D', |(_, c)| c)
}
