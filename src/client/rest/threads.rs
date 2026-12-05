//! Threads: creating them, listing active and archived ones, their members and searching them.

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{ChannelType, MessageFlags, ThreadSearchTagSetting};
use crate::error::Result;
use crate::id::{ChannelId, GuildId, MessageId, Snowflake, StickerId, UserId};
use crate::rest::{RequestFiles, endpoints};
use crate::structures::channel::AnyChannel;
use crate::structures::message::Message;
use crate::structures::thread_member::ThreadMember;
use crate::types::channel::AutoArchiveDuration;
use crate::types::component::Component;
use crate::util::json::{self, JsonOut};
use crate::util::time::to_iso8601;

use super::items;
use super::messages::{AllowedMentions, EmbedOptions, PartialAttachment, add_components_v2_flag};

/// Options of [`Client::create_thread_with_message`], and the base of the other thread options
/// (`CreateThreadOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreateThreadOptions {
    /// Minutes without messages before the thread is archived.
    pub auto_archive_duration: Option<AutoArchiveDuration>,
    /// Name of the thread.
    pub name: String,
    /// Seconds a member waits between two messages.
    pub rate_limit_per_user: Option<u64>,
    /// Audit log reason.
    pub reason: Option<String>,
}

/// The first message of a forum or media post (`CreateForumThreadOptions.message`): an
/// `AdvancedMessageContent` without `enforceNonce`, `file`, `messageReference`, `nonce`, `poll`,
/// `sharedClientTheme` and `tts`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ForumThreadMessage {
    /// Which mentions ping (the client's default when absent).
    pub allowed_mentions: Option<AllowedMentions>,
    /// Attachments (raw).
    pub attachments: Option<Vec<PartialAttachment>>,
    /// Components.
    pub components: Option<Vec<Component>>,
    /// Text.
    pub content: Option<String>,
    /// Embeds.
    pub embeds: Option<Vec<EmbedOptions>>,
    /// Message flags.
    pub flags: Option<MessageFlags>,
    /// Stickers to send.
    pub sticker_ids: Option<Vec<StickerId>>,
}

/// Options of a forum or media post (`CreateForumThreadOptions`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CreateForumThreadOptions {
    /// The base options.
    pub thread: CreateThreadOptions,
    /// Tags of the post.
    pub applied_tags: Option<Vec<Snowflake>>,
    /// The first message.
    pub message: ForumThreadMessage,
}

/// Options of a thread without a starter message (`CreateThreadWithoutMessageOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreateThreadWithoutMessageOptions {
    /// The base options.
    pub thread: CreateThreadOptions,
    /// Whether members who are not moderators can invite others (private threads).
    pub invitable: Option<bool>,
    /// Type of the thread.
    pub kind: Option<ChannelType>,
}

/// The options of [`Client::create_thread`]: a forum or media post, or a thread without a starter
/// message.
#[derive(Debug, Clone, PartialEq)]
pub enum NewThread {
    /// A forum or media post with its first message.
    Forum(CreateForumThreadOptions),
    /// A thread without a starter message.
    WithoutMessage(CreateThreadWithoutMessageOptions),
}

impl From<CreateForumThreadOptions> for NewThread {
    fn from(o: CreateForumThreadOptions) -> Self {
        Self::Forum(o)
    }
}

impl From<CreateThreadWithoutMessageOptions> for NewThread {
    fn from(o: CreateThreadWithoutMessageOptions) -> Self {
        Self::WithoutMessage(o)
    }
}

/// Which archived threads [`Client::get_archived_threads`] lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArchivedThreadType {
    /// Public threads (`"public"`).
    Public,
    /// Private threads (`"private"`).
    Private,
}

impl ArchivedThreadType {
    /// The path segment.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }
}

/// Options of the archived thread lists (`GetArchivedThreadsOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetArchivedThreadsOptions {
    /// Only threads archived before this time (Unix milliseconds, sent as an ISO string).
    pub before: Option<u64>,
    /// Maximum number of threads.
    pub limit: Option<u64>,
}

/// The active threads of a guild (`ListedGuildThreads`).
#[derive(Debug, Clone)]
pub struct ListedGuildThreads {
    /// The first message of each thread (forum and media channels), when Discord sends them.
    pub first_messages: Option<Vec<Message>>,
    /// The thread members of the bot.
    pub members: Vec<ThreadMember>,
    /// The threads.
    pub threads: Vec<AnyChannel>,
}

/// The archived threads of a channel (`ListedChannelThreads`).
#[derive(Debug, Clone)]
pub struct ListedChannelThreads {
    /// The threads, members and first messages.
    pub list: ListedGuildThreads,
    /// Whether more threads can be fetched.
    pub has_more: bool,
}

/// Options of [`Client::get_thread_members`] (`GetThreadMembersOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetThreadMembersOptions {
    /// Only members after this user.
    pub after: Option<UserId>,
    /// Maximum number of members.
    pub limit: Option<u64>,
    /// Whether to include the guild member of each.
    pub with_member: Option<bool>,
}

/// Options of [`Client::search_threads`] (`SearchThreadsOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchThreadsOptions {
    /// Archived or active threads only.
    pub archived: Option<bool>,
    /// Maximum number of threads.
    pub limit: Option<u64>,
    /// Only threads before this id.
    pub max_id: Option<ChannelId>,
    /// Only threads after this id.
    pub min_id: Option<ChannelId>,
    /// Text in the name.
    pub name: Option<String>,
    /// Number of results to skip.
    pub offset: Option<u64>,
    /// How far apart the words of the name may be.
    pub slop: Option<u64>,
    /// `relevance`, `creation_time`, `last_message_time` or `archive_time`.
    pub sort_by: Option<String>,
    /// `asc` or `desc`.
    pub sort_order: Option<String>,
    /// Tags the threads have.
    pub tag_ids: Option<Vec<Snowflake>>,
    /// Whether the threads need all the tags or any of them.
    pub tag_setting: Option<ThreadSearchTagSetting>,
}

/// The answer of [`Client::search_threads`] (`SearchThreadsResult`).
#[derive(Debug, Clone)]
pub struct SearchThreadsResult {
    /// Threads indexed so far.
    pub documents_indexed: Option<u64>,
    /// The first message of each thread.
    pub first_messages: Vec<Message>,
    /// Whether more results can be fetched.
    pub has_more: bool,
    /// Whether the channel is indexed (`false`: retry after `retry_after`).
    pub indexed: bool,
    /// The thread members of the bot.
    pub members: Vec<ThreadMember>,
    /// Seconds to wait before searching again, while indexing.
    pub retry_after: Option<f64>,
    /// The threads.
    pub threads: Vec<AnyChannel>,
    /// How many threads match.
    pub total_results: u64,
}

impl ForumThreadMessage {
    fn to_body(&self, client: &Client) -> Result<Value> {
        let mut body = JsonOut::new()
            .put_json(
                "allowed_mentions",
                client.allowed_mentions(self.allowed_mentions.as_ref())?,
            )
            .opt("attachments", self.attachments.as_ref())
            .opt("components", self.components.as_ref())
            .opt("content", self.content.as_ref())
            .opt("embeds", self.embeds.as_ref())
            .opt("flags", self.flags.as_ref())
            .opt("sticker_ids", self.sticker_ids.as_ref())
            .build();
        add_components_v2_flag(&mut body);
        Ok(body)
    }
}

impl Client {
    fn listed_threads(&self, r: &Value) -> ListedGuildThreads {
        let list = |key: &str| r.get(key).map(items).into_iter().flatten();
        ListedGuildThreads {
            first_messages: r
                .get("first_messages")
                .filter(|v| json::is_truthy(v))
                .map(|v| items(v).map(|m| Message::new(m, self)).collect()),
            members: list("members").map(|m| ThreadMember::new(m, self)).collect(),
            threads: list("threads").map(|t| AnyChannel::from_payload(t, self)).collect(),
        }
    }

    /// Creates a thread without a starter message, or a forum or media post with its first
    /// message (Eris's `createThread`). Files make the request multipart, with the options in
    /// `payload_json`.
    pub async fn create_thread(
        &self,
        channel_id: ChannelId,
        options: impl Into<NewThread>,
        file: Option<RequestFiles>,
    ) -> Result<AnyChannel> {
        let options = options.into();
        let (base, forum, without) = match &options {
            NewThread::Forum(o) => (&o.thread, Some(o), None),
            NewThread::WithoutMessage(o) => (&o.thread, None, Some(o)),
        };
        let mut out = JsonOut::new();
        out.opt("applied_tags", forum.and_then(|o| o.applied_tags.as_ref()))
            .opt("auto_archive_duration", base.auto_archive_duration.as_ref())
            .opt("invitable", without.and_then(|o| o.invitable.as_ref()));
        if let Some(o) = forum {
            out.put_json("message", o.message.to_body(self)?);
        }
        out.put("name", &base.name)
            .opt("rate_limit_per_user", base.rate_limit_per_user.as_ref())
            .opt("type", without.and_then(|o| o.kind.as_ref()));
        let payload = out.build();
        let call = self.call("POST", endpoints::thread_without_message(channel_id));
        let call = match file {
            Some(files) => call.body(json!({ "payload_json": payload })).files(Some(files)),
            None => call.body(payload),
        };
        // With a file, Eris leaves the reason inside payload_json, where Discord never reads it;
        // the header carries it in both cases here (a divergence the registry records).
        let answer = call.reason(base.reason.as_deref()).send().await?;
        Ok(AnyChannel::from_payload(&answer, self))
    }

    /// Creates a thread from an existing message (Eris's `createThreadWithMessage`).
    pub async fn create_thread_with_message(
        &self,
        channel_id: ChannelId,
        message_id: MessageId,
        options: CreateThreadOptions,
    ) -> Result<AnyChannel> {
        let body = JsonOut::new()
            .opt("auto_archive_duration", options.auto_archive_duration.as_ref())
            .put("name", &options.name)
            .opt("rate_limit_per_user", options.rate_limit_per_user.as_ref())
            .build();
        let answer = self
            .call("POST", endpoints::thread_with_message(channel_id, message_id))
            .body(body)
            .reason(options.reason.as_deref())
            .send()
            .await?;
        Ok(AnyChannel::from_payload(&answer, self))
    }

    /// Lists the active threads of a guild (Eris's `getActiveGuildThreads`).
    pub async fn get_active_guild_threads(&self, guild_id: GuildId) -> Result<ListedGuildThreads> {
        let answer = self
            .call("GET", endpoints::threads_guild_active(guild_id))
            .send()
            .await?;
        Ok(self.listed_threads(&answer))
    }

    /// Lists the archived public or private threads of a channel (Eris's `getArchivedThreads`).
    pub async fn get_archived_threads(
        &self,
        channel_id: ChannelId,
        kind: ArchivedThreadType,
        options: GetArchivedThreadsOptions,
    ) -> Result<ListedChannelThreads> {
        let url = endpoints::threads_archived(channel_id, kind.as_str());
        self.archived_threads(url, options).await
    }

    /// Lists the archived private threads the bot has joined (Eris's
    /// `getJoinedPrivateArchivedThreads`).
    pub async fn get_joined_private_archived_threads(
        &self,
        channel_id: ChannelId,
        options: GetArchivedThreadsOptions,
    ) -> Result<ListedChannelThreads> {
        let url = endpoints::threads_archived_joined(channel_id);
        self.archived_threads(url, options).await
    }

    async fn archived_threads(&self, url: String, options: GetArchivedThreadsOptions) -> Result<ListedChannelThreads> {
        let query = JsonOut::new()
            .opt("before", options.before.map(|ms| to_iso8601(ms as i64)).as_ref())
            .opt("limit", options.limit.as_ref())
            .build();
        let answer = self.call("GET", url).body(query).send().await?;
        Ok(ListedChannelThreads {
            has_more: json::truthy(&answer, "has_more").unwrap_or(false),
            list: self.listed_threads(&answer),
        })
    }

    /// Fetches a thread member (Eris's `getThreadMember`).
    pub async fn get_thread_member(
        &self,
        channel_id: ChannelId,
        user_id: UserId,
        with_member: Option<bool>,
    ) -> Result<ThreadMember> {
        let answer = self
            .call("GET", endpoints::thread_member(channel_id, user_id))
            .body(JsonOut::new().opt("with_member", with_member.as_ref()).build())
            .send()
            .await?;
        Ok(ThreadMember::new(&answer, self))
    }

    /// Lists the members of a thread (Eris's `getThreadMembers`).
    pub async fn get_thread_members(
        &self,
        channel_id: ChannelId,
        options: GetThreadMembersOptions,
    ) -> Result<Vec<ThreadMember>> {
        let query = JsonOut::new()
            .opt("after", options.after.as_ref())
            .opt("limit", options.limit.as_ref())
            .opt("with_member", options.with_member.as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::thread_members(channel_id))
            .body(query)
            .send()
            .await?;
        Ok(items(&answer).map(|m| ThreadMember::new(m, self)).collect())
    }

    /// Joins a thread, or adds a member to it (Eris's `joinThread`; the bot when `user_id` is
    /// `None`).
    pub async fn join_thread(&self, channel_id: ChannelId, user_id: Option<UserId>) -> Result<()> {
        let user = user_id.map_or_else(|| "@me".to_string(), |u| u.to_string());
        self.call("PUT", endpoints::thread_member(channel_id, user))
            .done()
            .await
    }

    /// Leaves a thread, or removes a member from it (Eris's `leaveThread`; the bot when `user_id`
    /// is `None`).
    pub async fn leave_thread(&self, channel_id: ChannelId, user_id: Option<UserId>) -> Result<()> {
        let user = user_id.map_or_else(|| "@me".to_string(), |u| u.to_string());
        self.call("DELETE", endpoints::thread_member(channel_id, user))
            .done()
            .await
    }

    /// Searches the threads of a forum or media channel (Eris's `searchThreads`).
    pub async fn search_threads(
        &self,
        channel_id: ChannelId,
        options: SearchThreadsOptions,
    ) -> Result<SearchThreadsResult> {
        let o = options;
        let query = JsonOut::new()
            .opt("archived", o.archived.as_ref())
            .opt("limit", o.limit.as_ref())
            .opt("max_id", o.max_id.as_ref())
            .opt("min_id", o.min_id.as_ref())
            .opt("name", o.name.as_ref())
            .opt("offset", o.offset.as_ref())
            .opt("slop", o.slop.as_ref())
            .opt("sort_by", o.sort_by.as_ref())
            .opt("sort_order", o.sort_order.as_ref())
            .opt("tag", o.tag_ids.as_ref())
            .opt("tag_setting", o.tag_setting.as_ref())
            .build();
        let r = self
            .call("GET", endpoints::threads_search(channel_id))
            .body(query)
            .send()
            .await?;
        let list = |key: &str| r.get(key).map(items).into_iter().flatten();
        Ok(SearchThreadsResult {
            documents_indexed: json::uint(&r, "documents_indexed"),
            first_messages: list("first_messages").map(|m| Message::new(m, self)).collect(),
            has_more: json::truthy(&r, "has_more").unwrap_or(false),
            indexed: r.get("retry_after").is_none(),
            members: list("members").map(|m| ThreadMember::new(m, self)).collect(),
            retry_after: r.get("retry_after").and_then(Value::as_f64),
            threads: list("threads").map(|t| AnyChannel::from_payload(t, self)).collect(),
            total_results: json::uint(&r, "total_results").unwrap_or(0),
        })
    }
}

#[cfg(test)]
mod tests;
