//! `Lobby`: a lobby of an application (Social SDK).

use serde_json::Value;

use crate::client::Client;
use crate::id::{ApplicationId, LobbyId};
use crate::structures::channel::AnyChannel;
use crate::structures::lobby_member::LobbyMember;
use crate::util::collection::{Collection, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A lobby (Eris's `Lobby`).
    pub struct Lobby {
        /// The id.
        pub id: LobbyId,
        /// The application.
        pub application_id: Option<ApplicationId>,
        /// The linked channel: the cached one, or one built from the payload.
        pub linked_channel: Option<Box<AnyChannel>>,
        /// Members.
        pub members: Collection<LobbyMember>,
        /// Metadata.
        pub metadata: Option<Value>,
        /// Lobby flags (0 when absent).
        pub flags: u64,
        /// Webhook URL overriding the application's event webhook.
        pub override_event_webhooks_url: Option<String>,
    }
    client;
}

display_id!(Lobby);

impl Lobby {
    /// A lobby from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let id: LobbyId = json::id(data, "id").unwrap_or_default();
        let members = Collection::new(None);
        for m in data.get("members").and_then(Value::as_array).into_iter().flatten() {
            members.add(LobbyMember::new(m, client, id), false);
        }
        let linked_channel = json::non_null(data, "linked_channel")
            .filter(|c| json::is_truthy(c))
            .map(|c| {
                Box::new(
                    json::id(c, "id")
                        .and_then(|i| client.get_channel(i))
                        .unwrap_or_else(|| AnyChannel::from_payload(c, client)),
                )
            });
        Self {
            id,
            application_id: json::id(data, "application_id"),
            linked_channel,
            members,
            metadata: json::non_null(data, "metadata").cloned(),
            flags: json::uint(data, "flags").unwrap_or(0),
            override_event_webhooks_url: json::string(data, "override_event_webhooks_url").filter(|s| !s.is_empty()),
            client: client.handle(),
        }
    }
}

impl ToJson for Lobby {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .opt("applicationID", self.application_id.as_ref())
            .put("flags", &self.flags)
            .put_json(
                "linkedChannel",
                self.linked_channel.as_ref().map_or(Value::Null, |c| c.to_json()),
            )
            .put_json("members", self.members.to_json())
            .put("metadata", &self.metadata)
            .put("overrideEventWebhooksURL", &self.override_event_webhooks_url)
            .build()
    }
}
