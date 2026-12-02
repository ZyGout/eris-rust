//! `LobbyMember`: a member of a lobby.

use serde_json::Value;

use crate::client::Client;
use crate::constants::LobbyMemberFlags;
use crate::id::{LobbyId, UserId};
use crate::util::collection::{Cached, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A member of a lobby (Eris's `LobbyMember`).
    pub struct LobbyMember {
        /// The user.
        pub id: UserId,
        /// The lobby.
        pub lobby_id: LobbyId,
        /// The member's additional name in the lobby.
        pub additional_name: Option<String>,
        /// Lobby member flags (0 when absent).
        pub flags: LobbyMemberFlags,
        /// Metadata.
        pub metadata: Option<Value>,
    }
    client;
}

display_id!(LobbyMember);

impl LobbyMember {
    /// A lobby member from a payload.
    pub fn new(data: &Value, client: &Client, lobby_id: LobbyId) -> Self {
        Self {
            id: json::id(data, "id").unwrap_or_default(),
            lobby_id,
            additional_name: json::string(data, "additional_name"),
            flags: LobbyMemberFlags::from_bits_retain(json::uint(data, "flags").unwrap_or(0)),
            metadata: json::non_null(data, "metadata").cloned(),
            client: client.handle(),
        }
    }
}

impl ToJson for LobbyMember {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .put("additionalName", &self.additional_name)
            .put("flags", &self.flags)
            .put("lobbyID", &self.lobby_id)
            .put("metadata", &self.metadata)
            .build()
    }
}

impl Cached for LobbyMember {
    type Key = UserId;
    const NAME: &'static str = "LobbyMember";
    fn key(&self) -> UserId {
        self.id
    }
}
