//! Drill the words missed in the last test. Reached from the results screen.

use super::{Ctx, Hud, Info, Mode, Start, word_hud};
use crate::engine::{Sep, Session, Target};
use std::time::Instant;

pub const INFO: Info = Info {
    id: "practice",
    help: "words you missed",
    amounts: &[],
    ranked: false,
    make: || Box::new(Practice),
};

const ROUNDS: usize = 4;

struct Practice;

impl Mode for Practice {
    fn start(&mut self, Ctx { cfg, rng, text, .. }: Ctx) -> Result<Start, String> {
        let mut words: Vec<&str> = text.unwrap_or_default().split_whitespace().collect();
        if words.is_empty() {
            return Err("nothing to practice".into());
        }
        let mut target = Target::new();
        for _ in 0..ROUNDS {
            rng.shuffle(&mut words);
            for w in &words {
                target.push(w, 0, Sep::Space);
            }
        }
        Ok(Start { session: Session::new(target, cfg.rules(), false), source: None })
    }

    fn hud(&self, s: &Session, _now: Instant) -> Hud {
        word_hud(s)
    }
}
