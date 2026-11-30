//! A small synthesizer for the bundled tracks: patterns in, sound out.

use super::Source;
use std::f32::consts::TAU;

pub const RATE: u32 = 44_100;
/// Steps in a bar: sixteenths of four beats.
const STEPS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    #[default]
    Pluck,
    Bell,
    Reed,
}

/// Every list of patterns is gone through bar by bar, over and over.
#[derive(Clone, Debug, Default)]
pub struct Music {
    pub bpm: f64,
    /// How late every other sixteenth is, as a part of one.
    pub swing: f32,
    pub chords: Vec<Chord>,
    pub kick: Vec<String>,
    pub snare: Vec<String>,
    pub hat: Vec<String>,
    /// Digits are notes of the chord.
    pub bass: Vec<String>,
    pub arp: Vec<String>,
    pub lead: Vec<String>,
    pub pad: bool,
    pub tone: Tone,
    /// Only a click on every beat.
    pub click: bool,
    /// Bars between the count-in and the closing chord.
    pub bars: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chord {
    /// 0 is C.
    root: u8,
    /// Semitones above the root.
    notes: Vec<u8>,
}

impl Chord {
    pub fn parse(s: &str) -> Option<Self> {
        let mut c = s.chars();
        let mut root: i8 = match c.next()? {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let mut rest = c.as_str();
        if let Some(r) = rest.strip_prefix('#') {
            (root, rest) = (root + 1, r);
        } else if let Some(r) = rest.strip_prefix('b') {
            (root, rest) = (root - 1, r);
        }
        let notes: &[u8] = match rest {
            "" => &[0, 4, 7],
            "m" => &[0, 3, 7],
            "7" => &[0, 4, 7, 10],
            "m7" => &[0, 3, 7, 10],
            "maj7" => &[0, 4, 7, 11],
            "sus2" => &[0, 2, 7],
            "sus4" => &[0, 5, 7],
            "add9" => &[0, 4, 7, 14],
            "m9" => &[0, 3, 7, 14],
            _ => return None,
        };
        Some(Self { root: root.rem_euclid(12) as u8, notes: notes.to_vec() })
    }

    /// Semitones above C for a digit in a pattern.
    fn note(&self, digit: u8) -> Option<u8> {
        let n = &self.notes;
        let above = match digit {
            b'1' => n[0],
            b'3' => n[1],
            b'5' => n[2],
            b'7' => n.get(3).copied().unwrap_or(12),
            b'8' => 12,
            b'9' => 14,
            b'0' => n[1] + 12,
            b'6' => n[2] + 12,
            _ => return None,
        };
        Some(self.root + above)
    }
}

fn hz(midi: f32) -> f32 {
    440.0 * 2f32.powf((midi - 69.0) / 12.0)
}

#[derive(Clone, Copy)]
enum Kind {
    Kick,
    Snare,
    Hat,
    Click,
    Bass,
    Note(Tone),
    Pad,
}

struct Voice {
    kind: Kind,
    hz: f32,
    amp: f32,
    /// -1 is left, 1 is right.
    pan: f32,
    /// Sent to the echo.
    wet: f32,
    secs: f32,
    /// Seconds it lasts.
    len: f32,
    phase: f32,
    low: f32,
}

impl Voice {
    /// The next sample, or `None` once it is over.
    fn next(&mut self, noise: &mut u32) -> Option<f32> {
        if self.secs >= self.len {
            return None;
        }
        let t = self.secs;
        self.secs += 1.0 / RATE as f32;
        let mut step = |hz: f32| {
            self.phase = (self.phase + hz / RATE as f32).fract();
            self.phase
        };
        let mut hiss = || {
            *noise ^= *noise << 13;
            *noise ^= *noise >> 17;
            *noise ^= *noise << 5;
            *noise as i32 as f32 / i32::MAX as f32
        };
        // Ends at exactly 0, so nothing clicks.
        let tail = ((self.len - t) * 200.0).min(1.0);
        let start = (t * 400.0).min(1.0);
        let v = match self.kind {
            Kind::Kick => (step(48.0 + 130.0 * (-t * 38.0).exp()) * TAU).sin() * (-t * 11.0).exp(),
            Kind::Snare => {
                let h = hiss();
                self.low += (h - self.low) * 0.25;
                let body = (step(185.0) * TAU).sin() * (-t * 28.0).exp();
                (h - self.low) * 0.6 * (-t * 20.0).exp() + body * 0.5
            }
            Kind::Hat => {
                let h = hiss();
                self.low += (h - self.low) * 0.6;
                (h - self.low) * (-t * 70.0).exp()
            }
            Kind::Click => (step(self.hz) * TAU).sin() * (-t * 45.0).exp() * start,
            Kind::Bass => {
                let p = step(self.hz);
                let tri = 4.0 * (p - 0.5).abs() - 1.0;
                ((p * TAU).sin() * 0.6 + tri * 0.5) * (-t * 2.2).exp() * start
            }
            Kind::Note(Tone::Pluck) => {
                let saw = step(self.hz) * 2.0 - 1.0;
                let open = 0.04 + 0.35 * (-t * 14.0).exp();
                self.low += (saw - self.low) * open;
                self.low * (-t * 4.5).exp() * start
            }
            Kind::Note(Tone::Bell) => {
                let p = step(self.hz) * TAU;
                let ring = (p * 3.0).sin() * 1.6 * (-t * 6.0).exp();
                (p + ring).sin() * (-t * 3.6).exp() * start
            }
            Kind::Note(Tone::Reed) => {
                let p = step(self.hz);
                let square = if p < 0.35 { 1.0 } else { -1.0 };
                self.low += (square - self.low) * 0.16;
                self.low * 0.8 * (-t * 3.0).exp() * start
            }
            Kind::Pad => {
                let p = step(self.hz);
                let wide = (self.hz * 1.004 * t).fract();
                self.low += ((p + wide - 1.0) - self.low) * 0.035;
                // Swells in, and out again at the end.
                let swell = (t / 0.5).min(1.0) * ((self.len - t) / 0.5).min(1.0);
                self.low * swell
            }
        };
        Some(v * self.amp * tail)
    }
}

pub struct Synth {
    music: Music,
    voices: Vec<Voice>,
    /// Frames done, and the step that comes next.
    at: u64,
    step: usize,
    noise: u32,
    echo: Vec<[f32; 2]>,
    echo_at: usize,
}

/// More at once than any track needs.
const MAX_VOICES: usize = 48;

impl Synth {
    pub fn new(music: Music) -> Self {
        let beat = RATE as f64 * 60.0 / music.bpm;
        Self {
            voices: Vec::with_capacity(MAX_VOICES),
            at: 0,
            step: 0,
            noise: 0x9E37_79B9,
            // Three quarters of a beat.
            echo: vec![[0.0; 2]; (beat * 0.75) as usize + 1],
            echo_at: 0,
            music,
        }
    }

    /// Frame at which a step sounds.
    fn due(&self, step: usize) -> u64 {
        let len = RATE as f64 * 15.0 / self.music.bpm;
        let late = if step % 2 == 1 { self.music.swing as f64 } else { 0.0 };
        ((step as f64 + late) * len) as u64
    }

    fn play(&mut self, kind: Kind, hz: f32, amp: f32, pan: f32, len: f32) {
        if self.voices.len() < MAX_VOICES {
            let wet = match kind {
                Kind::Note(_) => 0.35,
                Kind::Snare => 0.08,
                _ => 0.0,
            };
            let v = Voice { kind, hz, amp, pan, wet, secs: 0.0, len, phase: 0.0, low: 0.0 };
            self.voices.push(v);
        }
    }

    fn trigger(&mut self, step: usize) {
        let (bar, s) = (step / STEPS, step % STEPS);
        let m = &self.music;
        let beat = 60.0 / m.bpm as f32;
        if bar == 0 || (m.click && bar <= m.bars) {
            if s.is_multiple_of(4) {
                let hz = if s == 0 { 1320.0 } else { 880.0 };
                self.play(Kind::Click, hz, 0.5, 0.0, 0.12);
            }
            return;
        }
        // Counted from the end of the count-in.
        let bar = bar - 1;
        if m.chords.is_empty() || bar > m.bars {
            return;
        }
        let chord = m.chords[bar % m.chords.len()].clone();
        let last = bar == m.bars;
        if last && s > 0 {
            return;
        }
        let at = |list: &[String]| -> u8 {
            list.get(bar % list.len().max(1))
                .and_then(|p| p.as_bytes().get(s))
                .copied()
                .unwrap_or(b'.')
        };
        // Starts with less, and leaves a gap now and then.
        let drums = !last && bar >= 2 && !(bar % 8 == 7 && s >= 8);
        let hit = |list: &[String]| match at(list) {
            b'x' => 0.7,
            b'X' => 1.0,
            b'o' => 0.4,
            _ => 0.0,
        };
        let (kick, snare, hat) = (hit(&m.kick), hit(&m.snare), hit(&m.hat));
        let (bass, arp, lead) =
            if last { (b'1', b'1', b'.') } else { (at(&m.bass), at(&m.arp), at(&m.lead)) };
        let (tone, pad) = (m.tone, m.pad);
        if drums || (last && s == 0) {
            if kick > 0.0 {
                self.play(Kind::Kick, 0.0, kick * 0.55, 0.0, 0.4);
            }
            if snare > 0.0 && !last {
                self.play(Kind::Snare, 0.0, snare * 0.3, 0.05, 0.3);
            }
            if hat > 0.0 && !last {
                self.play(Kind::Hat, 0.0, hat * 0.16, 0.3, 0.09);
            }
        }
        let long = if last { 4.0 * beat } else { 1.0 };
        if let Some(n) = chord.note(bass) {
            self.play(Kind::Bass, hz(36.0 + n as f32), 0.34, 0.0, beat * 1.5 * long);
        }
        if let Some(n) = chord.note(arp) {
            let pan = if s.is_multiple_of(4) { -0.35 } else { 0.35 };
            self.play(Kind::Note(tone), hz(60.0 + n as f32), 0.17, pan, 1.4 * long);
        }
        if let Some(n) = chord.note(lead) {
            self.play(Kind::Note(tone), hz(72.0 + n as f32), 0.14, 0.1, 1.6);
        }
        if pad && s == 0 {
            for (i, n) in chord.notes.iter().enumerate() {
                let hz = hz(48.0 + (chord.root + n) as f32);
                let pan = i as f32 * 0.4 - 0.5;
                self.play(Kind::Pad, hz, 0.16, pan, 4.0 * beat + 0.3);
            }
        }
    }

    /// Steps there are, with room for the last chord.
    fn steps(&self) -> usize {
        (self.music.bars + 3) * STEPS
    }
}

impl Source for Synth {
    fn rate(&self) -> u32 {
        RATE
    }

    fn fill(&mut self, out: &mut [i16]) -> usize {
        let mut done = 0;
        for f in out.as_chunks_mut::<2>().0 {
            while self.step < self.steps() && self.due(self.step) <= self.at {
                self.trigger(self.step);
                self.step += 1;
            }
            if self.step >= self.steps() && self.voices.is_empty() {
                break;
            }
            let (mut dry, mut wet) = ([0.0f32; 2], [0.0f32; 2]);
            let noise = &mut self.noise;
            self.voices.retain_mut(|v| {
                let Some(x) = v.next(noise) else { return false };
                let sides = [x * (1.0 - v.pan.max(0.0)), x * (1.0 + v.pan.min(0.0))];
                for i in 0..2 {
                    dry[i] += sides[i];
                    wet[i] += sides[i] * v.wet;
                }
                true
            });
            // The echo comes back on the other side.
            let back = self.echo[self.echo_at];
            self.echo[self.echo_at] = [wet[1] + back[1] * 0.4, wet[0] + back[0] * 0.4];
            self.echo_at = (self.echo_at + 1) % self.echo.len();
            for i in 0..2 {
                f[i] = ((dry[i] + back[i]).tanh() * 30_000.0) as i16;
            }
            self.at += 1;
            done += 2;
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(m: Music) -> Vec<i16> {
        let mut s = Synth::new(m);
        let (mut v, mut b) = (Vec::new(), [0; 4096]);
        loop {
            let n = s.fill(&mut b);
            v.extend_from_slice(&b[..n]);
            if n < b.len() {
                return v;
            }
        }
    }

    #[test]
    fn chords() {
        let c = Chord::parse("Bbmaj7").unwrap();
        assert_eq!((c.root, &c.notes[..]), (10, &[0, 4, 7, 11][..]));
        assert_eq!(Chord::parse("Cb").unwrap().root, 11);
        assert_eq!(c.note(b'8'), Some(22));
        assert_eq!(c.note(b'.'), None);
        assert!(Chord::parse("H").is_none() && Chord::parse("Cfoo").is_none());
    }

    #[test]
    fn clicks_land_on_the_beat() {
        let v = all(Music { bpm: 120.0, click: true, bars: 2, ..Music::default() });
        // Loud right after each beat, quiet right before the next.
        for beat in 0..12 {
            let at = beat * RATE as usize / 2 * 2;
            let peak = |r: std::ops::Range<usize>| v[r].iter().map(|s| s.unsigned_abs()).max();
            assert!(peak(at..at + 2000) > Some(5000), "beat {beat}");
            assert!(peak(at + 30_000..at + 40_000) < Some(50), "beat {beat}");
        }
    }

    #[test]
    fn strange_music_is_harmless() {
        let m = Music {
            bpm: 400.0,
            chords: vec![Chord::parse("C").unwrap()],
            kick: vec!["XXXXXXXXXXXXXXXXXXXXXXXX".into(), String::new()],
            arp: vec!["1".repeat(16), "é?".into()],
            lead: vec!["9".repeat(16)],
            pad: true,
            bars: 40,
            ..Music::default()
        };
        assert!(all(m).len() > RATE as usize);
        assert!(!all(Music { bpm: 100.0, ..Music::default() }).is_empty());
    }
}
