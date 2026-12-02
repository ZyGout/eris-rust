//! The dispatch events of guilds, roles, emojis and stickers, and READY / RESUMED.

use serde_json::Value;

use super::misc::raw;
use super::pretty;
use crate::constants::{ChannelType, GATEWAY_VERSION};
use crate::error::Result;
use crate::events::{Event, OldGuild, OldRole, PossiblyUncached};
use crate::gateway::shard::{Core, ShardStatus};
use crate::id::{ChannelId, GuildId, RoleId, UserId};
use crate::structures::dm_channel::DmChannel;
use crate::types::guild::{Emoji, Sticker};
use crate::types::presence::Status;
use crate::util::json;

impl Core<'_> {
    pub(super) fn guild_create(&mut self, d: &Value) -> Result<()> {
        let id: GuildId = json::id(d, "id").unwrap_or_default();
        if d.get("unavailable").is_some_and(json::is_truthy) {
            self.client.guilds().remove(&id);
            let guild = self.client.unavailable_guilds().add_raw(d, self.client, false)?;
            self.emit(Event::UnavailableGuildCreate { guild });
            return Ok(());
        }
        let guild = self.create_guild(d)?;
        if self.ready() {
            if self.client.unavailable_guilds().remove(&id).is_some() {
                self.emit(Event::GuildAvailable { guild });
            } else {
                self.emit(Event::GuildCreate { guild });
            }
        } else {
            self.client.unavailable_guilds().remove(&id);
            self.restart_guild_create_timeout();
        }
        Ok(())
    }

    pub(super) fn guild_update(&mut self, d: &Value) -> Result<()> {
        let id: GuildId = json::id(d, "id").unwrap_or_default();
        let Some(guild) = self.client.guilds().get(&id) else {
            self.debug(format!("Guild {} undefined in GUILD_UPDATE", raw(d, "id")), false);
            return Ok(());
        };
        let old_guild = Box::new(OldGuild::of(&guild));
        let guild = self.client.guilds().update(d, self.client)?;
        self.emit(Event::GuildUpdate { guild, old_guild });
        Ok(())
    }

    pub(super) fn guild_delete(&mut self, d: &Value) -> Result<()> {
        // A voice connection of the guild is left there once voice exists (voice milestone).
        let id: GuildId = json::id(d, "id").unwrap_or_default();
        self.client.inner.guild_shard_map.remove(&id);
        let guild = self.client.guilds().remove(&id);
        if let Some(guild) = &guild {
            for channel in guild.channels.keys() {
                self.client.inner.channel_guild_map.remove(&channel);
            }
            for thread in guild.threads.keys() {
                self.client.inner.thread_guild_map.remove(&thread);
            }
        }
        if d.get("unavailable").is_some_and(json::is_truthy) {
            let guild = self.client.unavailable_guilds().add_raw(d, self.client, false)?;
            self.emit(Event::GuildUnavailable { guild });
        } else {
            self.emit(Event::GuildDelete {
                guild: PossiblyUncached::from_cache(guild, id),
            });
        }
        Ok(())
    }

    pub(super) fn guild_ban(&mut self, d: &Value, add: bool) -> Result<()> {
        let guild = self.possibly_guild(d, "guild_id");
        let user = self
            .client
            .users()
            .update(d.get("user").unwrap_or(&Value::Null), self.client)?;
        self.emit(if add {
            Event::GuildBanAdd { guild, user }
        } else {
            Event::GuildBanRemove { guild, user }
        });
        Ok(())
    }

    pub(super) fn guild_role_create(&mut self, d: &Value) -> Result<()> {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!("Missing guild {} in GUILD_ROLE_CREATE", raw(d, "guild_id")),
                false,
            );
            return Ok(());
        };
        let role = guild
            .roles
            .add_raw(d.get("role").unwrap_or(&Value::Null), (self.client, guild.id), false)?;
        self.emit(Event::GuildRoleCreate { guild, role });
        Ok(())
    }

    pub(super) fn guild_role_update(&mut self, d: &Value) -> Result<()> {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!("Guild {} undefined in GUILD_ROLE_UPDATE", raw(d, "guild_id")),
                false,
            );
            return Ok(());
        };
        let data = d.get("role").unwrap_or(&Value::Null);
        let id: RoleId = json::id(data, "id").unwrap_or_default();
        let old_role = guild.roles.get(&id).map(|r| OldRole::of(&r));
        let role = guild.roles.update(data, (self.client, guild.id))?;
        self.emit(Event::GuildRoleUpdate { guild, role, old_role });
        Ok(())
    }

    pub(super) fn guild_role_delete(&mut self, d: &Value) {
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!("Missing guild {} in GUILD_ROLE_DELETE", raw(d, "guild_id")),
                false,
            );
            return;
        };
        let id: RoleId = json::id(d, "role_id").unwrap_or_default();
        let Some(role) = guild.roles.remove(&id) else {
            self.debug(
                format!("Missing role {} in GUILD_ROLE_DELETE", raw(d, "role_id")),
                false,
            );
            return;
        };
        self.emit(Event::GuildRoleDelete { guild, role });
    }

    pub(super) fn guild_emojis_update(&mut self, d: &Value) {
        let id: GuildId = json::id(d, "guild_id").unwrap_or_default();
        let event = match self.client.guilds().get(&id) {
            Some(guild) => {
                let old_emojis = guild.emojis.clone();
                let guild = self.client.guilds().modify(&id, |g| g.update(d)).unwrap_or(guild);
                Event::GuildEmojisUpdate {
                    emojis: guild.emojis.clone(),
                    guild: PossiblyUncached::Cached(guild),
                    old_emojis: Some(old_emojis),
                }
            }
            None => Event::GuildEmojisUpdate {
                guild: PossiblyUncached::Uncached { id },
                emojis: json::typed::<Vec<Emoji>>(d, "emojis").unwrap_or_default(),
                old_emojis: None,
            },
        };
        self.emit(event);
    }

    pub(super) fn guild_stickers_update(&mut self, d: &Value) {
        let id: GuildId = json::id(d, "guild_id").unwrap_or_default();
        let event = match self.client.guilds().get(&id) {
            Some(guild) => {
                let old_stickers = guild.stickers.clone();
                let guild = self.client.guilds().modify(&id, |g| g.update(d)).unwrap_or(guild);
                Event::GuildStickersUpdate {
                    stickers: guild.stickers.clone(),
                    guild: PossiblyUncached::Cached(guild),
                    old_stickers: Some(old_stickers),
                }
            }
            None => Event::GuildStickersUpdate {
                guild: PossiblyUncached::Uncached { id },
                stickers: json::typed::<Vec<Sticker>>(d, "stickers").unwrap_or_default(),
                old_stickers: None,
            },
        };
        self.emit(event);
    }

    /// READY and RESUMED.
    pub(super) fn ready_event(&mut self, t: &str, d: &Value) -> Result<()> {
        self.st.connect_attempts = 0;
        self.st.reconnect_interval = 1000;
        self.shard.connecting.store(false, std::sync::atomic::Ordering::SeqCst);
        self.st.connect_timeout = None;
        self.set_status(ShardStatus::Ready);
        self.st.presence.status = Status::Online;
        self.ready_packet();
        if t == "RESUMED" {
            self.heartbeat(false);
            self.st.pre_ready = true;
            self.set_ready(true);
            self.shard_resume();
            return Ok(());
        }
        let mut resume_url = format!("{}?v={GATEWAY_VERSION}&encoding=json", raw(d, "resume_gateway_url"));
        if self.client.options().compress() {
            resume_url.push_str("&compress=zlib-stream");
        }
        self.st.resume_url = Some(resume_url);

        let user = self.client.set_user(d.get("user").unwrap_or(&Value::Null));
        if user.bot {
            self.client.state().bot = true;
            let mut token = self
                .client
                .inner
                .token
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !token.starts_with("Bot ") {
                *token = format!("Bot {token}");
            }
        } else {
            self.warn(
                "User accounts are against Discord Terms of Service and not supported",
                false,
            );
        }
        if let Some(trace) = d.get("_trace").filter(|t| json::is_truthy(t)) {
            self.st.discord_server_trace = Some(trace.clone());
        }
        self.set_session(json::string(d, "session_id"));

        let guilds = d.get("guilds").and_then(Value::as_array).cloned().unwrap_or_default();
        for guild in &guilds {
            let id: GuildId = json::id(guild, "id").unwrap_or_default();
            if guild.get("unavailable").is_some_and(json::is_truthy) {
                self.client.guilds().remove(&id);
                self.client.unavailable_guilds().add_raw(guild, self.client, true)?;
            } else {
                let guild = self.create_guild(guild)?;
                self.client.unavailable_guilds().remove(&guild.id);
            }
        }
        for channel in d
            .get("private_channels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let kind = json::uint(channel, "type");
            if kind.is_none() || kind == Some(ChannelType::Dm.value()) {
                let id: ChannelId = json::id(channel, "id").unwrap_or_default();
                if let Some(recipient) = channel
                    .get("recipients")
                    .and_then(|r| r.get(0))
                    .and_then(|r| json::id::<UserId>(r, "id"))
                {
                    self.client.inner.dm_channel_map.insert(recipient, id);
                }
                self.client
                    .dm_channels()
                    .add(DmChannel::new(channel, self.client), true);
            } else {
                self.warn(
                    format!("Unhandled READY private_channel type: {}", pretty(channel)),
                    false,
                );
            }
        }
        self.client.set_application(d.get("application"));

        self.st.pre_ready = true;
        self.emit(Event::ShardPreReady { shard_id: self.id() });
        if !self.client.unavailable_guilds().is_empty() && !guilds.is_empty() {
            self.restart_guild_create_timeout();
        } else {
            self.check_ready();
        }
        Ok(())
    }
}
