//! # eris-rust
//!
//! A Discord library for Rust, ported from [Eris](https://github.com/abalabahaha/eris):
//! one client that combines the REST API, the gateway (with sharding) and a shared cache,
//! with interactions, a prefix command framework and voice (DAVE included) behind cargo
//! features.
//!
//! The port is built milestone by milestone; `PLAN.md` at the root of the repository lists
//! them, and `cargo xtask parity` reports what remains against the Eris inventory.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[macro_use]
mod macros;

pub mod client;
#[cfg(feature = "command")]
pub mod command;
pub mod constants;
pub mod error;
pub mod errors;
pub mod events;
pub mod gateway;
pub mod id;
pub mod rest;
pub mod structures;
pub mod types;
pub mod util;
#[cfg(feature = "voice")]
pub mod voice;

#[cfg(test)]
pub(crate) mod test_util;

pub use client::{Client, ClientOptions};
#[cfg(feature = "command")]
pub use command::{Command, CommandClient};
pub use error::{Error, Result};

/// The version of this crate (Eris's `VERSION`, also sent in the `User-Agent` header).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
