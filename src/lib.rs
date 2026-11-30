//! clackr: a very fast typing trainer for the terminal.

pub mod app;
#[cfg_attr(not(feature = "sound"), allow(dead_code))]
pub mod audio;
pub mod config;
pub mod content;
pub mod docs;
pub mod engine;
pub mod modes;
pub mod store;
pub mod ui;

pub const NAME: &str = env!("CARGO_PKG_NAME");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
