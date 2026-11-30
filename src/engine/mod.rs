//! The typing engine. Pure: no IO, no terminal types, and no allocation per key.

pub mod session;
pub mod stats;
pub mod target;

pub use session::{Fail, Key, Outcome, Rules, Session};
pub use stats::Summary;
pub use target::{Class, Sep, Target};
