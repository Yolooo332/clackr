//! Text supplied by the user.

use super::{Ctx, Hud, Info, Mode, Start, word_hud};
use crate::content::clean;
use crate::engine::{Session, Target};
use std::time::Instant;

pub const INFO: Info = Info {
    id: "custom",
    help: "your own text: a file, stdin (-) or a paste",
    amounts: &[],
    ranked: false,
    make: || Box::new(Custom),
};

/// Longest text used, in characters.
const MAX: usize = 100_000;

struct Custom;

impl Mode for Custom {
    fn start(&mut self, Ctx { cfg, text, .. }: Ctx) -> Result<Start, String> {
        let text = text.ok_or(if cfg!(windows) {
            // Pasted text arrives as ordinary keys there.
            "run: clackr custom FILE"
        } else {
            "paste some text, or run: clackr custom FILE"
        })?;
        let text: String = text.chars().take(MAX).collect();
        let target = Target::prose(&clean(&text));
        if target.is_empty() {
            return Err("that text is empty".into());
        }
        Ok(Start { session: Session::new(target, cfg.rules(), false), source: None })
    }

    fn hud(&self, s: &Session, _now: Instant) -> Hud {
        word_hud(s)
    }
}
