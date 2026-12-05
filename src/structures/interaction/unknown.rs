//! `UnknownInteraction`: an interaction of a type this version does not know.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::client::rest::{
    InteractionCallbackResponse, InteractionContent, InteractionContentEdit, InteractionContentUpdate,
    InteractionOptions, WebhookMessageId,
};
use crate::constants::MessageFlags;
use crate::error::Result;
use crate::id::{GuildId, MessageId};
use crate::rest::RequestFiles;
use crate::structures::interaction::{InteractionBase, InteractionChannel, interaction_kind};
use crate::structures::member::Member;
use crate::structures::message::Message;
use crate::structures::user::User;
use crate::types::application_command::ApplicationCommandOptionChoice;
use crate::util::json;

/// The first responses named by the errors of `createFollowup`, `editMessage` and
/// `editOriginalMessage`.
const EDIT_FIRST: &str = "acknowledge, createMessage, defer, deferUpdate, editParent, pong, or result";
/// The first responses named by the errors of `deleteMessage`, `deleteOriginalMessage` and
/// `getOriginalMessage`.
const OTHER_FIRST: &str = "acknowledge, createMessage, defer, deferUpdate, editParent, or pong";

/// An interaction of an unknown type (Eris's `UnknownInteraction`): every response method is
/// available. Dereferences to [`InteractionBase`].
#[derive(Debug, Clone)]
pub struct UnknownInteraction {
    /// The common fields.
    pub base: InteractionBase,
    /// The channel, when the payload has one.
    pub channel: Option<InteractionChannel>,
    /// The data, as Discord sends it.
    pub data: Option<Value>,
    /// The guild, in a guild.
    pub guild_id: Option<GuildId>,
    /// The member, in a guild.
    pub member: Option<Arc<Member>>,
    /// The message, when the payload has one.
    pub message: Option<Message>,
    /// The user, outside a guild.
    pub user: Option<Arc<User>>,
}

interaction_kind!(UnknownInteraction);

impl UnknownInteraction {
    /// An unknown interaction from its payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let base = InteractionBase::new(data, client);
        let channel = data.get("channel_id").map(|_| InteractionChannel::of(data, client));
        let member = data
            .get("member")
            .and_then(|m| base.resolve_member(m, channel.as_ref(), data, client));
        Self {
            data: data.get("data").cloned(),
            guild_id: json::id(data, "guild_id"),
            member,
            message: json::non_null(data, "message").map(|m| Message::new(m, client)),
            user: data.get("user").and_then(|u| client.users().update(u, client).ok()),
            channel,
            base,
        }
    }

    /// Sends a response given in full (Eris's `acknowledge`).
    pub async fn acknowledge(&self, options: InteractionOptions) -> Result<()> {
        self.base.ensure_not_acknowledged()?;
        self.base.respond(options, None).await.map(drop)
    }

    /// Answers with a pong (Eris's `pong`).
    pub async fn pong(&self) -> Result<()> {
        self.base.ponged().await
    }

    /// Answers with autocomplete choices (Eris's `result`).
    pub async fn result(&self, choices: Vec<ApplicationCommandOptionChoice>) -> Result<()> {
        self.base.choices(choices).await
    }
}

/// The responses Eris's `UnknownInteraction` shares with the other kinds.
impl UnknownInteraction {
    /// Sends a followup message and returns it (Eris's `createFollowup`); fails before the
    /// interaction is answered. Followups always wait for the message.
    pub async fn create_followup(
        &self,
        content: impl Into<InteractionContent>,
        file: Option<RequestFiles>,
    ) -> Result<Message> {
        self.base.followup(content.into(), file, EDIT_FIRST).await
    }

    /// Answers with a message (Eris's `createMessage`), or sends a followup and returns it once
    /// the interaction is answered.
    pub async fn create_message(
        &self,
        content: impl Into<InteractionContent>,
        file: Option<RequestFiles>,
    ) -> Result<Option<Message>> {
        self.base.message(content.into(), file, EDIT_FIRST).await
    }

    /// Answers with a deferred message (Eris's `defer`); `EPHEMERAL` is the only flag Discord
    /// reads here.
    pub async fn defer(&self, flags: Option<MessageFlags>) -> Result<()> {
        self.base.deferred(flags).await
    }

    /// Deletes a followup message (Eris's `deleteMessage`).
    pub async fn delete_message(&self, message_id: MessageId) -> Result<()> {
        self.base.delete(message_id.into(), "deleteMessage", OTHER_FIRST).await
    }

    /// Deletes the original response (Eris's `deleteOriginalMessage`).
    pub async fn delete_original_message(&self) -> Result<()> {
        self.base
            .delete(WebhookMessageId::Original, "deleteOriginalMessage", OTHER_FIRST)
            .await
    }

    /// Edits a followup message (Eris's `editMessage`).
    pub async fn edit_message(
        &self,
        message_id: MessageId,
        content: impl Into<InteractionContentEdit>,
        file: Option<RequestFiles>,
    ) -> Result<Message> {
        self.base
            .edit(message_id.into(), content.into(), file, "editMessage", EDIT_FIRST)
            .await
    }

    /// Edits the original response (Eris's `editOriginalMessage`).
    pub async fn edit_original_message(
        &self,
        content: impl Into<InteractionContentEdit>,
        file: Option<RequestFiles>,
    ) -> Result<Message> {
        self.base
            .edit(
                WebhookMessageId::Original,
                content.into(),
                file,
                "editOriginalMessage",
                EDIT_FIRST,
            )
            .await
    }

    /// Fetches the original response (Eris's `getOriginalMessage`).
    pub async fn get_original_message(&self) -> Result<Message> {
        self.base.original(OTHER_FIRST).await
    }

    /// Answers by launching the application's Activity and returns the callback response
    /// (Eris's `launchActivity`), `None` when Discord answers without one.
    pub async fn launch_activity(&self) -> Result<Option<InteractionCallbackResponse>> {
        self.base.activity().await
    }

    /// Answers by deferring an update of the message (Eris's `deferUpdate`).
    pub async fn defer_update(&self) -> Result<()> {
        self.base.deferred_update().await
    }

    /// Answers by updating the message of the component (Eris's `editParent`), or edits the
    /// original response and returns it once the interaction is answered.
    pub async fn edit_parent(
        &self,
        content: impl Into<InteractionContentUpdate>,
        file: Option<RequestFiles>,
    ) -> Result<Option<Message>> {
        self.base.parent(content.into(), file, EDIT_FIRST).await
    }
}
