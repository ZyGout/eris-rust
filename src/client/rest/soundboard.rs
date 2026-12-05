//! Soundboard sounds, stage instances and guild templates.

use crate::client::Client;
use crate::constants::StageInstancePrivacyLevel;
use crate::error::Result;
use crate::id::{ChannelId, EmojiId, GuildId, ScheduledEventId, SoundId};
use crate::rest::endpoints;
use crate::structures::guild_template::GuildTemplate;
use crate::structures::soundboard_sound::SoundboardSound;
use crate::structures::stage_instance::StageInstance;
use crate::util::json::JsonOut;

use super::items;

/// The fields shared by the soundboard sound options (`GuildSoundboardSoundBase`). `Some(None)`
/// sends `null`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GuildSoundboardSoundBase {
    /// Custom emoji of the sound.
    pub emoji_id: Option<Option<EmojiId>>,
    /// Unicode emoji of the sound.
    pub emoji_name: Option<Option<String>>,
    /// Name.
    pub name: Option<String>,
    /// Volume, from 0 to 1.
    pub volume: Option<Option<f64>>,
}

/// Options of [`Client::create_guild_soundboard_sound`] (`GuildSoundboardSoundCreate`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GuildSoundboardSoundCreate {
    /// Emoji and volume (`name` is the field below).
    pub base: GuildSoundboardSoundBase,
    /// Name.
    pub name: String,
    /// The sound, as a base64 data URI (MP3 or OGG).
    pub sound: String,
}

/// Options of [`Client::edit_guild_soundboard_sound`] (`GuildSoundboardSoundEdit`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GuildSoundboardSoundEdit {
    /// Name, emoji and volume.
    pub base: GuildSoundboardSoundBase,
    /// Audit log reason.
    pub reason: Option<String>,
}

/// Options of [`Client::send_soundboard_sound`] (`GuildSoundboardSoundSend`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuildSoundboardSoundSend {
    /// The sound.
    pub sound_id: SoundId,
    /// The guild of a sound from another guild.
    pub source_guild_id: Option<GuildId>,
}

/// Options of [`Client::edit_stage_instance`] (`StageInstanceOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StageInstanceOptions {
    /// Who can see the stage.
    pub privacy_level: Option<StageInstancePrivacyLevel>,
    /// Topic.
    pub topic: Option<String>,
}

/// Options of [`Client::create_stage_instance`] (`CreateStageInstanceOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreateStageInstanceOptions {
    /// Topic and privacy level.
    pub stage: StageInstanceOptions,
    /// The scheduled event the stage is for (`Some(None)` sends `null`).
    pub guild_scheduled_event_id: Option<Option<ScheduledEventId>>,
    /// Whether to notify everyone that the stage started.
    pub send_start_notification: Option<bool>,
}

/// Options of [`Client::edit_guild_template`] (`GuildTemplateOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildTemplateOptions {
    /// Description (`Some(None)` sends `null`).
    pub description: Option<Option<String>>,
    /// Name.
    pub name: Option<String>,
}

impl GuildSoundboardSoundBase {
    fn write(&self, out: &mut JsonOut) {
        out.nullable("emoji_id", &self.emoji_id)
            .nullable("emoji_name", &self.emoji_name)
            .opt("name", self.name.as_ref())
            .nullable("volume", &self.volume);
    }
}

impl Client {
    /// Creates a soundboard sound in a guild (Eris's `createGuildSoundboardSound`).
    pub async fn create_guild_soundboard_sound(
        &self,
        guild_id: GuildId,
        sound: GuildSoundboardSoundCreate,
        reason: Option<&str>,
    ) -> Result<SoundboardSound> {
        let mut out = JsonOut::new();
        sound.base.write(&mut out);
        let body = out.put("name", &sound.name).put("sound", &sound.sound).build();
        let answer = self
            .call("POST", endpoints::soundboard_sounds_guild(guild_id))
            .body(body)
            .reason(reason)
            .send()
            .await?;
        Ok(SoundboardSound::new(&answer, self))
    }

    /// Edits a soundboard sound of a guild (Eris's `editGuildSoundboardSound`).
    pub async fn edit_guild_soundboard_sound(
        &self,
        guild_id: GuildId,
        sound_id: SoundId,
        options: GuildSoundboardSoundEdit,
    ) -> Result<SoundboardSound> {
        let mut out = JsonOut::new();
        options.base.write(&mut out);
        let answer = self
            .call("PATCH", endpoints::soundboard_sound_guild(guild_id, sound_id))
            .body(out.build())
            .reason(options.reason.as_deref())
            .send()
            .await?;
        Ok(SoundboardSound::new(&answer, self))
    }

    /// Deletes a soundboard sound of a guild (Eris's `deleteGuildSoundboardSound`).
    pub async fn delete_guild_soundboard_sound(
        &self,
        guild_id: GuildId,
        sound_id: SoundId,
        reason: Option<&str>,
    ) -> Result<()> {
        self.call("DELETE", endpoints::soundboard_sound_guild(guild_id, sound_id))
            .reason(reason)
            .done()
            .await
    }

    /// Fetches a soundboard sound of a guild (Eris's `getGuildSoundboardSound`).
    pub async fn get_guild_soundboard_sound(&self, guild_id: GuildId, sound_id: SoundId) -> Result<SoundboardSound> {
        let answer = self
            .call("GET", endpoints::soundboard_sound_guild(guild_id, sound_id))
            .send()
            .await?;
        Ok(SoundboardSound::new(&answer, self))
    }

    /// Lists the soundboard sounds of a guild (Eris's `getGuildSoundboardSounds`), read from the
    /// `items` of Discord's answer.
    pub async fn get_guild_soundboard_sounds(&self, guild_id: GuildId) -> Result<Vec<SoundboardSound>> {
        let answer = self
            .call("GET", endpoints::soundboard_sounds_guild(guild_id))
            .send()
            .await?;
        let list = answer.get("items").unwrap_or(&answer);
        Ok(items(list).map(|s| SoundboardSound::new(s, self)).collect())
    }

    /// Lists Discord's default soundboard sounds (Eris's `getSoundboardSounds`).
    pub async fn get_soundboard_sounds(&self) -> Result<Vec<SoundboardSound>> {
        let answer = self
            .call("GET", endpoints::SOUNDBOARD_SOUNDS_DEFAULT.to_string())
            .send()
            .await?;
        Ok(items(&answer).map(|s| SoundboardSound::new(s, self)).collect())
    }

    /// Plays a soundboard sound in the voice channel the bot is in (Eris's
    /// `sendSoundboardSound`).
    pub async fn send_soundboard_sound(&self, channel_id: ChannelId, options: GuildSoundboardSoundSend) -> Result<()> {
        let body = JsonOut::new()
            .put("sound_id", &options.sound_id)
            .opt("source_guild_id", options.source_guild_id.as_ref())
            .build();
        self.call("POST", endpoints::soundboard_sounds_send(channel_id))
            .body(body)
            .done()
            .await
    }

    /// Starts a stage instance (Eris's `createStageInstance`).
    pub async fn create_stage_instance(
        &self,
        channel_id: ChannelId,
        options: CreateStageInstanceOptions,
    ) -> Result<StageInstance> {
        let body = JsonOut::new()
            .put("channel_id", &channel_id)
            .nullable("guild_scheduled_event_id", &options.guild_scheduled_event_id)
            .opt("privacy_level", options.stage.privacy_level.as_ref())
            .opt("send_start_notification", options.send_start_notification.as_ref())
            .opt("topic", options.stage.topic.as_ref())
            .build();
        let answer = self
            .call("POST", endpoints::STAGE_INSTANCES.to_string())
            .body(body)
            .send()
            .await?;
        Ok(StageInstance::new(&answer, self))
    }

    /// Edits a stage instance (Eris's `editStageInstance`).
    pub async fn edit_stage_instance(
        &self,
        channel_id: ChannelId,
        options: StageInstanceOptions,
    ) -> Result<StageInstance> {
        let body = JsonOut::new()
            // Eris sends its options as given, so `privacyLevel`, which Discord ignores; this is
            // Discord's key, as createStageInstance sends it (a divergence the registry records).
            .opt("privacy_level", options.privacy_level.as_ref())
            .opt("topic", options.topic.as_ref())
            .build();
        let answer = self
            .call("PATCH", endpoints::stage_instance(channel_id))
            .body(body)
            .send()
            .await?;
        Ok(StageInstance::new(&answer, self))
    }

    /// Ends a stage instance (Eris's `deleteStageInstance`).
    pub async fn delete_stage_instance(&self, channel_id: ChannelId) -> Result<()> {
        self.call("DELETE", endpoints::stage_instance(channel_id)).done().await
    }

    /// Fetches the stage instance of a stage channel (Eris's `getStageInstance`).
    pub async fn get_stage_instance(&self, channel_id: ChannelId) -> Result<StageInstance> {
        let answer = self.call("GET", endpoints::stage_instance(channel_id)).send().await?;
        Ok(StageInstance::new(&answer, self))
    }

    /// Creates a template of a guild (Eris's `createGuildTemplate`).
    pub async fn create_guild_template(
        &self,
        guild_id: GuildId,
        name: &str,
        description: Option<Option<&str>>,
    ) -> Result<GuildTemplate> {
        let body = JsonOut::new()
            .put("name", name)
            .nullable("description", &description)
            .build();
        let answer = self
            .call("POST", endpoints::guild_templates(guild_id))
            .body(body)
            .send()
            .await?;
        Ok(GuildTemplate::new(&answer, self))
    }

    /// Edits a template of a guild (Eris's `editGuildTemplate`).
    pub async fn edit_guild_template(
        &self,
        guild_id: GuildId,
        code: &str,
        options: GuildTemplateOptions,
    ) -> Result<GuildTemplate> {
        let body = JsonOut::new()
            .opt("name", options.name.as_ref())
            .nullable("description", &options.description)
            .build();
        let answer = self
            .call("PATCH", endpoints::guild_template_guild(guild_id, code))
            .body(body)
            .send()
            .await?;
        Ok(GuildTemplate::new(&answer, self))
    }

    /// Deletes a template of a guild, returning it (Eris's `deleteGuildTemplate`).
    pub async fn delete_guild_template(&self, guild_id: GuildId, code: &str) -> Result<GuildTemplate> {
        let answer = self
            .call("DELETE", endpoints::guild_template_guild(guild_id, code))
            .send()
            .await?;
        Ok(GuildTemplate::new(&answer, self))
    }

    /// Fetches a guild template by code (Eris's `getGuildTemplate`).
    pub async fn get_guild_template(&self, code: &str) -> Result<GuildTemplate> {
        let answer = self.call("GET", endpoints::guild_template(code)).send().await?;
        Ok(GuildTemplate::new(&answer, self))
    }

    /// Lists the templates of a guild (Eris's `getGuildTemplates`).
    pub async fn get_guild_templates(&self, guild_id: GuildId) -> Result<Vec<GuildTemplate>> {
        let answer = self.call("GET", endpoints::guild_templates(guild_id)).send().await?;
        Ok(items(&answer).map(|t| GuildTemplate::new(t, self)).collect())
    }

    /// Updates a template with the current state of its guild (Eris's `syncGuildTemplate`).
    pub async fn sync_guild_template(&self, guild_id: GuildId, code: &str) -> Result<GuildTemplate> {
        let answer = self
            .call("PUT", endpoints::guild_template_guild(guild_id, code))
            .send()
            .await?;
        Ok(GuildTemplate::new(&answer, self))
    }
}

#[cfg(test)]
mod tests;
