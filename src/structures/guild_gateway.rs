//! The methods of [`Guild`] that go through the gateway connection of the guild's shard.

use std::sync::Arc;

use crate::error::{Error, Result};
use crate::events::ChannelInfo;
use crate::gateway::{GuildChannelInfoOptions, RequestGuildMembersOptions, RequestGuildSoundboardSoundsOptions, Shard};
use crate::structures::guild::Guild;
use crate::structures::member::Member;
use crate::structures::soundboard_sound::SoundboardSound;

impl Guild {
    /// The shard of the guild (Eris's `guild.shard`).
    pub fn shard(&self) -> Result<Shard> {
        let client = self.client.require()?;
        client
            .shards()
            .get(&self.shard_id)
            .map(|s| (*s).clone())
            .ok_or_else(|| Error::Invalid(format!("Shard {} is not running", self.shard_id)))
    }

    /// Requests every member over the gateway and returns how many arrived (Eris's
    /// `fetchAllMembers`); `timeout` defaults to the `request_timeout` client option.
    pub async fn fetch_all_members(&self, timeout: Option<u64>) -> Result<usize> {
        let members = self
            .fetch_members(RequestGuildMembersOptions {
                timeout,
                ..Default::default()
            })
            .await?;
        Ok(members.len())
    }

    /// Requests the ephemeral data of the guild's channels (voice status and start time) over
    /// the gateway (Eris's `fetchChannelInfo`).
    pub async fn fetch_channel_info(&self, options: GuildChannelInfoOptions) -> Result<Vec<ChannelInfo>> {
        self.shard()?.request_channel_info(self.id, options).await
    }

    /// Requests members over the gateway (Eris's `fetchMembers`, see
    /// [`Shard::request_guild_members`]).
    pub async fn fetch_members(&self, options: RequestGuildMembersOptions) -> Result<Vec<Arc<Member>>> {
        self.shard()?.request_guild_members(self.id, options).await
    }

    /// Requests the guild's soundboard sounds over the gateway and returns them (Eris's
    /// `fetchSoundboardSounds`); `None` when Discord did not answer in time. `timeout` defaults to
    /// the `request_timeout` client option.
    pub async fn fetch_soundboard_sounds(&self, timeout: Option<u64>) -> Result<Option<Vec<Arc<SoundboardSound>>>> {
        let mut sounds = self
            .shard()?
            .request_guild_soundboard_sounds(RequestGuildSoundboardSoundsOptions {
                guild_ids: vec![self.id],
                timeout,
            })
            .await?;
        Ok(sounds.shift_remove(&self.id).flatten())
    }
}
