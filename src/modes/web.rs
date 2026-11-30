//! A paragraph from the internet.

use super::{Ctx, Hud, Info, Mode, Start, word_hud};
use crate::config::{Topic, Value};
use crate::content::quotes;
use crate::content::web::Want;
use crate::engine::{Session, Target};
use std::time::Instant;

pub const INFO: Info = Info {
    id: "web",
    help: "a paragraph from Wikipedia",
    amounts: &["topic", "web_length"],
    ranked: true,
    make: || Box::new(Web { stand_in: false }),
};

struct Web {
    /// Showing a book passage because nothing has been fetched yet.
    stand_in: bool,
}

impl Mode for Web {
    fn start(&mut self, Ctx { cfg, rng, seed, web, .. }: Ctx) -> Result<Start, String> {
        let now = Instant::now();
        web.poll(now);
        let found = web.take(seed, Want::of(cfg), rng);
        if !cfg.offline {
            web.refill(Want::of(cfg), now);
        }
        self.stand_in = found.is_none();
        let (text, source) = match found {
            Some(p) => (p.text, p.credit),
            None => {
                let q = quotes::pick(cfg.web_length, rng).ok_or("no passages of that length")?;
                let what = match cfg.topic {
                    Topic::Random => "from the web".into(),
                    t => format!("about {}", t.show()),
                };
                // Its own line, because titles can be long.
                let credit = format!("{}, {}\nnothing {what} yet", q.author, q.title);
                (q.text.to_string(), credit)
            }
        };
        Ok(Start {
            session: Session::new(Target::prose(&text), cfg.rules(), false),
            source: Some(source),
        })
    }

    fn wants_web(&self) -> bool {
        self.stand_in
    }

    fn hud(&self, s: &Session, _now: Instant) -> Hud {
        word_hud(s)
    }
}
