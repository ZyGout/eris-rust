//! Guild data: emojis, stickers, sticker packs, welcome screen, incident data.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constants::{StickerFormat, StickerType};
use crate::id::{ChannelId, EmojiId, GuildId, RoleId, SkuId, Snowflake, StickerId, StickerPackId};
use crate::types::user::PartialUser;
use crate::util::json;

/// A custom emoji of a guild, as Discord sends it (`Emoji`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Emoji {
    /// Id.
    #[serde(default)]
    pub id: Option<EmojiId>,
    /// Name.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether the emoji is animated.
    #[serde(default)]
    pub animated: bool,
    /// Whether the emoji can be used (it may not after a boost loss).
    #[serde(default)]
    pub available: bool,
    /// Whether an integration manages the emoji.
    #[serde(default)]
    pub managed: bool,
    /// Whether the emoji needs colons.
    #[serde(default)]
    pub require_colons: bool,
    /// Roles allowed to use the emoji (empty for everyone).
    #[serde(default)]
    pub roles: Vec<RoleId>,
    /// The uploader, when the bot can see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<PartialUser>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A sticker, as Discord sends it (`Sticker`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sticker {
    /// Id.
    pub id: StickerId,
    /// The pack of a standard sticker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_id: Option<StickerPackId>,
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Description.
    #[serde(default)]
    pub description: Option<String>,
    /// Autocomplete tags.
    #[serde(default)]
    pub tags: String,
    /// Standard or guild sticker.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<StickerType>,
    /// Format.
    #[serde(default = "crate::types::message::png")]
    pub format_type: StickerFormat,
    /// Whether the sticker can be used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available: Option<bool>,
    /// The guild of a guild sticker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_id: Option<GuildId>,
    /// The uploader, when the bot can see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<PartialUser>,
    /// Order in the pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_value: Option<u64>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A pack of standard stickers, as Discord sends it (`StickerPack`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StickerPack {
    /// The banner image asset.
    #[serde(default)]
    pub banner_asset_id: Option<Snowflake>,
    /// The sticker shown as the pack icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_sticker_id: Option<StickerId>,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Id.
    pub id: StickerPackId,
    /// Name.
    #[serde(default)]
    pub name: String,
    /// The SKU of the pack.
    pub sku_id: SkuId,
    /// The stickers.
    #[serde(default)]
    pub stickers: Vec<Sticker>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A channel of a welcome screen (`WelcomeChannel`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct WelcomeChannel {
    /// The channel (Discord's `channel_id`; Eris reads `channel`).
    #[serde(rename = "channelID")]
    pub channel_id: Option<ChannelId>,
    /// Description.
    pub description: Option<String>,
    /// Custom emoji.
    #[serde(rename = "emojiID")]
    pub emoji_id: Option<EmojiId>,
    /// Unicode emoji.
    #[serde(rename = "emojiName")]
    pub emoji_name: Option<String>,
}

/// The welcome screen of a community guild (`WelcomeScreen`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct WelcomeScreen {
    /// Description.
    pub description: Option<String>,
    /// Channels shown, when the payload has them.
    #[serde(rename = "welcomeChannels")]
    pub welcome_channels: Option<Vec<WelcomeChannel>>,
}

impl WelcomeScreen {
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            description: json::string(data, "description"),
            welcome_channels: data.get("welcome_channels").and_then(Value::as_array).map(|list| {
                list.iter()
                    .map(|c| WelcomeChannel {
                        channel_id: json::id(c, "channel_id").or_else(|| json::id(c, "channel")),
                        description: json::string(c, "description"),
                        emoji_id: json::id(c, "emoji_id"),
                        emoji_name: json::string(c, "emoji_name"),
                    })
                    .collect()
            }),
        }
    }
}

/// The security incidents of a guild (`GuildIncidentData`), converted by Eris (Unix
/// milliseconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct GuildIncidentData {
    /// Until when DMs are disabled.
    #[serde(rename = "dmsDisabledUntil")]
    pub dms_disabled_until: Option<u64>,
    /// When DM spam was detected.
    #[serde(rename = "dmSpamDetectedAt")]
    pub dm_spam_detected_at: Option<u64>,
    /// Until when invites are disabled.
    #[serde(rename = "invitesDisabledUntil")]
    pub invites_disabled_until: Option<u64>,
    /// When a raid was detected.
    #[serde(rename = "raidDetectedAt")]
    pub raid_detected_at: Option<u64>,
}

impl GuildIncidentData {
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            dms_disabled_until: json::timestamp(data, "dms_disabled_until"),
            dm_spam_detected_at: json::timestamp(data, "dm_spam_detected_at"),
            invites_disabled_until: json::timestamp(data, "invites_disabled_until"),
            raid_detected_at: json::timestamp(data, "raid_detected_at"),
        }
    }
}
