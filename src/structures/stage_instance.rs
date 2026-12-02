//! `StageInstance`: a live stage.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::constants::StageInstancePrivacyLevel;
use crate::error::Result;
use crate::id::{ChannelId, GuildId, ScheduledEventId, StageInstanceId};
use crate::structures::channel::AnyChannel;
use crate::structures::guild::Guild;
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A live stage of a stage channel (Eris's `StageInstance`).
    pub struct StageInstance {
        /// The id.
        pub id: StageInstanceId,
        /// The stage channel (Eris keeps the channel object).
        pub channel_id: ChannelId,
        /// The guild (Eris keeps the guild object).
        pub guild_id: GuildId,
        /// Whether stage discovery is disabled.
        pub discoverable_disabled: Option<bool>,
        /// The scheduled event of the stage.
        pub guild_scheduled_event_id: Option<ScheduledEventId>,
        /// Privacy level.
        pub privacy_level: Option<StageInstancePrivacyLevel>,
        /// Topic.
        pub topic: Option<String>,
    }
    client;
}

display_id!(StageInstance);

impl StageInstance {
    /// A stage instance from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut stage = Self {
            id: json::id(data, "id").unwrap_or_default(),
            channel_id: json::id(data, "channel_id").unwrap_or_default(),
            guild_id: json::id(data, "guild_id").unwrap_or_default(),
            discoverable_disabled: None,
            guild_scheduled_event_id: None,
            privacy_level: None,
            topic: None,
            client: client.handle(),
        };
        stage.update(data);
        stage
    }

    /// Applies a partial payload.
    pub fn update(&mut self, data: &Value) {
        if json::has(data, "discoverable_disabled") {
            self.discoverable_disabled = data.get("discoverable_disabled").and_then(Value::as_bool);
        }
        if json::has(data, "guild_scheduled_event_id") {
            self.guild_scheduled_event_id = json::id(data, "guild_scheduled_event_id");
        }
        if json::has(data, "privacy_level") {
            self.privacy_level = json::uint(data, "privacy_level").map(StageInstancePrivacyLevel::from_value);
        }
        if json::has(data, "topic") {
            self.topic = json::string(data, "topic");
        }
    }

    /// The stage channel, when cached.
    pub fn channel(&self) -> Option<AnyChannel> {
        self.client.get()?.get_channel(self.channel_id)
    }

    /// The guild, when cached.
    pub fn guild(&self) -> Option<Arc<Guild>> {
        self.client.get()?.guilds().get(&self.guild_id)
    }
}

impl ToJson for StageInstance {
    /// `{ id, createdAt }` (Eris's `StageInstance` lists no other property).
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get()).build()
    }
}

impl Cached for StageInstance {
    type Key = StageInstanceId;
    const NAME: &'static str = "StageInstance";
    fn key(&self) -> StageInstanceId {
        self.id
    }
}

impl FromPayload for StageInstance {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<StageInstanceId> {
        json::id(data, "id")
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, _: &Client) {
        self.update(data);
    }
}
