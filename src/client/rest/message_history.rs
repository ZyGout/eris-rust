//! Messages, continued: editing, deleting (one, many, a purge), fetching (one, a page, the
//! history), reactions, pins, polls, crossposts and search.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{MessageFlags, ReactionType};
use crate::error::{Error, Result};
use crate::id::{ChannelId, GuildId, MessageId, RoleId, StickerId, UserId};
use crate::rest::{RequestFiles, endpoints};
use crate::structures::channel::AnyChannel;
use crate::structures::message::Message;
use crate::structures::thread_member::ThreadMember;
use crate::structures::user::User;
use crate::types::component::Component;
use crate::util::json::{self, JsonOut};
use crate::util::latency::now_ms;

use super::items;
use super::lobbies::Metadata;
use super::messages::{
    AllowedMentions, EmbedOptions, MessageContent, PartialAttachment, add_components_v2_flag, encode_reaction,
};

/// The content of a message edit (`AdvancedMessageContentEdit`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AdvancedMessageContentEdit {
    /// Which mentions ping (the client's default when content or embeds change).
    pub allowed_mentions: Option<AllowedMentions>,
    /// Attachments to keep.
    pub attachments: Option<Option<Vec<PartialAttachment>>>,
    /// Components.
    pub components: Option<Option<Vec<Component>>>,
    /// Text, or `null` to remove it.
    pub content: Option<Option<String>>,
    /// Embeds, or `null` to remove them.
    pub embeds: Option<Option<Vec<EmbedOptions>>>,
    /// New files (the edit is then multipart).
    pub file: Option<RequestFiles>,
    /// Message flags.
    pub flags: Option<Option<MessageFlags>>,
    /// `Some(())` sends `poll: null` (the only value an edit accepts).
    pub poll: Option<()>,
    /// Stickers (an edit accepts only an empty list).
    pub sticker_ids: Option<Vec<StickerId>>,
}

/// What to edit in a message (`MessageContentEdit`): the text, or full content.
#[derive(Debug, Clone, PartialEq)]
pub enum MessageContentEdit {
    /// New text.
    Text(String),
    /// Full content.
    Advanced(Box<AdvancedMessageContentEdit>),
    /// Nothing: the edit sends no body.
    Empty,
}

impl From<&str> for MessageContentEdit {
    fn from(s: &str) -> Self {
        MessageContentEdit::Text(s.to_string())
    }
}

impl From<String> for MessageContentEdit {
    fn from(s: String) -> Self {
        MessageContentEdit::Text(s)
    }
}

/// The edit that gives a message the content of a new message: its text, embeds, components,
/// flags, allowed mentions, attachments, files and stickers (what Eris's `editMessage` reads
/// from content written for `createMessage`, such as the response of a reaction button).
impl From<MessageContent> for MessageContentEdit {
    fn from(content: MessageContent) -> Self {
        match content {
            MessageContent::Text(text) => MessageContentEdit::Text(text),
            MessageContent::Empty => MessageContentEdit::Empty,
            MessageContent::Advanced(c) => {
                let c = *c;
                MessageContentEdit::Advanced(Box::new(AdvancedMessageContentEdit {
                    allowed_mentions: c.allowed_mentions,
                    attachments: c.attachments.map(Some),
                    components: c.components.map(Some),
                    content: c.content.map(Some),
                    embeds: c.embeds.map(Some),
                    file: c.file,
                    flags: c.flags.map(Some),
                    poll: None,
                    sticker_ids: c.sticker_ids,
                }))
            }
        }
    }
}

impl From<AdvancedMessageContentEdit> for MessageContentEdit {
    fn from(c: AdvancedMessageContentEdit) -> Self {
        MessageContentEdit::Advanced(Box::new(c))
    }
}

/// Options of [`Client::get_messages`] (`GetMessagesOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetMessagesOptions {
    /// Messages after this one.
    pub after: Option<MessageId>,
    /// Messages around this one (ignored above 100).
    pub around: Option<MessageId>,
    /// Messages before this one.
    pub before: Option<MessageId>,
    /// How many messages (50 by default); above 100, several pages are fetched.
    pub limit: Option<u64>,
}

/// Options of [`Client::get_message_reaction`] (`GetMessageReactionOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetMessageReactionOptions {
    /// Users after this one.
    pub after: Option<UserId>,
    /// How many users (100 by default).
    pub limit: Option<u64>,
    /// Normal or burst reactions.
    pub kind: Option<ReactionType>,
}

/// Options of [`Client::get_pins`] (`GetPinsOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetPinsOptions {
    /// Pins made before this time (Unix milliseconds).
    pub before: Option<u64>,
    /// How many pins.
    pub limit: Option<u64>,
}

/// A page of pinned messages (`GetPinsResponse`).
#[derive(Debug, Clone)]
pub struct GetPinsResponse {
    /// Whether more pins remain.
    pub has_more: bool,
    /// The pins.
    pub items: Vec<GetPinsResponseItem>,
}

/// A pinned message (`GetPinsResponseItem`).
#[derive(Debug, Clone)]
pub struct GetPinsResponseItem {
    /// When it was pinned (Unix milliseconds).
    pub pinned_at: Option<u64>,
    /// The message.
    pub message: Message,
}

/// Which messages a purge deletes.
#[derive(Clone)]
pub enum PurgeFilter {
    /// Messages whose content contains this text.
    Contains(String),
    /// Messages for which the function returns true.
    Func(Arc<dyn Fn(&Message) -> bool + Send + Sync>),
}

impl std::fmt::Debug for PurgeFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PurgeFilter::Contains(s) => f.debug_tuple("Contains").field(s).finish(),
            PurgeFilter::Func(_) => f.write_str("Func(..)"),
        }
    }
}

/// Options of [`Client::purge_channel`] (`PurgeChannelOptions`).
#[derive(Debug, Clone, Default)]
pub struct PurgeChannelOptions {
    /// Scan forwards from this message.
    pub after: Option<MessageId>,
    /// Scan backwards from this message.
    pub before: Option<MessageId>,
    /// Which messages to delete (every one by default).
    pub filter: Option<PurgeFilter>,
    /// How many messages to scan, `-1` for no limit.
    pub limit: i64,
    /// Audit log reason.
    pub reason: Option<String>,
}

/// Options of [`Client::get_poll_answer_voters`] (`GetPollAnswerVotersOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetPollAnswerVotersOptions {
    /// Voters after this user.
    pub after: Option<UserId>,
    /// How many voters.
    pub limit: Option<u64>,
}

/// Options of [`Client::search_guild_messages`] (`SearchGuildMessagesOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchGuildMessagesOptions {
    /// File extensions of attachments.
    pub attachment_extensions: Option<Vec<String>>,
    /// File names of attachments.
    pub attachment_filenames: Option<Vec<String>>,
    /// Authors.
    pub author_ids: Option<Vec<UserId>>,
    /// Kinds of authors (`user`, `bot`, `webhook`, or negated with `-`).
    pub author_types: Option<Vec<String>>,
    /// Channels.
    pub channel_ids: Option<Vec<ChannelId>>,
    /// Text.
    pub content: Option<String>,
    /// Embed providers.
    pub embed_providers: Option<Vec<String>>,
    /// Embed kinds.
    pub embed_types: Option<Vec<String>>,
    /// What the messages contain (or not, with `-`).
    pub has: Option<Vec<String>>,
    /// Whether to search age-restricted channels.
    pub include_nsfw: Option<bool>,
    /// How many messages.
    pub limit: Option<u64>,
    /// Link hostnames.
    pub link_hostnames: Option<Vec<String>>,
    /// Messages before this id.
    pub max_id: Option<MessageId>,
    /// Whether the messages mention everyone.
    pub mention_everyone: Option<bool>,
    /// Mentioned users.
    pub mentions: Option<Vec<UserId>>,
    /// Mentioned roles.
    pub mentions_role_ids: Option<Vec<RoleId>>,
    /// Messages after this id.
    pub min_id: Option<MessageId>,
    /// Results to skip.
    pub offset: Option<u64>,
    /// Whether the messages are pinned.
    pub pinned: Option<bool>,
    /// Messages replying to these messages.
    pub replied_to_message_ids: Option<Vec<MessageId>>,
    /// Messages replying to these users.
    pub replied_to_user_ids: Option<Vec<UserId>>,
    /// Maximum word distance of a phrase.
    pub slop: Option<u64>,
    /// `timestamp` or `relevance`.
    pub sort_by: Option<String>,
    /// `asc` or `desc`.
    pub sort_order: Option<String>,
}

/// The answer of a message search (`SearchGuildMessagesResult`).
#[derive(Debug, Clone)]
pub struct SearchGuildMessagesResult {
    /// Whether Discord is indexing old messages.
    pub doing_deep_historical_index: bool,
    /// Messages indexed so far.
    pub documents_indexed: Option<u64>,
    /// Whether the guild is indexed (`false`: retry after `retry_after`).
    pub indexed: bool,
    /// Members of the threads in the results.
    pub members: Vec<ThreadMember>,
    /// The messages.
    pub messages: Vec<Message>,
    /// Seconds to wait before searching again, while indexing.
    pub retry_after: Option<f64>,
    /// Threads in the results.
    pub threads: Vec<AnyChannel>,
    /// How many messages match.
    pub total_results: u64,
}

/// Whether a message id is older than Discord's bulk delete window (two weeks).
fn too_old(id: MessageId) -> bool {
    let oldest = (now_ms() - 1_421_280_000_000).max(0) as u64;
    id.get() < oldest << 22
}

impl Client {
    /// Edits a message (Eris's `editMessage`). New files make it multipart, with the content in
    /// `payload_json`.
    pub async fn edit_message(
        &self,
        channel_id: ChannelId,
        message_id: MessageId,
        content: impl Into<MessageContentEdit>,
    ) -> Result<Message> {
        let (body, file) = match content.into() {
            MessageContentEdit::Empty => (None, None),
            MessageContentEdit::Text(text) => {
                let c = AdvancedMessageContentEdit {
                    content: Some(Some(text)),
                    ..AdvancedMessageContentEdit::default()
                };
                (Some(self.edit_body(&c)?), None)
            }
            MessageContentEdit::Advanced(c) => (Some(self.edit_body(&c)?), c.file.clone()),
        };
        let body = match (body, &file) {
            (Some(b), Some(_)) => Some(json!({ "payload_json": b })),
            (b, _) => b,
        };
        let mut call = self
            .call("PATCH", endpoints::channel_message(channel_id, message_id))
            .files(file);
        if let Some(b) = body {
            call = call.body(b);
        }
        let answer = call.send().await?;
        Ok(Message::new(&answer, self))
    }

    fn edit_body(&self, c: &AdvancedMessageContentEdit) -> Result<Value> {
        let mut out = JsonOut::new();
        out.nullable("content", &c.content)
            .nullable("embeds", &c.embeds)
            .nullable("flags", &c.flags)
            .nullable("components", &c.components)
            .nullable("attachments", &c.attachments);
        if c.poll.is_some() {
            out.put_json("poll", Value::Null);
        }
        if c.content.is_some() || matches!(c.embeds, Some(Some(_))) || c.allowed_mentions.is_some() {
            out.put_json("allowed_mentions", self.allowed_mentions(c.allowed_mentions.as_ref())?);
        }
        out.opt("sticker_ids", c.sticker_ids.as_ref());
        let mut body = out.build();
        add_components_v2_flag(&mut body);
        Ok(body)
    }

    /// Deletes a message (Eris's `deleteMessage`).
    pub async fn delete_message(
        &self,
        channel_id: ChannelId,
        message_id: MessageId,
        reason: Option<&str>,
    ) -> Result<()> {
        self.call("DELETE", endpoints::channel_message(channel_id, message_id))
            .reason(reason)
            .done()
            .await
    }

    /// Deletes messages in bulk, 100 at a time (Eris's `deleteMessages`). Messages older than
    /// two weeks are refused before any request; a single message goes through
    /// [`Client::delete_message`].
    pub async fn delete_messages(
        &self,
        channel_id: ChannelId,
        message_ids: Vec<MessageId>,
        reason: Option<&str>,
    ) -> Result<()> {
        match message_ids.len() {
            0 => return Ok(()),
            1 => return self.delete_message(channel_id, message_ids[0], reason).await,
            _ => {}
        }
        if let Some(old) = message_ids.iter().find(|id| too_old(**id)) {
            return Err(Error::Invalid(format!("Message {old} is more than 2 weeks old.")));
        }
        // Eris calls itself again on what is left after each 100; a loop sends the same requests
        // without nesting a call per batch (a purge can pass thousands of ids).
        let mut rest = message_ids;
        loop {
            let batch: Vec<MessageId> = rest.drain(..rest.len().min(100)).collect();
            self.call("POST", endpoints::channel_bulk_delete(channel_id))
                .body(json!({ "messages": batch }))
                .reason(reason)
                .done()
                .await?;
            match rest.len() {
                0 => return Ok(()),
                1 => return self.delete_message(channel_id, rest[0], reason).await,
                _ => {}
            }
            // Eris's call on the rest checks the ages again: an id may have passed the limit
            // during a long purge.
            if let Some(old) = rest.iter().find(|id| too_old(**id)) {
                return Err(Error::Invalid(format!("Message {old} is more than 2 weeks old.")));
            }
        }
    }

    /// Fetches a message (Eris's `getMessage`).
    pub async fn get_message(&self, channel_id: ChannelId, message_id: MessageId) -> Result<Message> {
        let answer = self
            .call("GET", endpoints::channel_message(channel_id, message_id))
            .send()
            .await?;
        Ok(Message::new(&answer, self))
    }

    /// Fetches messages of a channel, 50 by default, paging past 100 (Eris's `getMessages`).
    /// The result is newest first.
    pub async fn get_messages(&self, channel_id: ChannelId, options: GetMessagesOptions) -> Result<Vec<Message>> {
        let mut limit = options.limit.unwrap_or(50);
        if limit <= 100 {
            let query = JsonOut::new()
                .put("limit", &limit)
                .opt("before", options.before.as_ref())
                .opt("after", options.after.as_ref())
                .opt("around", options.around.as_ref())
                .build();
            let answer = self
                .call("GET", endpoints::channel_messages(channel_id))
                .body(query)
                .send()
                .await?;
            return Ok(items(&answer).map(|m| Message::new(m, self)).collect());
        }
        let mut logs: Vec<Message> = Vec::new();
        let (mut before, mut after) = (options.before, options.after);
        let mut before_false = false;
        loop {
            let query = JsonOut::new()
                .put("limit", &100)
                .opt("before", before.as_ref())
                .opt("after", after.as_ref())
                .build();
            let answer = self
                .call("GET", endpoints::channel_messages(channel_id))
                .body(query)
                .send()
                .await?;
            let page: Vec<&Value> = items(&answer).collect();
            let n = page.len() as u64;
            if limit <= n {
                let take = limit as usize;
                return Ok(if after.is_some() {
                    let mut out: Vec<Message> = page[page.len() - take..]
                        .iter()
                        .map(|m| Message::new(m, self))
                        .collect();
                    out.extend(logs);
                    out
                } else {
                    logs.extend(page[..take].iter().map(|m| Message::new(m, self)));
                    logs
                });
            }
            limit -= n;
            let built: Vec<Message> = page.iter().map(|m| Message::new(m, self)).collect();
            if after.is_some() {
                let mut out = built;
                out.extend(logs);
                logs = out;
            } else {
                logs.extend(built);
            }
            if n < 100 {
                return Ok(logs);
            }
            // Eris passes `before` on as `(_before || !_after) && id`: `false` once paging forward.
            let shown = |id: Option<MessageId>, falsy: &str| id.map_or_else(|| falsy.to_string(), |i| i.to_string());
            self.debug(
                format!(
                    "Getting {limit} more messages during getMessages for {channel_id}: {} {}",
                    shown(before, if before_false { "false" } else { "undefined" }),
                    shown(after, "undefined")
                ),
                None,
            );
            let first: Option<MessageId> = page.first().and_then(|m| json::id(m, "id"));
            let last: Option<MessageId> = page.last().and_then(|m| json::id(m, "id"));
            let next_before = if before.is_some() || after.is_none() {
                last
            } else {
                None
            };
            after = if after.is_some() { first } else { None };
            before_false = next_before.is_none();
            before = next_before;
        }
    }

    /// Lists the users who reacted with an emoji; they are not cached (Eris's
    /// `getMessageReaction`).
    pub async fn get_message_reaction(
        &self,
        channel_id: ChannelId,
        message_id: MessageId,
        reaction: &str,
        options: GetMessageReactionOptions,
    ) -> Result<Vec<User>> {
        let reaction = encode_reaction(reaction)?;
        let query = JsonOut::new()
            .put("limit", &options.limit.unwrap_or(100))
            .opt("after", options.after.as_ref())
            .opt("type", options.kind.as_ref())
            .build();
        let answer = self
            .call(
                "GET",
                endpoints::channel_message_reaction(channel_id, message_id, &reaction),
            )
            .body(query)
            .send()
            .await?;
        Ok(items(&answer).map(|u| User::new(u, self)).collect())
    }

    /// Removes a reaction of the bot, or of another user (Eris's `removeMessageReaction`).
    pub async fn remove_message_reaction(
        &self,
        channel_id: ChannelId,
        message_id: MessageId,
        reaction: &str,
        user_id: Option<UserId>,
    ) -> Result<()> {
        let reaction = encode_reaction(reaction)?;
        let user = user_id.map_or_else(|| "@me".to_string(), |u| u.to_string());
        self.call(
            "DELETE",
            endpoints::channel_message_reaction_user(channel_id, message_id, &reaction, user),
        )
        .done()
        .await
    }

    /// Removes every reaction of one emoji (Eris's `removeMessageReactionEmoji`).
    pub async fn remove_message_reaction_emoji(
        &self,
        channel_id: ChannelId,
        message_id: MessageId,
        reaction: &str,
    ) -> Result<()> {
        let reaction = encode_reaction(reaction)?;
        self.call(
            "DELETE",
            endpoints::channel_message_reaction(channel_id, message_id, &reaction),
        )
        .done()
        .await
    }

    /// Removes every reaction of a message (Eris's `removeMessageReactions`).
    pub async fn remove_message_reactions(&self, channel_id: ChannelId, message_id: MessageId) -> Result<()> {
        self.call("DELETE", endpoints::channel_message_reactions(channel_id, message_id))
            .done()
            .await
    }

    /// Crossposts an announcement message (Eris's `crosspostMessage`).
    pub async fn crosspost_message(&self, channel_id: ChannelId, message_id: MessageId) -> Result<Message> {
        let answer = self
            .call("POST", endpoints::channel_crosspost(channel_id, message_id))
            .send()
            .await?;
        Ok(Message::new(&answer, self))
    }

    /// Ends a poll now (Eris's `endPoll`).
    pub async fn end_poll(&self, channel_id: ChannelId, message_id: MessageId) -> Result<Message> {
        let answer = self
            .call("POST", endpoints::poll_end(channel_id, message_id))
            .send()
            .await?;
        Ok(Message::new(&answer, self))
    }

    /// Pins a message (Eris's `pinMessage`).
    pub async fn pin_message(&self, channel_id: ChannelId, message_id: MessageId) -> Result<()> {
        self.call("PUT", endpoints::channel_pin(channel_id, message_id))
            .done()
            .await
    }

    /// Unpins a message (Eris's `unpinMessage`).
    pub async fn unpin_message(&self, channel_id: ChannelId, message_id: MessageId) -> Result<()> {
        self.call("DELETE", endpoints::channel_pin(channel_id, message_id))
            .done()
            .await
    }

    /// Lists the pinned messages of a channel, a page at a time (Eris's `getPins` with
    /// options).
    pub async fn get_pins(&self, channel_id: ChannelId, options: GetPinsOptions) -> Result<GetPinsResponse> {
        let before = options.before.map(|ms| crate::util::time::to_iso8601(ms as i64));
        let query = JsonOut::new()
            .opt("before", before.as_ref())
            .opt("limit", options.limit.as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::channel_pins(channel_id))
            .body(query)
            .send()
            .await?;
        Ok(GetPinsResponse {
            has_more: json::truthy(&answer, "has_more").unwrap_or(false),
            items: answer
                .get("items")
                .map(items)
                .into_iter()
                .flatten()
                .map(|pin| GetPinsResponseItem {
                    pinned_at: json::timestamp(pin, "pinned_at"),
                    message: Message::new(pin.get("message").unwrap_or(&Value::Null), self),
                })
                .collect(),
        })
    }

    /// Deletes recent messages of a channel that match a filter, scanning up to `limit`
    /// messages (`-1`: until the history ends or a message is two weeks old), and returns how
    /// many were deleted (Eris's `purgeChannel`).
    pub async fn purge_channel(&self, channel_id: ChannelId, options: PurgeChannelOptions) -> Result<u64> {
        let mut limit = options.limit;
        if limit != -1 && limit <= 0 {
            return Ok(0);
        }
        let keep = |m: &Message| match &options.filter {
            None => true,
            Some(PurgeFilter::Contains(text)) => m.content.contains(text.as_str()),
            Some(PurgeFilter::Func(f)) => f(m),
        };
        let mut to_delete = Vec::new();
        let (mut before, mut after) = (options.before, options.after);
        loop {
            let page = self
                .get_messages(
                    channel_id,
                    GetMessagesOptions {
                        limit: Some(100),
                        before,
                        after,
                        around: None,
                    },
                )
                .await?;
            if limit != -1 && limit <= 0 {
                break;
            }
            let mut too_old = false;
            for m in &page {
                if limit != -1 && limit <= 0 {
                    break;
                }
                if (m.timestamp as i64) < now_ms() - 1_209_600_000 {
                    too_old = true;
                    break;
                }
                if keep(m) {
                    to_delete.push(m.id);
                }
                if limit != -1 {
                    limit -= 1;
                }
            }
            if too_old || (limit != -1 && limit <= 0) || page.len() < 100 {
                break;
            }
            let next_before = if before.is_some() || after.is_none() {
                page.last().map(|m| m.id)
            } else {
                None
            };
            after = if after.is_some() {
                page.first().map(|m| m.id)
            } else {
                None
            };
            before = next_before;
        }
        let deleted = to_delete.len() as u64;
        self.delete_messages(channel_id, to_delete, options.reason.as_deref())
            .await?;
        Ok(deleted)
    }

    /// Lists the voters of a poll answer; they are not cached (Eris's `getPollAnswerVoters`).
    pub async fn get_poll_answer_voters(
        &self,
        channel_id: ChannelId,
        message_id: MessageId,
        answer_id: u64,
        options: GetPollAnswerVotersOptions,
    ) -> Result<Vec<User>> {
        let query = JsonOut::new()
            .opt("after", options.after.as_ref())
            .opt("limit", options.limit.as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::poll_answer_voters(channel_id, message_id, answer_id))
            .body(query)
            .send()
            .await?;
        Ok(answer
            .get("users")
            .map(items)
            .into_iter()
            .flatten()
            .map(|u| User::new(u, self))
            .collect())
    }

    /// Searches the messages of a guild (Eris's `searchGuildMessages`).
    pub async fn search_guild_messages(
        &self,
        guild_id: GuildId,
        options: SearchGuildMessagesOptions,
    ) -> Result<SearchGuildMessagesResult> {
        let o = &options;
        let query = JsonOut::new()
            .opt("attachment_extension", o.attachment_extensions.as_ref())
            .opt("attachment_filename", o.attachment_filenames.as_ref())
            .opt("author_id", o.author_ids.as_ref())
            .opt("author_type", o.author_types.as_ref())
            .opt("channel_id", o.channel_ids.as_ref())
            .opt("content", o.content.as_ref())
            .opt("embed_provider", o.embed_providers.as_ref())
            .opt("embed_type", o.embed_types.as_ref())
            .opt("has", o.has.as_ref())
            .opt("include_nsfw", o.include_nsfw.as_ref())
            .opt("limit", o.limit.as_ref())
            .opt("link_hostname", o.link_hostnames.as_ref())
            .opt("max_id", o.max_id.as_ref())
            .opt("mention_everyone", o.mention_everyone.as_ref())
            .opt("mentions", o.mentions.as_ref())
            .opt("mentions_role_id", o.mentions_role_ids.as_ref())
            .opt("min_id", o.min_id.as_ref())
            .opt("offset", o.offset.as_ref())
            .opt("pinned", o.pinned.as_ref())
            .opt("replied_to_message_id", o.replied_to_message_ids.as_ref())
            .opt("replied_to_user_id", o.replied_to_user_ids.as_ref())
            .opt("slop", o.slop.as_ref())
            .opt("sort_by", o.sort_by.as_ref())
            .opt("sort_order", o.sort_order.as_ref())
            .build();
        let r = self
            .call("GET", endpoints::guild_messages_search(guild_id))
            .body(query)
            .send()
            .await?;
        let list = |key: &str| r.get(key).map(items).into_iter().flatten();
        Ok(SearchGuildMessagesResult {
            doing_deep_historical_index: json::truthy(&r, "doing_deep_historical_index").unwrap_or(false),
            documents_indexed: json::uint(&r, "documents_indexed"),
            indexed: r.get("retry_after").is_none(),
            members: list("members").map(|m| ThreadMember::new(m, self)).collect(),
            messages: list("messages")
                .flat_map(|group| items(group).collect::<Vec<_>>())
                .map(|m| Message::new(m, self))
                .collect(),
            retry_after: r.get("retry_after").and_then(Value::as_f64),
            threads: list("threads").map(|t| AnyChannel::from_payload(t, self)).collect(),
            total_results: json::uint(&r, "total_results").unwrap_or(0),
        })
    }

    /// Sets the moderation metadata of a DM message (Eris's `editDMMessageModerationMetadata`);
    /// the metadata is the whole body, sent as is.
    pub async fn edit_dm_message_moderation_metadata(
        &self,
        user_id_1: UserId,
        user_id_2: UserId,
        message_id: MessageId,
        metadata: Metadata,
    ) -> Result<()> {
        self.call(
            "PUT",
            endpoints::partner_sdk_dm_message_moderation_metadata(user_id_1, user_id_2, message_id),
        )
        .body(serde_json::to_value(metadata)?)
        .raw_body()
        .done()
        .await
    }
}

#[cfg(test)]
mod tests;
