//! Messages: sending, reactions, and the options they share (allowed mentions, embeds, polls,
//! message references, shared client themes).

use serde::Serialize;
use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{BaseThemeType, MessageFlags, MessageReferenceType, PollLayoutType};
use crate::error::{Error, Result};
use crate::id::{AttachmentId, ChannelId, GuildId, MessageId, RoleId, StickerId, UserId};
use crate::rest::{RequestFiles, endpoints};
use crate::structures::message::Message;
use crate::types::component::Component;
use crate::types::message::{PollAnswer, PollMedia};
use crate::util::json::JsonOut;
use crate::util::uri::{decode_uri_component, encode_uri_component};

/// Who a list of mentions may ping: everyone of the kind, or only the listed ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MentionTargets<T> {
    /// Every mention of this kind pings (`true`).
    All,
    /// Only these ids ping (at most 100).
    Only(Vec<T>),
}

/// Which mentions of a message ping (Eris's `AllowedMentions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AllowedMentions {
    /// Whether `@everyone` and `@here` ping.
    pub everyone: bool,
    /// Whether the author of the replied message is pinged.
    pub replied_user: Option<bool>,
    /// Which roles ping (`None`: none).
    pub roles: Option<MentionTargets<RoleId>>,
    /// Which users ping (`None`: none).
    pub users: Option<MentionTargets<UserId>>,
}

impl AllowedMentions {
    /// Eris's default for a client: users and roles ping, everyone does not.
    pub fn client_default() -> Self {
        Self {
            everyone: false,
            replied_user: None,
            roles: Some(MentionTargets::All),
            users: Some(MentionTargets::All),
        }
    }
}

/// Discord's `allowed_mentions` object for some allowed mentions (Eris's
/// `_formatAllowedMentions`).
pub(crate) fn format_allowed_mentions(allowed: &AllowedMentions) -> Result<Value> {
    let mut parse = Vec::new();
    let mut out = serde_json::Map::new();
    if allowed.everyone {
        parse.push("everyone");
    }
    match &allowed.roles {
        Some(MentionTargets::All) => parse.push("roles"),
        Some(MentionTargets::Only(ids)) => {
            if ids.len() > 100 {
                return Err(Error::Invalid("Allowed role mentions cannot exceed 100.".to_string()));
            }
            out.insert("roles".to_string(), json!(ids));
        }
        None => {}
    }
    match &allowed.users {
        Some(MentionTargets::All) => parse.push("users"),
        Some(MentionTargets::Only(ids)) => {
            if ids.len() > 100 {
                return Err(Error::Invalid("Allowed user mentions cannot exceed 100.".to_string()));
            }
            out.insert("users".to_string(), json!(ids));
        }
        None => {}
    }
    let mut result = serde_json::Map::new();
    result.insert("parse".to_string(), json!(parse));
    result.extend(out);
    if let Some(replied) = allowed.replied_user {
        result.insert("replied_user".to_string(), json!(replied));
    }
    Ok(Value::Object(result))
}

impl Client {
    /// The `allowed_mentions` of a message: the given ones, or the client's default.
    pub(crate) fn allowed_mentions(&self, allowed: Option<&AllowedMentions>) -> Result<Value> {
        format_allowed_mentions(allowed.unwrap_or(&self.inner.options.allowed_mentions))
    }
}

/// The author of an embed (`EmbedAuthorOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct EmbedAuthorOptions {
    /// Name.
    pub name: String,
    /// Link of the name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Icon URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
}

/// The footer of an embed (`EmbedFooterOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct EmbedFooterOptions {
    /// Text.
    pub text: String,
    /// Icon URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
}

/// An image of an embed (`EmbedImageOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct EmbedImageOptions {
    /// URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A field of an embed (`EmbedField`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct EmbedFieldOptions {
    /// Name.
    pub name: String,
    /// Value.
    pub value: String,
    /// Whether it sits inline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inline: Option<bool>,
}

/// An embed to send (`EmbedOptions`), written with Discord's keys.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct EmbedOptions {
    /// Author.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<EmbedAuthorOptions>,
    /// Color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    /// Description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<EmbedFieldOptions>>,
    /// Footer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer: Option<EmbedFooterOptions>,
    /// Image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<EmbedImageOptions>,
    /// Thumbnail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<EmbedImageOptions>,
    /// Timestamp (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// Title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Link of the title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A poll to send (`PollCreateOptions`): a poll without expiry and results, with a duration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct PollCreateOptions {
    /// The question.
    pub question: PollMedia,
    /// The answers.
    pub answers: Vec<PollAnswer>,
    /// How long the poll lasts, in hours.
    pub duration: u32,
    /// Whether several answers can be chosen.
    pub allow_multiselect: bool,
    /// Layout.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_type: Option<PollLayoutType>,
}

/// A shared client theme to send (`SharedClientThemeOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SharedClientThemeOptions {
    /// Intensity of the theme colors (0-100).
    pub base_mix: u32,
    /// Base theme (`Some(None)` sends null).
    pub base_theme: Option<Option<BaseThemeType>>,
    /// Hex colors.
    pub colors: Vec<String>,
    /// Gradient angle (0-360).
    pub gradient_angle: u32,
}

/// Discord's `shared_client_theme` (Eris's `_formatSharedClientTheme`).
pub(crate) fn format_shared_client_theme(theme: &SharedClientThemeOptions) -> Value {
    JsonOut::new()
        .put("base_mix", &theme.base_mix)
        .nullable("base_theme", &theme.base_theme)
        .put("colors", &theme.colors)
        .put("gradient_angle", &theme.gradient_angle)
        .build()
}

/// A reply reference (`MessageReferenceReply`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MessageReferenceReply {
    /// The message replied to.
    pub message_id: MessageId,
    /// Its channel.
    pub channel_id: Option<ChannelId>,
    /// Its guild.
    pub guild_id: Option<GuildId>,
    /// Whether to fail when the message does not exist (default true).
    pub fail_if_not_exists: Option<bool>,
    /// Kind (default).
    pub kind: Option<MessageReferenceType>,
}

/// A forward reference (`MessageReferenceForward`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MessageReferenceForward {
    /// The message forwarded.
    pub message_id: MessageId,
    /// Its channel.
    pub channel_id: ChannelId,
    /// Its guild.
    pub guild_id: Option<GuildId>,
}

/// The message a new message refers to (`messageReference`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageReferenceOptions {
    /// A reply.
    Reply(MessageReferenceReply),
    /// A forward.
    Forward(MessageReferenceForward),
}

impl MessageReferenceOptions {
    pub(crate) fn to_json(&self) -> Value {
        match self {
            MessageReferenceOptions::Reply(r) => JsonOut::new()
                .opt("type", r.kind.as_ref())
                .put("message_id", &r.message_id)
                .opt("channel_id", r.channel_id.as_ref())
                .opt("guild_id", r.guild_id.as_ref())
                .opt("fail_if_not_exists", r.fail_if_not_exists.as_ref())
                .build(),
            MessageReferenceOptions::Forward(f) => JsonOut::new()
                .put("type", &MessageReferenceType::Forward)
                .put("message_id", &f.message_id)
                .put("channel_id", &f.channel_id)
                .opt("guild_id", f.guild_id.as_ref())
                .build(),
        }
    }
}

/// An attachment of a message being sent or edited (`PartialAttachment`): a new upload by its
/// index in the files, or an attachment the message keeps by its id.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct PartialAttachment {
    /// Alt text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Length of a voice message, in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    /// File name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// The index of the upload, or the id of an attachment the message has.
    pub id: PartialAttachmentId,
    /// Whether to blur it (also works on an attachment the message already has).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_spoiler: Option<bool>,
    /// Title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Waveform of a voice message, base64.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waveform: Option<String>,
}

/// Which attachment a [`PartialAttachment`] describes (`string | number`): the index of a new
/// upload (sent as a number) or the id of an attachment the message has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PartialAttachmentId {
    /// The index of a file uploaded with the request.
    Index(u64),
    /// The id of an attachment the message already has.
    Id(AttachmentId),
}

impl Default for PartialAttachmentId {
    fn default() -> Self {
        Self::Index(0)
    }
}

/// The content of a message to send (`AdvancedMessageContent`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AdvancedMessageContent {
    /// Which mentions ping (the client's default when absent).
    pub allowed_mentions: Option<AllowedMentions>,
    /// Attachments to keep or describe (`PartialAttachment`).
    pub attachments: Option<Vec<PartialAttachment>>,
    /// Components.
    pub components: Option<Vec<Component>>,
    /// Text.
    pub content: Option<String>,
    /// Embeds.
    pub embeds: Option<Vec<EmbedOptions>>,
    /// Whether the nonce must be unique among recent messages.
    pub enforce_nonce: Option<bool>,
    /// Files, for the methods that read them from the content (webhooks, interactions); the
    /// `file` argument of [`Client::create_message`] takes precedence.
    pub file: Option<RequestFiles>,
    /// Message flags.
    pub flags: Option<MessageFlags>,
    /// The message replied to or forwarded.
    pub message_reference: Option<MessageReferenceOptions>,
    /// Nonce (a string or a number).
    pub nonce: Option<Value>,
    /// Poll.
    pub poll: Option<PollCreateOptions>,
    /// Shared client theme.
    pub shared_client_theme: Option<SharedClientThemeOptions>,
    /// Stickers.
    pub sticker_ids: Option<Vec<StickerId>>,
    /// Text-to-speech.
    pub tts: Option<bool>,
}

/// What to send as a message (`MessageContent`): text, or full content.
#[derive(Debug, Clone, PartialEq)]
pub enum MessageContent {
    /// Text only.
    Text(String),
    /// Full content.
    Advanced(Box<AdvancedMessageContent>),
    /// No content: only the files are sent.
    Empty,
}

impl From<&str> for MessageContent {
    fn from(s: &str) -> Self {
        MessageContent::Text(s.to_string())
    }
}

impl From<String> for MessageContent {
    fn from(s: String) -> Self {
        MessageContent::Text(s)
    }
}

impl From<AdvancedMessageContent> for MessageContent {
    fn from(c: AdvancedMessageContent) -> Self {
        MessageContent::Advanced(Box::new(c))
    }
}

/// Adds the components V2 flag when a top-level component is not an action row (Eris's
/// `_addComponentsV2Flag`).
pub(crate) fn add_components_v2_flag(payload: &mut Value) {
    let v2 = payload.get("components").and_then(Value::as_array).is_some_and(|list| {
        list.iter()
            .any(|c| !c.is_null() && c.get("type").and_then(Value::as_u64) != Some(1))
    });
    if v2 && let Some(obj) = payload.as_object_mut() {
        let flags = obj.get("flags").and_then(Value::as_u64).unwrap_or(0);
        obj.insert(
            "flags".to_string(),
            json!(flags | MessageFlags::IS_COMPONENTS_V2.bits()),
        );
    }
}

impl AdvancedMessageContent {
    /// The content with Discord's keys, without the client's default allowed mentions (the
    /// JSON form of the content kept by a command).
    #[cfg(feature = "command")]
    pub(crate) fn to_json(&self) -> Value {
        let mut out = JsonOut::new();
        out.opt("content", self.content.as_ref())
            .opt("tts", self.tts.as_ref())
            .opt("nonce", self.nonce.as_ref())
            .opt("flags", self.flags.as_ref())
            .opt("components", self.components.as_ref())
            .opt("poll", self.poll.as_ref())
            .opt("attachments", self.attachments.as_ref())
            .opt("embeds", self.embeds.as_ref())
            .opt("enforce_nonce", self.enforce_nonce.as_ref())
            .opt("sticker_ids", self.sticker_ids.as_ref());
        if let Some(allowed) = &self.allowed_mentions
            && let Ok(v) = format_allowed_mentions(allowed)
        {
            out.put_json("allowed_mentions", v);
        }
        if let Some(theme) = &self.shared_client_theme {
            out.put_json("shared_client_theme", format_shared_client_theme(theme));
        }
        if let Some(reference) = &self.message_reference {
            out.put_json("message_reference", reference.to_json());
        }
        out.build()
    }

    /// The JSON body of a new message: Discord's keys, the allowed mentions of the client by
    /// default, and the components V2 flag when needed.
    pub(crate) fn to_body(&self, client: &Client) -> Result<Value> {
        let mut out = JsonOut::new();
        out.opt("content", self.content.as_ref())
            .opt("tts", self.tts.as_ref())
            .opt("nonce", self.nonce.as_ref())
            .opt("flags", self.flags.as_ref())
            .opt("components", self.components.as_ref())
            .opt("poll", self.poll.as_ref())
            .opt("attachments", self.attachments.as_ref())
            .opt("embeds", self.embeds.as_ref())
            .put_json(
                "allowed_mentions",
                client.allowed_mentions(self.allowed_mentions.as_ref())?,
            )
            .opt("enforce_nonce", self.enforce_nonce.as_ref())
            .opt("sticker_ids", self.sticker_ids.as_ref());
        if let Some(theme) = &self.shared_client_theme {
            out.put_json("shared_client_theme", format_shared_client_theme(theme));
        }
        if let Some(reference) = &self.message_reference {
            out.put_json("message_reference", reference.to_json());
        }
        let mut body = out.build();
        add_components_v2_flag(&mut body);
        Ok(body)
    }
}

impl Client {
    /// Sends a message to a channel (Eris's `createMessage`). With files, the content goes in
    /// `payload_json`.
    pub async fn create_message(
        &self,
        channel_id: ChannelId,
        content: impl Into<MessageContent>,
        file: Option<RequestFiles>,
    ) -> Result<Message> {
        let (body, content_file) = match content.into() {
            MessageContent::Text(text) => {
                let c = AdvancedMessageContent {
                    content: Some(text),
                    ..AdvancedMessageContent::default()
                };
                (Some(c.to_body(self)?), None)
            }
            MessageContent::Advanced(c) => (Some(c.to_body(self)?), c.file.clone()),
            MessageContent::Empty => (None, None),
        };
        let file = file.or(content_file);
        let body = match (body, &file) {
            (Some(b), Some(_)) => Some(json!({ "payload_json": b })),
            (b, _) => b,
        };
        let mut call = self.call("POST", endpoints::channel_messages(channel_id)).files(file);
        if let Some(b) = body {
            call = call.body(b);
        }
        let answer = call.send().await?;
        Ok(Message::new(&answer, self))
    }

    /// Adds the bot's reaction to a message (Eris's `addMessageReaction`). A unicode emoji is
    /// sent URI-encoded unless it already is; a custom emoji is `name:id`.
    pub async fn add_message_reaction(
        &self,
        channel_id: ChannelId,
        message_id: MessageId,
        reaction: &str,
    ) -> Result<()> {
        let reaction = encode_reaction(reaction)?;
        self.call(
            "PUT",
            endpoints::channel_message_reaction_user(channel_id, message_id, &reaction, "@me"),
        )
        .done()
        .await
    }
}

/// A reaction as one URL segment: decoded when it is already URI-encoded, then encoded as a
/// whole, so that the result is the same as Eris's for valid reactions and nothing in it can
/// reach another endpoint.
pub(crate) fn encode_reaction(reaction: &str) -> Result<String> {
    let decoded = decode_uri_component(reaction).ok_or_else(|| Error::Invalid("URI malformed".to_string()))?;
    Ok(encode_uri_component(&decoded))
}

#[cfg(test)]
mod tests;
