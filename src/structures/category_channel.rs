//! `CategoryChannel`: a guild category.

use serde_json::Value;

use crate::client::Client;
use crate::structures::channel::AnyChannel;
use crate::structures::guild_channel::{GuildChannel, read_overwrites};
use crate::structures::permission_overwrite::PermissionOverwrite;
use crate::util::collection::{Collection, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild category (Eris's `CategoryChannel`). Dereferences to [`GuildChannel`].
    pub struct CategoryChannel {
        /// The guild channel fields.
        pub base: GuildChannel,
        /// Position in the channel list.
        pub position: Option<i64>,
        /// Permission overwrites.
        pub permission_overwrites: Option<Collection<PermissionOverwrite>>,
    }
}

inherits!(CategoryChannel => GuildChannel);
display_id!(CategoryChannel);

impl CategoryChannel {
    /// A category from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut channel = Self {
            base: GuildChannel::new(data, client),
            position: None,
            permission_overwrites: None,
        };
        channel.update(data);
        channel
    }

    /// Applies a partial payload.
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        // `data.position !== undefined`: a null is stored too.
        if json::has(data, "position") {
            self.position = data.get("position").and_then(Value::as_i64);
        }
        if let Some(overwrites) = read_overwrites(data) {
            self.permission_overwrites = Some(overwrites);
        }
    }

    /// The cached channels of the guild whose parent is this category, computed on each call.
    pub fn channels(&self) -> Vec<AnyChannel> {
        self.guild().map_or_else(Vec::new, |g| {
            g.channels
                .filter(|c| c.as_guild_channel().is_some_and(|gc| gc.parent_id == Some(self.id)))
                .into_iter()
                .map(|c| (*c).clone())
                .collect()
        })
    }
}

impl ToJson for CategoryChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.base.json_fields(&mut out);
        out.seen(
            "permissionOverwrites",
            self.permission_overwrites.as_ref().map(ToJson::to_json).as_ref(),
            self.received("permissionOverwrites"),
        )
        .seen("position", self.position.as_ref(), self.received("position"))
        .build()
    }
}
