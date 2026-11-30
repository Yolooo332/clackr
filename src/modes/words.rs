//! A fixed number of random words.

use super::{Ctx, Info, Mode, Start};
use crate::content::words::Generator;
use crate::engine::{Sep, Session, Target};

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
        Ok(Start::new(Session::new(target, cfg.rules(), false)))
    }
}
