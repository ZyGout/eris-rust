//! The error type of the library.

use std::fmt;

use crate::errors::{DiscordHttpError, DiscordRestError};

/// Every error the library returns.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A call or a payload the library cannot use; the message is Eris's (for example
    /// `Missing object id`).
    Invalid(String),
    /// The client behind a structure was dropped, or the structure was built without one.
    ClientDropped,
    /// A JSON payload could not be read or written.
    Json(serde_json::Error),
    /// An I/O error.
    Io(std::io::Error),
    /// Discord answered with an HTTP error and no JSON error code (Eris's `DiscordHTTPError`).
    Http(Box<DiscordHttpError>),
    /// Discord answered with a JSON error (Eris's `DiscordRESTError`).
    Rest(Box<DiscordRestError>),
    /// A request took longer than the request timeout; the message is Eris's
    /// (`Request timed out (>15000ms) on GET /users/@me`).
    Timeout(String),
    /// A request could not be sent or its answer was cut off; the message names the cause
    /// (Eris rejects with the socket error, or `Request aborted by server on METHOD url`).
    Request(String),
    /// A gateway error: a close code with Eris's message for it, a lost connection or a refused
    /// gateway command; the message is Eris's (`Authentication failed`,
    /// `Connection timeout`...).
    Gateway(GatewayError),
    /// A voice error: a connection, playback or encoding failure; the message is Eris's (`Voice
    /// connection timeout`, `Already encoding`...).
    Voice(String),
    /// An error raised by the application's own code, such as a command generator, a hook or a
    /// requirement of the command framework (Eris passes on whatever such code throws).
    Custom(Box<dyn std::error::Error + Send + Sync>),
}

impl Error {
    /// An error of the application's own code.
    pub fn custom(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        Error::Custom(error.into())
    }
}

/// A gateway error (Eris's `Error` with its `code` for close codes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayError {
    /// The message.
    pub message: String,
    /// The close code of the WebSocket, when the error comes from one.
    pub code: Option<u16>,
}

impl GatewayError {
    /// An error without close code.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: None,
        }
    }
}

impl fmt::Display for GatewayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GatewayError {}

impl From<GatewayError> for Error {
    fn from(e: GatewayError) -> Self {
        Error::Gateway(e)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Invalid(message) => f.write_str(message),
            Error::ClientDropped => f.write_str("the client behind this structure is gone"),
            Error::Json(e) => write!(f, "JSON error: {e}"),
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::Http(e) => e.fmt(f),
            Error::Rest(e) => e.fmt(f),
            Error::Timeout(message) | Error::Request(message) | Error::Voice(message) => f.write_str(message),
            Error::Gateway(e) => e.fmt(f),
            Error::Custom(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Json(e) => Some(e),
            Error::Io(e) => Some(e),
            Error::Http(e) => Some(e.as_ref()),
            Error::Rest(e) => Some(e.as_ref()),
            Error::Gateway(e) => Some(e),
            Error::Custom(e) => Some(e.as_ref()),
            _ => None,
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// Result with [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;
