//! `GuildScheduledEvent`: a scheduled event of a guild.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::constants::{GuildScheduledEventEntityType, GuildScheduledEventPrivacyLevel, GuildScheduledEventStatus};
use crate::error::Result;
use crate::id::{ChannelId, GuildId, ScheduledEventId, Snowflake};
use crate::rest::endpoints;
use crate::structures::user::User;
use crate::types::guild_scheduled_event::{
    GuildScheduledEventException, GuildScheduledEventMetadata, GuildScheduledEventRecurrenceRule,
    GuildScheduledEventUserRsvp,
};
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A scheduled event of a guild (Eris's `GuildScheduledEvent`).
    pub struct GuildScheduledEvent {
        /// The id.
        pub id: ScheduledEventId,
        /// The user who created the event.
        pub creator: Option<Arc<User>>,
        /// The guild (Eris keeps the guild object).
        pub guild_id: GuildId,
        /// The channel of a stage or voice event (Eris keeps the channel object).
        pub channel_id: Option<ChannelId>,
        /// Name.
        pub name: Option<String>,
        /// Description.
        pub description: Option<String>,
        /// Start time (Unix milliseconds).
        pub scheduled_start_time: Option<u64>,
        /// End time (Unix milliseconds).
        pub scheduled_end_time: Option<u64>,
        /// Privacy level.
        pub privacy_level: Option<GuildScheduledEventPrivacyLevel>,
        /// Status.
        pub status: Option<GuildScheduledEventStatus>,
        /// Kind of entity (stage, voice, external).
        pub entity_type: Option<GuildScheduledEventEntityType>,
        /// The entity.
        pub entity_id: Option<Snowflake>,
        /// Metadata of an external event (its location).
        pub entity_metadata: Option<GuildScheduledEventMetadata>,
        /// Number of interested users.
        pub user_count: Option<u64>,
        /// Cover image hash.
        pub image: Option<String>,
        /// Exceptions of a recurring event.
        pub exceptions: Option<Vec<GuildScheduledEventException>>,
        /// The answer of the current user.
        pub user_rsvp: Option<GuildScheduledEventUserRsvp>,
        /// Recurrence.
        pub recurrence_rule: Option<GuildScheduledEventRecurrenceRule>,
    }
    client;
    seen;
}

/// The properties Eris assigns only when a payload has their key (`null` included).
const SEEN: &[json::SeenKey] = &[
    ("channel", "channel_id", false),
    ("description", "description", false),
    ("entityID", "entity_id", false),
    ("entityMetadata", "entity_metadata", false),
];

display_id!(GuildScheduledEvent);

impl GuildScheduledEvent {
    /// The guild, when cached (Eris's `guild` property).
    pub fn guild(&self) -> Option<std::sync::Arc<crate::structures::guild::Guild>> {
        self.client.get()?.guilds().get(&self.guild_id)
    }

    /// The channel of the event, when cached (Eris's `channel` property).
    pub fn channel(&self) -> Option<crate::structures::channel::AnyChannel> {
        self.client.get()?.get_channel(self.channel_id?)
    }

    /// An event from a payload; the creator is merged into the client user cache.
    pub fn new(data: &Value, client: &Client) -> Self {
        let creator = json::non_null(data, "creator").and_then(|c| client.users().update(c, client).ok());
        let mut event = Self {
            id: json::id(data, "id").unwrap_or_default(),
            creator,
            guild_id: json::id(data, "guild_id").unwrap_or_default(),
            channel_id: None,
            name: None,
            description: None,
            scheduled_start_time: None,
            scheduled_end_time: None,
            privacy_level: None,
            status: None,
            entity_type: None,
            entity_id: None,
            entity_metadata: None,
            user_count: None,
            image: None,
            exceptions: None,
            user_rsvp: None,
            recurrence_rule: None,
            client: client.handle(),
            seen: json::Seen::default(),
        };
        event.update(data);
        event
    }

    /// Applies a partial payload.
    pub fn update(&mut self, data: &Value) {
        self.seen.note_table(data, SEEN, false);
        if json::has(data, "channel_id") {
            self.channel_id = json::id(data, "channel_id");
        }
        if json::has(data, "name") {
            self.name = json::string(data, "name");
        }
        if json::has(data, "description") {
            self.description = json::string(data, "description");
        }
        if json::has(data, "scheduled_start_time") {
            self.scheduled_start_time = json::timestamp(data, "scheduled_start_time");
        }
        if json::has(data, "scheduled_end_time") {
            self.scheduled_end_time = json::timestamp(data, "scheduled_end_time");
        }
        if json::has(data, "privacy_level") {
            self.privacy_level = json::uint(data, "privacy_level").map(GuildScheduledEventPrivacyLevel::from_value);
        }
        if json::has(data, "status") {
            self.status = json::uint(data, "status").map(GuildScheduledEventStatus::from_value);
        }
        if json::has(data, "entity_type") {
            self.entity_type = json::uint(data, "entity_type").map(GuildScheduledEventEntityType::from_value);
        }
        if json::has(data, "entity_id") {
            self.entity_id = json::id(data, "entity_id");
        }
        if json::has(data, "entity_metadata") {
            self.entity_metadata = json::typed(data, "entity_metadata");
        }
        if json::has(data, "user_count") {
            self.user_count = json::uint(data, "user_count");
        }
        if json::has(data, "image") {
            self.image = json::string(data, "image");
        }
        if let Some(list) = data.get("guild_scheduled_event_exceptions").and_then(Value::as_array) {
            self.exceptions = Some(list.iter().map(GuildScheduledEventException::from_payload).collect());
        }
        if json::has(data, "user_rsvp") {
            self.user_rsvp = json::non_null(data, "user_rsvp").map(GuildScheduledEventUserRsvp::from_payload);
        }
        if json::has(data, "recurrence_rule") {
            self.recurrence_rule =
                json::non_null(data, "recurrence_rule").map(GuildScheduledEventRecurrenceRule::from_payload);
        }
    }

    /// URL of the cover image in the default format and size, `None` without image.
    pub fn image_url(&self) -> Result<Option<String>> {
        let Some(image) = &self.image else { return Ok(None) };
        Ok(Some(self.client.require()?.format_image(
            &endpoints::guild_scheduled_event_cover(self.id, image),
            None,
            None,
        )))
    }
}

impl ToJson for GuildScheduledEvent {
    fn to_json(&self) -> Value {
        let client = self.client.get();
        let channel = self.channel_id.map(|id| {
            client
                .as_ref()
                .and_then(|c| c.get_channel(id))
                .map_or_else(|| serde_json::json!({ "id": id }), |c| c.to_json())
        });
        let guild = client
            .as_ref()
            .and_then(|c| c.guilds().get(&self.guild_id))
            .map_or_else(|| serde_json::json!({ "id": self.guild_id }), |g| g.to_json());
        JsonOut::with_id(self.id.get())
            .seen("channel", channel.as_ref(), self.seen.has_json(SEEN, "channel"))
            .put_json("creator", self.creator.as_ref().map_or(Value::Null, |u| u.to_json()))
            .seen(
                "description",
                self.description.as_ref(),
                self.seen.has_json(SEEN, "description"),
            )
            .seen(
                "entityID",
                self.entity_id.as_ref(),
                self.seen.has_json(SEEN, "entityID"),
            )
            .seen(
                "entityMetadata",
                self.entity_metadata.as_ref(),
                self.seen.has_json(SEEN, "entityMetadata"),
            )
            .opt("entityType", self.entity_type.as_ref())
            .put_json("guild", guild)
            .opt("name", self.name.as_ref())
            .opt("privacyLevel", self.privacy_level.as_ref())
            .put("scheduledEndTime", &self.scheduled_end_time)
            .opt("scheduledStartTime", self.scheduled_start_time.as_ref())
            .opt("status", self.status.as_ref())
            .opt("userCount", self.user_count.as_ref())
            .build()
    }
}

impl Cached for GuildScheduledEvent {
    type Key = ScheduledEventId;
    const NAME: &'static str = "GuildScheduledEvent";
    fn key(&self) -> ScheduledEventId {
        self.id
    }
}

impl FromPayload for GuildScheduledEvent {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<ScheduledEventId> {
        json::id(data, "id")
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, _: &Client) {
        self.update(data);
    }
}
