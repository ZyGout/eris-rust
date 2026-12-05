//! Message data: attachments, embeds, reactions, polls, references and the other objects of a
//! message.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constants::{
    BaseThemeType, ChannelType, EmbedFlags, MessageActivityType, MessageReferenceType, PollLayoutType, ReactionType,
    StickerFormat,
};
use crate::id::{ApplicationId, AttachmentId, ChannelId, EmojiId, GuildId, MessageId, SkuId, StickerId};
use crate::types::application::OAuthApplicationInfo;
use crate::types::user::PartialUser;
use crate::util::json;

/// A file attached to a message, as Discord sends it (`Attachment`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Attachment {
    /// Id.
    pub id: AttachmentId,
    /// File name.
    #[serde(default)]
    pub filename: String,
    /// Title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Description (alt text).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Media type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Size in bytes.
    #[serde(default)]
    pub size: u64,
    /// Source URL.
    #[serde(default)]
    pub url: String,
    /// Proxied URL.
    #[serde(default)]
    pub proxy_url: String,
    /// Image height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u64>,
    /// Image width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u64>,
    /// Whether the attachment is ephemeral.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ephemeral: Option<bool>,
    /// Length of a voice message, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    /// Waveform of a voice message (base64).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waveform: Option<String>,
    /// Attachment flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<crate::constants::AttachmentFlags>,
    /// Thumbhash placeholder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// Placeholder version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder_version: Option<u64>,
    /// Users in a clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip_participants: Option<Vec<PartialUser>>,
    /// When a clip was created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip_created_at: Option<String>,
    /// The application of a clip (partial).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application: Option<OAuthApplicationInfo>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The author of an embed (`EmbedAuthor`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EmbedAuthor {
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Icon URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    /// Proxied icon URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_icon_url: Option<String>,
}

/// A field of an embed (`EmbedField`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EmbedField {
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Value.
    #[serde(default)]
    pub value: String,
    /// Whether the field is displayed inline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline: Option<bool>,
}

/// The footer of an embed (`EmbedFooter`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EmbedFooter {
    /// Text.
    #[serde(default)]
    pub text: String,
    /// Icon URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    /// Proxied icon URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_icon_url: Option<String>,
}

/// An image or thumbnail of an embed (`EmbedImage`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EmbedImage {
    /// URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Proxied URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    /// Height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u64>,
    /// Width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u64>,
    /// Media information (`EmbedMediaInfo`).
    #[serde(flatten)]
    pub media: EmbedMediaInfo,
}

/// Media information of an embed image or video (`EmbedMediaInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EmbedMediaInfo {
    /// Media type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Media flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<crate::constants::EmbedMediaFlags>,
    /// Whether the media is animated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_animated: Option<bool>,
    /// Thumbhash placeholder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// Placeholder version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder_version: Option<u64>,
}

/// The provider of an embed (`EmbedProvider`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EmbedProvider {
    /// Name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// The video of an embed (`EmbedVideo`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EmbedVideo {
    /// URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Proxied URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    /// Height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u64>,
    /// Width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u64>,
    /// Media information.
    #[serde(flatten)]
    pub media: EmbedMediaInfo,
}

/// The audio of an embed (`EmbedAudio`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EmbedAudio {
    /// URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Proxied URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    /// Media type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// An embed, as Discord sends it (`Embed`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Embed {
    /// Kind (`rich`, `image`, `video`...).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<EmbedType>,
    /// Title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Link of the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Timestamp (ISO 8601).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// Color, as an integer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u64>,
    /// Footer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<EmbedFooter>,
    /// Image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<EmbedImage>,
    /// Thumbnail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<EmbedImage>,
    /// Video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<EmbedVideo>,
    /// Audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<EmbedAudio>,
    /// Provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<EmbedProvider>,
    /// Author.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<EmbedAuthor>,
    /// Fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<EmbedField>>,
    /// Embed flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<EmbedFlags>,
    /// Components of the embed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<Vec<crate::types::component::Component>>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Normal and burst counts of a reaction (`ReactionCountDetails`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ReactionCountDetails {
    /// Burst (super) reactions.
    #[serde(default)]
    pub burst: u64,
    /// Normal reactions.
    #[serde(default)]
    pub normal: u64,
}

/// A reaction of a message, as Eris stores it under its emoji key (`Reaction`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Reaction {
    /// Colors of burst reactions (hex).
    #[serde(default)]
    pub burst_colors: Vec<String>,
    /// Total count.
    #[serde(default)]
    pub count: u64,
    /// Counts by kind.
    #[serde(default)]
    pub count_details: ReactionCountDetails,
    /// Whether the bot reacted.
    #[serde(default)]
    pub me: bool,
    /// Whether the bot reacted with a burst reaction.
    #[serde(default)]
    pub me_burst: bool,
    /// Kind of reaction (from reaction endpoints).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ReactionType>,
}

/// A reference to another message (`MessageReference`), converted by Eris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct MessageReference {
    /// Reply (0) or forward (1).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<MessageReferenceType>,
    /// The referenced message.
    #[serde(rename = "messageID", skip_serializing_if = "Option::is_none")]
    pub message_id: Option<MessageId>,
    /// Its channel.
    #[serde(rename = "channelID", skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<ChannelId>,
    /// Its guild (left out of the JSON form when absent, as Eris's undefined).
    #[serde(rename = "guildID", skip_serializing_if = "Option::is_none")]
    pub guild_id: Option<GuildId>,
}

impl MessageReference {
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            kind: json::uint(data, "type").map(MessageReferenceType::from_value),
            message_id: json::id(data, "message_id"),
            channel_id: json::id(data, "channel_id"),
            guild_id: json::id(data, "guild_id"),
        }
    }
}

/// The activity of a Rich Presence invite (`MessageActivity`), as Discord sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageActivity {
    /// Kind.
    #[serde(rename = "type")]
    pub kind: MessageActivityType,
    /// Party.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party_id: Option<String>,
}

/// The application of a Rich Presence invite (`MessageApplication`), as Discord sends it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MessageApplication {
    /// Id.
    pub id: ApplicationId,
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Icon hash.
    #[serde(default)]
    pub icon: Option<String>,
    /// Cover image hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_image: Option<String>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The call of a call message (`MessageCall`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct MessageCall {
    /// When the call ended (Unix milliseconds), `None` while it lasts or when invalid.
    #[serde(rename = "endedTimestamp")]
    pub ended_timestamp: Option<u64>,
    /// Users who joined the call.
    pub participants: Vec<crate::id::UserId>,
}

/// A channel mentioned in a crossposted message (`MessageMentionChannel`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct MessageMentionChannel {
    /// The guild.
    #[serde(rename = "guildID")]
    pub guild_id: Option<GuildId>,
    /// The channel.
    pub id: ChannelId,
    /// Name.
    pub name: String,
    /// Kind.
    #[serde(rename = "type")]
    pub kind: Option<ChannelType>,
}

/// A guild product purchase (`guildProductPurchase` of `MessagePurchaseNotification`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct GuildProductPurchase {
    /// The listing.
    #[serde(rename = "listingID")]
    pub listing_id: Option<SkuId>,
    /// Name of the product.
    #[serde(rename = "productName")]
    pub product_name: Option<String>,
}

/// The purchase of a purchase notification message (`MessagePurchaseNotification`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct MessagePurchaseNotification {
    /// The guild product purchase, when it is one.
    #[serde(rename = "guildProductPurchase", skip_serializing_if = "Option::is_none")]
    pub guild_product_purchase: Option<GuildProductPurchase>,
    /// Kind of purchase.
    #[serde(rename = "type")]
    pub kind: Option<u64>,
}

/// The emoji of a poll answer (`PartialEmoji`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PartialEmoji {
    /// Id of a custom emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<EmojiId>,
    /// Name (the character of a unicode emoji).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether a custom emoji is animated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animated: Option<bool>,
}

/// The text and emoji of a poll question or answer (`PollMedia`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PollMedia {
    /// Text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<PartialEmoji>,
}

/// An answer of a poll (`PollAnswer`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PollAnswer {
    /// Id of the answer, given by Discord (from 1); 0 when sending a new poll, which is then
    /// sent without it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub answer_id: u64,
    /// Text and emoji.
    #[serde(default)]
    pub poll_media: PollMedia,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// The votes of an answer (`PollAnswerCount`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PollAnswerCount {
    /// The answer.
    #[serde(default)]
    pub id: u64,
    /// Number of votes.
    #[serde(default)]
    pub count: u64,
    /// Whether the bot voted for it.
    #[serde(default)]
    pub me_voted: bool,
}

/// The results of a poll (`PollResult`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PollResult {
    /// Whether the votes are counted precisely.
    #[serde(default)]
    pub is_finalized: bool,
    /// Votes per answer.
    #[serde(default)]
    pub answer_counts: Vec<PollAnswerCount>,
}

/// A poll (`Poll`), raw except `expiry`, which Eris parses to Unix milliseconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Poll {
    /// The question.
    pub question: PollMedia,
    /// The answers.
    pub answers: Vec<PollAnswer>,
    /// When the poll ends (Unix milliseconds), `None` for a poll without expiry.
    pub expiry: Option<u64>,
    /// Whether several answers can be chosen.
    pub allow_multiselect: bool,
    /// Layout.
    pub layout_type: PollLayoutType,
    /// Results.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results: Option<PollResult>,
}

impl Poll {
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            question: json::typed(data, "question").unwrap_or_default(),
            answers: json::typed(data, "answers").unwrap_or_default(),
            expiry: json::timestamp(data, "expiry"),
            allow_multiselect: data.get("allow_multiselect").and_then(Value::as_bool).unwrap_or(false),
            layout_type: PollLayoutType::from_value(json::uint(data, "layout_type").unwrap_or(1)),
            results: json::typed(data, "results"),
        }
    }
}

/// A role subscription purchase (`RoleSubscriptionData`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct RoleSubscriptionData {
    /// Whether it is a renewal.
    #[serde(rename = "isRenewal")]
    pub is_renewal: bool,
    /// The SKU and listing.
    #[serde(rename = "roleSubscriptionListingID")]
    pub role_subscription_listing_id: Option<SkuId>,
    /// Name of the tier.
    #[serde(rename = "tierName")]
    pub tier_name: String,
    /// Months subscribed in total.
    #[serde(rename = "totalMonthsSubscribed")]
    pub total_months_subscribed: u64,
}

/// A client theme shared in a message (`SharedClientTheme`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct SharedClientTheme {
    /// Intensity of the colors (0 to 100).
    #[serde(rename = "baseMix")]
    pub base_mix: u64,
    /// Mode of the theme.
    #[serde(rename = "baseTheme")]
    pub base_theme: Option<BaseThemeType>,
    /// Colors (hex, up to 5).
    pub colors: Vec<String>,
    /// Direction of the colors (0 to 360).
    #[serde(rename = "gradientAngle")]
    pub gradient_angle: u64,
}

/// A sticker sent with a message (`StickerItems`), as Discord sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerItems {
    /// Id.
    pub id: StickerId,
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Format.
    #[serde(default = "png")]
    pub format_type: StickerFormat,
    /// The uploader, when Discord sends it (merged into the user cache by Eris).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<Value>,
}

pub(crate) fn png() -> StickerFormat {
    StickerFormat::Png
}

/// The installations that authorized an interaction (`AuthorizingIntegrationOwners`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct AuthorizingIntegrationOwners {
    /// The guild, for a guild installation.
    #[serde(rename = "guildInstall", skip_serializing_if = "Option::is_none")]
    pub guild_install: Option<crate::id::Snowflake>,
    /// The user, for a user installation.
    #[serde(rename = "userInstall", skip_serializing_if = "Option::is_none")]
    pub user_install: Option<crate::id::Snowflake>,
}

impl Default for MessageActivity {
    fn default() -> Self {
        Self {
            kind: MessageActivityType::Join,
            party_id: None,
        }
    }
}

/// The kind of an embed (`EmbedType`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EmbedType {
    /// `rich`: an embed built by a bot or webhook.
    Rich,
    /// `image`.
    Image,
    /// `video`.
    Video,
    /// `audio`.
    Audio,
    /// `gifv`: an animated GIF shown as a video.
    Gifv,
    /// `article`.
    Article,
    /// `link`.
    Link,
    /// `poll_result`: the result of a finished poll, see [`Embed::poll_result`].
    PollResult,
    /// `components`.
    Components,
    /// A kind this version does not know.
    Unknown(String),
}

impl_string_enum!(EmbedType = "EmbedType" {
    Rich = "rich" => "rich",
    Image = "image" => "image",
    Video = "video" => "video",
    Audio = "audio" => "audio",
    Gifv = "gifv" => "gifv",
    Article = "article" => "article",
    Link = "link" => "link",
    PollResult = "poll_result" => "poll_result",
    Components = "components" => "components",
});

/// The name of a field of a poll result embed (`PollEmbedField.name`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PollEmbedFieldName {
    /// `poll_question_text` (always present).
    PollQuestionText,
    /// `victor_answer_votes` (always present).
    VictorAnswerVotes,
    /// `total_votes` (always present).
    TotalVotes,
    /// `victor_answer_id`.
    VictorAnswerId,
    /// `victor_answer_text`.
    VictorAnswerText,
    /// `victor_answer_emoji_id`.
    VictorAnswerEmojiId,
    /// `victor_answer_emoji_name`.
    VictorAnswerEmojiName,
    /// `victor_answer_emoji_animated`.
    VictorAnswerEmojiAnimated,
    /// A name this version does not know.
    Unknown(String),
}

impl_string_enum!(PollEmbedFieldName = "PollEmbedField" {
    PollQuestionText = "poll_question_text" => "poll_question_text",
    VictorAnswerVotes = "victor_answer_votes" => "victor_answer_votes",
    TotalVotes = "total_votes" => "total_votes",
    VictorAnswerId = "victor_answer_id" => "victor_answer_id",
    VictorAnswerText = "victor_answer_text" => "victor_answer_text",
    VictorAnswerEmojiId = "victor_answer_emoji_id" => "victor_answer_emoji_id",
    VictorAnswerEmojiName = "victor_answer_emoji_name" => "victor_answer_emoji_name",
    VictorAnswerEmojiAnimated = "victor_answer_emoji_animated" => "victor_answer_emoji_animated",
});

/// A field of a poll result embed (`PollEmbedField`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollEmbedField {
    /// What the field holds.
    pub name: PollEmbedFieldName,
    /// The value, as text.
    pub value: String,
    /// Whether the field is displayed inline.
    pub inline: Option<bool>,
}

/// The embed Discord adds to the message announcing a finished poll (`PollEmbed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollEmbed {
    /// Always [`EmbedType::PollResult`].
    pub kind: EmbedType,
    /// The results.
    pub fields: Vec<PollEmbedField>,
}

impl Embed {
    /// The poll result this embed carries, when it is a `poll_result` embed.
    pub fn poll_result(&self) -> Option<PollEmbed> {
        if self.kind != Some(EmbedType::PollResult) {
            return None;
        }
        Some(PollEmbed {
            kind: EmbedType::PollResult,
            fields: self
                .fields
                .iter()
                .flatten()
                .map(|f| PollEmbedField {
                    name: PollEmbedFieldName::from_value(&f.name),
                    value: f.value.clone(),
                    inline: f.inline,
                })
                .collect(),
        })
    }
}

/// Who wrote the messages a search looks for (`SearchMessagesAuthorTypes`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SearchMessagesAuthorType {
    /// `user`.
    User,
    /// `bot`.
    Bot,
    /// `webhook`.
    Webhook,
    /// A value this version does not know.
    Unknown(String),
}

impl_string_enum!(SearchMessagesAuthorType = "SearchMessagesAuthorTypes" {
    User = "user" => "user",
    Bot = "bot" => "bot",
    Webhook = "webhook" => "webhook",
});

/// What the messages a search looks for contain (`SearchMessagesHasTypes`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SearchMessagesHasType {
    /// `image`.
    Image,
    /// `sound`.
    Sound,
    /// `video`.
    Video,
    /// `file`.
    File,
    /// `sticker`.
    Sticker,
    /// `embed`.
    Embed,
    /// `link`.
    Link,
    /// `poll`.
    Poll,
    /// `snapshot`: a forwarded message.
    Snapshot,
    /// A value this version does not know.
    Unknown(String),
}

impl_string_enum!(SearchMessagesHasType = "SearchMessagesHasTypes" {
    Image = "image" => "image",
    Sound = "sound" => "sound",
    Video = "video" => "video",
    File = "file" => "file",
    Sticker = "sticker" => "sticker",
    Embed = "embed" => "embed",
    Link = "link" => "link",
    Poll = "poll" => "poll",
    Snapshot = "snapshot" => "snapshot",
});
