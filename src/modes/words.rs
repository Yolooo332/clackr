//! A fixed number of random words.

use super::{Ctx, Hud, Info, Mode, Start, word_hud};
use crate::content::words::Generator;
use crate::engine::{Sep, Session, Target};
use std::time::Instant;

pub const INFO: Info = Info {
    id: "words",
    help: "a fixed number of words",
    amounts: &["words"],
    ranked: true,
    make: || Box::new(Words),
};

struct Words;

impl Mode for Words {
    fn start(&mut self, Ctx { cfg, rng, .. }: Ctx) -> Result<Start, String> {
        let mut g = Generator::new(cfg)?;
        let (mut target, mut buf) = (Target::new(), String::new());
        for _ in 0..cfg.words.min(10_000) {
            g.next(rng, &mut buf);
            target.push(&buf, 0, Sep::Space);
        }
        Ok(Start { session: Session::new(target, cfg.rules(), false), source: None })
    }

    fn hud(&self, s: &Session, _now: Instant) -> Hud {
        word_hud(s)
    }
}
