//! `GroupChannel`: a group direct message channel.

use serde_json::Value;

use crate::client::Client;
use crate::constants::ChannelFlags;
use crate::error::Result;
use crate::id::{ApplicationId, MessageId, UserId};
use crate::rest::endpoints;
use crate::structures::channel::Channel;
use crate::structures::user::User;
use crate::util::collection::{Collection, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A group direct message channel (Eris's `GroupChannel`). Dereferences to [`Channel`].
    pub struct GroupChannel {
        /// The channel fields.
        pub base: Channel,
        /// The application that created the group, for groups created by a bot.
        pub application_id: Option<ApplicationId>,
        /// Channel flags (0 when absent).
        pub flags: ChannelFlags,
        /// The last message sent.
        pub last_message_id: Option<MessageId>,
        /// When the last message was pinned (Unix milliseconds).
        pub last_pin_timestamp: Option<u64>,
        /// Whether an application manages the group.
        pub managed: Option<bool>,
        /// Name.
        pub name: Option<String>,
        /// The owner.
        pub owner_id: Option<UserId>,
        /// Icon hash.
        pub icon: Option<String>,
        /// The members, merged into the client user cache.
        pub recipients: Collection<User>,
    }
}

inherits!(GroupChannel => Channel);
display_id!(GroupChannel);

impl GroupChannel {
    /// A group channel from a payload; its recipients are added to the client user cache.
    pub fn new(data: &Value, client: &Client) -> Self {
        let recipients = Collection::new(None);
        for r in data.get("recipients").and_then(Value::as_array).into_iter().flatten() {
            if let Ok(user) = client.users().add_raw(r, client, false) {
                recipients.add((*user).clone(), false);
            }
        }
        Self {
            base: Channel::new(data, client),
            application_id: json::id(data, "application_id"),
            flags: ChannelFlags::from_bits_retain(json::uint(data, "flags").unwrap_or(0)),
            last_message_id: json::id(data, "last_message_id"),
            last_pin_timestamp: json::timestamp(data, "last_pin_timestamp"),
            managed: data.get("managed").and_then(Value::as_bool),
            name: json::string(data, "name"),
            owner_id: json::id(data, "owner_id"),
            icon: json::string(data, "icon"),
            recipients,
        }
    }

    /// URL of the group icon in the default format and size, `None` without icon.
    pub fn icon_url(&self) -> Result<Option<String>> {
        self.dynamic_icon_url(None, None)
    }

    /// URL of the group icon with a format and size, `None` without icon.
    pub fn dynamic_icon_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        let Some(icon) = &self.icon else { return Ok(None) };
        Ok(Some(self.client.require()?.format_image(
            &endpoints::channel_icon(self.id, icon),
            format,
            size,
        )))
    }
}

impl ToJson for GroupChannel {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .opt("type", crate::structures::channel::type_json(self.kind).as_ref())
            .seen(
                "applicationID",
                self.application_id.as_ref(),
                self.received("applicationID"),
            )
            .put("flags", &self.flags)
            .seen("icon", self.icon.as_ref(), self.received("icon"))
            .seen(
                "lastMessageID",
                self.last_message_id.as_ref(),
                self.received("lastMessageID"),
            )
            .put("lastPinTimestamp", &self.last_pin_timestamp)
            .seen("managed", self.managed.as_ref(), self.received("managed"))
            .seen("name", self.name.as_ref(), self.received("name"))
            .seen("ownerID", self.owner_id.as_ref(), self.received("ownerID"))
            .put_json("recipients", self.recipients.to_json())
            .build()
    }
}
