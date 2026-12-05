//! The dispatch events of auto moderation, voice channel data, webhooks, audit logs,
//! monetization, integrations, rate limits, stage instances, scheduled events, soundboard
//! sounds, channel info, invites and users.

use std::sync::Arc;

use serde_json::{Value, json};

use super::with;
use crate::error::Result;
use crate::events::{
    AutoModerationActionExecution, ChannelInfo, DeletedGuildIntegration, Event, GatewayRateLimit, GatewayRateLimitMeta,
    OldAutoModerationRule, OldGuildScheduledEvent, OldGuildSoundboardSound, OldStageInstance, OldUser,
    OldVoiceChannelStartTime, PossiblyUncached, PossiblyUncachedGuildScheduledEvent,
    PossiblyUncachedGuildSoundboardSound, UpdatedStageInstance, VoiceChannelEffect, VoiceStatus, WebhookData,
};
use crate::gateway::shard::Core;
use crate::id::{ChannelId, GuildId, IntegrationId, ScheduledEventId, SoundId, UserId};
use crate::structures::auto_moderation_rule::AutoModerationRule;
use crate::structures::entitlement::Entitlement;
use crate::structures::guild_audit_log_entry::GuildAuditLogEntry;
use crate::structures::guild_integration::GuildIntegration;
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::invite::{Invite, InviteChannel, InviteGuild};
use crate::structures::soundboard_sound::SoundboardSound;
use crate::structures::stage_instance::StageInstance;
use crate::structures::subscription::Subscription;
use crate::util::json;

/// `packet.d[key]` as Eris prints it in a template string (`undefined` when absent).
pub(crate) fn raw(d: &Value, key: &str) -> String {
    match d.get(key) {
        None => "undefined".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

impl Core<'_> {
    pub(super) fn auto_moderation_action_execution(&mut self, d: &Value) {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!(
                    "Missing guild {} in AUTO_MODERATION_ACTION_EXECUTION",
                    raw(d, "guild_id")
                ),
                false,
            );
            return;
        };
        self.emit(Event::AutoModerationActionExecution {
            guild,
            action: AutoModerationActionExecution::from_payload(d),
        });
    }

    pub(super) fn auto_moderation_rule_create(&mut self, d: &Value) -> Result<()> {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!("Missing guild {} in AUTO_MODERATION_RULE_CREATE", raw(d, "guild_id")),
                false,
            );
            return Ok(());
        };
        let rule = guild.auto_moderation_rules.add_raw(d, self.client, false)?;
        self.emit(Event::AutoModerationRuleCreate { guild, rule });
        Ok(())
    }

    pub(super) fn auto_moderation_rule_delete(&mut self, d: &Value) -> Result<()> {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!("Missing guild {} in AUTO_MODERATION_RULE_DELETE", raw(d, "guild_id")),
                false,
            );
            return Ok(());
        };
        let id = json::id(d, "id").unwrap_or_default();
        let rule = guild
            .auto_moderation_rules
            .remove(&id)
            .unwrap_or_else(|| Arc::new(AutoModerationRule::new(d, self.client)));
        self.emit(Event::AutoModerationRuleDelete { guild, rule });
        Ok(())
    }

    pub(super) fn auto_moderation_rule_update(&mut self, d: &Value) -> Result<()> {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!("Missing guild {} in AUTO_MODERATION_RULE_UPDATE", raw(d, "guild_id")),
                false,
            );
            return Ok(());
        };
        let id = json::id(d, "id").unwrap_or_default();
        let old_rule = guild
            .auto_moderation_rules
            .get(&id)
            .map(|r| OldAutoModerationRule::of(&r));
        let rule = guild.auto_moderation_rules.update(d, self.client)?;
        self.emit(Event::AutoModerationRuleUpdate { guild, rule, old_rule });
        Ok(())
    }

    pub(super) fn voice_channel_status_update(&mut self, d: &Value) {
        let id: ChannelId = json::id(d, "id").unwrap_or_default();
        let Some(channel) = self.client.get_channel(id) else {
            return;
        };
        let old_channel = VoiceStatus {
            status: channel.voice_status(),
        };
        let mut update = serde_json::Map::new();
        if let Some(status) = d.get("status") {
            update.insert("status".into(), status.clone());
        }
        let client = self.client;
        let channel = client
            .modify_channel(id, |c| c.update(&Value::Object(update), client))
            .unwrap_or(channel);
        self.emit(Event::VoiceChannelStatusUpdate {
            channel: Arc::new(channel),
            old_channel,
        });
    }

    pub(super) fn voice_channel_start_time_update(&mut self, d: &Value) {
        let id: ChannelId = json::id(d, "id").unwrap_or_default();
        let Some(channel) = self.client.get_channel(id) else {
            return;
        };
        let old_channel = OldVoiceChannelStartTime {
            voice_start_time: channel.voice_start_time(),
        };
        let start = d.get("voice_start_time").cloned().unwrap_or(Value::Null);
        let client = self.client;
        let channel = client
            .modify_channel(id, |c| c.update(&json!({ "voice_start_time": start }), client))
            .unwrap_or(channel);
        self.emit(Event::VoiceChannelStartTimeUpdate {
            channel: Arc::new(channel),
            old_channel,
        });
    }

    pub(super) fn voice_channel_effect_send(&mut self, d: &Value) {
        let effect = VoiceChannelEffect {
            channel: self.possibly_channel(d, "channel_id"),
            guild: self.possibly_guild(d, "guild_id"),
            user: self.possibly_user(d, "user_id"),
            emoji: json::typed(d, "emoji"),
            animation_type: json::uint(d, "animation_type").map(Into::into),
            animation_id: json::uint(d, "animation_id"),
            sound_id: json::id(d, "sound_id"),
            sound_volume: d.get("sound_volume").and_then(Value::as_f64),
        };
        self.emit(Event::VoiceChannelEffectSend { effect });
    }

    pub(super) fn webhooks_update(&mut self, d: &Value) {
        self.emit(Event::WebhooksUpdate {
            data: WebhookData {
                channel_id: json::id(d, "channel_id"),
                guild_id: json::id(d, "guild_id"),
            },
        });
    }

    pub(super) fn guild_audit_log_entry_create(&mut self, d: &Value) {
        self.emit(Event::GuildAuditLogEntryCreate {
            guild_audit_log_entry: Arc::new(GuildAuditLogEntry::new(d, self.client)),
        });
    }

    pub(super) fn entitlement(&mut self, t: &str, d: &Value) {
        let entitlement = Arc::new(Entitlement::new(d, self.client));
        self.emit(match t {
            "ENTITLEMENT_CREATE" => Event::EntitlementCreate { entitlement },
            "ENTITLEMENT_UPDATE" => Event::EntitlementUpdate { entitlement },
            _ => Event::EntitlementDelete { entitlement },
        });
    }

    pub(super) fn subscription(&mut self, t: &str, d: &Value) {
        let subscription = Arc::new(Subscription::new(d, self.client));
        self.emit(match t {
            "SUBSCRIPTION_CREATE" => Event::SubscriptionCreate { subscription },
            "SUBSCRIPTION_UPDATE" => Event::SubscriptionUpdate { subscription },
            _ => Event::SubscriptionDelete { subscription },
        });
    }

    pub(super) fn integration(&mut self, t: &str, d: &Value) {
        let guild = self.possibly_guild(d, "guild_id");
        let integration = Arc::new(GuildIntegration::new(d, guild.id(), self.client));
        self.emit(if t == "INTEGRATION_CREATE" {
            Event::IntegrationCreate { guild, integration }
        } else {
            Event::IntegrationUpdate { guild, integration }
        });
    }

    pub(super) fn integration_delete(&mut self, d: &Value) {
        self.emit(Event::IntegrationDelete {
            guild: self.possibly_guild(d, "guild_id"),
            integration: DeletedGuildIntegration {
                application_id: json::id(d, "application_id"),
                id: json::id::<IntegrationId>(d, "id").unwrap_or_default(),
            },
        });
    }

    pub(super) fn rate_limited(&mut self, d: &Value) {
        let meta = json::non_null(d, "meta").cloned().unwrap_or_else(|| json!({}));
        let opcode = json::uint(d, "opcode").unwrap_or(0);
        let nonce = json::string(&meta, "nonce");
        if opcode == crate::constants::GatewayOpcode::RequestGuildMembers.value()
            && let Some(nonce) = nonce.as_ref().filter(|n| !n.is_empty())
            && let Some(request) = self.st.request_members.shift_remove(nonce)
        {
            request.resolve();
        }
        self.emit(Event::RateLimited {
            rate_limit: GatewayRateLimit {
                meta: GatewayRateLimitMeta {
                    guild_id: json::id(&meta, "guild_id"),
                    nonce,
                },
                opcode,
                retry_after: d.get("retry_after").and_then(Value::as_f64),
            },
            shard_id: self.id(),
        });
    }

    pub(super) fn stage_instance_create(&mut self, d: &Value) -> Result<()> {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!("Missing guild {} in STAGE_INSTANCE_CREATE", raw(d, "guild_id")),
                false,
            );
            return Ok(());
        };
        let stage_instance = guild.stage_instances.add_raw(d, self.client, false)?;
        self.emit(Event::StageInstanceCreate { stage_instance });
        Ok(())
    }

    pub(super) fn stage_instance_update(&mut self, d: &Value) -> Result<()> {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.emit(Event::StageInstanceUpdate {
                stage_instance: UpdatedStageInstance::Raw(d.clone()),
                old_stage_instance: None,
            });
            return Ok(());
        };
        let id = json::id(d, "id").unwrap_or_default();
        let old_stage_instance = guild.stage_instances.get(&id).map(|s| OldStageInstance::of(&s));
        let stage_instance = guild.stage_instances.update(d, self.client)?;
        self.emit(Event::StageInstanceUpdate {
            stage_instance: UpdatedStageInstance::Cached(stage_instance),
            old_stage_instance,
        });
        Ok(())
    }

    pub(super) fn stage_instance_delete(&mut self, d: &Value) {
        let id = json::id(d, "id").unwrap_or_default();
        let stage_instance = self
            .guild_of(d, "guild_id")
            .and_then(|g| g.stage_instances.remove(&id))
            .unwrap_or_else(|| Arc::new(StageInstance::new(d, self.client)));
        self.emit(Event::StageInstanceDelete { stage_instance });
    }

    pub(super) fn guild_scheduled_event_create(&mut self, d: &Value) -> Result<()> {
        let event = match self.guild_of(d, "guild_id") {
            Some(guild) => guild.events.add_raw(d, self.client, false)?,
            None => Arc::new(GuildScheduledEvent::new(d, self.client)),
        };
        self.emit(Event::GuildScheduledEventCreate { event });
        Ok(())
    }

    pub(super) fn guild_scheduled_event_update(&mut self, d: &Value) -> Result<()> {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.emit(Event::GuildScheduledEventUpdate {
                event: Arc::new(GuildScheduledEvent::new(d, self.client)),
                old_event: None,
            });
            return Ok(());
        };
        let id = json::id(d, "id").unwrap_or_default();
        let old_event = guild.events.get(&id).map(|e| OldGuildScheduledEvent::of(&e));
        let event = guild.events.update(d, self.client)?;
        self.emit(Event::GuildScheduledEventUpdate { event, old_event });
        Ok(())
    }

    pub(super) fn guild_scheduled_event_delete(&mut self, d: &Value) {
        let id = json::id(d, "id").unwrap_or_default();
        let event = self
            .guild_of(d, "guild_id")
            .and_then(|g| g.events.remove(&id))
            .unwrap_or_else(|| Arc::new(GuildScheduledEvent::new(d, self.client)));
        self.emit(Event::GuildScheduledEventDelete { event });
    }

    pub(super) fn guild_scheduled_event_user(&mut self, d: &Value, add: bool) {
        let user = self.possibly_user(d, "user_id");
        let event_id: ScheduledEventId = json::id(d, "guild_scheduled_event_id").unwrap_or_default();
        let event = match self.guild_of(d, "guild_id") {
            None => PossiblyUncachedGuildScheduledEvent::Uncached {
                id: event_id,
                guild: self.possibly_guild(d, "guild_id"),
            },
            Some(guild) => {
                let changed = guild.events.modify(&event_id, |e| {
                    e.user_count = e
                        .user_count
                        .map(|c| if add { c.saturating_add(1) } else { c.saturating_sub(1) });
                });
                match changed {
                    Some(event) => PossiblyUncachedGuildScheduledEvent::Cached(event),
                    None => PossiblyUncachedGuildScheduledEvent::Uncached {
                        id: event_id,
                        guild: PossiblyUncached::Cached(guild),
                    },
                }
            }
        };
        self.emit(if add {
            Event::GuildScheduledEventUserAdd { event, user }
        } else {
            Event::GuildScheduledEventUserRemove { event, user }
        });
    }

    pub(super) fn guild_soundboard_sound_create(&mut self, d: &mut Value) -> Result<()> {
        *d = with(d, "id", d.get("sound_id").cloned().unwrap_or(Value::Null));
        let sound = match self.guild_of(d, "guild_id") {
            Some(guild) => guild.soundboard_sounds.add_raw(d, self.client, false)?,
            None => Arc::new(SoundboardSound::new(d, self.client)),
        };
        self.emit(Event::GuildSoundboardSoundCreate { sound });
        Ok(())
    }

    pub(super) fn guild_soundboard_sound_delete(&mut self, d: &mut Value) {
        *d = with(d, "id", d.get("sound_id").cloned().unwrap_or(Value::Null));
        let id: SoundId = json::id(d, "id").unwrap_or_default();
        let guild = self.guild_of(d, "guild_id");
        let sound = match guild.as_ref().and_then(|g| g.soundboard_sounds.remove(&id)) {
            Some(sound) => PossiblyUncachedGuildSoundboardSound::Cached(sound),
            None => PossiblyUncachedGuildSoundboardSound::Uncached {
                id,
                guild: self.possibly_guild(d, "guild_id"),
            },
        };
        self.emit(Event::GuildSoundboardSoundDelete { sound });
    }

    pub(super) fn guild_soundboard_sound_update(&mut self, d: &mut Value) -> Result<()> {
        *d = with(d, "id", d.get("sound_id").cloned().unwrap_or(Value::Null));
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.emit(Event::GuildSoundboardSoundUpdate {
                sound: Arc::new(SoundboardSound::new(d, self.client)),
                old_sound: None,
            });
            return Ok(());
        };
        let id: SoundId = json::id(d, "id").unwrap_or_default();
        let old_sound = guild
            .soundboard_sounds
            .get(&id)
            .map(|s| OldGuildSoundboardSound::of(&s));
        let sound = guild.soundboard_sounds.update(d, self.client)?;
        self.emit(Event::GuildSoundboardSoundUpdate { sound, old_sound });
        Ok(())
    }

    fn sounds_of(d: &Value) -> Vec<Value> {
        d.get("soundboard_sounds")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|s| with(s, "id", s.get("sound_id").cloned().unwrap_or(Value::Null)))
            .collect()
    }

    pub(super) fn guild_soundboard_sounds_update(&mut self, d: &Value) -> Result<()> {
        let sounds = Self::sounds_of(d);
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.emit(Event::GuildSoundboardSoundsUpdate {
                guild: self.possibly_guild(d, "guild_id"),
                sounds: sounds
                    .iter()
                    .map(|s| Arc::new(SoundboardSound::new(s, self.client)))
                    .collect(),
                old_sounds: None,
            });
            return Ok(());
        };
        let old_sounds = sounds
            .iter()
            .map(|s| {
                let id: SoundId = json::id(s, "id").unwrap_or_default();
                guild
                    .soundboard_sounds
                    .get(&id)
                    .map(|s| OldGuildSoundboardSound::of(&s))
            })
            .collect();
        let updated = sounds
            .iter()
            .map(|s| guild.soundboard_sounds.update(s, self.client))
            .collect::<Result<Vec<_>>>()?;
        self.emit(Event::GuildSoundboardSoundsUpdate {
            guild: PossiblyUncached::Cached(guild),
            sounds: updated,
            old_sounds: Some(old_sounds),
        });
        Ok(())
    }

    pub(super) fn soundboard_sounds(&mut self, d: &Value) -> Result<()> {
        let guild = self.guild_of(d, "guild_id");
        let guild_id: GuildId = json::id(d, "guild_id").unwrap_or_default();
        let sounds = Self::sounds_of(d)
            .iter()
            .map(|s| match &guild {
                Some(g) => g.soundboard_sounds.update(s, self.client),
                None => Ok(Arc::new(SoundboardSound::new(s, self.client))),
            })
            .collect::<Result<Vec<_>>>()?;
        self.emit(Event::SoundboardSounds {
            guild: PossiblyUncached::from_cache(guild, guild_id),
            sounds: sounds.clone(),
        });
        self.st.last_heartbeat_ack = true;
        let nonces: Vec<String> = self.st.request_soundboard_sounds.keys().cloned().collect();
        for nonce in nonces {
            let done = {
                let Some(request) = self.st.request_soundboard_sounds.get_mut(&nonce) else {
                    continue;
                };
                let Some(slot) = request.sounds.get_mut(&guild_id) else {
                    continue;
                };
                *slot = Some(sounds.clone());
                request.sounds.values().all(Option::is_some)
            };
            if done && let Some(request) = self.st.request_soundboard_sounds.shift_remove(&nonce) {
                request.resolve();
            }
        }
        Ok(())
    }

    pub(super) fn channel_info(&mut self, d: &Value) {
        let guild_id: GuildId = json::id(d, "guild_id").unwrap_or_default();
        let client = self.client;
        let channels: Vec<ChannelInfo> = d
            .get("channels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|info| {
                let id: ChannelId = json::id(info, "id").unwrap_or_default();
                let status = json::has(info, "status").then(|| json::string(info, "status"));
                let voice_start_time = json::has(info, "voice_start_time").then(|| {
                    json::uint(info, "voice_start_time")
                        .filter(|s| *s != 0)
                        .map(|s| s.saturating_mul(1000))
                });
                client.modify_channel(id, |c| {
                    if let Some(status) = &status {
                        c.set_voice_status(status.clone());
                    }
                    if let Some(start) = voice_start_time {
                        c.set_voice_start_time(start);
                    }
                });
                ChannelInfo {
                    id,
                    status,
                    voice_start_time,
                }
            })
            .collect();
        self.emit(Event::ChannelInfo {
            guild: self.possibly_guild(d, "guild_id"),
            channels: channels.clone(),
        });
        if let Some(requests) = self.st.request_channel_info.shift_remove(&guild_id) {
            for request in requests {
                request.resolve(channels.clone());
            }
        }
    }

    pub(super) fn invite(&mut self, d: &Value, create: bool) {
        let name = if create { "INVITE_CREATE" } else { "INVITE_DELETE" };
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(format!("Missing guild {} in {name}", raw(d, "guild_id")), false);
            return;
        };
        let channel_id: ChannelId = json::id(d, "channel_id").unwrap_or_default();
        let Some(channel) = self.client.get_channel(channel_id) else {
            self.debug(format!("Missing channel {} in {name}", raw(d, "channel_id")), false);
            return;
        };
        let mut data = d.clone();
        if let Some(o) = data.as_object_mut() {
            o.remove("guild");
            o.remove("channel");
        }
        let mut invite = Invite::new(&data, self.client);
        invite.guild = Some(InviteGuild::Cached(Arc::clone(&guild)));
        invite.channel = Some(InviteChannel::Cached(Box::new(channel)));
        let invite = Arc::new(invite);
        self.emit(if create {
            Event::InviteCreate { guild, invite }
        } else {
            Event::InviteDelete { guild, invite }
        });
    }

    pub(super) fn user_update(&mut self, d: &Value) -> Result<()> {
        let id: UserId = json::id(d, "id").unwrap_or_default();
        let old_user = self.client.users().get(&id).map(|u| OldUser::of(&u));
        let user = self.client.users().update(d, self.client)?;
        if self.is_bot(Some(id)) {
            self.client.update_user(d);
        }
        self.emit(Event::UserUpdate { user, old_user });
        Ok(())
    }
}
