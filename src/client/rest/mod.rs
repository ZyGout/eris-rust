//! The REST methods of the client (Eris's `Client` methods that call the API), grouped by
//! domain, with their option types.
//!
//! Every method keeps Eris's name in `snake_case`, takes typed ids, and takes one options
//! struct where Eris takes an options object; the struct is named after its `index.d.ts`
//! interface and its fields after Eris's options. Bodies carry only Discord's keys.

use serde_json::{Map, Value};

use crate::client::Client;
use crate::error::{Error, Result};
use crate::id::ApplicationId;
use crate::rest::{RequestFiles, RestRequest};

pub mod applications;
pub mod auto_moderation;
pub mod channels;
pub mod commands;
pub mod community;
pub mod emojis;
pub mod guilds;
pub mod interactions;
pub mod invites;
pub mod lobbies;
pub mod members;
pub mod message_history;
pub mod messages;
pub mod monetization;
pub mod roles;
pub mod scheduled_events;
pub mod soundboard;
pub mod threads;
pub mod users;
pub mod webhooks;

pub use applications::*;
pub use auto_moderation::*;
pub use channels::*;
pub use commands::*;
pub use community::*;
pub use emojis::*;
pub use guilds::*;
pub use interactions::*;
pub use invites::*;
pub use lobbies::*;
pub use members::*;
pub use message_history::*;
pub use messages::*;
pub use monetization::*;
pub use roles::*;
pub use scheduled_events::*;
pub use soundboard::*;
pub use threads::*;
pub use users::*;
pub use webhooks::*;

/// A REST call being prepared (authorized by default).
pub(crate) struct Call<'a> {
    client: &'a Client,
    request: RestRequest,
}

impl Client {
    /// An authorized call to an endpoint.
    pub(crate) fn call(&self, method: &str, url: String) -> Call<'_> {
        Call {
            client: self,
            request: RestRequest::new(method, url).auth(true),
        }
    }

    /// Fails unless the client is in REST mode (`Eris REST mode is not enabled`).
    pub(crate) fn require_rest_mode(&self) -> Result<()> {
        if self.inner.options.rest_mode {
            Ok(())
        } else {
            Err(Error::Invalid("Eris REST mode is not enabled".to_string()))
        }
    }

    /// The id of the bot's application, known once the client is ready (Eris's
    /// `this.application.id`).
    pub(crate) fn application_id(&self) -> Result<ApplicationId> {
        self.inner
            .application_id
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ok_or_else(|| Error::Invalid("The application is not known before the client is ready".to_string()))
    }
}

impl Call<'_> {
    /// Sets the payload.
    pub(crate) fn body(mut self, body: Value) -> Self {
        self.request.body = Some(body);
        self
    }

    /// Adds the audit log reason to the payload (Eris always sends `{ reason }`, so a body is
    /// created even without one).
    pub(crate) fn reason(mut self, reason: Option<&str>) -> Self {
        let body = self.request.body.get_or_insert_with(|| Value::Object(Map::new()));
        if let (Some(obj), Some(reason)) = (body.as_object_mut(), reason) {
            obj.insert("reason".to_string(), Value::String(reason.to_string()));
        }
        self
    }

    /// Sets the files.
    pub(crate) fn files(mut self, files: Option<RequestFiles>) -> Self {
        self.request.file = files;
        self
    }

    /// Sends no `Authorization` header.
    pub(crate) fn no_auth(mut self) -> Self {
        self.request.auth = false;
        self
    }

    /// Sends the body as is, a `reason` key included.
    pub(crate) fn raw_body(mut self) -> Self {
        self.request.options.raw_body = true;
        self
    }

    /// Adds a header.
    pub(crate) fn header(mut self, name: &str, value: &str) -> Self {
        self.request.options.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Sets the rate limit route.
    pub(crate) fn route(mut self, route: &str) -> Self {
        self.request.route = Some(route.to_string());
        self
    }

    /// Sends the request and returns the answer.
    pub(crate) async fn send(self) -> Result<Value> {
        self.client.request_handler().request(self.request).await
    }

    /// Sends the request and drops the answer.
    pub(crate) async fn done(self) -> Result<()> {
        self.send().await.map(drop)
    }
}

/// Reads an answer as a type.
pub(crate) fn read<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(Error::Json)
}

/// The elements of an array answer (an empty list for anything else).
pub(crate) fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

#[cfg(test)]
pub(crate) mod test_support {
    use crate::client::Client;
    use crate::id::ApplicationId;
    use crate::test_util::{MockServer, client_for};

    /// A mock server and a client sending to it, whose application id is 7.
    pub(crate) async fn mock() -> (MockServer, Client) {
        let server = MockServer::start().await;
        let client = client_for(&server);
        *client.inner.application_id.write().unwrap() = Some(ApplicationId::new(7));
        (server, client)
    }

    /// A mock server and a client in REST mode sending to it.
    pub(crate) async fn rest_mode() -> (MockServer, Client) {
        let server = MockServer::start().await;
        let options = crate::client::ClientOptions {
            rest_mode: true,
            rest: crate::rest::RestOptions {
                domain: server.domain(),
                ..Default::default()
            },
            ..Default::default()
        };
        let client = Client::new("Bot t", options).unwrap();
        (server, client)
    }
}
