//! Data types of Eris's `index.d.ts` that are not classes: objects Eris keeps as Discord sends
//! them (read and written with Discord's `snake_case` keys) and objects Eris converts (written
//! with Eris's `camelCase` keys, as its `toJSON` gives them).

pub mod application;
pub mod application_command;
pub mod auto_moderation;
pub mod channel;
pub mod component;
pub mod guild;
pub mod guild_scheduled_event;
pub mod guild_settings;
pub mod message;
pub mod presence;
pub mod role;
pub mod user;
pub mod webhook;

/// The payload a structure is built from (Eris's `BaseData`: an object with an `id` and any other
/// keys). Constructors read it as JSON.
pub type BaseData = serde_json::Value;

#[cfg(test)]
mod types_tests;
