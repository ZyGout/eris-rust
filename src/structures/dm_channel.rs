//! `DMChannel`: a direct message channel.

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::id::{ChannelId, MessageId};
use crate::structures::channel::Channel;
use crate::structures::message::Message;
use crate::structures::user::User;
use crate::util::collection::{Cached, Collection, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A direct message channel (Eris's `DMChannel`). Dereferences to [`Channel`].
    pub struct DmChannel {
        /// The channel fields.
        pub base: Channel,
        /// The last message sent.
        pub last_message_id: Option<MessageId>,
        /// The other user(s), merged into the client user cache.
        pub recipients: Collection<User>,
        /// Cached messages, up to the client's message limit.
        pub messages: Collection<Message>,
        /// When the last message was pinned (Unix milliseconds).
        pub last_pin_timestamp: Option<u64>,
    }
}

inherits!(DmChannel => Channel);
display_id!(DmChannel = "DMChannel");

impl DmChannel {
    /// A DM channel from a payload; its recipients are added to the client user cache.
    pub fn new(data: &Value, client: &Client) -> Self {
        let recipients = Collection::new(None);
        for r in data.get("recipients").and_then(Value::as_array).into_iter().flatten() {
            if let Ok(user) = client.users().add_raw(r, client, false) {
                recipients.add((*user).clone(), false);
            }
        }
        let mut channel = Self {
            base: Channel::new(data, client),
            last_message_id: json::id(data, "last_message_id"),
            recipients,
            messages: Collection::new(Some(client.options().message_limit)),
            last_pin_timestamp: None,
        };
        channel.update(data);
        channel
    }

    /// Applies a partial payload: `last_pin_timestamp` is read on every update (a payload
    /// without it sets it to `None`), as in Eris.
    pub fn update(&mut self, data: &Value) {
        self.base.note(data);
        self.last_pin_timestamp = json::timestamp(data, "last_pin_timestamp");
    }
}

impl ToJson for DmChannel {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .opt("type", crate::structures::channel::type_json(self.kind).as_ref())
            .seen(
                "lastMessageID",
                self.last_message_id.as_ref(),
                self.received("lastMessageID"),
            )
            .put("lastPinTimestamp", &self.last_pin_timestamp)
            .put_json("messages", self.messages.to_json())
            .put_json("recipients", self.recipients.to_json())
            .build()
    }
}

impl Cached for DmChannel {
    type Key = ChannelId;
    const NAME: &'static str = "DMChannel";
    fn key(&self) -> ChannelId {
        self.id
    }
}

impl FromPayload for DmChannel {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<ChannelId> {
        json::id(data, "id")
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, _: &Client) {
        self.update(data);
    }
}
