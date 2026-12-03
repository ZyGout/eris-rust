//! Guides: how to build a bot with this crate, topic by topic. They follow the guides of Eris,
//! rewritten for Rust, and their code is compiled with the crate's tests.
//!
//! 1. [Getting started](getting_started): create the application, add the crate and run a
//!    first bot.
//! 2. [Events and intents](events_and_intents): the event stream and the intents it needs.
//! 3. [Sending messages](sending_messages): text, embeds, files, replies, mentions and polls.
//! 4. [Slash commands](slash_commands): register application commands and answer them.
//! 5. [Components and modals](components_and_modals): buttons, select menus, modals and
//!    components V2 messages.
//! 6. [Prefix commands](prefix_commands): text commands with the `command` feature.
//! 7. [Sharding](sharding): split a large bot across shards and processes.
//! 8. [Voice](voice): join voice channels, play and receive audio, with the `voice` feature.
//! 9. [Errors and rate limits](errors_and_rate_limits): what fails, and what the client
//!    retries for you.
//! 10. [Lobbies and the Social SDK](lobbies_and_social_sdk): game lobbies and provisional
//!     accounts.
//! 11. [OAuth2 clients](oauth2): call the API on behalf of a user.
//! 12. [Migrating from Eris](migrating_from_eris): the same bot in JavaScript and in Rust, and
//!     what changed since Eris 0.18.
//!
//! The [`examples`](https://github.com/ZyGout/eris-rust/tree/main/examples) folder of the
//! repository holds a complete bot for each of Eris's examples.
//!
//! The voice and prefix command guides need their cargo feature: without it, their page only
//! says so. Build the documentation with `cargo doc --all-features --open` to read them all.

#[doc = include_str!("../docs/guides/getting-started.md")]
pub mod getting_started {}

#[doc = include_str!("../docs/guides/events-and-intents.md")]
pub mod events_and_intents {}

#[doc = include_str!("../docs/guides/sending-messages.md")]
pub mod sending_messages {}

#[doc = include_str!("../docs/guides/slash-commands.md")]
pub mod slash_commands {}

#[doc = include_str!("../docs/guides/components-and-modals.md")]
pub mod components_and_modals {}

// A guide that needs a feature always has a page, so the links to it resolve with any feature set;
// its content (and its doctests) come with the feature.
#[cfg_attr(feature = "command", doc = include_str!("../docs/guides/prefix-commands.md"))]
#[cfg_attr(
    not(feature = "command"),
    doc = "# Prefix commands\n\nThis guide needs the `command` cargo feature: build the documentation with \
           `cargo doc --features command` (or `--all-features`) to read it."
)]
pub mod prefix_commands {}

#[doc = include_str!("../docs/guides/sharding.md")]
pub mod sharding {}

#[cfg_attr(feature = "voice", doc = include_str!("../docs/guides/voice.md"))]
#[cfg_attr(
    not(feature = "voice"),
    doc = "# Voice\n\nThis guide needs the `voice` cargo feature: build the documentation with \
           `cargo doc --features voice` (or `--all-features`) to read it."
)]
pub mod voice {}

#[doc = include_str!("../docs/guides/errors-and-rate-limits.md")]
pub mod errors_and_rate_limits {}

#[doc = include_str!("../docs/guides/lobbies-and-social-sdk.md")]
pub mod lobbies_and_social_sdk {}

#[doc = include_str!("../docs/guides/oauth2.md")]
pub mod oauth2 {}

#[doc = include_str!("../docs/guides/migrating-from-eris.md")]
pub mod migrating_from_eris {}
