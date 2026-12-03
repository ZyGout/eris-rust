//! The initial response to an interaction (`createInteractionResponse`) and the content types
//! of the interaction methods.

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{InteractionResponseType, InteractionType, MessageFlags};
use crate::error::Result;
use crate::id::{ChannelId, GuildId, InteractionId, MessageId};
use crate::rest::{RequestFiles, endpoints};
use crate::structures::message::Message;
use crate::types::application_command::ApplicationCommandOptionChoice;
use crate::types::component::Component;
use crate::util::json::{self, JsonOut};

use super::messages::{AllowedMentions, EmbedOptions, PartialAttachment, PollCreateOptions, add_components_v2_flag};
use super::webhooks::{WebhookPayload, WebhookPayloadEdit};

/// The content of an interaction response or followup message (`InteractionContent`; also
/// `InteractionContentUpdate`, which ignores `poll`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InteractionContent {
    /// Which mentions ping (the client's default when the response has text or embeds).
    pub allowed_mentions: Option<AllowedMentions>,
    /// Attachments to keep or describe.
    pub attachments: Option<Vec<PartialAttachment>>,
    /// Components.
    pub components: Option<Vec<Component>>,
    /// Text.
    pub content: Option<String>,
    /// Embeds.
    pub embeds: Option<Vec<EmbedOptions>>,
    /// Message flags (`EPHEMERAL` makes the response visible to the user only).
    pub flags: Option<MessageFlags>,
    /// Poll.
    pub poll: Option<PollCreateOptions>,
    /// Whether the message is text-to-speech.
    pub tts: Option<bool>,
}

/// The content of an `UPDATE_MESSAGE` response (`InteractionContentUpdate`): the original
/// message becomes it (its `poll` is not used).
pub type InteractionContentUpdate = InteractionContent;

impl InteractionContent {
    /// Whether nothing is set (Eris's `undefined` content: the response has no `data`).
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The `data` of a response: Discord's keys, the allowed mentions formatted when given.
    pub(crate) fn to_data(&self, client: &Client) -> Result<Value> {
        let allowed_mentions = self
            .allowed_mentions
            .as_ref()
            .map(|a| client.allowed_mentions(Some(a)))
            .transpose()?;
        Ok(JsonOut::new()
            .opt("content", self.content.as_ref())
            .opt("tts", self.tts.as_ref())
            .opt("embeds", self.embeds.as_ref())
            .opt("allowed_mentions", allowed_mentions.as_ref())
            .opt("components", self.components.as_ref())
            .opt("attachments", self.attachments.as_ref())
            .opt("flags", self.flags.as_ref())
            .opt("poll", self.poll.as_ref())
            .build())
    }

    /// The webhook payload of a followup message, waiting for the message.
    pub(crate) fn into_followup(self, file: Option<RequestFiles>) -> WebhookPayload {
        WebhookPayload {
            allowed_mentions: self.allowed_mentions,
            attachments: self.attachments,
            components: self.components,
            content: self.content,
            embeds: self.embeds,
            file,
            flags: self.flags,
            poll: self.poll,
            tts: self.tts,
            wait: true,
            ..Default::default()
        }
    }
}

impl From<&str> for InteractionContent {
    fn from(s: &str) -> Self {
        Self {
            content: Some(s.to_string()),
            ..Default::default()
        }
    }
}

impl From<String> for InteractionContent {
    fn from(s: String) -> Self {
        Self {
            content: Some(s),
            ..Default::default()
        }
    }
}

/// The new content of an interaction response or followup message (`InteractionContentEdit`).
/// `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InteractionContentEdit {
    /// Which mentions ping.
    pub allowed_mentions: Option<AllowedMentions>,
    /// Attachments to keep.
    pub attachments: Option<Option<Vec<PartialAttachment>>>,
    /// Components.
    pub components: Option<Option<Vec<Component>>>,
    /// Text.
    pub content: Option<Option<String>>,
    /// Embeds.
    pub embeds: Option<Option<Vec<EmbedOptions>>>,
    /// Message flags.
    pub flags: Option<Option<MessageFlags>>,
    /// Poll (only when editing a deferred response).
    pub poll: Option<Option<PollCreateOptions>>,
}

impl InteractionContentEdit {
    /// The webhook payload of the edit.
    pub(crate) fn into_payload(self, file: Option<RequestFiles>) -> WebhookPayloadEdit {
        WebhookPayloadEdit {
            allowed_mentions: self.allowed_mentions,
            attachments: self.attachments,
            components: self.components,
            content: self.content,
            embeds: self.embeds,
            file,
            flags: self.flags,
            poll: self.poll,
            ..Default::default()
        }
    }
}

impl From<&str> for InteractionContentEdit {
    fn from(s: &str) -> Self {
        Self {
            content: Some(Some(s.to_string())),
            ..Default::default()
        }
    }
}

impl From<String> for InteractionContentEdit {
    fn from(s: String) -> Self {
        Self {
            content: Some(Some(s)),
            ..Default::default()
        }
    }
}

/// The edit of the original response that `editParent` makes once the interaction is
/// acknowledged: every field given replaces the message's (`tts` is not used).
impl From<InteractionContent> for InteractionContentEdit {
    fn from(c: InteractionContent) -> Self {
        Self {
            allowed_mentions: c.allowed_mentions,
            attachments: c.attachments.map(Some),
            components: c.components.map(Some),
            content: c.content.map(Some),
            embeds: c.embeds.map(Some),
            flags: c.flags.map(Some),
            poll: c.poll.map(Some),
        }
    }
}

/// A modal to show (`InteractionModal`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InteractionModal {
    /// The components (`ModalComponent`: labels, text displays, or legacy action rows of text
    /// inputs).
    pub components: Vec<Component>,
    /// The custom id, sent back with the submission.
    pub custom_id: String,
    /// The title.
    pub title: String,
}

/// The choices of an autocomplete response (`InteractionAutocomplete`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InteractionAutocomplete {
    /// The suggested choices.
    pub choices: Vec<ApplicationCommandOptionChoice>,
}

/// The `data` of an interaction response (`InteractionCallbackData`).
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum InteractionCallbackData {
    /// Autocomplete choices.
    Autocomplete(InteractionAutocomplete),
    /// A message (or the flags of a deferred response).
    Content(InteractionContent),
    /// A modal.
    Modal(InteractionModal),
    /// Raw data, sent as given.
    Raw(Value),
}

impl From<InteractionContent> for InteractionCallbackData {
    fn from(c: InteractionContent) -> Self {
        Self::Content(c)
    }
}

impl From<InteractionModal> for InteractionCallbackData {
    fn from(m: InteractionModal) -> Self {
        Self::Modal(m)
    }
}

impl From<InteractionAutocomplete> for InteractionCallbackData {
    fn from(a: InteractionAutocomplete) -> Self {
        Self::Autocomplete(a)
    }
}

/// An interaction response (`InteractionOptions`).
#[derive(Debug, Clone, PartialEq)]
pub struct InteractionOptions {
    /// The response type.
    pub kind: InteractionResponseType,
    /// The data of the response.
    pub data: Option<InteractionCallbackData>,
    /// Whether to return the callback response (`?with_response=true`).
    pub with_response: bool,
}

impl InteractionOptions {
    /// A response of a type, without data.
    pub fn new(kind: InteractionResponseType) -> Self {
        Self {
            kind,
            data: None,
            with_response: false,
        }
    }

    /// A response of a type with its data.
    pub fn with_data(kind: InteractionResponseType, data: impl Into<InteractionCallbackData>) -> Self {
        Self {
            kind,
            data: Some(data.into()),
            with_response: false,
        }
    }
}

/// The interaction a callback response is about (`InteractionCallback`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractionCallback {
    /// The Activity instance launched (`LAUNCH_ACTIVITY` responses).
    pub activity_instance_id: Option<String>,
    /// The channel.
    pub channel_id: Option<ChannelId>,
    /// The guild.
    pub guild_id: Option<GuildId>,
    /// The interaction.
    pub id: InteractionId,
    /// Whether the response message is ephemeral.
    pub response_message_ephemeral: Option<bool>,
    /// The response message.
    pub response_message_id: Option<MessageId>,
    /// Whether the response message is loading (deferred).
    pub response_message_loading: Option<bool>,
    /// The interaction type.
    pub kind: InteractionType,
}

/// What a response created (`InteractionCallbackResource`).
#[derive(Debug, Clone)]
pub struct InteractionCallbackResource {
    /// The Activity instance launched.
    pub activity_instance: Option<ActivityInstanceRef>,
    /// The message created or updated.
    pub message: Option<Message>,
    /// The response type.
    pub kind: InteractionResponseType,
}

/// The Activity instance of a `LAUNCH_ACTIVITY` response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityInstanceRef {
    /// The instance id.
    pub id: String,
}

/// The callback response of an interaction response (`InteractionCallbackResponse`).
#[derive(Debug, Clone)]
pub struct InteractionCallbackResponse {
    /// The interaction.
    pub interaction: InteractionCallback,
    /// What the response created.
    pub resource: Option<InteractionCallbackResource>,
}

impl InteractionCallbackResponse {
    fn from_payload(data: &Value, client: &Client) -> Self {
        let i = data.get("interaction").unwrap_or(&Value::Null);
        let interaction = InteractionCallback {
            activity_instance_id: json::string(i, "activity_instance_id"),
            channel_id: json::id(i, "channel_id"),
            guild_id: json::id(i, "guild_id"),
            id: json::id(i, "id").unwrap_or_default(),
            response_message_ephemeral: i.get("response_message_ephemeral").and_then(Value::as_bool),
            response_message_id: json::id(i, "response_message_id"),
            response_message_loading: i.get("response_message_loading").and_then(Value::as_bool),
            kind: InteractionType::from_value(json::uint(i, "type").unwrap_or(0)),
        };
        let resource = json::non_null(data, "resource")
            .filter(|r| json::is_truthy(r))
            .map(|r| InteractionCallbackResource {
                activity_instance: json::non_null(r, "activity_instance").map(|a| ActivityInstanceRef {
                    id: json::string(a, "id").unwrap_or_default(),
                }),
                message: json::non_null(r, "message")
                    .filter(|m| json::is_truthy(m))
                    .map(|m| Message::new(m, client)),
                kind: InteractionResponseType::from_value(json::uint(r, "type").unwrap_or(0)),
            });
        Self { interaction, resource }
    }
}

impl InteractionCallbackData {
    fn to_data(&self, client: &Client) -> Result<Value> {
        Ok(match self {
            Self::Content(c) => c.to_data(client)?,
            Self::Modal(m) => json!({ "custom_id": m.custom_id, "title": m.title, "components": m.components }),
            Self::Autocomplete(a) => json!({ "choices": a.choices }),
            Self::Raw(raw) => raw.clone(),
        })
    }
}

impl Client {
    /// Sends the initial response to an interaction (Eris's `createInteractionResponse`): the
    /// response type and its data, as multipart with the files. With `with_response`, returns
    /// the callback response.
    pub async fn create_interaction_response(
        &self,
        interaction_id: InteractionId,
        interaction_token: &str,
        options: InteractionOptions,
        file: Option<RequestFiles>,
    ) -> Result<Option<InteractionCallbackResponse>> {
        let mut body = JsonOut::new();
        body.put("type", &options.kind);
        if let Some(data) = &options.data {
            let mut data = data.to_data(self)?;
            if matches!(
                options.kind,
                InteractionResponseType::ChannelMessageWithSource | InteractionResponseType::UpdateMessage
            ) {
                add_components_v2_flag(&mut data);
            }
            body.put_json("data", data);
        }
        let body = body.build();
        let mut url = endpoints::interaction_respond(interaction_id, interaction_token);
        if options.with_response {
            url.push_str("?with_response=true");
        }
        let call = self.call("POST", url).route("/interactions/:id/:token/callback");
        let call = match file {
            Some(files) => call.body(json!({ "payload_json": body })).files(Some(files)),
            None => call.body(body),
        };
        let answer = call.send().await?;
        if !options.with_response || !json::is_truthy(&answer) {
            return Ok(None);
        }
        Ok(Some(InteractionCallbackResponse::from_payload(&answer, self)))
    }
}

/// The id of a message sent through an interaction or a webhook: a message id, or the original
/// response of an interaction (`@original`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WebhookMessageId {
    /// A message.
    Id(MessageId),
    /// The original response of an interaction.
    Original,
}

impl From<MessageId> for WebhookMessageId {
    fn from(id: MessageId) -> Self {
        Self::Id(id)
    }
}

impl std::fmt::Display for WebhookMessageId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Id(id) => write!(f, "{id}"),
            Self::Original => f.write_str("@original"),
        }
    }
}

#[cfg(test)]
mod tests;
