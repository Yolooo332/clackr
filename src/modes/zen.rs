//! Type anything. Nothing is wrong.

use super::{Ctx, Hud, Info, Mode, Start};
use crate::engine::Session;
use std::time::Instant;

pub const INFO: Info = Info {
    id: "zen",
    help: "type anything you like; esc to finish",
    amounts: &[],
    ranked: false,
    make: || Box::new(Zen),
};

struct Zen;

impl Mode for Zen {
    fn start(&mut self, _: Ctx) -> Result<Start, String> {
        Ok(Start { session: Session::zen(), source: None })
    }

    fn esc_finishes(&self) -> bool {
        true
    }

    fn hud(&self, s: &Session, _now: Instant) -> Hud {
        let open = usize::from(s.state(s.current()).typed > 0);
        Hud { text: format!("{} words", s.current() + open), progress: 0.0 }
    }
}
