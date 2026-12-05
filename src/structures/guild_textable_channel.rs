//! `GuildTextableChannel`: a guild channel that holds messages.

use serde_json::Value;

use crate::client::Client;
use crate::id::MessageId;
use crate::structures::guild_channel::GuildChannel;
use crate::structures::message::Message;
use crate::util::collection::Collection;
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild channel that holds messages (Eris's `GuildTextableChannel`). Dereferences to
    /// [`GuildChannel`].
    pub struct GuildTextableChannel {
        /// The guild channel fields.
        pub base: GuildChannel,
        /// Cached messages, up to the message limit.
        pub messages: Collection<Message>,
        /// The last message sent.
        pub last_message_id: Option<MessageId>,
        /// Slowmode, in seconds.
        pub rate_limit_per_user: Option<u64>,
    }
}

inherits!(GuildTextableChannel => GuildChannel);
display_id!(GuildTextableChannel);

impl GuildTextableChannel {
    /// A textable guild channel from a payload; the message cache holds `message_limit`
    /// messages, or the client's `message_limit` when `None`.
    pub fn new(data: &Value, client: &Client, message_limit: Option<usize>) -> Self {
        let limit = message_limit.unwrap_or(client.options().message_limit);
        let mut channel = Self {
            base: GuildChannel::new(data, client),
            messages: Collection::new(Some(limit)),
            last_message_id: json::id(data, "last_message_id"),
            rate_limit_per_user: None,
        };
        channel.update(data);
        channel
    }

    /// Applies a partial payload.
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        if json::has(data, "rate_limit_per_user") {
            self.rate_limit_per_user = json::uint(data, "rate_limit_per_user");
        }
    }

    /// `last_pin_timestamp` is `None` for the subclasses that never set it (Eris skips the
    /// undefined property).
    pub(crate) fn json_fields(&self, out: &mut JsonOut, last_pin_timestamp: Option<Option<u64>>) {
        self.base.json_fields(out);
        out.put("lastMessageID", &self.last_message_id)
            .opt("lastPinTimestamp", last_pin_timestamp.as_ref())
            .seen(
                "rateLimitPerUser",
                self.rate_limit_per_user.as_ref(),
                self.received("rateLimitPerUser"),
            );
    }
}
