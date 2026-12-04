//! `TextChannel`: a guild text channel.

use serde_json::Value;

use crate::client::Client;
use crate::structures::guild_channel::read_overwrites;
use crate::structures::guild_textable_channel::GuildTextableChannel;
use crate::structures::permission_overwrite::PermissionOverwrite;
use crate::types::channel::AutoArchiveDuration;
use crate::util::collection::{Collection, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild text channel (Eris's `TextChannel`). Dereferences to [`GuildTextableChannel`].
    pub struct TextChannel {
        /// The textable channel fields.
        pub base: GuildTextableChannel,
        /// Position in the channel list.
        pub position: Option<i64>,
        /// Permission overwrites.
        pub permission_overwrites: Option<Collection<PermissionOverwrite>>,
        /// Whether the channel is age-restricted.
        pub nsfw: Option<bool>,
        /// Topic.
        pub topic: Option<String>,
        /// Default auto-archive duration of new threads, in minutes.
        pub default_auto_archive_duration: Option<AutoArchiveDuration>,
        /// When the last message was pinned (Unix milliseconds).
        pub last_pin_timestamp: Option<u64>,
    }
}

inherits!(TextChannel => GuildTextableChannel);
display_id!(TextChannel);

impl TextChannel {
    /// A text channel from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self::with_limit(data, client, None)
    }

    pub(crate) fn with_limit(data: &Value, client: &Client, message_limit: Option<usize>) -> Self {
        let mut channel = Self {
            base: GuildTextableChannel::new(data, client, message_limit),
            position: None,
            permission_overwrites: None,
            nsfw: None,
            topic: None,
            default_auto_archive_duration: None,
            last_pin_timestamp: None,
        };
        channel.update(data);
        channel
    }

    /// Applies a partial payload. `last_pin_timestamp` is read on every update: a payload
    /// without it sets it to `None`, as in Eris.
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        if let Some(position) = data.get("position").and_then(Value::as_i64) {
            self.position = Some(position);
        }
        if let Some(overwrites) = read_overwrites(data) {
            self.permission_overwrites = Some(overwrites);
        }
        if json::has(data, "nsfw") {
            self.nsfw = data.get("nsfw").and_then(Value::as_bool);
        }
        if json::has(data, "topic") {
            self.topic = json::string(data, "topic");
        }
        if json::has(data, "default_auto_archive_duration") {
            self.default_auto_archive_duration =
                json::uint(data, "default_auto_archive_duration").map(AutoArchiveDuration::from_value);
        }
        self.last_pin_timestamp = json::timestamp(data, "last_pin_timestamp");
    }

    pub(crate) fn json_fields(&self, out: &mut JsonOut) {
        self.base.json_fields(out, Some(self.last_pin_timestamp));
        out.opt(
            "defaultAutoArchiveDuration",
            self.default_auto_archive_duration.as_ref(),
        )
        .opt("nsfw", self.nsfw.as_ref())
        .put_json(
            "permissionOverwrites",
            self.permission_overwrites.as_ref().map_or(Value::Null, ToJson::to_json),
        )
        .opt("position", self.position.as_ref())
        .put("topic", &self.topic);
    }
}

impl ToJson for TextChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.json_fields(&mut out);
        out.build()
    }
}
