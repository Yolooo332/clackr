//! Code, line by line.

use super::{Ctx, Hud, Info, Mode, Start, word_hud};
use crate::content::code;
use crate::engine::{Session, Target};
use std::time::Instant;

pub const INFO: Info = Info {
    id: "code",
    help: "code in a language of your choice",
    amounts: &["code_language", "code_snippets"],
    ranked: true,
    make: || Box::new(Code),
};

struct Code;

impl Mode for Code {
    fn start(&mut self, Ctx { cfg, rng, .. }: Ctx) -> Result<Start, String> {
        let p = code::pick(&cfg.code_language, cfg.code_snippets as usize, rng)?;
        let target = Target::code(&p.code, cfg.auto_indent, &p.classes);
        Ok(Start { session: Session::new(target, cfg.rules(), false), source: Some(p.titles) })
    }

    fn lines(&self) -> u16 {
        14
    }

    fn hud(&self, s: &Session, _now: Instant) -> Hud {
        word_hud(s)
    }
}
