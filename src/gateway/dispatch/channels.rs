//! The dispatch events of channels.

use std::sync::Arc;

use serde_json::Value;

use super::misc::raw;
use super::pretty;
use crate::constants::ChannelType;
use crate::events::{Event, OldGuildChannel};
use crate::gateway::shard::Core;
use crate::id::{ChannelId, GuildId};
use crate::structures::channel::AnyChannel;
use crate::util::json;

impl Core<'_> {
    pub(super) fn channel_create(&mut self, d: &Value, packet: &Value) {
        let channel = AnyChannel::from_payload(d, self.client);
        if !json::non_null(d, "guild_id").is_some_and(json::is_truthy) {
            self.warn(format!("Unhandled CHANNEL_CREATE type: {}", pretty(packet)), false);
            return;
        }
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!(
                    "Received CHANNEL_CREATE for channel in missing guild {}",
                    raw(d, "guild_id")
                ),
                false,
            );
            return;
        };
        guild.channels.add(channel.clone(), false);
        self.client.inner.channel_guild_map.insert(channel.id(), guild.id);
        self.emit(Event::ChannelCreate {
            channel: Arc::new(channel),
        });
    }

    pub(super) fn channel_update(&mut self, d: &Value, packet: &Value) {
        let id: ChannelId = json::id(d, "id").unwrap_or_default();
        let Some(channel) = self.client.get_channel(id) else {
            return;
        };
        let old_channel = OldGuildChannel::of(&channel).map(Box::new);
        if old_channel.is_none() {
            self.warn(
                format!(
                    "Unexpected CHANNEL_UPDATE for channel {} with type {}",
                    raw(d, "id"),
                    channel.kind().value()
                ),
                false,
            );
        }
        let old_type = channel.kind().value();
        let new_type = json::uint(d, "type");
        let channel = if new_type == Some(old_type) {
            let client = self.client;
            client.modify_channel(id, |c| c.update(d, client)).unwrap_or(channel)
        } else {
            self.debug(
                format!(
                    "Channel {} changed from type {old_type} to {}",
                    raw(d, "id"),
                    raw(d, "type")
                ),
                false,
            );
            let new_channel = AnyChannel::from_payload(d, self.client);
            if json::non_null(d, "guild_id").is_some_and(json::is_truthy) {
                let Some(guild) = self.guild_of(d, "guild_id") else {
                    self.debug(
                        format!(
                            "Received CHANNEL_UPDATE for channel in missing guild {}",
                            raw(d, "guild_id")
                        ),
                        false,
                    );
                    return;
                };
                guild.channels.remove(&id);
                guild.channels.add(new_channel.clone(), false);
            } else if let AnyChannel::Dm(_) = channel {
                self.client.dm_channels().remove(&id);
                if let AnyChannel::Dm(dm) = &new_channel {
                    self.client.dm_channels().add(dm.clone(), false);
                }
            } else {
                self.warn(format!("Unhandled CHANNEL_UPDATE type: {}", pretty(packet)), false);
                return;
            }
            new_channel
        };
        self.emit(Event::ChannelUpdate {
            channel: Arc::new(channel),
            old_channel,
        });
    }

    pub(super) fn channel_delete(&mut self, d: &Value, packet: &Value) {
        let id: ChannelId = json::id(d, "id").unwrap_or_default();
        let kind = json::uint(d, "type");
        if kind.is_none() || kind == Some(ChannelType::Dm.value()) {
            if self.id() == 0
                && let Some(channel) = self.client.dm_channels().remove(&id)
            {
                if let Some(recipient) = channel.recipients.values().first() {
                    self.client.inner.dm_channel_map.remove(&recipient.id);
                }
                self.emit(Event::ChannelDelete {
                    channel: Arc::new(AnyChannel::Dm((*channel).clone())),
                });
            }
            return;
        }
        if !json::non_null(d, "guild_id").is_some_and(json::is_truthy) {
            self.warn(format!("Unhandled CHANNEL_DELETE type: {}", pretty(packet)), false);
            return;
        }
        self.client.inner.channel_guild_map.remove(&id);
        let guild_id: GuildId = json::id(d, "guild_id").unwrap_or_default();
        let Some(guild) = self.client.guilds().get(&guild_id) else {
            self.debug(format!("Missing guild {} in CHANNEL_DELETE", raw(d, "guild_id")), false);
            return;
        };
        let Some(channel) = guild.channels.remove(&id) else {
            return;
        };
        if channel.is_voice()
            && let Some(voice_members) = channel.voice_members()
        {
            for member in voice_members.values() {
                voice_members.remove(&member.id);
                self.emit(Event::VoiceChannelLeave {
                    member,
                    old_channel: Arc::clone(&channel),
                });
            }
        }
        self.emit(Event::ChannelDelete { channel });
    }

    pub(super) fn channel_pins_update(&mut self, d: &Value) {
        let id: ChannelId = json::id(d, "channel_id").unwrap_or_default();
        let Some(channel) = self.client.get_channel(id) else {
            self.debug(
                format!("CHANNEL_PINS_UPDATE target channel {} not found", raw(d, "channel_id")),
                false,
            );
            return;
        };
        let old_timestamp = channel.last_pin_timestamp();
        let timestamp = json::timestamp(d, "last_pin_timestamp");
        let channel = self
            .client
            .modify_channel(id, |c| c.set_last_pin_timestamp(timestamp))
            .unwrap_or(channel);
        self.emit(Event::ChannelPinUpdate {
            channel: Arc::new(channel),
            timestamp,
            old_timestamp,
        });
    }
}
