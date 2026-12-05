//! # eris-rust
//!
//! A Discord library for Rust, ported from [Eris](https://github.com/abalabahaha/eris) (through
//! its maintained fork [`@zygout/eris`](https://github.com/ZyGout/eris)): one [`Client`] that
//! combines the REST API, the gateway with sharding and a shared cache, with interactions, a
//! prefix command framework and voice (DAVE end-to-end encryption included) behind cargo
//! features.
//!
//! ```rust,no_run
//! use eris_rust::events::Event;
//! use eris_rust::structures::interaction::Interaction;
//! use eris_rust::types::application_command::ApplicationCommandCreateOptions;
//! use eris_rust::{Client, ClientOptions};
//!
//! #[tokio::main]
//! async fn main() -> eris_rust::Result<()> {
//!     let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN");
//!     let client = Client::new(format!("Bot {token}"), ClientOptions::default())?;
//!     let mut events = client.subscribe();
//!     client.connect().await?;
//!
//!     while let Some(event) = events.recv().await {
//!         match &*event {
//!             Event::Ready => {
//!                 // Creating a command that already exists updates it
//!                 let ping = ApplicationCommandCreateOptions {
//!                     name: "ping".into(),
//!                     description: "Check that the bot answers".into(),
//!                     ..ApplicationCommandCreateOptions::default()
//!                 };
//!                 client.create_command(ping).await?;
//!             }
//!             Event::InteractionCreate { interaction } => {
//!                 if let Interaction::Command(command) = &**interaction
//!                     && command.data.name == "ping"
//!                 {
//!                     command.create_message("Pong!", None).await?;
//!                 }
//!             }
//!             Event::Error { error, .. } => eprintln!("{error}"),
//!             _ => {}
//!         }
//!     }
//!     Ok(())
//! }
//! ```
//!
//! ## Where to start
//!
//! - The [`guides`] (built with the documentation): getting started, events and intents,
//!   messages, slash commands, components, voice, sharding, errors, and migrating from Eris.
//! - The [examples](https://github.com/ZyGout/eris-rust/tree/main/examples): Eris's ten
//!   examples, as complete Rust bots.
//! - [`Client`] has one method per Discord route, [`events::Event`] one variant per event, and
//!   [`constants`] the enums and flags of the API.
//!
//! ## Cargo features
//!
//! | Feature | Adds |
//! | --- | --- |
//! | `voice` | Voice connections, playback, receive and DAVE (the `voice` module, see the [guide](guides::voice)). Playing most formats needs FFmpeg on the `PATH`. |
//! | `command` | The prefix command framework (`CommandClient`, see the [guide](guides::prefix_commands)). |
//! | `compression` | zlib-stream compression of the gateway (the `compress` option). |
//!
//! The crate runs on Tokio: use the client inside a Tokio runtime (`#[tokio::main]`), where its
//! shards, timers and rate limits run their tasks. Called from a thread without one, the methods
//! that start a task panic.
//!
//! Every item's documentation names its Eris counterpart. `PLAN.md`, at the root of the
//! repository, records how the port is checked against Eris (`cargo xtask parity`) and every
//! place where it deliberately differs.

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
// Documentation only: built by rustdoc, and compiled by the doctests.
#[cfg(any(doc, doctest))]
pub mod guides;
pub mod id;
pub mod rest;
pub mod structures;
pub mod types;
pub mod util;
#[cfg(feature = "voice")]
pub mod voice;

#[cfg(test)]
pub(crate) mod test_util;

// The code of the README is compiled with the doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

pub use client::{Client, ClientOptions};
#[cfg(feature = "command")]
pub use command::{Command, CommandClient};
pub use error::{Error, Result};

/// The version of this crate (Eris's `VERSION`, also sent in the `User-Agent` header).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
