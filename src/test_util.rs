//! Helpers of the unit tests.

use crate::client::{Client, ClientOptions};

/// A client with the default options.
pub(crate) fn client() -> Client {
    Client::new("Bot test-token", ClientOptions::default()).expect("default options are valid")
}
