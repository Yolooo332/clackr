//! Type as much as you can before time runs out.

use super::{Ctx, Hud, Info, Mode, Start};
use crate::content::words::Generator;
use crate::engine::{Outcome, Sep, Session, Target};
use fastrand::Rng;
use std::time::{Duration, Instant};

pub const INFO: Info = Info {
    id: "time",
    help: "as many words as you can before time runs out",
    amounts: &["time"],
    ranked: true,
    make: || Box::new(Time { limit: Duration::ZERO, words: None, buf: String::new() }),
};

/// Keep this many words ahead of the typist.
const AHEAD: usize = 60;
const BATCH: usize = 60;

struct Time {
    limit: Duration,
    words: Option<Generator>,
    buf: String,
}

impl Time {
    fn fill(&mut self, t: &mut Target, rng: &mut Rng) {
        if let Some(g) = &mut self.words {
            for _ in 0..BATCH {
                g.next(rng, &mut self.buf);
                t.push(&self.buf, 0, Sep::Space);
            }
        }
    }
}

impl Mode for Time {
    fn start(&mut self, Ctx { cfg, rng, .. }: Ctx) -> Result<Start, String> {
        self.limit = Duration::from_secs(cfg.time as u64);
        self.words = Some(Generator::new(cfg)?);
        let mut target = Target::new();
        self.fill(&mut target, rng);
        self.fill(&mut target, rng);
        Ok(Start { session: Session::new(target, cfg.rules(), true), source: None })
    }

    fn on_outcome(&mut self, o: Outcome, s: &mut Session, rng: &mut Rng, _now: Instant) {
        if matches!(o, Outcome::Word { .. }) && s.target.len() - s.current() < AHEAD {
            s.extend(|t| self.fill(t, rng));
        }
    }

    fn limit(&self) -> Option<Duration> {
        Some(self.limit)
    }

    fn hud(&self, s: &Session, now: Instant) -> Hud {
        let left = self.limit.saturating_sub(s.elapsed(now));
        Hud {
            text: (left.as_millis().div_ceil(1000)).to_string(),
            progress: 1.0 - left.as_secs_f64() / self.limit.as_secs_f64(),
        }
    }
}
