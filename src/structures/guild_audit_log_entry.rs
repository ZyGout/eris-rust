//! `GuildAuditLogEntry`: an entry of a guild's audit log.

use std::sync::Arc;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::client::Client;
use crate::constants::{AuditLogAction, AutoModerationTriggerType};
use crate::error::{Error, Result};
use crate::id::{AuditLogEntryId, ChannelId, GuildId, MessageId, Snowflake, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::guild::Guild;
use crate::structures::invite::Invite;
use crate::structures::member::Member;
use crate::structures::message::Message;
use crate::structures::role::Role;
use crate::structures::stage_instance::StageInstance;
use crate::structures::user::User;
use crate::types::guild::{Emoji, Sticker};
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

/// A reference Eris resolves from the cache or leaves as `{ id }`.
#[derive(Debug, Clone)]
pub enum Resolved<T> {
    /// The cached object.
    Cached(Arc<T>),
    /// Only the id is known.
    Id(Snowflake),
}

/// The role of a permission overwrite entry: the cached role, or its id and name.
#[derive(Debug, Clone)]
pub enum AuditLogRole {
    /// The cached role.
    Cached(Arc<Role>),
    /// The id and name given by the entry.
    Partial {
        /// The role.
        id: Snowflake,
        /// Its name.
        name: Option<String>,
    },
}

/// What an audit log entry is about (Eris's `GuildAuditLogEntry.target`).
#[derive(Debug, Clone)]
pub enum AuditLogTarget {
    /// The guild.
    Guild(Option<Arc<Guild>>),
    /// A channel.
    Channel(Box<AnyChannel>),
    /// A member.
    Member(Arc<Member>),
    /// A role.
    Role(Arc<Role>),
    /// An invite rebuilt from the changes.
    Invite(Box<Invite>),
    /// A guild emoji.
    Emoji(Emoji),
    /// The author of the messages.
    User(Arc<User>),
    /// A stage instance.
    StageInstance(Arc<StageInstance>),
    /// A guild sticker.
    Sticker(Sticker),
}

structure! {
    /// An entry of a guild's audit log (Eris's `GuildAuditLogEntry`).
    pub struct GuildAuditLogEntry {
        /// The id.
        pub id: AuditLogEntryId,
        /// What was done.
        pub action_type: AuditLogAction,
        /// The guild (Eris keeps the cached guild or `{ id }`).
        pub guild_id: GuildId,
        /// The reason, `None` when absent or empty.
        pub reason: Option<String>,
        /// The user who acted, when cached.
        pub user: Option<Arc<User>>,
        /// Values before the change, by key (`None` without changes).
        pub before: Option<Map<String, Value>>,
        /// Values after the change, by key (`None` without changes).
        pub after: Option<Map<String, Value>>,
        /// The target.
        pub target_id: Option<Snowflake>,
        /// Number of entities targeted.
        pub count: Option<u64>,
        /// The channel of the action.
        pub channel: Option<Resolved<AnyChannel>>,
        /// The message of the action (cached in a guild channel, or its id).
        pub message: Option<Resolved<Message>>,
        /// Days of inactivity of a prune.
        pub delete_member_days: Option<u64>,
        /// Members removed by a prune.
        pub members_removed: Option<u64>,
        /// The member of a member overwrite entry.
        pub member: Option<Resolved<Member>>,
        /// The role of a role overwrite entry.
        pub role: Option<AuditLogRole>,
        /// The new voice channel status.
        pub status: Option<String>,
        /// The auto moderation rule that acted.
        pub auto_moderation_rule_name: Option<String>,
        /// The trigger of that rule (Discord sends it as a string).
        pub auto_moderation_rule_trigger_type: Option<AutoModerationTriggerType>,
    }
    client;
}

display_id!(GuildAuditLogEntry);

fn number(v: &Value, key: &str) -> Option<u64> {
    json::uint(v, key)
}

impl GuildAuditLogEntry {
    /// The guild, when cached (Eris's `guild` property).
    pub fn guild(&self) -> Option<std::sync::Arc<crate::structures::guild::Guild>> {
        self.client.get()?.guilds().get(&self.guild_id)
    }

    /// An entry from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let guild_id: GuildId = json::id(data, "guild_id").unwrap_or_default();
        let guild = client.guilds().get(&guild_id);
        let (mut before, mut after) = (None, None);
        if let Some(changes) = data.get("changes").filter(|c| json::is_truthy(c)) {
            let (mut b, mut a) = (Map::new(), Map::new());
            for change in changes.as_array().into_iter().flatten() {
                let key = json::string(change, "key").unwrap_or_default();
                if let Some(old) = json::non_null(change, "old_value") {
                    b.insert(key.clone(), old.clone());
                }
                if let Some(new) = json::non_null(change, "new_value") {
                    a.insert(key, new.clone());
                }
            }
            before = Some(b);
            after = Some(a);
        }
        let mut entry = Self {
            id: json::id(data, "id").unwrap_or_default(),
            action_type: AuditLogAction::from_value(json::uint(data, "action_type").unwrap_or(0)),
            guild_id,
            reason: json::string(data, "reason").filter(|r| !r.is_empty()),
            user: json::id(data, "user_id").and_then(|u: UserId| client.users().get(&u)),
            before,
            after,
            target_id: json::non_null(data, "target_id")
                .filter(|t| json::is_truthy(t))
                .and_then(json::value_u64)
                .map(Snowflake::new),
            count: None,
            channel: None,
            message: None,
            delete_member_days: None,
            members_removed: None,
            member: None,
            role: None,
            status: None,
            auto_moderation_rule_name: None,
            auto_moderation_rule_trigger_type: None,
            client: client.handle(),
        };
        let Some(options) = data.get("options").filter(|o| json::is_truthy(o)) else {
            return entry;
        };
        let truthy = |k: &str| json::truthy(options, k).unwrap_or(false);
        if truthy("count") {
            entry.count = number(options, "count");
        }
        let mut cached_channel = None;
        if truthy("channel_id") {
            let id: ChannelId = json::id(options, "channel_id").unwrap_or_default();
            cached_channel = client.get_channel(id);
            entry.channel = Some(match &cached_channel {
                Some(c) => Resolved::Cached(Arc::new(c.clone())),
                None => Resolved::Id(id.into()),
            });
        }
        if truthy("message_id") {
            let id: MessageId = json::id(options, "message_id").unwrap_or_default();
            let cached = cached_channel
                .as_ref()
                .filter(|c| c.as_guild_channel().is_some())
                .and_then(|c| c.messages()?.get(&id));
            entry.message = Some(cached.map_or(Resolved::Id(id.into()), Resolved::Cached));
        }
        if truthy("delete_member_days") {
            entry.delete_member_days = number(options, "delete_member_days");
            entry.members_removed = number(options, "members_removed");
        }
        let target: Option<Snowflake> = json::id(options, "id");
        match options.get("type").and_then(Value::as_str) {
            Some("1") => {
                let id = target.unwrap_or_default();
                let cached = guild.as_ref().and_then(|g| g.members.get(&id.cast()));
                entry.member = Some(cached.map_or(Resolved::Id(id), Resolved::Cached));
            }
            Some("0") => {
                let id = target.unwrap_or_default();
                entry.role = Some(match guild.as_ref().and_then(|g| g.roles.get(&id.cast())) {
                    Some(r) => AuditLogRole::Cached(r),
                    None => AuditLogRole::Partial {
                        id,
                        name: json::string(options, "role_name"),
                    },
                });
            }
            _ => {}
        }
        if truthy("status") {
            entry.status = json::string(options, "status");
        }
        if truthy("auto_moderation_rule_name") {
            entry.auto_moderation_rule_name = json::string(options, "auto_moderation_rule_name");
            entry.auto_moderation_rule_trigger_type =
                number(options, "auto_moderation_rule_trigger_type").map(AutoModerationTriggerType::from_value);
        }
        entry
    }

    /// What the entry is about, by action type (Eris's `target` getter). Webhook and
    /// integration entries, member moves and disconnects, and uncached targets give `None`;
    /// an unknown action type gives `Unrecognized action type: <type>`.
    pub fn target(&self) -> Result<Option<AuditLogTarget>> {
        let client = self.client.require()?;
        let guild = client.guilds().get(&self.guild_id);
        let kind = self.action_type.value();
        let target = self.target_id;
        Ok(match kind {
            0..10 => Some(AuditLogTarget::Guild(guild)),
            _ if kind < 20 || kind == 192 || kind == 193 => target
                .and_then(|t| client.get_channel(t.cast()))
                .map(|c| AuditLogTarget::Channel(Box::new(c))),
            26 | 27 => None,
            20..30 => target
                .and_then(|t| guild.as_ref()?.members.get(&t.cast()))
                .map(AuditLogTarget::Member),
            30..40 => target
                .and_then(|t| guild.as_ref()?.roles.get(&t.cast()))
                .map(AuditLogTarget::Role),
            40..50 => {
                let changes = if kind == 42 { &self.before } else { &self.after };
                let c = changes.clone().unwrap_or_default();
                let mut data = serde_json::json!({
                    "code": c.get("code"), "channel": c.get("channel"), "uses": c.get("uses"),
                    "max_uses": c.get("max_uses"), "max_age": c.get("max_age"), "temporary": c.get("temporary"),
                    "guild": { "id": self.guild_id.to_string() },
                });
                if let Some(o) = data.as_object_mut() {
                    o.retain(|_, v| !v.is_null());
                }
                Some(AuditLogTarget::Invite(Box::new(Invite::new(&data, &client))))
            }
            50..60 => None,
            60..70 => target
                .and_then(|t| {
                    guild
                        .as_ref()?
                        .emojis
                        .iter()
                        .find(|e| e.id.map(|i| i.get()) == Some(t.get()))
                        .cloned()
                })
                .map(AuditLogTarget::Emoji),
            70..80 => target
                .and_then(|t| client.users().get(&t.cast()))
                .map(AuditLogTarget::User),
            80..83 => None,
            83..90 => target
                .and_then(|t| guild.as_ref()?.stage_instances.get(&t.cast()))
                .map(AuditLogTarget::StageInstance),
            90..100 => target
                .and_then(|t| guild.as_ref()?.stickers.iter().find(|s| s.id.get() == t.get()).cloned())
                .map(AuditLogTarget::Sticker),
            _ => return Err(Error::Invalid(format!("Unrecognized action type: {kind}"))),
        })
    }
}

#[derive(Serialize)]
struct IdOnly {
    id: Snowflake,
}

fn resolved_json<T: ToJson>(r: &Resolved<T>) -> Value {
    match r {
        Resolved::Cached(v) => v.to_json(),
        Resolved::Id(id) => serde_json::to_value(IdOnly { id: *id }).unwrap_or(Value::Null),
    }
}

impl ToJson for GuildAuditLogEntry {
    fn to_json(&self) -> Value {
        let role = self.role.as_ref().map(|r| match r {
            AuditLogRole::Cached(role) => role.to_json(),
            // `{ id, name: role_name }`: an undefined name is left out.
            AuditLogRole::Partial { id, name } => match name {
                Some(name) => serde_json::json!({ "id": id, "name": name }),
                None => serde_json::json!({ "id": id }),
            },
        });
        let mut out = JsonOut::with_id(self.id.get());
        out.put("actionType", &self.action_type)
            .put("after", &self.after)
            .opt("autoModerationRuleName", self.auto_moderation_rule_name.as_ref())
            .opt(
                "autoModerationRuleTriggerType",
                self.auto_moderation_rule_trigger_type.as_ref(),
            )
            .put("before", &self.before);
        if let Some(c) = &self.channel {
            out.put_json("channel", resolved_json(c));
        }
        out.opt("count", self.count.as_ref())
            .opt("deleteMemberDays", self.delete_member_days.as_ref());
        if let Some(m) = &self.member {
            out.put_json("member", resolved_json(m));
        }
        out.opt("membersRemoved", self.members_removed.as_ref())
            .put("reason", &self.reason);
        if let Some(r) = role {
            out.put_json("role", r);
        }
        out.opt("targetID", self.target_id.as_ref())
            .opt("user", self.user.as_ref().map(|u| u.to_json()).as_ref())
            .build()
    }
}
