//! The responses of the interactions. Eris repeats them in each class; the port writes them
//! once on [`InteractionBase`] and gives each kind the methods its Eris class has, with the
//! error messages of that class.

use crate::client::Client;
use crate::client::rest::{
    InteractionAutocomplete, InteractionCallbackData, InteractionCallbackResponse, InteractionContent,
    InteractionContentEdit, InteractionModal, InteractionOptions, WebhookMessageId,
};
use crate::constants::{InteractionResponseType, MessageFlags};
use crate::error::{Error, Result};
use crate::rest::RequestFiles;
use crate::structures::interaction::InteractionBase;
use crate::structures::message::Message;
use crate::types::application_command::ApplicationCommandOptionChoice;

/// Eris's error when an interaction is answered twice.
pub(crate) const ALREADY_ACKNOWLEDGED: &str = "You have already acknowledged this interaction.";

impl InteractionBase {
    fn require_client(&self) -> Result<Client> {
        self.client.require()
    }

    /// Fails when the interaction has been answered.
    pub(crate) fn ensure_not_acknowledged(&self) -> Result<()> {
        if self.acknowledged() {
            Err(Error::Invalid(ALREADY_ACKNOWLEDGED.to_string()))
        } else {
            Ok(())
        }
    }

    /// Fails when the interaction has not been answered yet (a followup or an edit cannot be the
    /// first response).
    pub(crate) fn ensure_acknowledged(&self, method: &str, first: &str) -> Result<()> {
        if self.acknowledged() {
            Ok(())
        } else {
            Err(Error::Invalid(format!(
                "{method} cannot be used to acknowledge an interaction, please use {first} first."
            )))
        }
    }

    /// Sends the initial response, then marks the interaction answered.
    pub(crate) async fn respond(
        &self,
        options: InteractionOptions,
        file: Option<RequestFiles>,
    ) -> Result<Option<InteractionCallbackResponse>> {
        let client = self.require_client()?;
        let answer = client
            .create_interaction_response(self.id, &self.token, options, file)
            .await?;
        self.update();
        Ok(answer)
    }

    /// `createFollowup`: a message through the interaction's webhook, returned.
    pub(crate) async fn followup(
        &self,
        content: InteractionContent,
        file: Option<RequestFiles>,
        first: &str,
    ) -> Result<Message> {
        self.ensure_acknowledged("createFollowup", first)?;
        let client = self.require_client()?;
        let message = client
            .execute_webhook(self.application_id.cast(), &self.token, content.into_followup(file))
            .await?;
        message.ok_or_else(|| Error::Invalid("Discord did not return the followup message".to_string()))
    }

    /// The content of a message response: the client's allowed mentions apply when the
    /// response has text, embeds or allowed mentions.
    fn with_allowed_mentions(&self, mut content: InteractionContent) -> Result<InteractionContent> {
        if content.allowed_mentions.is_none() && (content.content.is_some() || content.embeds.is_some()) {
            content.allowed_mentions = Some(self.require_client()?.options().allowed_mentions.clone());
        }
        Ok(content)
    }

    /// `createMessage`: a `CHANNEL_MESSAGE_WITH_SOURCE` response, or a followup (returned) once
    /// the interaction has been answered.
    pub(crate) async fn message(
        &self,
        content: InteractionContent,
        file: Option<RequestFiles>,
        first: &str,
    ) -> Result<Option<Message>> {
        if self.acknowledged() {
            return self.followup(content, file, first).await.map(Some);
        }
        // Eris sends `data: content` whenever content is given: with files, an empty content is
        // `data: {}`, which a file-only response needs.
        let data = (!content.is_empty() || file.is_some())
            .then(|| self.with_allowed_mentions(content))
            .transpose()?
            .map(InteractionCallbackData::Content);
        self.respond(
            InteractionOptions {
                kind: InteractionResponseType::ChannelMessageWithSource,
                data,
                with_response: false,
            },
            file,
        )
        .await?;
        Ok(None)
    }

    /// `createModal`: a `MODAL` response (Eris does not check whether the interaction has been
    /// answered).
    pub(crate) async fn modal(&self, modal: InteractionModal) -> Result<()> {
        self.respond(
            InteractionOptions::with_data(InteractionResponseType::Modal, modal),
            None,
        )
        .await
        .map(drop)
    }

    /// `defer`: a `DEFERRED_CHANNEL_MESSAGE_WITH_SOURCE` response with its flags (0 by default).
    pub(crate) async fn deferred(&self, flags: Option<MessageFlags>) -> Result<()> {
        self.ensure_not_acknowledged()?;
        let data = InteractionContent {
            flags: Some(flags.unwrap_or_default()),
            ..Default::default()
        };
        self.respond(
            InteractionOptions::with_data(InteractionResponseType::DeferredChannelMessageWithSource, data),
            None,
        )
        .await
        .map(drop)
    }

    /// `deferUpdate`: a `DEFERRED_UPDATE_MESSAGE` response.
    pub(crate) async fn deferred_update(&self) -> Result<()> {
        self.ensure_not_acknowledged()?;
        self.respond(
            InteractionOptions::new(InteractionResponseType::DeferredUpdateMessage),
            None,
        )
        .await
        .map(drop)
    }

    /// `deleteMessage` and `deleteOriginalMessage`.
    pub(crate) async fn delete(&self, message: WebhookMessageId, method: &str, first: &str) -> Result<()> {
        self.ensure_acknowledged(method, first)?;
        self.require_client()?
            .delete_webhook_message(self.application_id.cast(), &self.token, message, None)
            .await
    }

    /// `editMessage` and `editOriginalMessage`.
    pub(crate) async fn edit(
        &self,
        message: WebhookMessageId,
        content: InteractionContentEdit,
        file: Option<RequestFiles>,
        method: &str,
        first: &str,
    ) -> Result<Message> {
        self.ensure_acknowledged(method, first)?;
        self.require_client()?
            .edit_webhook_message(
                self.application_id.cast(),
                &self.token,
                message,
                content.into_payload(file),
            )
            .await
    }

    /// `editParent`: an `UPDATE_MESSAGE` response, or an edit of the original response
    /// (returned) once the interaction has been answered.
    pub(crate) async fn parent(
        &self,
        content: InteractionContent,
        file: Option<RequestFiles>,
        first: &str,
    ) -> Result<Option<Message>> {
        if self.acknowledged() {
            return self
                .edit(
                    WebhookMessageId::Original,
                    content.into(),
                    file,
                    "editOriginalMessage",
                    first,
                )
                .await
                .map(Some);
        }
        // Eris sends `data: content` whenever content is given: with files, an empty content is
        // `data: {}`, which a file-only response needs.
        let data = (!content.is_empty() || file.is_some())
            .then(|| self.with_allowed_mentions(content))
            .transpose()?
            .map(InteractionCallbackData::Content);
        self.respond(
            InteractionOptions {
                kind: InteractionResponseType::UpdateMessage,
                data,
                with_response: false,
            },
            file,
        )
        .await?;
        Ok(None)
    }

    /// `getOriginalMessage`.
    pub(crate) async fn original(&self, first: &str) -> Result<Message> {
        self.ensure_acknowledged("getOriginalMessage", first)?;
        self.require_client()?
            .get_webhook_message(
                self.application_id.cast(),
                &self.token,
                WebhookMessageId::Original,
                None,
            )
            .await
    }

    /// `launchActivity`: a `LAUNCH_ACTIVITY` response, returning the callback response.
    pub(crate) async fn activity(&self) -> Result<InteractionCallbackResponse> {
        self.ensure_not_acknowledged()?;
        let answer = self
            .respond(
                InteractionOptions {
                    kind: InteractionResponseType::LaunchActivity,
                    data: None,
                    with_response: true,
                },
                None,
            )
            .await?;
        answer.ok_or_else(|| Error::Invalid("Discord did not return the callback response".to_string()))
    }

    /// `pong`: a `PONG` response.
    pub(crate) async fn ponged(&self) -> Result<()> {
        self.ensure_not_acknowledged()?;
        self.respond(InteractionOptions::new(InteractionResponseType::Pong), None)
            .await
            .map(drop)
    }

    /// `result`: an `APPLICATION_COMMAND_AUTOCOMPLETE_RESULT` response with the choices.
    pub(crate) async fn choices(&self, choices: Vec<ApplicationCommandOptionChoice>) -> Result<()> {
        self.ensure_not_acknowledged()?;
        self.respond(
            InteractionOptions::with_data(
                InteractionResponseType::ApplicationCommandAutocompleteResult,
                InteractionAutocomplete { choices },
            ),
            None,
        )
        .await
        .map(drop)
    }
}
