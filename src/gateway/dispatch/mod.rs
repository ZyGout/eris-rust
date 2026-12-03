//! Eris's `wsEvent`: one handler per dispatch event. Each one applies the event to the cache as
//! Eris does and emits the client events with Eris's arguments.

mod channels;
mod guilds;
pub(crate) mod members;
mod messages;
mod misc;
mod threads;
#[cfg(feature = "voice")]
mod voice;

use std::sync::Arc;

use serde_json::Value;

use crate::error::Result;
use crate::events::{Event, MessageChannel, PossiblyUncached, PossiblyUncachedMessage, RawPacket, UncachedMessage};
use crate::gateway::shard::Core;
use crate::id::{ChannelId, GuildId, MessageId, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::guild::Guild;
use crate::structures::interaction::Interaction;
use crate::structures::member::MemberCtx;
use crate::structures::user::User;
use crate::util::json;

impl Core<'_> {
    /// Eris's `wsEvent`: applies a dispatch packet. A handler error is reported by the caller as
    /// an `error` event, as Eris's `_onWSMessage` catches what `wsEvent` throws.
    pub(crate) fn ws_event(&mut self, t: &str, packet: &mut Value) -> Result<()> {
        let mut d = packet.get("d").cloned().unwrap_or(Value::Null);
        let d = &mut d;
        match t {
            "AUTO_MODERATION_ACTION_EXECUTION" => self.auto_moderation_action_execution(d),
            "AUTO_MODERATION_RULE_CREATE" => self.auto_moderation_rule_create(d)?,
            "AUTO_MODERATION_RULE_DELETE" => self.auto_moderation_rule_delete(d)?,
            "AUTO_MODERATION_RULE_UPDATE" => self.auto_moderation_rule_update(d)?,
            "PRESENCE_UPDATE" => self.presence_update(d, packet)?,
            "VOICE_STATE_UPDATE" => self.voice_state_update(d)?,
            "VOICE_CHANNEL_STATUS_UPDATE" => self.voice_channel_status_update(d),
            "VOICE_CHANNEL_START_TIME_UPDATE" => self.voice_channel_start_time_update(d),
            "VOICE_CHANNEL_EFFECT_SEND" => self.voice_channel_effect_send(d),
            "TYPING_START" => self.typing_start(d)?,
            "MESSAGE_CREATE" => self.message_create(d)?,
            "MESSAGE_UPDATE" => self.message_update(d)?,
            "MESSAGE_DELETE" => self.message_delete(d),
            "MESSAGE_DELETE_BULK" => self.message_delete_bulk(d),
            "MESSAGE_REACTION_ADD" => self.message_reaction_add(d)?,
            "MESSAGE_REACTION_REMOVE" => self.message_reaction_remove(d),
            "MESSAGE_REACTION_REMOVE_ALL" => self.message_reaction_remove_all(d),
            "MESSAGE_REACTION_REMOVE_EMOJI" => self.message_reaction_remove_emoji(d),
            "MESSAGE_POLL_VOTE_ADD" => self.message_poll_vote(d, true),
            "MESSAGE_POLL_VOTE_REMOVE" => self.message_poll_vote(d, false),
            "GUILD_AUDIT_LOG_ENTRY_CREATE" => self.guild_audit_log_entry_create(d),
            "GUILD_MEMBER_ADD" => self.guild_member_add(d)?,
            "GUILD_MEMBER_UPDATE" => self.guild_member_update(d)?,
            "GUILD_MEMBER_REMOVE" => self.guild_member_remove(d),
            "GUILD_CREATE" => self.guild_create(d)?,
            "GUILD_UPDATE" => self.guild_update(d)?,
            "GUILD_DELETE" => self.guild_delete(d)?,
            "GUILD_BAN_ADD" => self.guild_ban(d, true)?,
            "GUILD_BAN_REMOVE" => self.guild_ban(d, false)?,
            "GUILD_ROLE_CREATE" => self.guild_role_create(d)?,
            "GUILD_ROLE_UPDATE" => self.guild_role_update(d)?,
            "GUILD_ROLE_DELETE" => self.guild_role_delete(d),
            "INVITE_CREATE" => self.invite(d, true),
            "INVITE_DELETE" => self.invite(d, false),
            "CHANNEL_CREATE" => self.channel_create(d, packet),
            "CHANNEL_UPDATE" => self.channel_update(d, packet),
            "CHANNEL_DELETE" => self.channel_delete(d, packet),
            "GUILD_MEMBERS_CHUNK" => self.guild_members_chunk(d)?,
            "RESUMED" | "READY" => self.ready_event(t, d)?,
            #[cfg(feature = "voice")]
            "VOICE_SERVER_UPDATE" => self.voice_server_update(d),
            // Without the voice feature, there is no voice connection to give it to.
            #[cfg(not(feature = "voice"))]
            "VOICE_SERVER_UPDATE" => {}
            "USER_UPDATE" => self.user_update(d)?,
            "GUILD_EMOJIS_UPDATE" => self.guild_emojis_update(d),
            "GUILD_STICKERS_UPDATE" => self.guild_stickers_update(d),
            "CHANNEL_PINS_UPDATE" => self.channel_pins_update(d),
            "WEBHOOKS_UPDATE" => self.webhooks_update(d),
            "THREAD_CREATE" => self.thread_create(d),
            "THREAD_UPDATE" => self.thread_update(d),
            "THREAD_DELETE" => self.thread_delete(d),
            "THREAD_LIST_SYNC" => self.thread_list_sync(d)?,
            "THREAD_MEMBER_UPDATE" => self.thread_member_update(d)?,
            "THREAD_MEMBERS_UPDATE" => self.thread_members_update(d)?,
            "STAGE_INSTANCE_CREATE" => self.stage_instance_create(d)?,
            "STAGE_INSTANCE_UPDATE" => self.stage_instance_update(d)?,
            "STAGE_INSTANCE_DELETE" => self.stage_instance_delete(d),
            "GUILD_SCHEDULED_EVENT_CREATE" => self.guild_scheduled_event_create(d)?,
            "GUILD_SCHEDULED_EVENT_UPDATE" => self.guild_scheduled_event_update(d)?,
            "GUILD_SCHEDULED_EVENT_DELETE" => self.guild_scheduled_event_delete(d),
            "GUILD_SCHEDULED_EVENT_USER_ADD" => self.guild_scheduled_event_user(d, true),
            "GUILD_SCHEDULED_EVENT_USER_REMOVE" => self.guild_scheduled_event_user(d, false),
            "INTERACTION_CREATE" => self.emit(Event::InteractionCreate {
                interaction: Arc::new(Interaction::from_payload(d, self.client)),
            }),
            "APPLICATION_COMMAND_PERMISSIONS_UPDATE" => self.emit(Event::ApplicationCommandPermissionsUpdate {
                guild_application_command_permissions: d.clone(),
            }),
            "GUILD_INTEGRATIONS_UPDATE" => self.emit(Event::GuildIntegrationsUpdate {
                guild: self.possibly_guild(d, "guild_id"),
            }),
            "GUILD_SOUNDBOARD_SOUND_CREATE" => self.guild_soundboard_sound_create(d)?,
            "GUILD_SOUNDBOARD_SOUND_DELETE" => self.guild_soundboard_sound_delete(d),
            "GUILD_SOUNDBOARD_SOUND_UPDATE" => self.guild_soundboard_sound_update(d)?,
            "GUILD_SOUNDBOARD_SOUNDS_UPDATE" => self.guild_soundboard_sounds_update(d)?,
            "SOUNDBOARD_SOUNDS" => self.soundboard_sounds(d)?,
            "CHANNEL_INFO" => self.channel_info(d),
            "ENTITLEMENT_CREATE" | "ENTITLEMENT_UPDATE" | "ENTITLEMENT_DELETE" => self.entitlement(t, d),
            "INTEGRATION_CREATE" | "INTEGRATION_UPDATE" => self.integration(t, d),
            "INTEGRATION_DELETE" => self.integration_delete(d),
            "RATE_LIMITED" => self.rate_limited(d),
            "SUBSCRIPTION_CREATE" | "SUBSCRIPTION_UPDATE" | "SUBSCRIPTION_DELETE" => self.subscription(t, d),
            _ => self.emit(Event::Unknown {
                packet: RawPacket::from_value(packet),
                shard_id: Some(self.id()),
            }),
        }
        Ok(())
    }

    // ------------------------------------------------------------------ helpers

    /// The cached guild of `d[key]`.
    pub(crate) fn guild_of(&self, d: &Value, key: &str) -> Option<Arc<Guild>> {
        json::id::<GuildId>(d, key).and_then(|g| self.client.guilds().get(&g))
    }

    /// The cached guild of `d[key]`, or its id (Eris's `guild || { id }`).
    pub(crate) fn possibly_guild(&self, d: &Value, key: &str) -> PossiblyUncached<Guild> {
        let id: GuildId = json::id(d, key).unwrap_or_default();
        PossiblyUncached::from_cache(self.client.guilds().get(&id), id)
    }

    /// The cached user of `d[key]`, or its id.
    pub(crate) fn possibly_user(&self, d: &Value, key: &str) -> PossiblyUncached<User> {
        let id: UserId = json::id(d, key).unwrap_or_default();
        PossiblyUncached::from_cache(self.client.users().get(&id), id)
    }

    /// The cached channel of `d[key]`, or its id.
    pub(crate) fn possibly_channel(&self, d: &Value, key: &str) -> PossiblyUncached<AnyChannel> {
        let id: ChannelId = json::id(d, key).unwrap_or_default();
        PossiblyUncached::from_cache(self.client.get_channel(id).map(Arc::new), id)
    }

    /// What a member of a cached guild is built with.
    pub(crate) fn member_ctx<'g>(&'g self, guild: &'g Guild) -> MemberCtx<'g> {
        MemberCtx {
            client: self.client,
            guild: Some((guild.id, &guild.voice_states)),
        }
    }

    /// Whether `user` is the bot (`packet.d.user_id === this.client.user.id`).
    pub(crate) fn is_bot(&self, user: Option<UserId>) -> bool {
        user.is_some() && self.client.user_id() == user
    }

    /// The placeholder of an uncached message of a reaction or poll event: its id, its channel
    /// (the cached one, or `{ id }` with `guild: { id }` when Discord sent a guild id) and the
    /// guild id.
    pub(crate) fn placeholder_message(&self, d: &Value, channel: Option<AnyChannel>) -> PossiblyUncachedMessage {
        let guild_id: Option<GuildId> = json::id(d, "guild_id");
        let channel_id: ChannelId = json::id(d, "channel_id").unwrap_or_default();
        PossiblyUncachedMessage::Uncached(UncachedMessage {
            id: json::id::<MessageId>(d, "message_id").unwrap_or_default(),
            channel: match channel {
                Some(c) => MessageChannel::Cached(Arc::new(c)),
                None => MessageChannel::Uncached {
                    id: channel_id,
                    guild_id,
                },
            },
            guild_id,
        })
    }
}

/// `d` with `key` set to `value`.
pub(crate) fn with(d: &Value, key: &str, value: Value) -> Value {
    let mut d = d.clone();
    if let Some(o) = d.as_object_mut() {
        o.insert(key.to_string(), value);
    }
    d
}

/// An id as a JSON string.
pub(crate) fn id_value(id: impl std::fmt::Display) -> Value {
    Value::String(id.to_string())
}

/// `JSON.stringify(value, null, 2)`.
pub(crate) fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

#[cfg(test)]
mod tests;
