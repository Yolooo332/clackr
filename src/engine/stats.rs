//! Speed, accuracy and consistency.

use super::session::Fail;
use std::time::Duration;

/// One counted key press.
#[derive(Clone, Copy, Debug)]
pub struct KeyRec {
    pub at_ms: u32,
    pub ok: bool,
    /// The character that was due.
    pub want: char,
}

/// One second of a test.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    /// Speed within this second, all keys.
    pub raw: f64,
    /// Average speed from the start, correct keys only.
    pub wpm: f64,
    pub errors: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub elapsed: Duration,
    pub wpm: f64,
    pub raw: f64,
    pub accuracy: f64,
    /// 0 to 100; 100 is a perfectly even pace.
    pub consistency: f64,
    /// Characters that counted towards speed.
    pub chars: u32,
    pub presses: u32,
    pub errors: u32,
    pub samples: Vec<Sample>,
    /// Characters missed most often, worst first.
    pub missed_keys: Vec<(char, u32)>,
    pub missed_words: Vec<usize>,
    pub failed: Option<Fail>,
}

pub struct Input<'a> {
    pub elapsed: Duration,
    pub good: u32,
    pub all: u32,
    pub accuracy: f64,
    pub presses: u32,
    pub hits: u32,
    pub keys: &'a [KeyRec],
    pub missed_words: Vec<usize>,
    pub failed: Option<Fail>,
}

/// Standard words (five characters) per minute.
pub fn per_minute(chars: u32, elapsed: Duration) -> f64 {
    let secs = elapsed.as_secs_f64();
    if secs <= 0.0 { 0.0 } else { chars as f64 * 12.0 / secs }
}

pub fn summarize(i: Input) -> Summary {
    let samples = sample(i.keys, i.elapsed);
    let raws: Vec<f64> = samples.iter().map(|s| s.raw).collect();
    Summary {
        elapsed: i.elapsed,
        wpm: per_minute(i.good, i.elapsed),
        raw: per_minute(i.all, i.elapsed),
        accuracy: i.accuracy,
        consistency: consistency(&raws),
        chars: i.good,
        presses: i.presses,
        errors: i.presses - i.hits,
        missed_keys: missed(i.keys),
        samples,
        missed_words: i.missed_words,
        failed: i.failed,
    }
}

fn sample(keys: &[KeyRec], elapsed: Duration) -> Vec<Sample> {
    let secs = elapsed.as_secs_f64();
    if secs <= 0.0 {
        return Vec::new();
    }
    let n = secs.ceil() as usize;
    let mut raw = vec![0u32; n];
    let mut good = vec![0u32; n];
    for k in keys {
        let s = (k.at_ms as usize / 1000).min(n - 1);
        raw[s] += 1;
        good[s] += u32::from(k.ok);
    }
    let mut out = Vec::with_capacity(n);
    let mut sum = 0;
    for s in 0..n {
        sum += good[s];
        let end = ((s + 1) as f64).min(secs);
        let width = end - s as f64;
        // A sliver at the end would produce a meaningless spike.
        if width < 0.25 && s > 0 {
            let last: &mut Sample = out.last_mut().expect("s > 0");
            last.errors += raw[s] - good[s];
            break;
        }
        out.push(Sample {
            raw: raw[s] as f64 * 12.0 / width,
            wpm: sum as f64 * 12.0 / end,
            errors: raw[s] - good[s],
        });
    }
    out
}

/// Maps the coefficient of variation onto 0 to 100.
pub fn consistency(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    if mean <= 0.0 {
        return 0.0;
    }
    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64;
    100.0 * (1.0 - (var.sqrt() / mean).tanh())
}

fn missed(keys: &[KeyRec]) -> Vec<(char, u32)> {
    let mut v: Vec<(char, u32)> = Vec::new();
    for k in keys.iter().filter(|k| !k.ok) {
        match v.iter_mut().find(|(c, _)| *c == k.want) {
            Some((_, n)) => *n += 1,
            None => v.push((k.want, 1)),
        }
    }
    v.sort_by_key(|(c, n)| (std::cmp::Reverse(*n), *c));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consistency_bounds() {
        assert_eq!(consistency(&[80.0, 80.0, 80.0]), 100.0);
        assert!(consistency(&[10.0, 150.0, 20.0]) < 50.0);
        assert_eq!(consistency(&[]), 0.0);
        assert_eq!(consistency(&[0.0, 0.0]), 0.0);
    }

    #[test]
    fn samples_merge_a_short_tail() {
        let keys: Vec<KeyRec> =
            (0..21).map(|i| KeyRec { at_ms: i * 100, ok: i != 20, want: 'a' }).collect();
        let s = sample(&keys, Duration::from_millis(2050));
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].raw, 120.0);
        assert_eq!(s[1].errors, 1);
    }

    #[test]
    fn missed_keys_are_ranked() {
        let k = |want, ok| KeyRec { at_ms: 0, ok, want };
        let keys = [k('b', false), k('a', false), k('a', false), k('c', true)];
        assert_eq!(missed(&keys), [('a', 2), ('b', 1)]);
    }
}
