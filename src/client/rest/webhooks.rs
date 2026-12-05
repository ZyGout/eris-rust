//! Webhooks: creating, editing and deleting them, executing them (plain, Slack and GitHub
//! payloads) and their messages.

use serde_json::{Map, Value, json};

use crate::client::Client;
use crate::constants::MessageFlags;
use crate::error::Result;
use crate::id::{ChannelId, GuildId, Snowflake, WebhookId};
use crate::rest::{RequestFiles, endpoints};
use crate::structures::message::Message;
use crate::types::component::Component;
use crate::types::webhook::Webhook;
use crate::util::json::JsonOut;

use super::interactions::WebhookMessageId;
use super::messages::{AllowedMentions, EmbedOptions, PartialAttachment, PollCreateOptions, add_components_v2_flag};
use super::{Call, read};

/// Options of [`Client::create_channel_webhook`] (`WebhookCreateOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WebhookCreateOptions {
    /// Default avatar, as a base64 data URI (`Some(None)` sends `null`).
    pub avatar: Option<Option<String>>,
    /// Default name.
    pub name: String,
}

/// Options of [`Client::edit_webhook`] (`WebhookEditOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WebhookEditOptions {
    /// Default avatar, as a base64 data URI (`Some(None)` removes it).
    pub avatar: Option<Option<String>>,
    /// The channel to move the webhook to (not with the webhook token).
    pub channel_id: Option<ChannelId>,
    /// Default name.
    pub name: Option<String>,
}

/// Options of [`Client::execute_webhook`] (`WebhookPayload`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WebhookPayload {
    /// Which mentions ping (sent only when set).
    pub allowed_mentions: Option<AllowedMentions>,
    /// Tags of the thread created with `thread_name` (forum and media channels).
    pub applied_tags: Option<Vec<Snowflake>>,
    /// Attachments (`PartialAttachment`, raw).
    pub attachments: Option<Vec<PartialAttachment>>,
    /// Whether to send the bot authorization too.
    pub auth: bool,
    /// Avatar URL of this message.
    pub avatar_url: Option<String>,
    /// Components.
    pub components: Option<Vec<Component>>,
    /// Text.
    pub content: Option<String>,
    /// Embeds.
    pub embeds: Option<Vec<EmbedOptions>>,
    /// Files (the request becomes multipart, with the payload in `payload_json`).
    pub file: Option<RequestFiles>,
    /// Message flags.
    pub flags: Option<MessageFlags>,
    /// Poll.
    pub poll: Option<PollCreateOptions>,
    /// The thread to send to.
    pub thread_id: Option<ChannelId>,
    /// Creates a thread with this name (forum and media channels).
    pub thread_name: Option<String>,
    /// Whether the message is text-to-speech.
    pub tts: Option<bool>,
    /// Name of this message.
    pub username: Option<String>,
    /// Whether to wait for the message and return it.
    pub wait: bool,
    /// Sends `components` through a webhook that no application owns.
    pub with_components: bool,
}

/// Options of [`Client::edit_webhook_message`] (`WebhookPayloadEdit`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WebhookPayloadEdit {
    /// Which mentions ping (sent only when set).
    pub allowed_mentions: Option<AllowedMentions>,
    /// Attachments to keep (`PartialAttachment`, raw).
    pub attachments: Option<Option<Vec<PartialAttachment>>>,
    /// Components.
    pub components: Option<Option<Vec<Component>>>,
    /// Text.
    pub content: Option<Option<String>>,
    /// Embeds.
    pub embeds: Option<Option<Vec<EmbedOptions>>>,
    /// New files (the request becomes multipart, with the payload in `payload_json`).
    pub file: Option<RequestFiles>,
    /// Message flags.
    pub flags: Option<Option<MessageFlags>>,
    /// Poll (only when editing a deferred interaction response).
    pub poll: Option<Option<PollCreateOptions>>,
    /// The thread of the message.
    pub thread_id: Option<ChannelId>,
    /// Sends `components` through a webhook that no application owns.
    pub with_components: bool,
}

/// Options of [`Client::execute_slack_webhook`]: the Slack payload and Eris's own keys.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlackWebhookOptions {
    /// Whether to send the bot authorization too.
    pub auth: bool,
    /// The Slack payload, sent as is.
    pub payload: Map<String, Value>,
    /// The thread to send to.
    pub thread_id: Option<ChannelId>,
    /// Whether to wait for the message.
    pub wait: bool,
}

/// Options of [`Client::execute_github_webhook`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GitHubWebhookOptions {
    /// Whether to send the bot authorization too.
    pub auth: bool,
    /// The thread to send to.
    pub thread_id: Option<ChannelId>,
    /// Whether to wait for the message (`wait=true` or `wait=false` when set).
    pub wait: Option<bool>,
}

/// A path with its query parameters joined by `&`.
fn with_query(url: String, params: &[String]) -> String {
    if params.is_empty() {
        url
    } else {
        format!("{url}?{}", params.join("&"))
    }
}

/// A webhook request with its token (no bot authorization) or with the bot token.
fn webhook_call<'a>(client: &'a Client, method: &str, webhook_id: WebhookId, token: Option<&str>) -> Call<'a> {
    // Eris tests the token for truth, so an empty one falls back to the bot's authorization. Here
    // a token given is always used, empty or not (Discord refuses an empty one): a token taken
    // from a user must never turn into the bot's own rights over the webhook.
    match token {
        Some(token) => client
            .call(method, endpoints::webhook_token(webhook_id, token))
            .no_auth(),
        None => client.call(method, endpoints::webhook(webhook_id)),
    }
}

impl Client {
    /// Creates a webhook in a channel (Eris's `createChannelWebhook`).
    pub async fn create_channel_webhook(
        &self,
        channel_id: ChannelId,
        options: WebhookCreateOptions,
        reason: Option<&str>,
    ) -> Result<Webhook> {
        let body = JsonOut::new()
            .put("name", &options.name)
            .nullable("avatar", &options.avatar)
            .build();
        read(
            self.call("POST", endpoints::channel_webhooks(channel_id))
                .body(body)
                .reason(reason)
                .send()
                .await?,
        )
    }

    /// Lists the webhooks of a channel (Eris's `getChannelWebhooks`).
    pub async fn get_channel_webhooks(&self, channel_id: ChannelId) -> Result<Vec<Webhook>> {
        read(self.call("GET", endpoints::channel_webhooks(channel_id)).send().await?)
    }

    /// Lists the webhooks of a guild (Eris's `getGuildWebhooks`).
    pub async fn get_guild_webhooks(&self, guild_id: GuildId) -> Result<Vec<Webhook>> {
        read(self.call("GET", endpoints::guild_webhooks(guild_id)).send().await?)
    }

    /// Fetches a webhook, with its token (no bot authorization) or with the bot token (Eris's
    /// `getWebhook`).
    pub async fn get_webhook(&self, webhook_id: WebhookId, token: Option<&str>) -> Result<Webhook> {
        read(webhook_call(self, "GET", webhook_id, token).send().await?)
    }

    /// Edits a webhook, with its token (no bot authorization) or with the bot token (Eris's
    /// `editWebhook`).
    pub async fn edit_webhook(
        &self,
        webhook_id: WebhookId,
        options: WebhookEditOptions,
        token: Option<&str>,
        reason: Option<&str>,
    ) -> Result<Webhook> {
        let body = JsonOut::new()
            .opt("name", options.name.as_ref())
            .nullable("avatar", &options.avatar)
            .opt("channel_id", options.channel_id.as_ref())
            .build();
        read(
            webhook_call(self, "PATCH", webhook_id, token)
                .body(body)
                .reason(reason)
                .send()
                .await?,
        )
    }

    /// Deletes a webhook, with its token (no bot authorization) or with the bot token (Eris's
    /// `deleteWebhook`).
    pub async fn delete_webhook(&self, webhook_id: WebhookId, token: Option<&str>, reason: Option<&str>) -> Result<()> {
        webhook_call(self, "DELETE", webhook_id, token)
            .reason(reason)
            .done()
            .await
    }

    /// Sends a message with a webhook (Eris's `executeWebhook`): the message when `wait` is set.
    pub async fn execute_webhook(
        &self,
        webhook_id: WebhookId,
        token: &str,
        options: WebhookPayload,
    ) -> Result<Option<Message>> {
        let mut params = Vec::new();
        if options.wait {
            params.push("wait=true".to_string());
        }
        if let Some(thread) = options.thread_id {
            params.push(format!("thread_id={thread}"));
        }
        if options.with_components {
            params.push("with_components=true".to_string());
        }
        let allowed_mentions = options
            .allowed_mentions
            .as_ref()
            .map(|a| self.allowed_mentions(Some(a)))
            .transpose()?;
        let mut payload = JsonOut::new()
            .opt("content", options.content.as_ref())
            .opt("username", options.username.as_ref())
            .opt("avatar_url", options.avatar_url.as_ref())
            .opt("tts", options.tts.as_ref())
            .opt("embeds", options.embeds.as_ref())
            .opt("allowed_mentions", allowed_mentions.as_ref())
            .opt("components", options.components.as_ref())
            .opt("attachments", options.attachments.as_ref())
            .opt("flags", options.flags.as_ref())
            .opt("thread_name", options.thread_name.as_ref())
            .opt("applied_tags", options.applied_tags.as_ref())
            .opt("poll", options.poll.as_ref())
            .build();
        add_components_v2_flag(&mut payload);
        let url = with_query(endpoints::webhook_token(webhook_id, token), &params);
        let mut call = self.call("POST", url);
        if !options.auth {
            call = call.no_auth();
        }
        let call = match options.file {
            Some(files) => call.body(json!({ "payload_json": payload })).files(Some(files)),
            None => call.body(payload),
        };
        let answer = call.send().await?;
        Ok(options.wait.then(|| Message::new(&answer, self)))
    }

    /// Sends a Slack-compatible payload with a webhook (Eris's `executeSlackWebhook`); the
    /// answer is returned as Discord sends it.
    pub async fn execute_slack_webhook(
        &self,
        webhook_id: WebhookId,
        token: &str,
        options: SlackWebhookOptions,
    ) -> Result<Value> {
        let mut params = Vec::new();
        if options.wait {
            params.push("wait=true".to_string());
        }
        if let Some(thread) = options.thread_id {
            params.push(format!("thread_id={thread}"));
        }
        let url = with_query(endpoints::webhook_token_slack(webhook_id, token), &params);
        let mut call = self.call("POST", url).body(Value::Object(options.payload));
        if !options.auth {
            call = call.no_auth();
        }
        call.send().await
    }

    /// Sends a GitHub event payload with a webhook (Eris's `executeGitHubWebhook`): the payload
    /// as is, with the `X-GitHub-Event` header.
    pub async fn execute_github_webhook(
        &self,
        webhook_id: WebhookId,
        token: &str,
        event: &str,
        payload: Value,
        options: GitHubWebhookOptions,
    ) -> Result<()> {
        let mut params = Vec::new();
        if let Some(wait) = options.wait {
            params.push(format!("wait={wait}"));
        }
        if let Some(thread) = options.thread_id {
            params.push(format!("thread_id={thread}"));
        }
        let url = with_query(endpoints::webhook_token_github(webhook_id, token), &params);
        let mut call = self
            .call("POST", url)
            .body(payload)
            .raw_body()
            .header("X-GitHub-Event", event);
        if !options.auth {
            call = call.no_auth();
        }
        call.done().await
    }

    /// Fetches a message sent by a webhook (Eris's `getWebhookMessage`).
    pub async fn get_webhook_message(
        &self,
        webhook_id: WebhookId,
        token: &str,
        message_id: impl Into<WebhookMessageId>,
        thread_id: Option<ChannelId>,
    ) -> Result<Message> {
        let answer = self
            .call("GET", endpoints::webhook_message(webhook_id, token, message_id.into()))
            .no_auth()
            .body(JsonOut::new().opt("thread_id", thread_id.as_ref()).build())
            .send()
            .await?;
        Ok(Message::new(&answer, self))
    }

    /// Edits a message sent by a webhook (Eris's `editWebhookMessage`).
    pub async fn edit_webhook_message(
        &self,
        webhook_id: WebhookId,
        token: &str,
        message_id: impl Into<WebhookMessageId>,
        options: WebhookPayloadEdit,
    ) -> Result<Message> {
        let mut params = Vec::new();
        if let Some(thread) = options.thread_id {
            params.push(format!("thread_id={thread}"));
        }
        if options.with_components {
            params.push("with_components=true".to_string());
        }
        let allowed_mentions = options
            .allowed_mentions
            .as_ref()
            .map(|a| self.allowed_mentions(Some(a)))
            .transpose()?;
        let mut payload = JsonOut::new()
            .nullable("content", &options.content)
            .nullable("embeds", &options.embeds)
            .nullable("components", &options.components)
            .nullable("attachments", &options.attachments)
            .nullable("flags", &options.flags)
            .nullable("poll", &options.poll)
            .opt("allowed_mentions", allowed_mentions.as_ref())
            .build();
        add_components_v2_flag(&mut payload);
        let url = with_query(
            endpoints::webhook_message(webhook_id, token, message_id.into()),
            &params,
        );
        let call = self.call("PATCH", url).no_auth();
        let call = match options.file {
            Some(files) => call.body(json!({ "payload_json": payload })).files(Some(files)),
            None => call.body(payload),
        };
        let answer = call.send().await?;
        Ok(Message::new(&answer, self))
    }

    /// Deletes a message sent by a webhook (Eris's `deleteWebhookMessage`).
    pub async fn delete_webhook_message(
        &self,
        webhook_id: WebhookId,
        token: &str,
        message_id: impl Into<WebhookMessageId>,
        thread_id: Option<ChannelId>,
    ) -> Result<()> {
        self.call(
            "DELETE",
            endpoints::webhook_message(webhook_id, token, message_id.into()),
        )
        .no_auth()
        .body(JsonOut::new().opt("thread_id", thread_id.as_ref()).build())
        .done()
        .await
    }
}

#[cfg(test)]
mod tests;
