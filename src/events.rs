//! Client events. Each Eris event becomes a variant of [`Event`]; the gateway milestone adds
//! the dispatch events, this module starts with the diagnostic ones the structures emit.

use serde_json::Value;

use crate::error::Error;
use crate::rest::request_handler::RequestFiles;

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
    /// The REST handler received an answer (Eris's `rawREST`).
    RawRest(Box<RawRestEvent>),
    /// An error that did not stop the client (Eris's `error`).
    Error {
        /// The error.
        error: Error,
        /// The shard it comes from.
        shard_id: Option<u32>,
    },
}

/// A REST answer (Eris's `rawREST` payload).
#[derive(Debug, Clone)]
pub struct RawRestEvent {
    /// Uppercase HTTP method.
    pub method: String,
    /// URL of the endpoint.
    pub url: String,
    /// Whether the request carried the token.
    pub auth: bool,
    /// The payload.
    pub body: Option<Value>,
    /// The uploaded files.
    pub file: Option<RequestFiles>,
    /// The rate limit route.
    pub route: String,
    /// Whether the request was prioritized in its queue.
    pub short: bool,
    /// HTTP status of the answer (Eris passes the whole response object).
    pub status: u16,
    /// Headers of the answer.
    pub headers: Vec<(String, String)>,
    /// Time from sending to the answer's headers, in milliseconds.
    pub latency: i64,
}
