//! The voice methods of the client (Eris's `joinVoiceChannel`, `leaveVoiceChannel` and
//! `closeVoiceConnection`), behind the `voice` feature.

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{GatewayOpcode, Permissions};
use crate::error::{Error, Result};
use crate::id::{ChannelId, GuildId};
use crate::voice::{JoinVoiceChannelOptions, VoiceConnection, VoiceConnectionManager, VoiceServerUpdateData};

impl Client {
    /// The voice connections, by guild (Eris's `voiceConnections`).
    pub fn voice_connections(&self) -> &VoiceConnectionManager {
        &self.inner.voice_connections
    }

    /// Sends a voice state update (op 4) on a shard, which must exist (Eris throws on a missing
    /// shard).
    fn send_voice_state(&self, shard_id: u32, data: Value) -> Result<()> {
        let shard = self
            .shards()
            .get(&shard_id)
            .ok_or_else(|| Error::Invalid(format!("Shard {shard_id} does not exist")))?;
        shard.send_ws(GatewayOpcode::VoiceStateUpdate, data, false)
    }

    /// Joins a voice channel and resolves with its voice connection once ready (Eris's
    /// `joinVoiceChannel`). The channel must be cached; when the bot member is cached it needs
    /// `voiceConnect` there. `opus_only` defaults to the client option.
    pub async fn join_voice_channel(
        &self,
        channel_id: ChannelId,
        mut options: JoinVoiceChannelOptions,
    ) -> Result<VoiceConnection> {
        if channel_id.get() == 0 {
            return Err(Error::Invalid(format!("Invalid channel ID: {channel_id}")));
        }
        let channel = self
            .get_channel(channel_id)
            .ok_or_else(|| Error::Invalid("Channel not found".into()))?;
        let guild_id = self.channel_guild_id(channel_id);
        if let (Some(gc), Some(user)) = (channel.as_guild_channel(), self.user())
            && self.guilds().get(&gc.guild_id).is_some_and(|g| g.members.has(&user.id))
        {
            let allowed = channel
                .permissions_of(user.id)
                .is_ok_and(|p| p.allow.contains(Permissions::VOICE_CONNECT));
            if !allowed {
                return Err(Error::Invalid(
                    "Insufficient permission to connect to voice channel".into(),
                ));
            }
        }
        let shard_id = guild_id.and_then(|g| self.guild_shard_id(g)).unwrap_or(0);
        self.send_voice_state(
            shard_id,
            json!({
                "guild_id": guild_id,
                "channel_id": channel_id,
                "self_mute": options.self_mute,
                "self_deaf": options.self_deaf,
            }),
        )?;
        if options.opus_only.is_none() {
            options.opus_only = Some(self.options().opus_only);
        }
        // Eris joins with an undefined guild id for a channel outside a guild; no voice server
        // ever answers that join, so it times out the same way here.
        self.voice_connections()
            .join(guild_id.unwrap_or_default(), channel_id, options)
            .await
    }

    /// Leaves the voice channel of the guild that owns a channel (Eris's `leaveVoiceChannel`);
    /// nothing when the channel's guild is unknown.
    pub fn leave_voice_channel(&self, channel_id: ChannelId) -> Result<()> {
        if channel_id.get() == 0 {
            return Ok(());
        }
        let Some(guild_id) = self.channel_guild_id(channel_id) else {
            return Ok(());
        };
        self.close_voice_connection(guild_id)
    }

    /// Leaves the voice channel of a guild and closes its voice connection (Eris's
    /// `closeVoiceConnection`).
    pub fn close_voice_connection(&self, guild_id: GuildId) -> Result<()> {
        let shard_id = self.guild_shard_id(guild_id).unwrap_or(0);
        self.close_voice_connection_on(shard_id, guild_id)
    }

    /// `closeVoiceConnection` with the shard already resolved (the shard resolves it before
    /// forgetting a deleted guild).
    pub(crate) fn close_voice_connection_on(&self, shard_id: u32, guild_id: GuildId) -> Result<()> {
        self.send_voice_state(
            shard_id,
            json!({
                "guild_id": (guild_id.get() != 0).then_some(guild_id),
                "channel_id": null,
                "self_mute": false,
                "self_deaf": false,
            }),
        )?;
        self.voice_connections().leave(guild_id);
        Ok(())
    }
}

/// What a shard asks of the voice connections once its lock is released.
pub(crate) enum VoiceAction {
    /// `VOICE_SERVER_UPDATE`, completed by the shard.
    ServerUpdate(VoiceServerUpdateData),
    /// The bot's own voice state in a guild with a voice connection: `None` leaves, another
    /// channel switches the connection to it (reactively).
    OwnState { guild: GuildId, channel: Option<ChannelId> },
    /// `GUILD_DELETE` of a guild with a voice connection: its channels and shard as they were
    /// before the guild was forgotten.
    GuildDelete {
        guild: GuildId,
        channels: Vec<ChannelId>,
        shard: Option<u32>,
    },
    /// `seed_voice_connections`: the bot was in a voice channel of a new guild.
    Seed { guild: GuildId, channel: ChannelId },
}

impl Client {
    /// Runs a voice action of a shard.
    pub(crate) fn run_voice_action(&self, action: VoiceAction) {
        match action {
            VoiceAction::ServerUpdate(data) => self.voice_connections().voice_server_update(data),
            VoiceAction::OwnState { guild, channel } => {
                let Some(connection) = self.voice_connections().get(guild) else {
                    return;
                };
                match channel {
                    None => self.voice_connections().leave(guild),
                    Some(channel) if connection.channel_id() != Some(channel) => {
                        connection.switch_channel(Some(channel), true);
                    }
                    Some(_) => {}
                }
            }
            VoiceAction::GuildDelete { guild, channels, shard } => {
                let Some(connection) = self.voice_connections().get(guild) else {
                    return;
                };
                let Some(channel) = connection.channel_id() else {
                    self.voice_connections().leave(guild);
                    return;
                };
                // Eris's leaveVoiceChannel(channel), with the maps as they were before the delete.
                let target = if channels.contains(&channel) {
                    Some((guild, shard.unwrap_or(0)))
                } else {
                    self.channel_guild_id(channel)
                        .map(|g| (g, self.guild_shard_id(g).unwrap_or(0)))
                };
                if let Some((guild, shard)) = target
                    && let Err(error) = self.close_voice_connection_on(shard, guild)
                {
                    self.emit(crate::events::Event::Error {
                        error: std::sync::Arc::new(error),
                        shard_id: shard.into(),
                    });
                }
            }
            VoiceAction::Seed { guild, channel } => {
                if self.voice_connections().get(guild).is_some() {
                    return;
                }
                let client = self.clone();
                tokio::spawn(async move {
                    let _ = client
                        .join_voice_channel(channel, JoinVoiceChannelOptions::default())
                        .await;
                });
            }
        }
    }
}
