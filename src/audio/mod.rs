//! Plays one thing at a time on its own thread, and tells how far it has got.
//!
//! Each system's own audio service is used directly, and only once there is
//! something to play.

#[cfg(feature = "sound")]
pub mod file;
pub mod synth;
#[cfg(all(feature = "sound", target_os = "macos"))]
#[path = "macos.rs"]
mod system;
#[cfg(all(feature = "sound", target_os = "linux"))]
#[path = "linux.rs"]
mod system;
#[cfg(all(feature = "sound", windows))]
#[path = "windows.rs"]
mod system;

#[cfg(not(all(feature = "sound", any(target_os = "macos", target_os = "linux", windows))))]
mod system {
    pub fn play(_: super::Feed, _: &super::Shared) -> Result<(), String> {
        Err("built without sound".into())
    }
}

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Stereo sound, both channels in turn.
pub trait Source: Send {
    fn rate(&self) -> u32;
    /// Fill `out` and return how much of it. Less than all means the end.
    fn fill(&mut self, out: &mut [i16]) -> usize;
}

#[derive(Default)]
pub struct Shared {
    stop: AtomicBool,
    /// When the sound that is heard now began.
    began: Mutex<Option<Instant>>,
    problem: Mutex<Option<String>>,
}

impl Shared {
    #[allow(dead_code)]
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The sound heard at `at` is this far in.
    #[allow(dead_code)]
    fn heard(&self, at: Instant, pos: Duration) {
        let Some(new) = at.checked_sub(pos) else { return };
        let Ok(mut began) = self.began.lock() else { return };
        *began = Some(match *began {
            // Reports jitter, so small differences are only leaned towards.
            Some(old) => {
                let (gap, late) = if new > old { (new - old, true) } else { (old - new, false) };
                match (gap > JUMP, late) {
                    (true, _) => new,
                    (false, true) => old + gap / 8,
                    (false, false) => old.checked_sub(gap / 8).unwrap_or(old),
                }
            }
            None => new,
        });
    }
}

/// A difference this big is a gap in the sound, not jitter.
const JUMP: Duration = Duration::from_millis(60);

/// What the system takes sound from. Silent after the end, and fades out when
/// stopped.
pub struct Feed {
    source: Box<dyn Source>,
    shared: Arc<Shared>,
    volume: f32,
    /// Fades to 0.
    level: f32,
}

#[allow(dead_code)]
impl Feed {
    fn rate(&self) -> u32 {
        self.source.rate()
    }

    fn fill(&mut self, out: &mut [i16]) {
        let n = self.source.fill(out).min(out.len());
        out[n..].fill(0);
        let fade = if self.shared.stopping() {
            1.0 / (self.rate() as f32 * FADE.as_secs_f32())
        } else {
            0.0
        };
        for frame in out.chunks_mut(2) {
            self.level = (self.level - fade).max(0.0);
            for s in frame {
                *s = (*s as f32 * self.volume * self.level) as i16;
            }
        }
    }
}

const FADE: Duration = Duration::from_millis(150);

pub struct Player {
    shared: Arc<Shared>,
}

impl Player {
    /// `volume` is 0 to 100.
    pub fn start(source: Box<dyn Source>, volume: u32) -> Self {
        let shared = Arc::new(Shared::default());
        let (theirs, stop) = (shared.clone(), shared.clone());
        // Loudness is heard roughly as the square.
        let volume = (volume.min(100) as f32 / 100.0).powi(2);
        let feed = Feed { source, shared: theirs.clone(), volume, level: 1.0 };
        let run = move || {
            if let Err(e) = system::play(feed, &theirs)
                && let Ok(mut p) = theirs.problem.lock()
            {
                *p = Some(e);
            }
        };
        if std::thread::Builder::new().name("audio".into()).spawn(run).is_err()
            && let Ok(mut p) = stop.problem.lock()
        {
            *p = Some("no thread for sound".into());
        }
        Self { shared }
    }

    /// Seconds into the sound that is heard at `now`, once there is any.
    pub fn position(&self, now: Instant) -> Option<f64> {
        let began = (*self.shared.began.lock().ok()?)?;
        Some(match now.checked_duration_since(began) {
            Some(d) => d.as_secs_f64(),
            None => -(began - now).as_secs_f64(),
        })
    }

    /// Why there is no sound.
    pub fn problem(&self) -> Option<String> {
        self.shared.problem.lock().ok()?.clone()
    }

    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Open a sound file by its extension.
pub fn open(path: &Path) -> Result<Box<dyn Source>, String> {
    #[cfg(feature = "sound")]
    return file::open(path);
    #[cfg(not(feature = "sound"))]
    Err(format!("{}: built without sound", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Ones(usize);
    impl Source for Ones {
        fn rate(&self) -> u32 {
            1000
        }
        fn fill(&mut self, out: &mut [i16]) -> usize {
            let n = self.0.min(out.len());
            out[..n].fill(1000);
            self.0 -= n;
            n
        }
    }

    #[test]
    fn silent_after_the_end_and_fades_when_stopped() {
        let shared = Arc::new(Shared::default());
        let mut f =
            Feed { source: Box::new(Ones(300)), shared: shared.clone(), volume: 1.0, level: 1.0 };
        let mut b = [7; 200];
        f.fill(&mut b);
        assert_eq!(b, [1000; 200]);
        shared.stop.store(true, Ordering::Relaxed);
        f.fill(&mut b);
        assert!(b[0] < 1000 && b[98] < b[0] && b[98] > 0 && b[100..] == [0; 100], "{b:?}");
        for _ in 0..3 {
            f.fill(&mut b);
        }
        assert_eq!(f.level, 0.0);
    }

    #[test]
    fn the_clock_ignores_jitter_but_follows_gaps() {
        let s = Shared::default();
        let t = Instant::now() + Duration::from_secs(10);
        let ms = Duration::from_millis;
        s.heard(t, ms(1000));
        let p = Player { shared: Arc::new(s) };
        assert_eq!(p.position(t), Some(1.0));
        p.shared.heard(t + ms(100), ms(1108));
        let near = p.position(t + ms(100)).unwrap();
        assert!((near - 1.101).abs() < 1e-6, "{near}");
        p.shared.heard(t + ms(200), ms(900));
        assert_eq!(p.position(t + ms(200)), Some(0.9));
    }
}
