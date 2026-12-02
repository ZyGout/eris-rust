//! Guild settings: onboarding, widget, vanity URL, discovery, voice regions, join requests and
//! the new member welcome, with the options that edit them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constants::{
    GuildJoinRequestStatus, GuildMemberVerificationFormFieldType, GuildOnboardingMode, GuildOnboardingPromptType,
    NewMemberActionType,
};
use crate::id::{ChannelId, EmojiId, GuildId, RoleId, Snowflake, UserId};
use crate::types::message::PartialEmoji;
use crate::util::json;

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

/// The new incident actions of a guild (`EditGuildIncidentDataOptions`): times in Unix
/// milliseconds, sent as ISO strings; `Some(None)` clears one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EditGuildIncidentDataOptions {
    /// Until when DMs are disabled.
    pub dms_disabled_until: Option<Option<u64>>,
    /// Until when invites are disabled.
    pub invites_disabled_until: Option<Option<u64>>,
}

/// An answer of a member verification form (`GuildJoinRequestFormResponse`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GuildJoinRequestFormResponse {
    /// Choices of a multiple choice field.
    pub choices: Option<Vec<String>>,
    /// Description.
    pub description: Option<String>,
    /// Type of field.
    #[serde(rename = "fieldType")]
    pub field_type: Option<GuildMemberVerificationFormFieldType>,
    /// Label.
    pub label: Option<String>,
    /// Placeholder.
    pub placeholder: Option<String>,
    /// Whether the field is required.
    pub required: Option<bool>,
    /// The answer (a boolean, a number or a string).
    pub response: Option<Value>,
    /// Values of the field.
    pub values: Option<Vec<String>>,
}

impl GuildJoinRequestFormResponse {
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            choices: json::typed(data, "choices"),
            description: json::string(data, "description"),
            field_type: json::string(data, "field_type").map(GuildMemberVerificationFormFieldType::from),
            label: json::string(data, "label"),
            placeholder: json::string(data, "placeholder"),
            required: data.get("required").and_then(Value::as_bool),
            response: data.get("response").cloned(),
            values: json::typed(data, "values"),
        }
    }
}

/// The new state of a join request (`EditGuildJoinRequestOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditGuildJoinRequestOptions {
    /// `APPROVED` or `REJECTED`.
    pub action: Option<GuildJoinRequestStatus>,
    /// Why the request is rejected (`Some(None)` sends `null`).
    pub rejection_reason: Option<Option<String>>,
}

/// Options of the join request list (`GetGuildJoinRequestsOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetGuildJoinRequestsOptions {
    /// Only requests after this one.
    pub after: Option<Snowflake>,
    /// Only requests before this one.
    pub before: Option<Snowflake>,
    /// Maximum number of requests.
    pub limit: Option<u64>,
    /// Only requests with this status.
    pub status: Option<GuildJoinRequestStatus>,
}

/// A channel of the new member welcome (`GuildResourceChannel`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GuildResourceChannel {
    /// The channel.
    #[serde(rename = "channelID")]
    pub channel_id: Option<ChannelId>,
    /// Description.
    pub description: Option<String>,
    /// Emoji.
    pub emoji: Option<PartialEmoji>,
    /// Icon hash.
    pub icon: Option<String>,
    /// Title.
    pub title: Option<String>,
}

impl GuildResourceChannel {
    fn from_payload(data: &Value) -> Self {
        Self {
            channel_id: json::id(data, "channel_id"),
            description: json::string(data, "description"),
            emoji: json::typed(data, "emoji"),
            icon: json::string(data, "icon"),
            title: json::string(data, "title"),
        }
    }
}

/// A to-do of the new member welcome (`GuildNewMemberAction`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GuildNewMemberAction {
    /// What the member has to do.
    #[serde(rename = "actionType")]
    pub action_type: Option<NewMemberActionType>,
    /// The channel, description, emoji, icon and title.
    #[serde(flatten)]
    pub channel: GuildResourceChannel,
}

/// The welcome message of the new member welcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GuildWelcomeMessage {
    /// The authors shown.
    #[serde(rename = "authorIDs")]
    pub author_ids: Vec<UserId>,
    /// The message.
    pub message: Option<String>,
}

/// The new member welcome settings of a guild (`GuildNewMemberWelcome`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GuildNewMemberWelcome {
    /// Whether it is enabled.
    pub enabled: Option<bool>,
    /// The guild.
    #[serde(rename = "guildID")]
    pub guild_id: Option<GuildId>,
    /// To-dos.
    #[serde(rename = "newMemberActions")]
    pub new_member_actions: Vec<GuildNewMemberAction>,
    /// Resource channels.
    #[serde(rename = "resourceChannels")]
    pub resource_channels: Vec<GuildResourceChannel>,
    /// The welcome message, when set.
    #[serde(rename = "welcomeMessage")]
    pub welcome_message: Option<GuildWelcomeMessage>,
}

impl GuildNewMemberWelcome {
    pub(crate) fn from_payload(data: &Value) -> Self {
        let list = |key: &str| data.get(key).and_then(Value::as_array).into_iter().flatten();
        Self {
            enabled: data.get("enabled").and_then(Value::as_bool),
            guild_id: json::id(data, "guild_id"),
            new_member_actions: list("new_member_actions")
                .map(|a| GuildNewMemberAction {
                    action_type: json::uint(a, "action_type").map(NewMemberActionType::from_value),
                    channel: GuildResourceChannel::from_payload(a),
                })
                .collect(),
            resource_channels: list("resource_channels")
                .map(GuildResourceChannel::from_payload)
                .collect(),
            welcome_message: data
                .get("welcome_message")
                .filter(|m| json::is_truthy(m))
                .map(|m| GuildWelcomeMessage {
                    author_ids: json::typed(m, "author_ids").unwrap_or_default(),
                    message: json::string(m, "message"),
                }),
        }
    }
}

/// A channel as Eris's typings describe it for guild creation (`PartialChannel`), with Discord's
/// keys.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PartialChannel {
    /// Bitrate of a voice channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<u64>,
    /// Id (a placeholder number for a new channel).
    pub id: Snowflake,
    /// Name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether the channel is age-restricted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nsfw: Option<bool>,
    /// The placeholder id of the parent category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u64>,
    /// Permission overwrites.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_overwrites: Option<Vec<crate::types::channel::Overwrite>>,
    /// Slowmode, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit_per_user: Option<u64>,
    /// Topic (`Some(None)` for `null`).
    #[serde(
        default,
        deserialize_with = "crate::util::serde::double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub topic: Option<Option<String>>,
    /// Type.
    #[serde(rename = "type")]
    pub kind: u64,
    /// User limit of a voice channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_limit: Option<u64>,
}

/// A role as Eris's typings describe it for guild creation (`PartialRole`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PartialRole {
    /// Color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u64>,
    /// Role flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<u64>,
    /// Whether members are shown apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hoist: Option<bool>,
    /// Id (a placeholder number for a new role).
    pub id: Snowflake,
    /// Whether anyone can mention the role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentionable: Option<bool>,
    /// Name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Permissions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<u64>,
    /// Position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<i64>,
}

/// The settings of a guild integration as Eris's typings describe them (`IntegrationOptions`),
/// with Eris's keys.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct IntegrationOptions {
    /// Whether emoticons are synced (Twitch).
    #[serde(rename = "enableEmoticons", default, skip_serializing_if = "Option::is_none")]
    pub enable_emoticons: Option<String>,
    /// What happens when a subscription expires.
    #[serde(rename = "expireBehavior", default, skip_serializing_if = "Option::is_none")]
    pub expire_behavior: Option<String>,
    /// Grace period before that, in days.
    #[serde(rename = "expireGracePeriod", default, skip_serializing_if = "Option::is_none")]
    pub expire_grace_period: Option<String>,
}
