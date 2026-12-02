//! Guild settings Eris returns as Discord sends them: onboarding, widget, vanity URL, discovery
//! and voice regions, with the options that edit them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constants::{GuildOnboardingMode, GuildOnboardingPromptType};
use crate::id::{ChannelId, EmojiId, GuildId, RoleId, Snowflake};
use crate::types::message::PartialEmoji;

/// The onboarding of a guild (`GuildOnboarding`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuildOnboarding {
    /// Channels members join by default.
    #[serde(default)]
    pub default_channel_ids: Vec<ChannelId>,
    /// Whether onboarding is enabled.
    #[serde(default)]
    pub enabled: bool,
    /// The guild.
    pub guild_id: GuildId,
    /// How the default channels count toward the requirements.
    pub mode: GuildOnboardingMode,
    /// The questions.
    #[serde(default)]
    pub prompts: Vec<GuildOnboardingPrompt>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A question of the onboarding (`GuildOnboardingPrompt`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuildOnboardingPrompt {
    /// Id.
    pub id: Snowflake,
    /// Whether it is asked during onboarding (otherwise only in Channels & Roles).
    #[serde(default)]
    pub in_onboarding: bool,
    /// The answers.
    #[serde(default)]
    pub options: Vec<GuildOnboardingPromptOption>,
    /// Whether an answer is required.
    #[serde(default)]
    pub required: bool,
    /// Whether only one answer can be picked.
    #[serde(default)]
    pub single_select: bool,
    /// Title.
    #[serde(default)]
    pub title: String,
    /// Multiple choice or dropdown.
    #[serde(rename = "type")]
    pub kind: GuildOnboardingPromptType,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An answer of an onboarding question (`GuildOnboardingPromptOption`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuildOnboardingPromptOption {
    /// Channels the answer opens.
    #[serde(default)]
    pub channel_ids: Vec<ChannelId>,
    /// Description.
    #[serde(default)]
    pub description: Option<String>,
    /// Emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<PartialEmoji>,
    /// Id.
    pub id: Snowflake,
    /// Roles the answer gives.
    #[serde(default)]
    pub role_ids: Vec<RoleId>,
    /// Title.
    #[serde(default)]
    pub title: String,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The new onboarding of a guild (`GuildOnboardingOptions`), sent with Discord's keys.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct GuildOnboardingOptions {
    /// Channels members join by default (Eris's `defaultChannelIDs`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_channel_ids: Option<Vec<ChannelId>>,
    /// Whether onboarding is enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// How the default channels count toward the requirements.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<GuildOnboardingMode>,
    /// The questions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompts: Option<Vec<GuildOnboardingPromptOptions>>,
}

/// A question of the new onboarding (`GuildOnboardingPromptOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GuildOnboardingPromptOptions {
    /// Id (any unique number for a new question).
    pub id: Snowflake,
    /// Whether it is asked during onboarding.
    pub in_onboarding: bool,
    /// The answers.
    pub options: Vec<GuildOnboardingPromptOptionOptions>,
    /// Whether an answer is required.
    pub required: bool,
    /// Whether only one answer can be picked.
    pub single_select: bool,
    /// Title.
    pub title: String,
    /// Multiple choice or dropdown.
    #[serde(rename = "type")]
    pub kind: GuildOnboardingPromptType,
}

/// An answer of a new onboarding question (`GuildOnboardingPromptOptionOptions`): the emoji is
/// given by its fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GuildOnboardingPromptOptionOptions {
    /// Channels the answer opens.
    pub channel_ids: Vec<ChannelId>,
    /// Description.
    pub description: Option<String>,
    /// Whether the custom emoji is animated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emoji_animated: Option<bool>,
    /// Id of a custom emoji.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emoji_id: Option<EmojiId>,
    /// Name of the emoji (the character of a unicode emoji).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emoji_name: Option<String>,
    /// Id (any unique number for a new answer).
    pub id: Snowflake,
    /// Roles the answer gives.
    pub role_ids: Vec<RoleId>,
    /// Title.
    pub title: String,
}

/// The new widget settings of a guild (`WidgetOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WidgetOptions {
    /// The channel invites lead to (`Some(None)` for none).
    pub channel_id: Option<Option<ChannelId>>,
    /// Whether the widget is enabled.
    pub enabled: Option<bool>,
    /// Audit log reason.
    pub reason: Option<String>,
}

/// The widget settings of a guild (`Widget`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Widget {
    /// The channel invites lead to.
    #[serde(default)]
    pub channel_id: Option<ChannelId>,
    /// Whether the widget is enabled.
    #[serde(default)]
    pub enabled: bool,
}

/// The public widget of a guild (`WidgetData`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetData {
    /// Voice channels shown.
    #[serde(default)]
    pub channels: Vec<WidgetChannel>,
    /// The guild.
    pub id: GuildId,
    /// Invite URL, when a channel is set.
    #[serde(default)]
    pub instant_invite: Option<String>,
    /// Online members shown (at most 100, with anonymized ids).
    #[serde(default)]
    pub members: Vec<WidgetMember>,
    /// Guild name.
    #[serde(default)]
    pub name: String,
    /// Online members.
    #[serde(default)]
    pub presence_count: u64,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A voice channel of a widget (`WidgetChannel`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetChannel {
    /// Id.
    pub id: ChannelId,
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Position.
    #[serde(default)]
    pub position: i64,
}

/// An online member of a widget (`WidgetMember`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetMember {
    /// Avatar hash (always `null`).
    #[serde(default)]
    pub avatar: Option<String>,
    /// Avatar URL.
    #[serde(default)]
    pub avatar_url: String,
    /// Discriminator.
    #[serde(default)]
    pub discriminator: String,
    /// Anonymized id (`"0"`, `"1"`...).
    #[serde(default)]
    pub id: String,
    /// Status.
    #[serde(default)]
    pub status: String,
    /// Name.
    #[serde(default)]
    pub username: String,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The vanity URL of a guild (`GuildVanity`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GuildVanity {
    /// Code (`None` when the guild has none).
    #[serde(default)]
    pub code: Option<String>,
    /// How many times it was used.
    #[serde(default)]
    pub uses: u64,
}

/// A discovery category (`DiscoveryCategory`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryCategory {
    /// Id.
    pub id: u64,
    /// Whether it can be a primary category.
    #[serde(default)]
    pub is_primary: bool,
    /// Name.
    pub name: DiscoveryCategoryName,
}

/// The name of a discovery category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryCategoryName {
    /// Default name.
    #[serde(default)]
    pub default: String,
    /// Names by locale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub localizations: Option<std::collections::BTreeMap<String, String>>,
}

/// The discovery settings of a guild (`DiscoveryMetadata`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscoveryMetadata {
    /// Subcategories.
    #[serde(default)]
    pub category_ids: Vec<u64>,
    /// Whether guild emojis can be discovered.
    #[serde(default)]
    pub emoji_discoverability_enabled: bool,
    /// The guild.
    pub guild_id: GuildId,
    /// Search keywords.
    #[serde(default)]
    pub keywords: Option<Vec<String>>,
    /// Primary category.
    #[serde(default)]
    pub primary_category_id: u64,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The new discovery settings of a guild (`DiscoveryOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiscoveryOptions {
    /// Whether guild emojis can be discovered.
    pub emoji_discoverability_enabled: Option<bool>,
    /// Search keywords.
    pub keywords: Option<Vec<String>>,
    /// Primary category.
    pub primary_category_id: Option<Snowflake>,
    /// Audit log reason.
    pub reason: Option<String>,
}

/// A subcategory added to a guild (`DiscoverySubcategoryResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverySubcategoryResponse {
    /// The category.
    pub category_id: u64,
    /// The guild.
    pub guild_id: GuildId,
}

/// A voice region (`VoiceRegion`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceRegion {
    /// Whether it is a custom region (events).
    #[serde(default)]
    pub custom: bool,
    /// Whether it is deprecated.
    #[serde(default)]
    pub deprecated: bool,
    /// Id.
    pub id: String,
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Whether it is the closest to the client.
    #[serde(default)]
    pub optimal: bool,
    /// Whether it is for VIP servers.
    #[serde(default)]
    pub vip: bool,
}
