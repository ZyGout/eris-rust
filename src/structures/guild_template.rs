//! `GuildTemplate`: a template to create guilds from.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::id::GuildId;
use crate::structures::guild::Guild;
use crate::structures::user::User;
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

structure! {
    /// A template to create guilds from (Eris's `GuildTemplate`, which has no id).
    pub struct GuildTemplate {
        /// The template code.
        pub code: Option<String>,
        /// When the template was created (Unix milliseconds).
        pub created_at: Option<u64>,
        /// The creator, merged into the user cache.
        pub creator: Option<Arc<User>>,
        /// Description.
        pub description: Option<String>,
        /// Whether the template has unsynced changes.
        pub is_dirty: Option<bool>,
        /// Name.
        pub name: Option<String>,
        /// The guild snapshot of the template (built, not cached).
        pub serialized_source_guild: Box<Guild>,
        /// The source guild (Eris keeps the cached guild or `{ id }`).
        pub source_guild_id: Option<GuildId>,
        /// When the template was last synced (Unix milliseconds).
        pub updated_at: Option<u64>,
        /// Number of guilds created from it.
        pub usage_count: Option<u64>,
    }
    client;
}

impl GuildTemplate {
    /// A template from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self {
            code: json::string(data, "code"),
            created_at: json::timestamp(data, "created_at"),
            creator: json::non_null(data, "creator").and_then(|c| client.users().update(c, client).ok()),
            description: json::string(data, "description"),
            is_dirty: data.get("is_dirty").and_then(Value::as_bool),
            name: json::string(data, "name"),
            serialized_source_guild: Box::new(Guild::new(
                data.get("serialized_source_guild").unwrap_or(&Value::Null),
                client,
            )),
            source_guild_id: json::id(data, "source_guild_id"),
            updated_at: json::timestamp(data, "updated_at"),
            usage_count: json::uint(data, "usage_count"),
            client: client.handle(),
        }
    }

    /// The source guild, when cached.
    pub fn source_guild(&self) -> Option<Arc<Guild>> {
        self.client.get()?.guilds().get(&self.source_guild_id?)
    }
}

impl ToJson for GuildTemplate {
    /// Eris's form, without `id` (the template has none).
    fn to_json(&self) -> Value {
        let source = self
            .source_guild()
            .map_or_else(|| serde_json::json!({ "id": self.source_guild_id }), |g| g.to_json());
        JsonOut::new()
            .opt("code", self.code.as_ref())
            .opt("createdAt", self.created_at.as_ref())
            .put_json("creator", self.creator.as_ref().map_or(Value::Null, |u| u.to_json()))
            .put("description", &self.description)
            .put("isDirty", &self.is_dirty)
            .opt("name", self.name.as_ref())
            .put_json("serializedSourceGuild", self.serialized_source_guild.to_json())
            .put_json("sourceGuild", source)
            .opt("updatedAt", self.updated_at.as_ref())
            .opt("usageCount", self.usage_count.as_ref())
            .build()
    }
}
