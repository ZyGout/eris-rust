//! Client events. Each Eris event becomes a variant of [`Event`]; the gateway milestone adds
//! the dispatch events, this module starts with the diagnostic ones the structures emit.

use crate::error::Error;

/// An event of the client (Eris's `Client` events).
#[derive(Debug)]
#[non_exhaustive]
pub enum Event {
    /// A warning (Eris's `warn`).
    Warn {
        /// The message.
        message: String,
        /// The shard it comes from.
        shard_id: Option<u32>,
    },
    /// Debug information (Eris's `debug`).
    Debug {
        /// The message.
        message: String,
        /// The shard it comes from.
        shard_id: Option<u32>,
    },
    /// An error that did not stop the client (Eris's `error`).
    Error {
        /// The error.
        error: Error,
        /// The shard it comes from.
        shard_id: Option<u32>,
    },
}
