//! `ThreadChannel`: what every thread has.

use serde_json::Value;

use crate::client::Client;
use crate::id::UserId;
use crate::structures::guild_textable_channel::GuildTextableChannel;
use crate::structures::thread_member::ThreadMember;
use crate::types::channel::ThreadMetadata;
use crate::util::collection::{Collection, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A thread (Eris's `ThreadChannel`). Dereferences to [`GuildTextableChannel`].
    pub struct ThreadChannel {
        /// The textable channel fields.
        pub base: GuildTextableChannel,
        /// Cached members of the thread.
        pub members: Collection<ThreadMember>,
        /// The user who created the thread.
        pub owner_id: Option<UserId>,
        /// Number of messages (without the starter message).
        pub message_count: Option<u64>,
        /// Approximate number of members (stops at 50).
        pub member_count: Option<u64>,
        /// Thread metadata.
        pub thread_metadata: Option<ThreadMetadata>,
        /// Number of messages ever sent in the thread.
        pub total_message_sent: Option<u64>,
        /// The bot's own thread member, when it joined.
        pub member: Option<ThreadMember>,
        /// When the last message was pinned (Unix milliseconds).
        pub last_pin_timestamp: Option<u64>,
    }
}

inherits!(ThreadChannel => GuildTextableChannel);
display_id!(ThreadChannel);

impl ThreadChannel {
    /// A thread from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut thread = Self {
            base: GuildTextableChannel::new(data, client, None),
            members: Collection::new(None),
            owner_id: json::id(data, "owner_id"),
            message_count: None,
            member_count: None,
            thread_metadata: None,
            total_message_sent: None,
            member: None,
            last_pin_timestamp: None,
        };
        thread.update(data);
        thread
    }

    /// Applies a partial payload. `last_pin_timestamp` is read on every update, as in Eris.
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        if json::has(data, "message_count") {
            self.message_count = json::uint(data, "message_count");
        }
        if json::has(data, "member_count") {
            self.member_count = json::uint(data, "member_count");
        }
        if let Some(meta) = data.get("thread_metadata") {
            self.thread_metadata = Some(ThreadMetadata::from_payload(meta));
        }
        if json::has(data, "total_message_sent") {
            self.total_message_sent = json::uint(data, "total_message_sent");
        }
        if let Some(member) = data.get("member")
            && let Some(client) = self.client.get()
        {
            self.member = Some(ThreadMember::new(member, &client));
        }
        self.last_pin_timestamp = json::timestamp(data, "last_pin_timestamp");
    }

    pub(crate) fn json_fields(&self, out: &mut JsonOut) {
        self.base.json_fields(out, Some(self.last_pin_timestamp));
        out.seen(
            "member",
            self.member.as_ref().map(ToJson::to_json).as_ref(),
            self.received("member"),
        )
        .seen("memberCount", self.member_count.as_ref(), self.received("memberCount"))
        .put_json("members", self.members.to_json())
        .seen(
            "messageCount",
            self.message_count.as_ref(),
            self.received("messageCount"),
        )
        .seen("ownerID", self.owner_id.as_ref(), self.received("ownerID"))
        .seen(
            "threadMetadata",
            self.thread_metadata.as_ref(),
            self.received("threadMetadata"),
        )
        .seen(
            "totalMessageSent",
            self.total_message_sent.as_ref(),
            self.received("totalMessageSent"),
        );
    }
}

impl ToJson for ThreadChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.json_fields(&mut out);
        out.build()
    }
}
