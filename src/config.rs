//! Settings. One table drives the file format, `--set`, and the UI.

use crate::engine::session::{Confidence, Difficulty, Rules, StopOnError};
use std::path::{Path, PathBuf};

/// A setting's value type.
pub trait Value: Sized + PartialEq {
    fn parse(s: &str) -> Option<Self>;
    fn show(&self) -> String;
    /// Values to step through in the UI; none if it is free-form.
    fn choices() -> &'static [&'static str] {
        &[]
    }
}

impl Value for bool {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "on" | "true" | "yes" => Some(true),
            "off" | "false" | "no" => Some(false),
            _ => None,
        }
    }
    fn show(&self) -> String {
        if *self { "on" } else { "off" }.into()
    }
    fn choices() -> &'static [&'static str] {
        &["off", "on"]
    }
}

impl Value for String {
    fn parse(s: &str) -> Option<Self> {
        Some(s.into())
    }
    fn show(&self) -> String {
        self.clone()
    }
}

impl Value for u32 {
    fn parse(s: &str) -> Option<Self> {
        s.parse().ok().filter(|n| (1..=100_000).contains(n))
    }
    fn show(&self) -> String {
        self.to_string()
    }
}

macro_rules! choice {
    ($t:ty { $($v:ident = $s:literal),+ $(,)? }) => {
        impl Value for $t {
            fn parse(s: &str) -> Option<Self> {
                match s { $($s => Some(Self::$v),)+ _ => None }
            }
            fn show(&self) -> String {
                match self { $(Self::$v => $s,)+ }.into()
            }
            fn choices() -> &'static [&'static str] { &[$($s),+] }
        }
    };
}

choice!(Difficulty { Normal = "normal", Expert = "expert", Master = "master" });
choice!(StopOnError { Off = "off", Letter = "letter", Word = "word" });
choice!(Confidence { Off = "off", On = "on", Max = "max" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caret {
    Bar,
    Block,
    Underline,
    Off,
}
choice!(Caret { Bar = "bar", Block = "block", Underline = "underline", Off = "off" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Background {
    Theme,
    Transparent,
}
choice!(Background { Theme = "theme", Transparent = "transparent" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickRestart {
    Tab,
    Esc,
    Enter,
}
choice!(QuickRestart { Tab = "tab", Esc = "esc", Enter = "enter" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuoteLength {
    Any,
    Short,
    Medium,
    Long,
    Huge,
}
choice!(QuoteLength { Any = "any", Short = "short", Medium = "medium", Long = "long", Huge = "huge" });

impl QuoteLength {
    /// Whether `n` characters are this length, given where medium, long and huge begin.
    pub fn fits(self, n: usize, [medium, long, huge]: [usize; 3]) -> bool {
        match self {
            Self::Any => true,
            Self::Short => n < medium,
            Self::Medium => (medium..long).contains(&n),
            Self::Long => (long..huge).contains(&n),
            Self::Huge => n >= huge,
        }
    }
}

/// What web paragraphs are about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Topic {
    #[default]
    Random,
    Tech,
    Biology,
    Space,
    Physics,
    Chemistry,
    Math,
    Medicine,
    Engineering,
    Nature,
    History,
    Philosophy,
    Books,
    Art,
    Music,
    Film,
    Games,
    Sports,
    Food,
}
choice!(Topic {
    Random = "random",
    Tech = "tech",
    Biology = "biology",
    Space = "space",
    Physics = "physics",
    Chemistry = "chemistry",
    Math = "math",
    Medicine = "medicine",
    Engineering = "engineering",
    Nature = "nature",
    History = "history",
    Philosophy = "philosophy",
    Books = "books",
    Art = "art",
    Music = "music",
    Film = "film",
    Games = "games",
    Sports = "sports",
    Food = "food",
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Easy,
    Normal,
    Hard,
}
choice!(Level { Easy = "easy", Normal = "normal", Hard = "hard" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typos {
    Off,
    Replace,
}
choice!(Typos { Off = "off", Replace = "replace" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Highlight {
    Letter,
    Word,
    Off,
}
choice!(Highlight { Letter = "letter", Word = "word", Off = "off" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tape {
    Off,
    Letter,
    Word,
}
choice!(Tape { Off = "off", Letter = "letter", Word = "word" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timer {
    Text,
    Bar,
    Off,
}
choice!(Timer { Text = "text", Bar = "bar", Off = "off" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Off,
    Average,
    Best,
    Last,
    Custom,
}
choice!(Pace { Off = "off", Average = "average", Best = "best", Last = "last", Custom = "custom" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Wpm,
    Cpm,
    Wps,
    Cps,
}
choice!(Unit { Wpm = "wpm", Cpm = "cpm", Wps = "wps", Cps = "cps" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RandomTheme {
    Off,
    All,
    Favorites,
}
choice!(RandomTheme { Off = "off", All = "all", Favorites = "favorites" });

impl Unit {
    /// Show a speed given in words per minute.
    pub fn format(self, wpm: f64, decimals: bool) -> String {
        match self {
            Self::Wpm if decimals => format!("{wpm:.2}"),
            Self::Wpm => format!("{wpm:.0}"),
            Self::Cpm if decimals => format!("{:.2}", wpm * 5.0),
            Self::Cpm => format!("{:.0}", wpm * 5.0),
            Self::Wps => format!("{:.2}", wpm / 60.0),
            Self::Cps => format!("{:.2}", wpm / 12.0),
        }
    }
}

/// A number that can be off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit(pub u32);

impl Value for Limit {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self(0)),
            _ => s.parse().ok().filter(|n| *n <= 1000).map(Self),
        }
    }
    fn show(&self) -> String {
        if self.0 == 0 { "off".into() } else { self.0.to_string() }
    }
}

/// A time that can be negative.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Millis(pub i32);

impl Value for Millis {
    fn parse(s: &str) -> Option<Self> {
        s.parse().ok().filter(|n| (-500..=500).contains(n)).map(Self)
    }
    fn show(&self) -> String {
        self.0.to_string()
    }
}

pub struct Setting {
    pub key: &'static str,
    pub group: &'static str,
    pub help: &'static str,
    /// Values to step through; empty for free-form settings.
    pub choices: fn() -> &'static [&'static str],
    pub get: fn(&Config) -> String,
    pub set: fn(&mut Config, &str) -> bool,
}

macro_rules! settings {
    ($($group:literal { $($key:ident : $t:ty = $default:expr, $help:literal;)+ })+) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Config { $($(pub $key: $t,)+)+ }

        impl Default for Config {
            fn default() -> Self { Self { $($($key: $default,)+)+ } }
        }

        pub static SETTINGS: &[Setting] = &[$($(Setting {
            key: stringify!($key),
            group: $group,
            help: $help,
            choices: <$t as Value>::choices,
            get: |c| c.$key.show(),
            set: |c, s| match <$t>::parse(s) {
                Some(v) => { c.$key = v; true }
                None => false,
            },
        }),+),+];
    };
}

settings! {
    "test" {
        mode: String = "time".into(), "What kind of test to run";
        time: u32 = 30, "Seconds in a time test";
        words: u32 = 25, "Words in a words test";
        quote_length: QuoteLength = QuoteLength::Any, "Length of quotes";
        topic: Topic = Topic::Random, "What web paragraphs are about";
        web_length: QuoteLength = QuoteLength::Any, "Length of web paragraphs";
        offline: bool = false, "Never use the network";
        code_language: String = "rust".into(), "Language in code mode";
        code_snippets: u32 = 1, "Snippets in a code test";
        breach_level: Level = Level::Normal, "How long and how fast Breach missions are";
        mission: String = "random".into(), "Breach mission";
        cadence_level: Level = Level::Normal, "How many words cadence asks for";
        track: String = "paper_boats".into(), "Music in cadence";
        bpm: u32 = 80, "Speed of the cadence metronome, in beats per minute";
        language: String = "english".into(), "Word list";
        punctuation: bool = false, "Add punctuation and capitals";
        numbers: bool = false, "Mix in numbers";
        tag: String = String::new(), "Label saved with each result";
        save_results: bool = true, "Keep results in the history";
    }
    "behavior" {
        difficulty: Difficulty = Difficulty::Normal, "expert fails on a wrong word, master on a wrong key";
        quick_restart: QuickRestart = QuickRestart::Tab, "Key that starts a new test";
        stop_on_error: StopOnError = StopOnError::Off, "Refuse to move on past a mistake";
        confidence: Confidence = Confidence::Off, "on: no returning to earlier words; max: no backspace";
        freedom: bool = false, "Allow deleting words that were typed correctly";
        strict_space: bool = false, "Space at the start of a word counts as a mistake";
        quick_end: bool = false, "End on the last letter even if the last word is wrong";
        lazy: bool = false, "Accept plain letters for accented ones";
        auto_indent: bool = true, "Fill in the indent of code; off types it with Tab or Space";
        blind: bool = false, "Do not show mistakes while typing";
        min_wpm: Limit = Limit(0), "Fail when speed drops below this";
        min_accuracy: Limit = Limit(0), "Fail when accuracy drops below this";
        min_burst: Limit = Limit(0), "Fail when a single word is slower than this";
    }
    "pace" {
        pace: Pace = Pace::Off, "Second caret to race against";
        pace_wpm: u32 = 80, "Speed of the custom pace caret, in wpm";
        repeat_pace: bool = false, "Race your last run when repeating a test";
    }
    "feedback" {
        live_wpm: bool = true, "Show speed while typing";
        live_accuracy: bool = false, "Show accuracy while typing";
        live_burst: bool = false, "Show the speed of the last word";
        timer: Timer = Timer::Text, "How progress is shown";
        typos: Typos = Typos::Off, "replace shows the letter you typed instead";
        hide_extra: bool = false, "Do not show letters typed past the end of a word";
        highlight: Highlight = Highlight::Letter, "What stands out while typing";
        syntax: bool = true, "Color code by its syntax";
        caps_warning: bool = true, "Warn when caps lock seems to be on";
    }
    "sound" {
        sound: bool = true, "Play sound in cadence";
        volume: u32 = 70, "Loudness, 1 to 100";
        audio_offset: Millis = Millis(0), "Milliseconds that sound reaches you late; o after a cadence run sets it";
    }
    "display" {
        theme: String = "ember".into(), "Colors";
        favorites: String = String::new(), "Favorite themes, separated by commas";
        random_theme: RandomTheme = RandomTheme::Off, "New theme for every test";
        background: Background = Background::Theme, "transparent keeps the terminal's own background";
        caret: Caret = Caret::Bar, "Cursor shape";
        tape: Tape = Tape::Off, "One line that scrolls past a fixed caret";
        width: u32 = 76, "Widest line of text, in columns";
        lines: u32 = 3, "Lines of text shown";
        unit: Unit = Unit::Wpm, "How speed is measured";
        decimals: bool = false, "Show decimals";
        key_tips: bool = true, "Show key hints";
    }
}

/// Usual values of free-form settings, for stepping through.
pub fn presets(key: &str) -> &'static [&'static str] {
    match key {
        "time" => &["15", "30", "60", "120"],
        "code_snippets" => &["1", "2", "3", "5"],
        "words" => &["10", "25", "50", "100"],
        "min_wpm" | "min_burst" => &["off", "40", "60", "80", "100", "120"],
        "min_accuracy" => &["off", "80", "90", "95", "98", "100"],
        "pace_wpm" => &["40", "60", "80", "100", "120", "150"],
        "width" => &["50", "60", "76", "90", "110"],
        "bpm" => &["50", "60", "70", "80", "90", "100", "110", "120"],
        "volume" => &["10", "30", "50", "70", "85", "100"],
        "audio_offset" => &["-100", "-50", "0", "50", "100", "150", "200", "300"],
        "lines" => &["1", "2", "3", "4", "5", "8"],
        _ => &[],
    }
}

pub fn setting(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.key == key)
}

impl Config {
    pub fn rules(&self) -> Rules {
        Rules {
            difficulty: self.difficulty,
            stop_on_error: self.stop_on_error,
            confidence: self.confidence,
            freedom: self.freedom,
            strict_space: self.strict_space,
            quick_end: self.quick_end,
            lazy: self.lazy,
            min_wpm: self.min_wpm.0,
            min_accuracy: self.min_accuracy.0,
            min_burst: self.min_burst.0,
        }
    }

    pub fn get(&self, key: &str) -> String {
        setting(key).map_or_else(String::new, |s| (s.get)(self))
    }

    pub fn favorites(&self) -> Vec<&str> {
        self.favorites.split(',').map(str::trim).filter(|s| !s.is_empty()).collect()
    }

    pub fn toggle_favorite(&mut self, theme: &str) {
        let mut list = self.favorites();
        match list.iter().position(|t| *t == theme) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(theme),
        }
        self.favorites = list.join(",");
    }

    /// Set by name. Errors are for people to read.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let s = setting(key).ok_or_else(|| format!("unknown setting `{key}`"))?;
        if (s.set)(self, value) {
            return Ok(());
        }
        Err(match (s.choices)() {
            [] => format!("`{value}` is not valid for `{key}`"),
            list => format!("`{value}` is not valid for `{key}` (try {})", list.join(", ")),
        })
    }

    /// Parse a file. Anything invalid is reported and left at its default.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut c = Self::default();
        let mut warnings = Vec::new();
        match text.parse::<toml::Table>() {
            Err(e) => warnings.push(format!("config.toml: {}", e.message())),
            Ok(table) => {
                for (k, v) in &table {
                    let v = match v {
                        toml::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    if let Err(e) = c.set(k, &v) {
                        warnings.push(format!("config.toml: {e}"));
                    }
                }
            }
        }
        (c, warnings)
    }

    /// Only settings that differ from the default are written.
    pub fn to_toml(&self) -> String {
        let default = Self::default();
        let mut out = String::from("# clackr settings. Only changed values are listed.\n");
        for s in SETTINGS {
            let v = (s.get)(self);
            if v == (s.get)(&default) {
                continue;
            }
            let v = match v.parse::<u32>() {
                Ok(n) if n.to_string() == v => v,
                _ => toml::Value::String(v).to_string(),
            };
            out.push_str(&format!("{} = {v}\n", s.key));
        }
        out
    }

    pub fn load() -> (Self, Vec<String>) {
        match path().map(std::fs::read_to_string) {
            Some(Ok(text)) => Self::parse(&text),
            Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => {
                (Self::default(), vec![format!("config.toml: {e}")])
            }
            _ => (Self::default(), Vec::new()),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = path() else { return Ok(()) };
        crate::store::replace(&path, &self.to_toml())
    }
}

/// Writes settings changed inside the app, but not this run's options.
pub struct Persist {
    /// What is in the file.
    pub saved: Config,
    /// What the app started with.
    pub started: Config,
}

impl Persist {
    pub fn save(&mut self, now: &Config) -> std::io::Result<()> {
        let mut next = self.saved.clone();
        for s in SETTINGS {
            let v = (s.get)(now);
            if v != (s.get)(&self.started) {
                (s.set)(&mut next, &v);
            }
        }
        if next != self.saved {
            next.save()?;
            self.saved = next;
            self.started = now.clone();
        }
        Ok(())
    }
}

/// The first of these folders that is set. `home` is below $HOME, or on Windows
/// below the folder `windows` names.
fn base(var: &str, home: &str, windows: (&str, &str)) -> Option<PathBuf> {
    let env = |v: &str| std::env::var_os(v).map(PathBuf::from).filter(|p| p.is_absolute());
    let (root, rest) = if cfg!(windows) {
        (windows.0, Path::new("clackr").join(windows.1))
    } else {
        ("HOME", Path::new(home).join("clackr"))
    };
    env(var).map(|d| d.join("clackr")).or_else(|| Some(env(root)?.join(rest)))
}

pub fn dir() -> Option<PathBuf> {
    base("XDG_CONFIG_HOME", ".config", ("APPDATA", ""))
}

pub fn data_dir() -> Option<PathBuf> {
    base("XDG_DATA_HOME", ".local/share", ("LOCALAPPDATA", "data"))
}

pub fn cache_dir() -> Option<PathBuf> {
    base("XDG_CACHE_HOME", ".cache", ("LOCALAPPDATA", "cache"))
}

/// Names of the user's own files of one kind, e.g. themes.
pub fn user_files(folder: &str, ext: &str) -> Vec<String> {
    let Some(entries) = dir().and_then(|d| std::fs::read_dir(d.join(folder)).ok()) else {
        return Vec::new();
    };
    let mut v: Vec<String> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .filter_map(|p| p.file_stem().and_then(|s| s.to_str()).map(str::to_string))
        .collect();
    v.sort();
    v
}

/// Contents of one of the user's own files.
pub fn user_file(folder: &str, name: &str, ext: &str) -> Option<String> {
    std::fs::read_to_string(user_path(folder, name, ext)?).ok()
}

/// One of the user's own files, if it is there.
pub fn user_path(folder: &str, name: &str, ext: &str) -> Option<PathBuf> {
    // Names come from the command line and config, so keep them to one path part.
    if name.is_empty() || name.contains(['/', '\\', '.', ':']) {
        return None;
    }
    Some(dir()?.join(folder).join(format!("{name}.{ext}"))).filter(|p| p.is_file())
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_setting() {
        let mut c = Config::default();
        for s in SETTINGS {
            let now = (s.get)(&c);
            // Any other value: the next choice, a preset, or some text.
            let other = (s.choices)()
                .iter()
                .chain(presets(s.key))
                .find(|v| **v != now)
                .map_or("words", |v| *v);
            c.set(s.key, other).unwrap();
            assert_ne!((s.get)(&c), now, "{}", s.key);
        }
        assert_eq!(c.to_toml().lines().count(), SETTINGS.len() + 1);
        let (back, warnings) = Config::parse(&c.to_toml());
        assert_eq!((back, warnings), (c, vec![]));
    }

    #[test]
    fn presets_are_valid() {
        for s in SETTINGS {
            for v in presets(s.key) {
                Config::default().set(s.key, v).unwrap();
            }
        }
    }

    #[test]
    fn favorites_toggle() {
        let mut c = Config::default();
        c.toggle_favorite("moss");
        c.toggle_favorite("ember");
        assert_eq!(c.favorites(), ["moss", "ember"]);
        c.toggle_favorite("moss");
        assert_eq!(c.favorites, "ember");
    }

    #[test]
    fn units() {
        assert_eq!(Unit::Wpm.format(96.4, false), "96");
        assert_eq!(Unit::Cpm.format(96.4, false), "482");
        assert_eq!(Unit::Wps.format(96.0, false), "1.60");
        assert_eq!(Unit::Cps.format(96.0, false), "8.00");
    }

    #[test]
    fn numeric_text_stays_text() {
        // A tag such as "007" must not come back as 7.
        let mut c = Config::default();
        c.set("tag", "007").unwrap();
        assert_eq!(Config::parse(&c.to_toml()).0.tag, "007");
    }

    #[test]
    fn user_file_names_cannot_leave_the_folder() {
        assert!(user_file("themes", "../secrets", "toml").is_none());
        assert!(user_file("themes", "", "toml").is_none());
    }

    #[test]
    fn bad_values_warn_and_keep_defaults() {
        let (c, w) =
            Config::parse("time = 0\nnope = 1\ncaret = \"star\"\nwords = 50\nblind = true");
        assert_eq!((c.time, c.words, c.blind, w.len()), (30, 50, true, 3));
        let (c, w) = Config::parse("not toml [");
        assert_eq!((c, w.len()), (Config::default(), 1));
    }
}
