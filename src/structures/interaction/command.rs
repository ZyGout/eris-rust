//! `CommandInteraction`: a slash, user or message command used.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::client::rest::{
    InteractionCallbackResponse, InteractionContent, InteractionContentEdit, InteractionModal, WebhookMessageId,
};
use crate::constants::{ApplicationCommandType, MessageFlags};
use crate::error::Result;
use crate::id::{GuildId, MessageId};
use crate::rest::RequestFiles;
use crate::structures::interaction::{CommandInteractionData, InteractionBase, InteractionChannel, interaction_kind};
use crate::structures::member::Member;
use crate::structures::message::Message;
use crate::structures::user::User;
use crate::util::json;

/// The first responses named by the errors of `createFollowup`, `editMessage` and
/// `editOriginalMessage`.
const EDIT_FIRST: &str = "acknowledge, createMessage, or defer";
/// The first responses named by the errors of `deleteMessage`, `deleteOriginalMessage` and
/// `getOriginalMessage`.
const OTHER_FIRST: &str = "acknowledge, createMessage, or defer";

/// A command used (Eris's `CommandInteraction`). Dereferences to [`InteractionBase`].
#[derive(Debug, Clone)]
pub struct CommandInteraction {
    /// The common fields.
    pub base: InteractionBase,
    /// The channel.
    pub channel: InteractionChannel,
    /// The command, its options and what they refer to.
    pub data: CommandInteractionData,
    /// The guild, in a guild.
    pub guild_id: Option<GuildId>,
    /// The member who used the command, in a guild.
    pub member: Option<Arc<Member>>,
    /// The user who used the command, outside a guild.
    pub user: Option<Arc<User>>,
}

interaction_kind!(CommandInteraction);

impl CommandInteraction {
    /// A command interaction from its payload: the resolved users go through the user cache,
    /// the resolved members through the member cache of the guild.
    pub fn new(data: &Value, client: &Client) -> Self {
        let base = InteractionBase::new(data, client);
        let channel = InteractionChannel::of(data, client);
        let raw = data.get("data").unwrap_or(&Value::Null);
        let command = CommandInteractionData {
            guild_id: json::id(raw, "guild_id"),
            id: json::id(raw, "id").unwrap_or_default(),
            name: json::string(raw, "name").unwrap_or_default(),
            kind: ApplicationCommandType::from_value(json::uint(raw, "type").unwrap_or(1)),
            target_id: json::id(raw, "target_id"),
            resolved: json::non_null(raw, "resolved").map(|r| base.resolve_data(r, Some(&channel), data, client)),
            options: json::typed(raw, "options"),
        };
        let member = data
            .get("member")
            .and_then(|m| base.resolve_member(m, Some(&channel), data, client));
        Self {
            data: command,
            guild_id: json::id(data, "guild_id"),
            member,
            user: data.get("user").and_then(|u| client.users().update(u, client).ok()),
            channel,
            base,
        }
    }

    /// Answers with a deferred message (Eris's `acknowledge`, see
    /// [`CommandInteraction::defer`]).
    pub async fn acknowledge(&self, flags: Option<MessageFlags>) -> Result<()> {
        self.defer(flags).await
    }

    /// Answers with a modal (Eris's `createModal`).
    pub async fn create_modal(&self, modal: InteractionModal) -> Result<()> {
        self.base.modal(modal).await
    }
}

/// The responses Eris's `CommandInteraction` shares with the other kinds.
impl CommandInteraction {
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
}
