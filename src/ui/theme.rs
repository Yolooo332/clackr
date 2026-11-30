//! Colors.

use crate::config::{self, Background, Config};
use crate::engine::Class;
use ratatui::style::{Color, Modifier, Style};

macro_rules! bundled {
    ($($n:literal),+ $(,)?) => {
        &[$(($n, include_str!(concat!("../../data/themes/", $n, ".toml")))),+]
    };
}

const BUNDLED: &[(&str, &str)] = bundled![
    "ember",
    "tidepool",
    "moss",
    "paper",
    "neonrain",
    "amberglass",
    "apricot",
    "aurora",
    "glacier",
    "graphite",
    "harbor",
    "inkwell",
    "kiln",
    "lavafield",
    "lichen",
    "mintleaf",
    "orchid",
    "plumwine",
    "saltflat",
    "signal",
];

/// Uses the terminal's own palette.
pub const TERMINAL: &str = "terminal";

/// How many colors the terminal can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    True,
    Ansi256,
    Ansi16,
    None,
}

impl Depth {
    pub fn detect(var: impl Fn(&str) -> Option<String>) -> Self {
        if var("NO_COLOR").is_some_and(|v| !v.is_empty()) {
            return Self::None;
        }
        let term = var("TERM").unwrap_or_default();
        if matches!(term.as_str(), "dumb") {
            return Self::None;
        }
        let colorterm = var("COLORTERM").unwrap_or_default();
        if colorterm == "truecolor"
            || colorterm == "24bit"
            || ["kitty", "ghostty", "alacritty", "direct"].iter().any(|t| term.contains(t))
        {
            Self::True
        } else if term.contains("256color") {
            Self::Ansi256
        } else if cfg!(windows) && term.is_empty() {
            // Every console since Windows 10 1703.
            Self::True
        } else {
            Self::Ansi16
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub bg: Color,
    pub text: Style,
    pub dim: Style,
    pub accent: Style,
    pub error: Style,
    /// Code: typed and not yet typed, for keywords, strings, numbers and comments.
    pub syntax: [(Style, Style); 4],
    /// For OSC 12 (cursor) and OSC 11 (window padding), when known.
    pub cursor_hex: Option<String>,
    pub bg_hex: Option<String>,
}

/// Bundled themes, the terminal's own colors, then the user's themes.
pub fn names() -> Vec<String> {
    let mut v: Vec<String> = BUNDLED.iter().map(|(n, _)| n.to_string()).collect();
    v.push(TERMINAL.into());
    v.extend(config::user_files("themes", "toml"));
    v
}

impl Theme {
    /// Style of code once typed, and before.
    pub fn code(&self, c: Class) -> (Style, Style) {
        match c {
            Class::Plain => (self.text, self.dim),
            Class::Keyword => self.syntax[0],
            Class::Str => self.syntax[1],
            Class::Number => self.syntax[2],
            Class::Comment => self.syntax[3],
        }
    }

    pub fn load(cfg: &Config, depth: Depth) -> Result<Self, String> {
        if depth == Depth::None {
            return Ok(Self::mono(&cfg.theme));
        }
        if cfg.theme == TERMINAL || depth == Depth::Ansi16 {
            return Ok(Self::ansi(&cfg.theme));
        }
        let text = match BUNDLED.iter().find(|(n, _)| *n == cfg.theme) {
            Some((_, t)) => (*t).to_string(),
            None => config::user_file("themes", &cfg.theme, "toml")
                .ok_or_else(|| format!("no theme `{}`", cfg.theme))?,
        };
        Self::parse(&cfg.theme, &text, depth, cfg.background == Background::Transparent)
    }

    fn parse(name: &str, text: &str, depth: Depth, transparent: bool) -> Result<Self, String> {
        let t: toml::Table = text
            .parse()
            .map_err(|e: toml::de::Error| format!("theme `{name}`: {}", e.message()))?;
        let hex = |key: &str| {
            t.get(key)
                .and_then(|v| v.as_str())
                .filter(|s| rgb(s).is_some())
                .map(str::to_string)
                .ok_or_else(|| format!("theme `{name}`: `{key}` must be a color like \"#aabbcc\""))
        };
        let color = |key: &str| hex(key).map(|h| to_color(rgb(&h).expect("checked"), depth));
        let fg = |key: &str| color(key).map(|c| Style::new().fg(c));
        let bg = color("bg")?;
        let raw = |key: &str| hex(key).map(|h| rgb(&h).expect("checked"));
        let (ground, text, dim) = (raw("bg")?, raw("text")?, raw("dim")?);
        let (accent, error) = (raw("accent")?, raw("error")?);
        let [string, number] = companions(accent, error);
        let comment = mix(text, dim, 0.6);
        let syntax = [accent, string, number, comment].map(|c| {
            let typed = readable(c, text, ground);
            let pair = [typed, mix(dim, typed, 0.25)];
            let [a, b] = pair.map(|c| Style::new().fg(to_color(c, depth)));
            (a, b)
        });
        Ok(Self {
            name: name.into(),
            bg: if transparent { Color::Reset } else { bg },
            text: fg("text")?,
            dim: fg("dim")?,
            accent: fg("accent")?,
            error: fg("error")?,
            syntax,
            cursor_hex: Some(hex("accent")?),
            bg_hex: if transparent { None } else { Some(hex("bg")?) },
        })
    }

    fn ansi(name: &str) -> Self {
        Self {
            name: name.into(),
            bg: Color::Reset,
            text: Style::new().fg(Color::Reset),
            dim: Style::new().fg(Color::DarkGray),
            accent: Style::new().fg(Color::Yellow),
            error: Style::new().fg(Color::Red),
            syntax: [Color::Yellow, Color::Green, Color::Cyan, Color::Gray]
                .map(|c| (Style::new().fg(c), Style::new().fg(Color::DarkGray))),
            cursor_hex: None,
            bg_hex: None,
        }
    }

    /// No colors: meaning is carried by weight, underline and reverse.
    fn mono(name: &str) -> Self {
        let m = |m| Style::new().add_modifier(m);
        Self {
            name: name.into(),
            bg: Color::Reset,
            text: m(Modifier::BOLD),
            dim: m(Modifier::DIM),
            accent: m(Modifier::BOLD),
            error: m(Modifier::REVERSED),
            syntax: [(m(Modifier::BOLD), m(Modifier::DIM)); 4],
            cursor_hex: None,
            bg_hex: None,
        }
    }
}

fn rgb(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

type Rgb = (u8, u8, u8);

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let m = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

fn luminance((r, g, b): Rgb) -> f64 {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `c`, moved towards the text color until it is easy to read.
fn readable(c: Rgb, text: Rgb, bg: Rgb) -> Rgb {
    (0..=10)
        .map(|i| mix(c, text, i as f64 / 10.0))
        .find(|c| contrast(*c, bg) >= 5.5)
        .unwrap_or(text)
}

/// Hue in degrees, saturation and lightness.
fn hsl((r, g, b): Rgb) -> (f64, f64, f64) {
    let [r, g, b] = [r, g, b].map(|v| v as f64 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (d, l) = (hi - lo, (hi + lo) / 2.0);
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let h = if hi == r {
        (g - b) / d
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h * 60.0).rem_euclid(360.0), d / (1.0 - (2.0 * l - 1.0).abs()), l)
}

fn from_hsl((h, s, l): (f64, f64, f64)) -> Rgb {
    let a = s * l.min(1.0 - l);
    let f = |n: f64| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    (f(0.0), f(8.0), f(4.0))
}

/// Two colors that go with the accent and are far from it and from the error color.
fn companions(accent: Rgb, error: Rgb) -> [Rgb; 2] {
    let (h, s, l) = hsl(accent);
    let away = |a: f64, b: f64| {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    };
    let mut taken = vec![h, hsl(error).0];
    [(); 2].map(|()| {
        let best = (0..12)
            .map(|i| h + 30.0 * i as f64)
            .max_by_key(|x| taken.iter().map(|t| away(*x, *t) as u32).min())
            .unwrap_or(h);
        taken.push(best);
        from_hsl((best, s, l))
    })
}

fn to_color((r, g, b): (u8, u8, u8), depth: Depth) -> Color {
    if depth == Depth::True {
        return Color::Rgb(r, g, b);
    }
    // Nearest of the 6x6x6 cube and the gray ramp.
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let near = |v: u8| (0..6).min_by_key(|&i| STEPS[i].abs_diff(v)).unwrap_or(0);
    let dist = |x: (u8, u8, u8)| {
        let d = |a: u8, b: u8| (a.abs_diff(b) as u32).pow(2);
        d(x.0, r) + d(x.1, g) + d(x.2, b)
    };
    let (i, j, k) = (near(r), near(g), near(b));
    let cube = dist((STEPS[i], STEPS[j], STEPS[k]));
    let gray = (0..24u8).min_by_key(|n| dist((8 + n * 10, 8 + n * 10, 8 + n * 10))).unwrap_or(0);
    let gv = 8 + gray * 10;
    if dist((gv, gv, gv)) < cube {
        Color::Indexed(232 + gray)
    } else {
        Color::Indexed((16 + 36 * i + 6 * j + k) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_round_trips() {
        for c in [(255, 155, 84), (12, 200, 99), (40, 40, 200), (9, 9, 9), (255, 255, 255)] {
            assert_eq!(from_hsl(hsl(c)), c);
        }
    }

    #[test]
    fn code_is_readable_and_typed_stands_out_in_every_theme() {
        for (name, text) in BUNDLED {
            let t = Theme::parse(name, text, Depth::True, false).unwrap();
            let rgb = |c: Option<Color>| match c {
                Some(Color::Rgb(r, g, b)) => (r, g, b),
                c => panic!("{c:?}"),
            };
            let bg = rgb(Some(t.bg));
            for (i, (typed, waiting)) in t.syntax.iter().enumerate() {
                let (a, b) = (contrast(rgb(typed.fg), bg), contrast(rgb(waiting.fg), bg));
                assert!(a >= 4.5, "{name} {i}: typed {a:.1}");
                assert!(b >= 2.5, "{name} {i}: waiting {b:.1}");
                assert!(
                    contrast(rgb(typed.fg), rgb(waiting.fg)) >= 1.25,
                    "{name} {i}: {a:.1} {b:.1}"
                );
            }
        }
    }

    #[test]
    fn bundled_themes_load_at_every_depth() {
        for name in names() {
            let cfg = Config { theme: name, ..Config::default() };
            for d in [Depth::True, Depth::Ansi256, Depth::Ansi16, Depth::None] {
                Theme::load(&cfg, d).unwrap();
            }
        }
    }

    #[test]
    fn text_is_readable() {
        let lum = |h: &str| {
            let (r, g, b) = rgb(h).unwrap();
            let f = |v: u8| {
                let v = v as f64 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
        };
        for (name, text) in BUNDLED {
            let t: toml::Table = text.parse().unwrap();
            let get = |k: &str| t[k].as_str().unwrap().to_string();
            let ratio = |a: &str, b: &str| {
                let (a, b) = (lum(&get(a)), lum(&get(b)));
                (a.max(b) + 0.05) / (a.min(b) + 0.05)
            };
            assert!(ratio("text", "bg") >= 7.0, "{name} text {}", ratio("text", "bg"));
            assert!(ratio("accent", "bg") >= 4.5, "{name} accent {}", ratio("accent", "bg"));
            assert!(ratio("error", "bg") >= 4.5, "{name} error {}", ratio("error", "bg"));
            assert!(ratio("dim", "bg") >= 3.0, "{name} dim {}", ratio("dim", "bg"));
            assert_eq!(get("name"), *name);
        }
    }

    #[test]
    fn detects_depth() {
        let d = |pairs: &[(&str, &str)]| {
            Depth::detect(|k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string()))
        };
        assert_eq!(d(&[("TERM", "xterm-ghostty")]), Depth::True);
        assert_eq!(d(&[("TERM", "xterm-256color")]), Depth::Ansi256);
        assert_eq!(d(&[("TERM", "xterm-256color"), ("COLORTERM", "truecolor")]), Depth::True);
        assert_eq!(d(&[("TERM", "xterm")]), Depth::Ansi16);
        assert_eq!(d(&[("TERM", "xterm-kitty"), ("NO_COLOR", "1")]), Depth::None);
        assert_eq!(d(&[]), if cfg!(windows) { Depth::True } else { Depth::Ansi16 });
    }

    #[test]
    fn down_sampling() {
        assert_eq!(to_color((255, 0, 0), Depth::Ansi256), Color::Indexed(196));
        assert_eq!(to_color((18, 18, 18), Depth::Ansi256), Color::Indexed(233));
    }
}
