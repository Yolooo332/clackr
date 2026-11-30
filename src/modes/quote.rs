//! A passage from a book.

use super::{Ctx, Info, Mode, Start};
use crate::content::quotes;
use crate::engine::{Session, Target};

pub const INFO: Info = Info {
    id: "quote",
    help: "a passage from a book",
    amounts: &["quote_length"],
    ranked: true,
    make: || Box::new(Quote),
};

struct Quote;

impl Mode for Quote {
    fn start(&mut self, Ctx { cfg, rng, .. }: Ctx) -> Result<Start, String> {
        let q = quotes::pick(cfg.quote_length, rng).ok_or("no quotes of that length")?;
        Ok(Start {
            session: Session::new(Target::prose(q.text), cfg.rules(), false),
            source: Some(format!("{}, {}", q.author, q.title)),
        })
    }
}
