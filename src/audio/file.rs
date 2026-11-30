//! Sound files: MP3 and WAV.

use super::Source;
use nanomp3_core::{Decoder, MAX_SAMPLES_PER_FRAME};
use std::path::Path;

/// Biggest file that is read.
const MAX: u64 = 128 << 20;

pub fn open(path: &Path) -> Result<Box<dyn Source>, String> {
    let name = || path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let fail = |why: &str| format!("{}: {why}", name());
    let size = std::fs::metadata(path).map_err(|e| fail(&e.to_string()))?.len();
    if size > MAX {
        return Err(fail("too big"));
    }
    let data = std::fs::read(path).map_err(|e| fail(&e.to_string()))?;
    match path.extension().and_then(|e| e.to_str()) {
        Some("wav") => Wav::new(data)
            .map(|w| Box::new(w) as _)
            .ok_or_else(|| fail("not a WAV file that can be played")),
        _ => Mp3::new(data)
            .map(|m| Box::new(m) as _)
            .ok_or_else(|| fail("not an MP3 file that can be played")),
    }
}

struct Mp3 {
    data: Vec<u8>,
    at: usize,
    decoder: Box<Decoder>,
    rate: u32,
    /// Decoded, as stereo, and how much of it is used.
    pcm: Vec<i16>,
    used: usize,
}

impl Mp3 {
    fn new(data: Vec<u8>) -> Option<Self> {
        let at = after_id3(&data);
        let mut m = Self {
            data,
            at,
            decoder: Box::new(Decoder::new()),
            rate: 0,
            pcm: Vec::with_capacity(MAX_SAMPLES_PER_FRAME),
            used: 0,
        };
        // The first frame tells the rate.
        (m.decode() && (8000..=96_000).contains(&m.rate)).then_some(m)
    }

    /// Decode the next frame. False at the end.
    fn decode(&mut self) -> bool {
        let mut b = [0i16; MAX_SAMPLES_PER_FRAME];
        while self.at < self.data.len() {
            let (n, r) = self.decoder.decode(&self.data[self.at..], &mut b);
            self.at += n;
            match r {
                Ok(i) if i.samples_produced > 0 => {
                    // The stream has one rate; a file that changes it is odd.
                    if self.rate == 0 {
                        self.rate = i.sample_rate;
                    }
                    let ch = i.channels.num() as usize;
                    self.pcm.clear();
                    self.used = 0;
                    for f in b[..i.samples_produced * ch].chunks(ch) {
                        self.pcm.extend([f[0], f[ch - 1]]);
                    }
                    return true;
                }
                _ if n == 0 => return false,
                _ => {}
            }
        }
        false
    }
}

/// Where the sound begins. Pictures in tags can look like frames.
fn after_id3(d: &[u8]) -> usize {
    match d.first_chunk::<10>() {
        Some([b'I', b'D', b'3', _, _, flags, a, b, c, e]) if (a | b | c | e) & 0x80 == 0 => {
            let n = [a, b, c, e].iter().fold(0usize, |n, x| n << 7 | **x as usize);
            let footer = if flags & 0x10 != 0 { 10 } else { 0 };
            (10 + n + footer).min(d.len())
        }
        _ => 0,
    }
}

impl Source for Mp3 {
    fn rate(&self) -> u32 {
        self.rate
    }

    fn fill(&mut self, out: &mut [i16]) -> usize {
        let mut done = 0;
        while done < out.len() {
            if self.used == self.pcm.len() && !self.decode() {
                break;
            }
            let n = (out.len() - done).min(self.pcm.len() - self.used);
            out[done..done + n].copy_from_slice(&self.pcm[self.used..self.used + n]);
            done += n;
            self.used += n;
        }
        done
    }
}

struct Wav {
    data: Vec<u8>,
    at: usize,
    end: usize,
    rate: u32,
    channels: usize,
    /// Bytes per sample; 4 is floating point.
    width: usize,
}

impl Wav {
    fn new(data: Vec<u8>) -> Option<Self> {
        if data.get(..4)? != b"RIFF" || data.get(8..12)? != b"WAVE" {
            return None;
        }
        let u16_at = |i: usize| Some(u16::from_le_bytes(data.get(i..i + 2)?.try_into().ok()?));
        let u32_at = |i: usize| Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?));
        let (mut at, mut format) = (12usize, None);
        loop {
            let (id, len) = (data.get(at..at + 4)?, u32_at(at + 4)? as usize);
            let body = at + 8;
            match id {
                b"fmt " => {
                    let mut kind = u16_at(body)?;
                    if kind == 0xFFFE {
                        kind = u16_at(body + 24)?;
                    }
                    format = Some((kind, u16_at(body + 2)?, u32_at(body + 4)?, u16_at(body + 14)?));
                }
                b"data" => {
                    let (kind, channels, rate, bits) = format?;
                    let ok = matches!((kind, bits), (1, 16) | (1, 24) | (3, 32))
                        && (1..=8).contains(&channels)
                        && (8000..=192_000).contains(&rate);
                    let end = body.checked_add(len)?.min(data.len());
                    let (channels, width) = (channels as usize, bits as usize / 8);
                    return ok.then_some(Self { data, at: body, end, rate, channels, width });
                }
                _ => {}
            }
            at = body.checked_add(len)?.checked_add(len & 1)?;
        }
    }

    fn sample(&self, i: usize) -> i16 {
        let b = &self.data[i..i + self.width];
        match self.width {
            4 => (f32::from_le_bytes([b[0], b[1], b[2], b[3]]) * 32767.0) as i16,
            // The high bytes are enough.
            n => i16::from_le_bytes([b[n - 2], b[n - 1]]),
        }
    }
}

impl Source for Wav {
    fn rate(&self) -> u32 {
        self.rate
    }

    fn fill(&mut self, out: &mut [i16]) -> usize {
        let step = self.channels * self.width;
        let mut done = 0;
        for f in out.as_chunks_mut::<2>().0 {
            if self.at + step > self.end {
                break;
            }
            f[0] = self.sample(self.at);
            f[1] = if self.channels > 1 { self.sample(self.at + self.width) } else { f[0] };
            self.at += step;
            done += 2;
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(kind: u16, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut v = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x10\0\0\0".to_vec();
        for x in [kind, channels] {
            v.extend(x.to_le_bytes());
        }
        v.extend(8000u32.to_le_bytes());
        v.extend([0; 6]);
        v.extend(bits.to_le_bytes());
        v.extend(b"data");
        v.extend((data.len() as u32).to_le_bytes());
        v.extend(data);
        v
    }

    #[test]
    fn wav_kinds() {
        let mut out = [9i16; 6];
        let mut w = Wav::new(wav(1, 1, 16, &[1, 0, 2, 0])).unwrap();
        assert_eq!((w.rate(), w.fill(&mut out), &out[..4]), (8000, 4, &[1, 1, 2, 2][..]));
        assert_eq!(w.fill(&mut out), 0);
        let mut w = Wav::new(wav(1, 2, 24, &[0, 1, 0, 0, 2, 0])).unwrap();
        assert_eq!((w.fill(&mut out), &out[..2]), (2, &[1, 2][..]));
        let mut w = Wav::new(wav(3, 1, 32, &1.0f32.to_le_bytes())).unwrap();
        assert_eq!((w.fill(&mut out), out[0]), (2, 32767));
    }

    #[test]
    fn damaged_files_are_refused_or_cut_short() {
        assert!(Wav::new(b"RIFF".to_vec()).is_none());
        assert!(Wav::new(wav(1, 0, 16, &[])).is_none());
        assert!(Wav::new(wav(7, 1, 8, &[0])).is_none());
        let whole = wav(1, 2, 16, &[1; 64]);
        for n in 0..whole.len() {
            if let Some(mut w) = Wav::new(whole[..n].to_vec()) {
                assert!(w.fill(&mut [0; 100]) <= 32);
            }
        }
        assert!(Mp3::new(Vec::new()).is_none());
        assert!(Mp3::new(vec![0xFF; 5000]).is_none());
        assert!(Mp3::new(b"ID3\x04\0\0\x7f\x7f\x7f\x7f".to_vec()).is_none());
        let mut rng = fastrand::Rng::with_seed(1);
        for _ in 0..200 {
            let noise: Vec<u8> = (0..3000).map(|_| rng.u8(..)).collect();
            if let Some(mut m) = Mp3::new(noise) {
                while m.fill(&mut [0; 4096]) == 4096 {}
            }
        }
    }
}
