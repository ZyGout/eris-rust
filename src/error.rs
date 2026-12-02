//! The error type of the library.

use std::fmt;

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
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Invalid(message) => f.write_str(message),
            Error::ClientDropped => f.write_str("the client behind this structure is gone"),
            Error::Json(e) => write!(f, "JSON error: {e}"),
            Error::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Json(e) => Some(e),
            Error::Io(e) => Some(e),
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
