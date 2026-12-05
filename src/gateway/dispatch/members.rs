//! The dispatch events of users, presences, members, typing and voice states.

use std::sync::Arc;

use serde_json::Value;

use super::{id_value, with};
use crate::constants::Intents;
use crate::error::Result;
use crate::events::{
    Event, MemberPartial, OldMember, OldUser, OldVoiceState, RemovedMember, UncachedMemberVoiceState, VoiceStateMember,
};
use crate::gateway::shard::Core;
use crate::id::{ChannelId, GuildId, UserId};
use crate::structures::user::User;
use crate::types::presence::Presence;
use crate::util::json;

use super::misc::raw;

/// The asset of an avatar decoration payload, or `None`.
fn decoration_asset(data: Option<&Value>) -> Option<String> {
    data.and_then(|d| json::string(d, "asset"))
}

/// Eris's `hasUserChanged`: whether a user payload differs from the cached user in the fields
/// `userUpdate` reports.
pub(crate) fn has_user_changed(user: &User, data: &Value) -> bool {
    if Some(user.username.as_str()) != data.get("username").and_then(Value::as_str)
        || user.global_name.as_deref() != data.get("global_name").and_then(Value::as_str)
        || Some(user.discriminator.as_str()) != data.get("discriminator").and_then(Value::as_str)
        || user.avatar.as_deref() != data.get("avatar").and_then(Value::as_str)
    {
        return true;
    }
    if let Some(decoration) = data.get("avatar_decoration_data") {
        let old = user.avatar_decoration_data.as_ref().map(|d| d.asset.clone());
        let new = decoration_asset(Some(decoration).filter(|d| !d.is_null()));
        if old != new {
            return true;
        }
    }
    if let Some(collectibles) = data.get("collectibles") {
        let old = user
            .collectibles
            .as_ref()
            .and_then(|c| c.nameplate.as_ref())
            .and_then(|n| n.sku_id.map(|s| s.to_string()));
        let new = collectibles
            .get("nameplate")
            .filter(|n| !n.is_null())
            .and_then(|n| n.get("sku_id"))
            .and_then(|s| match s {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            });
        if old != new {
            return true;
        }
    }
    if let Some(primary) = data.get("primary_guild") {
        let old = user.primary_guild.clone().unwrap_or_default();
        let new = if primary.is_null() {
            Default::default()
        } else {
            crate::types::user::PrimaryGuild::from_payload(primary)
        };
        if old.identity_guild_id != new.identity_guild_id
            || old.identity_enabled != new.identity_enabled
            || old.tag != new.tag
            || old.badge != new.badge
        {
            return true;
        }
    }
    false
}

impl Core<'_> {
    /// The `userUpdate` check of PRESENCE_UPDATE and GUILD_MEMBER_UPDATE: a new or changed full
    /// user updates the cache and emits `userUpdate`.
    fn check_user_change(&mut self, user: &Value) -> Result<()> {
        let id: UserId = json::id(user, "id").unwrap_or_default();
        let cached = self.client.users().get(&id);
        let old_user = cached
            .as_ref()
            .filter(|u| has_user_changed(u, user))
            .map(|u| OldUser::of(u));
        if cached.is_none() || old_user.is_some() {
            let user = self.client.users().update(user, self.client)?;
            self.emit(Event::UserUpdate { user, old_user });
        }
        Ok(())
    }

    pub(super) fn presence_update(&mut self, d: &mut Value, packet: &Value) -> Result<()> {
        let user = d.get("user").cloned().unwrap_or(Value::Null);
        if json::has(&user, "username") {
            self.check_user_change(&user)?;
        }
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(format!("Rogue presence update: {packet}"), true);
            return Ok(());
        };
        let uid: UserId = json::id(&user, "id").unwrap_or_default();
        *d = with(d, "id", id_value(uid));
        let old_presence = guild.members.get(&uid).map(|m| Presence {
            activities: m.activities.clone(),
            client_status: m.client_status.clone(),
            status: m.status.clone(),
        });
        let full = user.get("username").is_some_and(json::is_truthy);
        if (old_presence.is_none() && full) || old_presence.is_some() {
            let other = guild.members.update(d, self.member_ctx(&guild))?;
            guild.sync_voice_member(&other);
            self.emit(Event::PresenceUpdate { other, old_presence });
        }
        Ok(())
    }

    pub(super) fn typing_start(&mut self, d: &Value) -> Result<()> {
        let mut member = None;
        if let Some(guild) = self.guild_of(d, "guild_id")
            && let Some(data) = json::non_null(d, "member")
        {
            let data = with(data, "id", d.get("user_id").cloned().unwrap_or(Value::Null));
            let updated = guild.members.update(&data, self.member_ctx(&guild))?;
            guild.sync_voice_member(&updated);
            member = Some(updated);
        }
        if self.has_listeners() {
            self.emit(Event::TypingStart {
                channel: self.possibly_channel(d, "channel_id"),
                user: self.possibly_user(d, "user_id"),
                member,
            });
        }
        Ok(())
    }

    pub(super) fn guild_member_add(&mut self, d: &mut Value) -> Result<()> {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!("Missing guild {} in GUILD_MEMBER_ADD", raw(d, "guild_id")),
                false,
            );
            return Ok(());
        };
        let uid = d.get("user").and_then(|u| u.get("id")).cloned().unwrap_or(Value::Null);
        *d = with(d, "id", uid);
        let guild = self
            .client
            .guilds()
            .modify(&guild.id, |g| g.member_count = g.member_count.map(|c| c + 1))
            .unwrap_or(guild);
        let member = guild.members.add_raw(d, self.member_ctx(&guild), false)?;
        self.emit(Event::GuildMemberAdd { guild, member });
        Ok(())
    }

    pub(super) fn guild_member_update(&mut self, d: &mut Value) -> Result<()> {
        let user = d.get("user").cloned().unwrap_or(Value::Null);
        if !self.intents().contains(Intents::GUILD_PRESENCES) && json::has(&user, "username") {
            self.check_user_change(&user)?;
        }
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!("Missing guild {} in GUILD_MEMBER_UPDATE", raw(d, "guild_id")),
                false,
            );
            return Ok(());
        };
        let uid: UserId = json::id(&user, "id").unwrap_or_default();
        *d = with(d, "id", id_value(uid));
        let old_member = guild.members.get(&uid).map(|m| OldMember::of(&m));
        let member = guild.members.update(d, self.member_ctx(&guild))?;
        guild.sync_voice_member(&member);
        self.emit(Event::GuildMemberUpdate {
            guild,
            member,
            old_member,
        });
        Ok(())
    }

    pub(super) fn guild_member_remove(&mut self, d: &mut Value) {
        let user = d.get("user").cloned().unwrap_or(Value::Null);
        let uid: UserId = json::id(&user, "id").unwrap_or_default();
        if self.is_bot(Some(uid)) {
            return;
        }
        let Some(guild) = self.guild_of(d, "guild_id") else {
            return;
        };
        let guild = self
            .client
            .guilds()
            .modify(&guild.id, |g| {
                g.member_count = g.member_count.map(|c| c.saturating_sub(1))
            })
            .unwrap_or(guild);
        *d = with(d, "id", id_value(uid));
        let member = match guild.members.remove(&uid) {
            Some(m) => RemovedMember::Cached(m),
            None => RemovedMember::Partial(MemberPartial {
                id: uid,
                user: Arc::new(User::new(&user, self.client)),
            }),
        };
        self.emit(Event::GuildMemberRemove { guild, member });
    }

    pub(super) fn guild_members_chunk(&mut self, d: &Value) -> Result<()> {
        let guild_id: GuildId = json::id(d, "guild_id").unwrap_or_default();
        let Some(guild) = self.client.guilds().get(&guild_id) else {
            let state = if self.client.unavailable_guilds().has(&guild_id) {
                "unavailable"
            } else {
                "missing"
            };
            self.debug(
                format!(
                    "Received GUILD_MEMBERS_CHUNK, but guild {} is {state}",
                    raw(d, "guild_id")
                ),
                true,
            );
            return Ok(());
        };
        let ctx = self.member_ctx(&guild);
        let mut members = Vec::new();
        for member in d.get("members").and_then(Value::as_array).into_iter().flatten() {
            let uid = member
                .get("user")
                .and_then(|u| u.get("id"))
                .cloned()
                .unwrap_or(Value::Null);
            members.push(guild.members.add_raw(&with(member, "id", uid), ctx, false)?);
        }
        for presence in d.get("presences").and_then(Value::as_array).into_iter().flatten() {
            if let Some(uid) = presence.get("user").and_then(|u| json::id::<UserId>(u, "id"))
                && let Some(member) = guild.members.modify(&uid, |m| m.update(presence, ctx))
            {
                guild.sync_voice_member(&member);
            }
        }
        let nonce = json::string(d, "nonce").unwrap_or_default();
        if let Some(request) = self.st.request_members.get_mut(&nonce) {
            request.members.extend(members.iter().cloned());
        }
        let index = d.get("chunk_index").and_then(Value::as_i64);
        let count = d.get("chunk_count").and_then(Value::as_i64);
        if let (Some(index), Some(count)) = (index, count)
            && index >= count.saturating_sub(1)
        {
            if let Some(request) = self.st.request_members.shift_remove(&nonce) {
                request.resolve();
            }
            if self.st.get_all_users_count.shift_remove(&guild.id).is_some() {
                self.check_ready();
            }
        }
        self.emit(Event::GuildMemberChunk { guild, members });
        self.st.last_heartbeat_ack = true;
        Ok(())
    }

    pub(super) fn voice_state_update(&mut self, d: &mut Value) -> Result<()> {
        // The bot's own voice state drives its voice connection.
        #[cfg(feature = "voice")]
        self.own_voice_state(d);
        if !json::has(d, "self_stream") {
            *d = with(d, "self_stream", Value::Bool(false));
        }
        let Some(guild) = self.guild_of(d, "guild_id") else {
            return Ok(());
        };
        let uid: UserId = json::id(d, "user_id").unwrap_or_default();
        *d = with(d, "id", id_value(uid));
        let ctx = self.member_ctx(&guild);
        if !guild.members.has(&uid) {
            let Some(member) = json::non_null(d, "member") else {
                self.emit(Event::VoiceStateUpdate {
                    member: VoiceStateMember::Uncached(UncachedMemberVoiceState {
                        id: uid,
                        voice_state: OldVoiceState::from_payload(d),
                    }),
                    old_state: None,
                });
                return Ok(());
            };
            guild.members.add_raw(&with(member, "id", id_value(uid)), ctx, false)?;
            if let Some(channel) = guild
                .channels
                .find(|c| c.is_voice() && c.voice_members().is_some_and(|v| v.has(&uid)))
            {
                if let Some(voice_members) = channel.voice_members() {
                    voice_members.remove(&uid);
                }
                self.debug(format!("VOICE_STATE_UPDATE member null but in channel: {uid}"), true);
            }
        }
        let Some(before) = guild.members.get(&uid).map(|m| m.voice_state()) else {
            return Ok(());
        };
        let old_state = OldVoiceState::of(&before);
        let old_channel_id = before.channel_id;
        let Some(member) = guild.members.modify(&uid, |m| m.update(d, ctx)) else {
            return Ok(());
        };
        // Same channel (mute, deaf...): the copy in the channel's voice members follows.
        guild.sync_voice_member(&member);
        let new_channel_id: Option<ChannelId> = json::id(d, "channel_id");
        if old_channel_id != new_channel_id {
            let mut old_channel = None;
            if let Some(id) = old_channel_id {
                old_channel = guild.channels.get(&id);
                if old_channel.as_ref().is_some_and(|c| !c.is_voice()) {
                    self.warn(format!("Old channel not a recognized voice channel: {id}"), true);
                    old_channel = None;
                }
            }
            let new_channel = new_channel_id
                .and_then(|id| guild.channels.get(&id))
                .filter(|c| c.is_voice());
            match (new_channel, old_channel) {
                (Some(new_channel), Some(old_channel)) => {
                    if let Some(v) = old_channel.voice_members() {
                        v.remove(&uid);
                    }
                    let member = new_channel
                        .voice_members()
                        .map_or_else(|| Arc::clone(&member), |v| v.set((*member).clone()));
                    self.emit(Event::VoiceChannelSwitch {
                        member,
                        new_channel,
                        old_channel,
                    });
                }
                (Some(new_channel), None) => {
                    let member = new_channel
                        .voice_members()
                        .map_or_else(|| Arc::clone(&member), |v| v.set((*member).clone()));
                    self.emit(Event::VoiceChannelJoin { member, new_channel });
                }
                (None, Some(old_channel)) => {
                    if let Some(v) = old_channel.voice_members() {
                        v.remove(&uid);
                    }
                    self.emit(Event::VoiceChannelLeave {
                        member: Arc::clone(&member),
                        old_channel,
                    });
                }
                (None, None) => {}
            }
        }
        if OldVoiceState::of(&member.voice_state()) != old_state {
            self.emit(Event::VoiceStateUpdate {
                member: VoiceStateMember::Member(member),
                old_state: Some(old_state),
            });
        }
        Ok(())
    }
}
