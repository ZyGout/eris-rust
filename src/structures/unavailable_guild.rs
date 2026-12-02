//! `UnavailableGuild`: a guild known only by id while unavailable.

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::id::GuildId;
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild known only by id while it is unavailable (Eris's `UnavailableGuild`).
    pub struct UnavailableGuild {
        /// The id.
        pub id: GuildId,
        /// The shard of the guild (Eris keeps the shard object; the port keeps its id).
        pub shard_id: Option<u32>,
        /// Whether the guild is unavailable because of an outage.
        pub unavailable: bool,
    }
    client;
}

display_id!(UnavailableGuild);

impl UnavailableGuild {
    /// An unavailable guild from a payload; its shard comes from the client's guild-shard map.
    pub fn new(data: &Value, client: &Client) -> Self {
        let id = json::id(data, "id").unwrap_or_default();
        Self {
            id,
            shard_id: client.guild_shard_id(id),
            unavailable: json::truthy(data, "unavailable").unwrap_or(false),
            client: client.handle(),
        }
    }
}

impl ToJson for UnavailableGuild {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .put("unavailable", &self.unavailable)
            .build()
    }
}

impl Cached for UnavailableGuild {
    type Key = GuildId;
    const NAME: &'static str = "UnavailableGuild";
    fn key(&self) -> GuildId {
        self.id
    }
}

impl FromPayload for UnavailableGuild {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<GuildId> {
        json::id(data, "id")
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, _: &Client) {
        if let Some(u) = json::truthy(data, "unavailable") {
            self.unavailable = u;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::client;
    use serde_json::json;

    // parity: UnavailableGuild.constructor:shard, UnavailableGuild.constructor:unavailable-bool, UnavailableGuild.toJSON:props
    #[test]
    fn reads_the_shard_and_the_flag() {
        let c = client();
        c.inner.guild_shard_map.insert(GuildId::new(41771983423143937), 3);
        let g = UnavailableGuild::new(&json!({ "id": "41771983423143937", "unavailable": true }), &c);
        assert_eq!(g.shard_id, Some(3));
        assert!(g.unavailable);
        assert_eq!(
            g.to_json(),
            json!({ "id": "41771983423143937", "createdAt": crate::id::GuildId::new(41771983423143937).created_at(), "unavailable": true })
        );
        let g = UnavailableGuild::new(&json!({ "id": "5" }), &c);
        assert_eq!(g.shard_id, None);
        assert!(!g.unavailable);
    }
}
