//! Emojis and stickers: application and guild emojis, guild stickers and sticker packs.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::client::Client;
use crate::error::Result;
use crate::id::{EmojiId, GuildId, RoleId, StickerId, StickerPackId};
use crate::rest::{FileContent, RequestFiles, endpoints};
use crate::structures::guild::Guild;
use crate::types::guild::{Emoji, Sticker, StickerPack};
use crate::util::json::JsonOut;

use super::read;

/// Options of [`Client::create_emoji`] (`ApplicationEmojiOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ApplicationEmojiOptions {
    /// The image, as a base64 data URI.
    pub image: String,
    /// Name.
    pub name: String,
}

/// Options of [`Client::edit_emoji`] (`EditApplicationEmojiOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditApplicationEmojiOptions {
    /// Name.
    pub name: String,
}

/// Options of [`Client::create_guild_emoji`] (`EmojiOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EmojiOptions {
    /// The image, as a base64 data URI.
    pub image: String,
    /// Name.
    pub name: String,
    /// Roles allowed to use the emoji.
    pub roles: Option<Vec<RoleId>>,
}

/// Options of [`Client::edit_guild_emoji`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditGuildEmojiOptions {
    /// Name.
    pub name: Option<String>,
    /// Roles allowed to use the emoji.
    pub roles: Option<Vec<RoleId>>,
}

/// The emojis of the application (`ApplicationEmojis`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ApplicationEmojis {
    /// The emojis.
    #[serde(default)]
    pub items: Vec<Emoji>,
}

/// Options of [`Client::create_guild_sticker`] (`CreateStickerOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreateStickerOptions {
    /// Description (`""` when absent).
    pub description: Option<String>,
    /// The image, sent as the `file` form field.
    pub file: FileContent,
    /// Name.
    pub name: String,
    /// Autocomplete tags.
    pub tags: String,
}

/// Options of [`Client::edit_guild_sticker`] (`EditStickerOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditStickerOptions {
    /// Description.
    pub description: Option<String>,
    /// Name.
    pub name: Option<String>,
    /// Autocomplete tags.
    pub tags: Option<String>,
}

/// The standard sticker packs (the answer of [`Client::get_sticker_packs`]).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StickerPacks {
    /// The packs.
    #[serde(default)]
    pub sticker_packs: Vec<StickerPack>,
}

impl Client {
    /// Merges the creator of an application emoji into the user cache (Eris replaces `user` with
    /// the cached user; the Rust emoji keeps the user as sent).
    fn cache_emoji_user(&self, emoji: &Value) {
        if let Some(user) = emoji.get("user").filter(|u| u.is_object()) {
            let _ = self.users().update(user, self);
        }
    }

    /// Creates an application emoji (Eris's `createEmoji`).
    pub async fn create_emoji(&self, options: ApplicationEmojiOptions) -> Result<Emoji> {
        let application = self.application_id()?;
        read(
            self.call("POST", endpoints::application_emojis(application))
                .body(json!({ "image": options.image, "name": options.name }))
                .send()
                .await?,
        )
    }

    /// Edits an application emoji (Eris's `editEmoji`).
    pub async fn edit_emoji(&self, emoji_id: EmojiId, options: EditApplicationEmojiOptions) -> Result<Emoji> {
        let application = self.application_id()?;
        read(
            self.call("PATCH", endpoints::application_emoji(application, emoji_id))
                .body(json!({ "name": options.name }))
                .send()
                .await?,
        )
    }

    /// Deletes an application emoji (Eris's `deleteEmoji`).
    pub async fn delete_emoji(&self, emoji_id: EmojiId) -> Result<()> {
        let application = self.application_id()?;
        self.call("DELETE", endpoints::application_emoji(application, emoji_id))
            .done()
            .await
    }

    /// Fetches an application emoji, merging its creator into the user cache (Eris's
    /// `getEmoji`).
    pub async fn get_emoji(&self, emoji_id: EmojiId) -> Result<Emoji> {
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::application_emoji(application, emoji_id))
            .send()
            .await?;
        self.cache_emoji_user(&answer);
        read(answer)
    }

    /// Lists the application emojis, merging their creators into the user cache (Eris's
    /// `getEmojis`).
    pub async fn get_emojis(&self) -> Result<ApplicationEmojis> {
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::application_emojis(application))
            .send()
            .await?;
        for emoji in answer.get("items").and_then(Value::as_array).into_iter().flatten() {
            self.cache_emoji_user(emoji);
        }
        read(answer)
    }

    /// Fetches the guild that owns a custom emoji (Eris's `getEmojiGuild`); the guild is not
    /// cached.
    pub async fn get_emoji_guild(&self, emoji_id: EmojiId) -> Result<Guild> {
        let answer = self.call("GET", endpoints::custom_emoji_guild(emoji_id)).send().await?;
        Ok(Guild::new(&answer, self))
    }

    /// Creates a guild emoji (Eris's `createGuildEmoji`).
    pub async fn create_guild_emoji(
        &self,
        guild_id: GuildId,
        options: EmojiOptions,
        reason: Option<&str>,
    ) -> Result<Emoji> {
        let body = JsonOut::new()
            .put("name", &options.name)
            .put("image", &options.image)
            .opt("roles", options.roles.as_ref())
            .build();
        read(
            self.call("POST", endpoints::guild_emojis(guild_id))
                .body(body)
                .reason(reason)
                .send()
                .await?,
        )
    }

    /// Edits a guild emoji (Eris's `editGuildEmoji`).
    pub async fn edit_guild_emoji(
        &self,
        guild_id: GuildId,
        emoji_id: EmojiId,
        options: EditGuildEmojiOptions,
        reason: Option<&str>,
    ) -> Result<Emoji> {
        let body = JsonOut::new()
            .opt("name", options.name.as_ref())
            .opt("roles", options.roles.as_ref())
            .build();
        read(
            self.call("PATCH", endpoints::guild_emoji(guild_id, emoji_id))
                .body(body)
                .reason(reason)
                .send()
                .await?,
        )
    }

    /// Deletes a guild emoji (Eris's `deleteGuildEmoji`).
    pub async fn delete_guild_emoji(&self, guild_id: GuildId, emoji_id: EmojiId, reason: Option<&str>) -> Result<()> {
        self.call("DELETE", endpoints::guild_emoji(guild_id, emoji_id))
            .reason(reason)
            .done()
            .await
    }

    /// Fetches a guild emoji over REST, in REST mode only (Eris's `getRESTGuildEmoji`).
    pub async fn get_rest_guild_emoji(&self, guild_id: GuildId, emoji_id: EmojiId) -> Result<Emoji> {
        self.require_rest_mode()?;
        read(
            self.call("GET", endpoints::guild_emoji(guild_id, emoji_id))
                .send()
                .await?,
        )
    }

    /// Lists the emojis of a guild over REST, in REST mode only (Eris's `getRESTGuildEmojis`).
    pub async fn get_rest_guild_emojis(&self, guild_id: GuildId) -> Result<Vec<Emoji>> {
        self.require_rest_mode()?;
        read(self.call("GET", endpoints::guild_emojis(guild_id)).send().await?)
    }

    /// Creates a guild sticker from a file (Eris's `createGuildSticker`): a multipart request
    /// with the image in the `file` field.
    pub async fn create_guild_sticker(
        &self,
        guild_id: GuildId,
        options: CreateStickerOptions,
        reason: Option<&str>,
    ) -> Result<Sticker> {
        let body = json!({
            "description": options.description.unwrap_or_default(),
            "name": options.name,
            "tags": options.tags,
        });
        read(
            self.call("POST", endpoints::guild_stickers(guild_id))
                .body(body)
                .files(Some(RequestFiles::One(options.file)))
                .reason(reason)
                .send()
                .await?,
        )
    }

    /// Edits a guild sticker (Eris's `editGuildSticker`).
    pub async fn edit_guild_sticker(
        &self,
        guild_id: GuildId,
        sticker_id: StickerId,
        options: EditStickerOptions,
        reason: Option<&str>,
    ) -> Result<Sticker> {
        let body = JsonOut::new()
            .opt("description", options.description.as_ref())
            .opt("name", options.name.as_ref())
            .opt("tags", options.tags.as_ref())
            .build();
        read(
            self.call("PATCH", endpoints::guild_sticker(guild_id, sticker_id))
                .body(body)
                .reason(reason)
                .send()
                .await?,
        )
    }

    /// Deletes a guild sticker (Eris's `deleteGuildSticker`).
    pub async fn delete_guild_sticker(
        &self,
        guild_id: GuildId,
        sticker_id: StickerId,
        reason: Option<&str>,
    ) -> Result<()> {
        self.call("DELETE", endpoints::guild_sticker(guild_id, sticker_id))
            .reason(reason)
            .done()
            .await
    }

    /// Fetches a guild sticker over REST, in REST mode only (Eris's `getRESTGuildSticker`).
    pub async fn get_rest_guild_sticker(&self, guild_id: GuildId, sticker_id: StickerId) -> Result<Sticker> {
        self.require_rest_mode()?;
        read(
            self.call("GET", endpoints::guild_sticker(guild_id, sticker_id))
                .send()
                .await?,
        )
    }

    /// Lists the stickers of a guild over REST, in REST mode only (Eris's
    /// `getRESTGuildStickers`).
    pub async fn get_rest_guild_stickers(&self, guild_id: GuildId) -> Result<Vec<Sticker>> {
        self.require_rest_mode()?;
        read(self.call("GET", endpoints::guild_stickers(guild_id)).send().await?)
    }

    /// Fetches a sticker over REST, in REST mode only (Eris's `getRESTSticker`).
    pub async fn get_rest_sticker(&self, sticker_id: StickerId) -> Result<Sticker> {
        self.require_rest_mode()?;
        read(self.call("GET", endpoints::sticker(sticker_id)).send().await?)
    }

    /// Fetches a standard sticker pack (Eris's `getStickerPack`).
    pub async fn get_sticker_pack(&self, pack_id: StickerPackId) -> Result<StickerPack> {
        read(self.call("GET", endpoints::sticker_pack(pack_id)).send().await?)
    }

    /// Lists the standard sticker packs (Eris's `getStickerPacks`).
    pub async fn get_sticker_packs(&self) -> Result<StickerPacks> {
        read(self.call("GET", endpoints::STICKER_PACKS.to_string()).send().await?)
    }
}

#[cfg(test)]
mod tests;
