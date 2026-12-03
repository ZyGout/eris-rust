//! What the dispatch events do to the voice connections (Eris's `VOICE_SERVER_UPDATE`, the bot's
//! own `VOICE_STATE_UPDATE`, `GUILD_DELETE` and the guild constructor's `seedVoiceConnections`).
//! The voice connections send on the shard, so each action runs once the shard's lock is
//! released.

use serde_json::Value;

use crate::client::VoiceAction;
use crate::gateway::shard::{After, Core};
use crate::id::{ChannelId, GuildId, UserId};
use crate::structures::guild::Guild;
use crate::util::json;
use crate::voice::VoiceServerUpdateData;

impl Core<'_> {
    /// `VOICE_SERVER_UPDATE`: the payload, completed with the shard's session, the bot user and
    /// the shard, goes to the voice connection manager; no client event.
    pub(super) fn voice_server_update(&mut self, d: &Value) {
        let data = VoiceServerUpdateData {
            guild_id: json::id(d, "guild_id").unwrap_or_default(),
            endpoint: json::string(d, "endpoint"),
            token: json::string(d, "token"),
            session_id: self.shard.session(),
            user_id: self.client.user().map(|u| u.id),
            shard: Some(self.shard_handle()),
        };
        self.defer(After::Voice(VoiceAction::ServerUpdate(data)));
    }

    /// The bot's own voice state in a guild with a voice connection: a null channel leaves the
    /// connection, another channel switches it.
    pub(super) fn own_voice_state(&mut self, d: &Value) {
        let Some(guild) = json::id::<GuildId>(d, "guild_id").filter(|g| g.get() != 0) else {
            return;
        };
        let user: Option<UserId> = json::id(d, "user_id");
        if user.is_none() || user != self.client.user().map(|u| u.id) {
            return;
        }
        if self.client.voice_connections().get(guild).is_none() {
            return;
        }
        let channel = json::id::<ChannelId>(d, "channel_id");
        self.defer(After::Voice(VoiceAction::OwnState { guild, channel }));
    }

    /// `GUILD_DELETE` of a guild with a voice connection: called before the guild is forgotten.
    pub(super) fn guild_delete_voice(&mut self, guild: GuildId) {
        if self.client.voice_connections().get(guild).is_none() {
            return;
        }
        let channels = self
            .client
            .inner
            .channel_guild_map
            .entries()
            .into_iter()
            .filter(|(_, g)| *g == guild)
            .map(|(c, _)| c)
            .collect();
        let shard = self.client.guild_shard_id(guild);
        self.defer(After::Voice(VoiceAction::GuildDelete { guild, channels, shard }));
    }

    /// `seedVoiceConnections`: a voice state of the bot user (a cached member) in a new guild
    /// without voice connection rejoins its channel once the guild is cached.
    pub(crate) fn seed_voice_connection(&mut self, guild: &Guild, data: &Value) {
        if !self.client.options().seed_voice_connections {
            return;
        }
        let Some(bot) = self.client.user().map(|u| u.id) else {
            return;
        };
        if !guild.members.has(&bot) || self.client.voice_connections().get(guild.id).is_some() {
            return;
        }
        let Some(states) = data.get("voice_states").and_then(Value::as_array) else {
            return;
        };
        for state in states {
            if json::id::<UserId>(state, "user_id") == Some(bot)
                && let Some(channel) = json::id::<ChannelId>(state, "channel_id")
            {
                self.defer(After::Voice(VoiceAction::Seed {
                    guild: guild.id,
                    channel,
                }));
            }
        }
    }
}
