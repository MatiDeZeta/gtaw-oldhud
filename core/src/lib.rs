//! Everything gtaw-oldhud does: read the settings, attach to the interface, install the old HUD
//! into it, and check every few seconds that it is still there.
//!
//! There is no unsafe code here and there are no dependencies. The only things this crate touches
//! outside itself are four files next to the plugin and a socket to `127.0.0.1`.

#![forbid(unsafe_code)]

pub mod cdp;
pub mod json;
pub mod layout;
pub mod log;
pub mod net;
pub mod payload;
pub mod settings;
mod util;
mod worker;

pub use worker::{run, supervise};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
