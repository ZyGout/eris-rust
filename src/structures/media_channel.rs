//! `MediaChannel`: a guild media channel (the base of forum channels).

use serde_json::Value;

use crate::client::Client;
use crate::constants::{SortOrderType, ThreadSearchTagSetting};
use crate::id::ChannelId;
use crate::structures::channel::AnyThreadChannel;
use crate::structures::guild_channel::{GuildChannel, read_overwrites};
use crate::structures::permission_overwrite::PermissionOverwrite;
use crate::types::channel::AutoArchiveDuration;
use crate::types::channel::{DefaultReactionEmoji, ForumTag};
use crate::util::collection::{Collection, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild media channel (Eris's `MediaChannel`), also the base of forum channels.
    /// Dereferences to [`GuildChannel`].
    pub struct MediaChannel {
        /// The guild channel fields.
        pub base: GuildChannel,
        /// The most recent thread.
        pub last_message_id: Option<ChannelId>,
        /// Guidelines of the channel.
        pub topic: Option<String>,
        /// Tags that can be applied to posts.
        pub available_tags: Option<Vec<ForumTag>>,
        /// Default auto-archive duration of new posts, in minutes.
        pub default_auto_archive_duration: Option<AutoArchiveDuration>,
        /// Default reaction of new posts.
        pub default_reaction_emoji: Option<DefaultReactionEmoji>,
        /// Default sort order of posts.
        pub default_sort_order: Option<SortOrderType>,
        /// Whether searches match all tags or some by default.
        pub default_tag_setting: Option<ThreadSearchTagSetting>,
        /// Initial slowmode of new posts, in seconds.
        pub default_thread_rate_limit_per_user: Option<u64>,
        /// Whether the channel is age-restricted.
        pub nsfw: Option<bool>,
        /// Permission overwrites.
        pub permission_overwrites: Option<Collection<PermissionOverwrite>>,
        /// Position in the channel list.
        pub position: Option<i64>,
        /// Slowmode for creating posts, in seconds.
        pub rate_limit_per_user: Option<u64>,
    }
}

inherits!(MediaChannel => GuildChannel);
display_id!(MediaChannel);

impl MediaChannel {
    /// A media channel from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut channel = Self {
            base: GuildChannel::new(data, client),
            last_message_id: json::id(data, "last_message_id"),
            topic: None,
            available_tags: None,
            default_auto_archive_duration: None,
            default_reaction_emoji: None,
            default_sort_order: None,
            default_tag_setting: None,
            default_thread_rate_limit_per_user: None,
            nsfw: None,
            permission_overwrites: None,
            position: None,
            rate_limit_per_user: None,
        };
        channel.update(data);
        channel
    }

    /// Applies a partial payload.
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        if json::has(data, "topic") {
            self.topic = json::string(data, "topic");
        }
        if json::has(data, "available_tags") {
            self.available_tags = json::typed(data, "available_tags");
        }
        if json::has(data, "default_auto_archive_duration") {
            self.default_auto_archive_duration =
                json::uint(data, "default_auto_archive_duration").map(AutoArchiveDuration::from_value);
        }
        if json::has(data, "default_reaction_emoji") {
            self.default_reaction_emoji = json::typed(data, "default_reaction_emoji");
        }
        if json::has(data, "default_sort_order") {
            self.default_sort_order = json::uint(data, "default_sort_order").map(SortOrderType::from_value);
        }
        if json::has(data, "default_tag_setting") {
            self.default_tag_setting = json::string(data, "default_tag_setting").map(ThreadSearchTagSetting::from);
        }
        if json::has(data, "default_thread_rate_limit_per_user") {
            self.default_thread_rate_limit_per_user = json::uint(data, "default_thread_rate_limit_per_user");
        }
        if json::has(data, "nsfw") {
            self.nsfw = data.get("nsfw").and_then(Value::as_bool);
        }
        if let Some(overwrites) = read_overwrites(data) {
            self.permission_overwrites = Some(overwrites);
        }
        // `data.position !== undefined`: a null is stored too.
        if json::has(data, "position") {
            self.position = data.get("position").and_then(Value::as_i64);
        }
        if json::has(data, "rate_limit_per_user") {
            self.rate_limit_per_user = json::uint(data, "rate_limit_per_user");
        }
    }

    /// The cached threads of the guild whose parent is this channel, computed on each call.
    pub fn threads(&self) -> Vec<AnyThreadChannel> {
        self.guild().map_or_else(Vec::new, |g| {
            g.threads
                .filter(|t| t.thread().parent_id == Some(self.id))
                .into_iter()
                .map(|t| (*t).clone())
                .collect()
        })
    }

    pub(crate) fn json_fields(&self, out: &mut JsonOut) {
        self.base.json_fields(out);
        out.seen(
            "availableTags",
            self.available_tags.as_ref(),
            self.received("availableTags"),
        )
        .seen(
            "defaultAutoArchiveDuration",
            self.default_auto_archive_duration.as_ref(),
            self.received("defaultAutoArchiveDuration"),
        )
        .seen(
            "defaultReactionEmoji",
            self.default_reaction_emoji.as_ref(),
            self.received("defaultReactionEmoji"),
        )
        .seen(
            "defaultSortOrder",
            self.default_sort_order.as_ref(),
            self.received("defaultSortOrder"),
        )
        .seen(
            "defaultTagSetting",
            self.default_tag_setting.as_ref(),
            self.received("defaultTagSetting"),
        )
        .seen(
            "defaultThreadRateLimitPerUser",
            self.default_thread_rate_limit_per_user.as_ref(),
            self.received("defaultThreadRateLimitPerUser"),
        )
        .put("lastMessageID", &self.last_message_id)
        .seen("nsfw", self.nsfw.as_ref(), self.received("nsfw"))
        .seen(
            "permissionOverwrites",
            self.permission_overwrites.as_ref().map(ToJson::to_json).as_ref(),
            self.received("permissionOverwrites"),
        )
        .seen("position", self.position.as_ref(), self.received("position"))
        .seen(
            "rateLimitPerUser",
            self.rate_limit_per_user.as_ref(),
            self.received("rateLimitPerUser"),
        )
        .seen("topic", self.topic.as_ref(), self.received("topic"));
    }
}

impl ToJson for MediaChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.json_fields(&mut out);
        out.build()
    }
}
