//! The typing engine. Pure: no IO, no terminal types, and no allocation per key.

pub mod session;
pub mod stats;
pub mod target;

pub use session::{Difficulty, Fail, Key, Outcome, Rules, Session, StopOnError};
pub use stats::{Sample, Summary};
pub use target::{Class, Sep, Target, Word};
