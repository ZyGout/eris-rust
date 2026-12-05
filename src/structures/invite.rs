//! `Invite`: an invite to a guild, a group DM or a friend.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::client::Client;
use crate::constants::{ChannelType, InviteFlags, InviteTargetType, InviteType};
use crate::id::{ApplicationId, ChannelId, GuildId, MessageId, RoleId};
use crate::structures::channel::AnyChannel;
use crate::structures::guild::Guild;
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::role::Role;
use crate::structures::user::User;
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

/// The partial channel of an invite whose guild is not cached (`InvitePartialChannel`), as
/// Discord sends it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InvitePartialChannel {
    /// Id.
    pub id: ChannelId,
    /// Name.
    #[serde(default)]
    pub name: Option<String>,
    /// Kind.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ChannelType>,
    /// Icon of a group DM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Members of a group DM (usernames only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipients: Option<Vec<InviteRecipient>>,
    /// Whether the channel is age-restricted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nsfw: Option<bool>,
    /// The object as received, which the invite's JSON form writes back as Eris does.
    #[serde(skip)]
    pub(crate) raw: Option<Value>,
}

/// The partial channel of a payload, keeping the object as received.
fn partial_channel(data: &Value) -> Option<InviteChannel> {
    let mut channel: InvitePartialChannel = serde_json::from_value(data.clone()).ok()?;
    channel.raw = Some(data.clone());
    Some(InviteChannel::Partial(channel))
}

/// A member of the group DM of an invite: only its name.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InviteRecipient {
    /// Name.
    pub username: String,
}

/// The channel of an invite: a cached channel, or the partial one Discord sent.
#[derive(Debug, Clone)]
pub enum InviteChannel {
    /// The channel of a cached guild.
    Cached(Box<AnyChannel>),
    /// The partial channel of the payload.
    Partial(InvitePartialChannel),
}

/// The guild of an invite: the cached one, one built from the payload, or only its id.
#[derive(Debug, Clone)]
pub enum InviteGuild {
    /// A cached guild, updated with the invite's data.
    Cached(Arc<Guild>),
    /// A guild built from the invite's data (not cached).
    Built(Box<Guild>),
    /// Only the id is known.
    Id(GuildId),
}

impl InviteGuild {
    /// The guild id.
    pub fn id(&self) -> GuildId {
        match self {
            InviteGuild::Cached(g) => g.id,
            InviteGuild::Built(g) => g.id,
            InviteGuild::Id(id) => *id,
        }
    }

    fn guild(&self) -> Option<&Guild> {
        match self {
            InviteGuild::Cached(g) => Some(g),
            InviteGuild::Built(g) => Some(g),
            InviteGuild::Id(_) => None,
        }
    }
}

structure! {
    /// An invite (Eris's `Invite`); it has no snowflake id, its code identifies it.
    pub struct Invite {
        /// The code.
        pub code: String,
        /// The channel.
        pub channel: Option<InviteChannel>,
        /// The guild (`None` for a group DM or friend invite).
        pub guild: Option<InviteGuild>,
        /// The user who created the invite, added to the user cache.
        pub inviter: Option<Arc<User>>,
        /// Number of uses.
        pub uses: Option<u64>,
        /// Maximum number of uses.
        pub max_uses: Option<u64>,
        /// Duration in seconds.
        pub max_age: Option<u64>,
        /// Whether membership is temporary.
        pub temporary: Option<bool>,
        /// Creation date as sent (ISO 8601); see [`Invite::created_at`].
        pub created_at_raw: Option<String>,
        /// Expiry date as sent (ISO 8601); see [`Invite::expires_at`].
        pub expires_at_raw: Option<String>,
        /// Approximate number of online members.
        pub presence_count: Option<u64>,
        /// Approximate number of members.
        pub member_count: Option<u64>,
        /// Invite flags.
        pub flags: Option<InviteFlags>,
        /// The scheduled event of the invite.
        pub guild_scheduled_event: Option<Box<GuildScheduledEvent>>,
        /// Roles granted by the invite.
        pub role_ids: Option<Vec<RoleId>>,
        /// Roles granted by the invite: the cached role or one built from the payload.
        pub roles: Option<Vec<Arc<Role>>>,
        /// Kind of invite.
        pub kind: Option<InviteType>,
        /// Whether it is a contact invite.
        pub is_contact: Option<bool>,
        /// Whether the nickname can be changed.
        pub is_nickname_changeable: Option<bool>,
        /// Target channel.
        pub target_channel_id: Option<ChannelId>,
        /// Target message.
        pub target_message_id: Option<MessageId>,
        /// The embedded application of the invite.
        pub target_application_id: Option<ApplicationId>,
        /// Kind of target.
        pub target_type: Option<InviteTargetType>,
        /// The user whose stream is the target.
        pub target_user: Option<Arc<User>>,
    }
    client;
    seen;
}

/// The properties Eris assigns only when a payload has their key (`null` included).
const SEEN: &[json::SeenKey] = &[
    ("channel", "channel", false),
    ("flags", "flags", false),
    ("roleIDs", "role_ids", false),
    ("type", "type", false),
];

impl std::fmt::Display for Invite {
    /// `[Invite code]`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[Invite {}]", self.code)
    }
}

impl Invite {
    /// An invite from a payload. With a cached guild, the guild and its channel are updated
    /// with the payload; an uncached guild with more than an id is built (not cached).
    pub fn new(data: &Value, client: &Client) -> Self {
        let guild_data = json::non_null(data, "guild").filter(|g| json::is_truthy(g));
        let guild_id: Option<GuildId> = guild_data.and_then(|g| json::id(g, "id"));
        let cached = guild_id.and_then(|g| client.guilds().get(&g));
        let channel_data = json::non_null(data, "channel");
        let channel = match (&cached, channel_data) {
            (Some(g), Some(c)) => {
                let id: Option<ChannelId> = json::id(c, "id");
                match id.and_then(|i| g.channels.modify(&i, |ch| ch.update(c, client))) {
                    Some(ch) => Some(InviteChannel::Cached(Box::new((*ch).clone()))),
                    None => partial_channel(c),
                }
            }
            (None, Some(c)) => partial_channel(c),
            _ => None,
        };
        // The cached guild is updated in place only if it is still cached: a shard task can remove
        // it after the lookup above, and the invite's partial guild must not be cached then.
        let updated = cached
            .as_ref()
            .and_then(|c| guild_data.and_then(|g| client.guilds().modify(&c.id, |guild| guild.update(g))));
        let guild = guild_data.map(|g| match updated {
            Some(guild) => InviteGuild::Cached(guild),
            None if g.as_object().is_some_and(|o| o.len() != 1) => InviteGuild::Built(Box::new(Guild::new(g, client))),
            None => InviteGuild::Id(guild_id.unwrap_or_default()),
        });
        let inviter = json::non_null(data, "inviter").and_then(|u| client.users().add_raw(u, client, false).ok());
        let roles = data.get("roles").and_then(Value::as_array).map(|list| {
            list.iter()
                .map(|r| {
                    let id: Option<RoleId> = json::id(r, "id");
                    id.and_then(|i| {
                        guild
                            .as_ref()
                            .and_then(InviteGuild::guild)
                            .and_then(|g| g.roles.get(&i))
                    })
                    .unwrap_or_else(|| {
                        Arc::new(Role::new(
                            r,
                            guild.as_ref().map(InviteGuild::id).unwrap_or_default(),
                            client,
                        ))
                    })
                })
                .collect()
        });

        let mut invite = Self {
            code: json::string(data, "code").unwrap_or_default(),
            channel,
            guild,
            inviter,
            uses: json::uint(data, "uses"),
            max_uses: json::uint(data, "max_uses"),
            max_age: json::uint(data, "max_age"),
            temporary: data.get("temporary").and_then(Value::as_bool),
            created_at_raw: json::string(data, "created_at"),
            expires_at_raw: json::string(data, "expires_at"),
            presence_count: json::uint(data, "approximate_presence_count"),
            member_count: json::uint(data, "approximate_member_count"),
            flags: json::uint(data, "flags").map(InviteFlags::from_bits_retain),
            guild_scheduled_event: json::non_null(data, "guild_scheduled_event")
                .map(|e| Box::new(GuildScheduledEvent::new(e, client))),
            role_ids: json::typed(data, "role_ids"),
            roles,
            kind: json::uint(data, "type").map(InviteType::from_value),
            is_contact: data.get("is_contact").and_then(Value::as_bool),
            is_nickname_changeable: data.get("is_nickname_changeable").and_then(Value::as_bool),
            target_channel_id: json::id(data, "target_channel_id"),
            target_message_id: json::id(data, "target_message_id"),
            target_application_id: json::non_null(data, "target_application").and_then(|a| json::id(a, "id")),
            target_type: json::uint(data, "target_type").map(InviteTargetType::from_value),
            target_user: json::non_null(data, "target_user").and_then(|u| client.users().update(u, client).ok()),
            client: client.handle(),
            seen: json::Seen::default(),
        };
        invite.seen.note_table(data, SEEN, true);
        invite
    }

    /// When the invite was created (Unix milliseconds), `None` when absent or unparseable.
    pub fn created_at(&self) -> Option<u64> {
        self.created_at_raw
            .as_deref()
            .and_then(crate::util::time::parse_iso8601)
            .and_then(|ms| u64::try_from(ms).ok())
            .filter(|ms| *ms != 0)
    }

    /// When the invite expires (Unix milliseconds), `None` when it never expires or unparseable.
    pub fn expires_at(&self) -> Option<u64> {
        self.expires_at_raw
            .as_deref()
            .and_then(crate::util::time::parse_iso8601)
            .and_then(|ms| u64::try_from(ms).ok())
            .filter(|ms| *ms != 0)
    }
}

impl ToJson for Invite {
    /// Eris's form, without `id` (an invite has none); `revoked` is never set, so it never
    /// appears.
    fn to_json(&self) -> Value {
        let channel = match &self.channel {
            Some(InviteChannel::Cached(c)) => c.to_json(),
            Some(InviteChannel::Partial(p)) => p
                .raw
                .clone()
                .unwrap_or_else(|| serde_json::to_value(p).unwrap_or(Value::Null)),
            None => Value::Null,
        };
        // `data.channel` as received: null when received as null, left out when absent.
        let channel_received = self.channel.is_some() || self.seen.has_json(SEEN, "channel");
        let guild = match &self.guild {
            Some(InviteGuild::Cached(g)) => g.to_json(),
            Some(InviteGuild::Built(g)) => g.to_json(),
            Some(InviteGuild::Id(id)) => serde_json::json!({ "id": id }),
            None => Value::Null,
        };
        let mut out = JsonOut::new();
        out.seen("channel", channel_received.then_some(&channel), false)
            .put("code", &self.code)
            .put("createdAt", &self.created_at());
        out.seen("flags", self.flags.as_ref(), self.seen.has_json(SEEN, "flags"));
        if self.guild.is_some() {
            out.put_json("guild", guild);
        }
        if let Some(e) = &self.guild_scheduled_event {
            out.put_json("guildScheduledEvent", e.to_json());
        }
        out.put("maxAge", &self.max_age)
            .put("maxUses", &self.max_uses)
            .put("memberCount", &self.member_count)
            .put("presenceCount", &self.presence_count)
            .seen("roleIDs", self.role_ids.as_ref(), self.seen.has_json(SEEN, "roleIDs"));
        if let Some(roles) = &self.roles {
            out.put_json("roles", Value::Array(roles.iter().map(|r| r.to_json()).collect()));
        }
        out.put("targetApplicationID", &self.target_application_id)
            .put("targetType", &self.target_type)
            .put_json(
                "targetUser",
                self.target_user.as_ref().map_or(Value::Null, |u| u.to_json()),
            )
            .put("temporary", &self.temporary)
            .seen("type", self.kind.as_ref(), self.seen.has_json(SEEN, "type"))
            .put("uses", &self.uses)
            .build()
    }
}
