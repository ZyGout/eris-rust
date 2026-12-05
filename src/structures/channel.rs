//! `Channel`: the base of every channel, and the [`AnyChannel`] enum of the channel kinds.

use serde_json::Value;

use crate::client::{Client, ClientRef};
use crate::constants::ChannelType;
use crate::id::{ChannelId, GuildId, UserId};
use crate::structures::category_channel::CategoryChannel;
use crate::structures::dm_channel::DmChannel;
use crate::structures::forum_channel::ForumChannel;
use crate::structures::group_channel::GroupChannel;
use crate::structures::guild_channel::GuildChannel;
use crate::structures::media_channel::MediaChannel;
use crate::structures::member::Member;
use crate::structures::message::Message;
use crate::structures::news_channel::NewsChannel;
use crate::structures::news_thread_channel::NewsThreadChannel;
use crate::structures::permission_overwrite::PermissionOverwrite;
use crate::structures::private_thread_channel::PrivateThreadChannel;
use crate::structures::public_thread_channel::PublicThreadChannel;
use crate::structures::stage_channel::StageChannel;
use crate::structures::text_channel::TextChannel;
use crate::structures::thread_channel::ThreadChannel;
use crate::structures::voice_channel::VoiceChannel;
use crate::util::collection::{Cached, Collection, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// The fields of every channel (Eris's `Channel`); also the channel of a kind this version
    /// does not know.
    pub struct Channel {
        /// The id.
        pub id: ChannelId,
        /// The kind.
        pub kind: ChannelType,
    }
    client;
    seen;
}

/// The channel properties Eris assigns only when a payload has their key (`null` included),
/// for every kind: each kind's JSON form writes its own once received.
const SEEN: &[json::SeenKey] = &[
    ("type", "type", false),
    ("name", "name", false),
    ("parentID", "parent_id", false),
    ("flags", "flags", false),
    ("position", "position", false),
    ("permissionOverwrites", "permission_overwrites", false),
    ("nsfw", "nsfw", false),
    ("topic", "topic", false),
    ("rateLimitPerUser", "rate_limit_per_user", false),
    ("defaultAutoArchiveDuration", "default_auto_archive_duration", false),
    ("bitrate", "bitrate", false),
    ("userLimit", "user_limit", false),
    ("rtcRegion", "rtc_region", false),
    ("videoQualityMode", "video_quality_mode", false),
    ("status", "status", false),
    ("voiceStartTime", "voice_start_time", false),
    ("availableTags", "available_tags", false),
    ("defaultReactionEmoji", "default_reaction_emoji", false),
    ("defaultSortOrder", "default_sort_order", false),
    ("defaultTagSetting", "default_tag_setting", false),
    (
        "defaultThreadRateLimitPerUser",
        "default_thread_rate_limit_per_user",
        false,
    ),
    ("defaultForumLayout", "default_forum_layout", false),
    // Read by the constructors only (thread, group), as lastMessageID.
    ("ownerID", "owner_id", true),
    ("messageCount", "message_count", false),
    ("memberCount", "member_count", false),
    ("threadMetadata", "thread_metadata", false),
    ("totalMessageSent", "total_message_sent", false),
    ("member", "member", false),
    ("lastMessageID", "last_message_id", true),
    ("applicationID", "application_id", false),
    ("icon", "icon", false),
    ("managed", "managed", false),
];

display_id!(Channel);

impl Channel {
    /// The channel fields of a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self::with_handle(data, client.handle())
    }

    pub(crate) fn with_handle(data: &Value, client: ClientRef) -> Self {
        let mut channel = Self {
            id: json::id(data, "id").unwrap_or_default(),
            kind: ChannelType::from_value(json::uint(data, "type").unwrap_or(u64::MAX)),
            client,
            seen: json::Seen::default(),
        };
        channel.seen.note_table(data, SEEN, true);
        channel
    }

    /// Records the keys of a payload the channel received (called by each kind's update).
    pub(crate) fn note(&mut self, data: &Value) {
        self.seen.note_table(data, SEEN, false);
    }

    /// Whether the property with this JSON name was received.
    pub(crate) fn received(&self, json: &str) -> bool {
        self.seen.has_json(SEEN, json)
    }

    /// The channel mention, `<#id>`.
    pub fn mention(&self) -> String {
        format!("<#{}>", self.id)
    }
}

impl ToJson for Channel {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .opt("type", type_json(self.kind).as_ref())
            .build()
    }
}

/// The `type` of a payload as a JavaScript template literal writes `data.type` (`undefined` when
/// absent, `null`, or the value).
pub(crate) fn type_text(data: &Value) -> String {
    match data.get("type") {
        None => "undefined".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}

/// The channel type for a JSON form: a payload without a numeric `type` has none (Eris keeps
/// `undefined`, which `toJSON` skips), stored as `Unknown(u64::MAX)`.
pub(crate) fn type_json(kind: ChannelType) -> Option<ChannelType> {
    (kind != ChannelType::Unknown(u64::MAX)).then_some(kind)
}

/// Any channel, by kind (`AnyChannel` of `index.d.ts`, what Eris's `Channel.from` builds).
#[derive(Debug, Clone)]
pub enum AnyChannel {
    /// A text channel.
    Text(TextChannel),
    /// An announcement channel.
    News(NewsChannel),
    /// A voice channel.
    Voice(VoiceChannel),
    /// A stage channel.
    Stage(StageChannel),
    /// A category.
    Category(CategoryChannel),
    /// A forum channel.
    Forum(ForumChannel),
    /// A media channel.
    Media(MediaChannel),
    /// A thread of an announcement channel.
    NewsThread(NewsThreadChannel),
    /// A public thread.
    PublicThread(PublicThreadChannel),
    /// A private thread.
    PrivateThread(PrivateThreadChannel),
    /// A guild channel of a kind without its own class (directory, server hub, unknown).
    Guild(GuildChannel),
    /// A DM channel.
    Dm(DmChannel),
    /// A group DM channel.
    Group(GroupChannel),
    /// A channel of a kind this version does not know, outside a guild.
    Unknown(Channel),
}

/// Any thread (`AnyThreadChannel` of `index.d.ts`).
#[derive(Debug, Clone)]
pub enum AnyThreadChannel {
    /// A thread of an announcement channel.
    News(NewsThreadChannel),
    /// A public thread.
    Public(PublicThreadChannel),
    /// A private thread.
    Private(PrivateThreadChannel),
}

impl AnyThreadChannel {
    /// The permissions of a member in this thread: those of its parent channel (Eris's
    /// `permissionsOf` on a thread). See [`AnyChannel::permissions_of`].
    pub fn permissions_of(&self, member: UserId) -> crate::error::Result<crate::structures::permission::Permission> {
        AnyChannel::from(self.clone()).permissions_of(member)
    }

    /// The thread fields.
    pub fn thread(&self) -> &ThreadChannel {
        match self {
            AnyThreadChannel::News(t) => &t.base,
            AnyThreadChannel::Public(t) => &t.base,
            AnyThreadChannel::Private(t) => &t.base,
        }
    }

    /// The thread fields, mutable.
    pub fn thread_mut(&mut self) -> &mut ThreadChannel {
        match self {
            AnyThreadChannel::News(t) => &mut t.base,
            AnyThreadChannel::Public(t) => &mut t.base,
            AnyThreadChannel::Private(t) => &mut t.base,
        }
    }

    /// The thread of a payload built by Eris's `Channel.from` (THREAD_CREATE, THREAD_UPDATE of an
    /// uncached thread, the threads of GUILD_CREATE): a type the library does not know emits the
    /// warning `Channel.from` emits for it, and a type that is not a thread type is built as a
    /// public thread.
    pub(crate) fn from_channel_payload(data: &Value, client: &Client) -> Self {
        let kind = ChannelType::from_value(json::uint(data, "type").unwrap_or(u64::MAX));
        if matches!(kind, ChannelType::Unknown(_)) {
            let raw = type_text(data);
            if json::non_null(data, "guild_id").is_some_and(json::is_truthy) {
                if json::has(data, "last_message_id") {
                    client.warn(format!("Unknown guild text channel type: {raw}\n{data}"));
                } else {
                    client.warn(format!("Unknown guild channel type: {raw}\n{data}"));
                }
            } else {
                client.warn(format!("Unknown channel type: {raw}\n{data}"));
            }
        }
        Self::from_payload(data, client)
    }

    /// The thread of a payload, by its `type` (public when the type is not a thread type).
    pub fn from_payload(data: &Value, client: &Client) -> Self {
        match ChannelType::from_value(json::uint(data, "type").unwrap_or(0)) {
            ChannelType::GuildNewsThread => AnyThreadChannel::News(NewsThreadChannel::new(data, client)),
            ChannelType::GuildPrivateThread => AnyThreadChannel::Private(PrivateThreadChannel::new(data, client)),
            _ => AnyThreadChannel::Public(PublicThreadChannel::new(data, client)),
        }
    }

    /// Applies a partial payload.
    pub fn update(&mut self, data: &Value) {
        match self {
            AnyThreadChannel::News(t) => t.update(data),
            AnyThreadChannel::Public(t) => t.update(data),
            AnyThreadChannel::Private(t) => t.update(data),
        }
    }
}

/// The string form of the channel's class (`[TextChannel id]`...), as Eris's `toString`.
impl std::fmt::Display for AnyChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnyChannel::Text(c) => c.fmt(f),
            AnyChannel::News(c) => c.fmt(f),
            AnyChannel::Voice(c) => c.fmt(f),
            AnyChannel::Stage(c) => c.fmt(f),
            AnyChannel::Category(c) => c.fmt(f),
            AnyChannel::Forum(c) => c.fmt(f),
            AnyChannel::Media(c) => c.fmt(f),
            AnyChannel::NewsThread(c) => c.fmt(f),
            AnyChannel::PublicThread(c) => c.fmt(f),
            AnyChannel::PrivateThread(c) => c.fmt(f),
            AnyChannel::Guild(c) => c.fmt(f),
            AnyChannel::Dm(c) => c.fmt(f),
            AnyChannel::Group(c) => c.fmt(f),
            AnyChannel::Unknown(c) => c.fmt(f),
        }
    }
}

/// The string form of the thread's class (`[PublicThreadChannel id]`...).
impl std::fmt::Display for AnyThreadChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnyThreadChannel::News(t) => t.fmt(f),
            AnyThreadChannel::Public(t) => t.fmt(f),
            AnyThreadChannel::Private(t) => t.fmt(f),
        }
    }
}

impl From<AnyThreadChannel> for AnyChannel {
    fn from(t: AnyThreadChannel) -> Self {
        match t {
            AnyThreadChannel::News(t) => AnyChannel::NewsThread(t),
            AnyThreadChannel::Public(t) => AnyChannel::PublicThread(t),
            AnyThreadChannel::Private(t) => AnyChannel::PrivateThread(t),
        }
    }
}

impl ToJson for AnyThreadChannel {
    fn to_json(&self) -> Value {
        AnyChannel::from(self.clone()).to_json()
    }
}

impl Cached for AnyThreadChannel {
    type Key = ChannelId;
    const NAME: &'static str = "ThreadChannel";
    fn key(&self) -> ChannelId {
        self.thread().id
    }
}

impl AnyChannel {
    /// The channel of a payload, by its `type` (Eris's `Channel.from`). An unknown type gives a
    /// text channel inside a guild when the payload has `last_message_id`, a guild channel inside
    /// a guild otherwise, and a bare channel outside a guild; each emits a warning.
    pub fn from_payload(data: &Value, client: &Client) -> Self {
        use ChannelType as T;
        match ChannelType::from_value(json::uint(data, "type").unwrap_or(u64::MAX)) {
            T::GuildText => AnyChannel::Text(TextChannel::new(data, client)),
            T::Dm => AnyChannel::Dm(DmChannel::new(data, client)),
            T::GuildVoice => AnyChannel::Voice(VoiceChannel::new(data, client)),
            T::GroupDm => AnyChannel::Group(GroupChannel::new(data, client)),
            T::GuildCategory => AnyChannel::Category(CategoryChannel::new(data, client)),
            T::GuildNews => AnyChannel::News(NewsChannel::new(data, client)),
            T::GuildNewsThread => AnyChannel::NewsThread(NewsThreadChannel::new(data, client)),
            T::GuildPublicThread => AnyChannel::PublicThread(PublicThreadChannel::new(data, client)),
            T::GuildPrivateThread => AnyChannel::PrivateThread(PrivateThreadChannel::new(data, client)),
            T::GuildStageVoice => AnyChannel::Stage(StageChannel::new(data, client)),
            T::GuildForum => AnyChannel::Forum(ForumChannel::new(data, client)),
            T::GuildMedia => AnyChannel::Media(MediaChannel::new(data, client)),
            T::GuildDirectory | T::GuildServerHub => AnyChannel::Guild(GuildChannel::new(data, client)),
            _ => {
                let raw = type_text(data);
                if json::non_null(data, "guild_id").is_some_and(json::is_truthy) {
                    if json::has(data, "last_message_id") {
                        client.warn(format!("Unknown guild text channel type: {raw}\n{data}"));
                        return AnyChannel::Text(TextChannel::new(data, client));
                    }
                    client.warn(format!("Unknown guild channel type: {raw}\n{data}"));
                    return AnyChannel::Guild(GuildChannel::new(data, client));
                }
                client.warn(format!("Unknown channel type: {raw}\n{data}"));
                AnyChannel::Unknown(Channel::new(data, client))
            }
        }
    }

    /// The channel fields shared by every kind.
    pub fn channel(&self) -> &Channel {
        match self {
            AnyChannel::Dm(c) => &c.base,
            AnyChannel::Group(c) => &c.base,
            AnyChannel::Unknown(c) => c,
            other => {
                &other
                    .as_guild_channel()
                    .expect("every other kind is a guild channel")
                    .base
            }
        }
    }

    /// The id.
    pub fn id(&self) -> ChannelId {
        self.channel().id
    }

    /// The kind.
    pub fn kind(&self) -> ChannelType {
        self.channel().kind
    }

    /// The channel mention, `<#id>`.
    pub fn mention(&self) -> String {
        self.channel().mention()
    }

    /// The guild channel fields, for guild channels and threads.
    pub fn as_guild_channel(&self) -> Option<&GuildChannel> {
        Some(match self {
            AnyChannel::Text(c) => &c.base.base,
            AnyChannel::News(c) => &c.base.base.base,
            AnyChannel::Voice(c) => &c.base.base,
            AnyChannel::Stage(c) => &c.base.base.base,
            AnyChannel::Category(c) => &c.base,
            AnyChannel::Forum(c) => &c.base.base,
            AnyChannel::Media(c) => &c.base,
            AnyChannel::NewsThread(c) => &c.base.base.base,
            AnyChannel::PublicThread(c) => &c.base.base.base,
            AnyChannel::PrivateThread(c) => &c.base.base.base,
            AnyChannel::Guild(c) => c,
            AnyChannel::Dm(_) | AnyChannel::Group(_) | AnyChannel::Unknown(_) => return None,
        })
    }

    /// The guild, for guild channels and threads.
    pub fn guild_id(&self) -> Option<GuildId> {
        self.as_guild_channel().map(|c| c.guild_id)
    }

    /// The name (guild channels, threads and group DMs).
    pub fn name(&self) -> Option<&str> {
        match self {
            AnyChannel::Group(c) => c.name.as_deref(),
            other => other.as_guild_channel().map(|c| c.name.as_str()),
        }
    }

    /// The sorting position of a guild channel that has one (text, news, voice, stage,
    /// category, forum and media channels).
    pub fn position(&self) -> Option<i64> {
        match self {
            AnyChannel::Text(c) => c.position,
            AnyChannel::News(c) => c.position,
            AnyChannel::Voice(c) => c.position,
            AnyChannel::Stage(c) => c.position,
            AnyChannel::Category(c) => c.position,
            AnyChannel::Forum(c) => c.position,
            AnyChannel::Media(c) => c.position,
            _ => None,
        }
    }

    /// Whether the channel is a thread.
    pub fn is_thread(&self) -> bool {
        matches!(
            self,
            AnyChannel::NewsThread(_) | AnyChannel::PublicThread(_) | AnyChannel::PrivateThread(_)
        )
    }

    /// The thread fields, for threads.
    pub fn as_thread(&self) -> Option<&ThreadChannel> {
        match self {
            AnyChannel::NewsThread(c) => Some(&c.base),
            AnyChannel::PublicThread(c) => Some(&c.base),
            AnyChannel::PrivateThread(c) => Some(&c.base),
            _ => None,
        }
    }

    /// The permission overwrites, for the kinds that have them.
    pub fn permission_overwrites(&self) -> Option<&Collection<PermissionOverwrite>> {
        match self {
            AnyChannel::Text(c) => c.permission_overwrites.as_ref(),
            AnyChannel::News(c) => c.permission_overwrites.as_ref(),
            AnyChannel::Voice(c) => c.permission_overwrites.as_ref(),
            AnyChannel::Stage(c) => c.permission_overwrites.as_ref(),
            AnyChannel::Category(c) => c.permission_overwrites.as_ref(),
            AnyChannel::Forum(c) => c.permission_overwrites.as_ref(),
            AnyChannel::Media(c) => c.permission_overwrites.as_ref(),
            _ => None,
        }
    }

    /// The overwrites field, for the kinds that have one (guild channels other than threads).
    pub(crate) fn permission_overwrites_slot(&mut self) -> Option<&mut Option<Collection<PermissionOverwrite>>> {
        match self {
            AnyChannel::Text(c) => Some(&mut c.permission_overwrites),
            AnyChannel::News(c) => Some(&mut c.permission_overwrites),
            AnyChannel::Voice(c) => Some(&mut c.permission_overwrites),
            AnyChannel::Stage(c) => Some(&mut c.permission_overwrites),
            AnyChannel::Category(c) => Some(&mut c.permission_overwrites),
            AnyChannel::Forum(c) => Some(&mut c.permission_overwrites),
            AnyChannel::Media(c) => Some(&mut c.permission_overwrites),
            _ => None,
        }
    }

    /// The message cache, for the channels that hold messages.
    pub fn messages(&self) -> Option<&Collection<Message>> {
        match self {
            AnyChannel::Text(c) => Some(&c.messages),
            AnyChannel::News(c) => Some(&c.messages),
            AnyChannel::Voice(c) => Some(&c.messages),
            AnyChannel::Stage(c) => Some(&c.messages),
            AnyChannel::NewsThread(c) => Some(&c.messages),
            AnyChannel::PublicThread(c) => Some(&c.messages),
            AnyChannel::PrivateThread(c) => Some(&c.messages),
            AnyChannel::Dm(c) => Some(&c.messages),
            _ => None,
        }
    }

    /// The members connected to a voice or stage channel.
    pub fn voice_members(&self) -> Option<&Collection<Member>> {
        match self {
            AnyChannel::Voice(c) => Some(&c.voice_members),
            AnyChannel::Stage(c) => Some(&c.voice_members),
            _ => None,
        }
    }

    /// Applies a partial payload to the channel.
    pub fn update(&mut self, data: &Value, _client: &Client) {
        match self {
            AnyChannel::Text(c) => c.update(data),
            AnyChannel::News(c) => c.update(data),
            AnyChannel::Voice(c) => c.update(data),
            AnyChannel::Stage(c) => c.update(data),
            AnyChannel::Category(c) => c.update(data),
            AnyChannel::Forum(c) => c.update(data),
            AnyChannel::Media(c) => c.update(data),
            AnyChannel::NewsThread(c) => c.update(data),
            AnyChannel::PublicThread(c) => c.update(data),
            AnyChannel::PrivateThread(c) => c.update(data),
            AnyChannel::Guild(c) => c.update(data),
            AnyChannel::Dm(c) => c.update(data),
            // Eris's GroupChannel has no update: its fields keep their creation values.
            AnyChannel::Group(_) => {}
            AnyChannel::Unknown(_) => {
                if let Some(kind) = json::uint(data, "type") {
                    self.set_kind(kind.into());
                }
            }
        }
    }

    fn set_kind(&mut self, kind: ChannelType) {
        if let AnyChannel::Unknown(c) = self {
            c.kind = kind;
        }
    }
}

impl ToJson for AnyChannel {
    fn to_json(&self) -> Value {
        match self {
            AnyChannel::Text(c) => c.to_json(),
            AnyChannel::News(c) => c.to_json(),
            AnyChannel::Voice(c) => c.to_json(),
            AnyChannel::Stage(c) => c.to_json(),
            AnyChannel::Category(c) => c.to_json(),
            AnyChannel::Forum(c) => c.to_json(),
            AnyChannel::Media(c) => c.to_json(),
            AnyChannel::NewsThread(c) => c.to_json(),
            AnyChannel::PublicThread(c) => c.to_json(),
            AnyChannel::PrivateThread(c) => c.to_json(),
            AnyChannel::Guild(c) => c.to_json(),
            AnyChannel::Dm(c) => c.to_json(),
            AnyChannel::Group(c) => c.to_json(),
            AnyChannel::Unknown(c) => c.to_json(),
        }
    }
}

impl Cached for AnyChannel {
    type Key = ChannelId;
    const NAME: &'static str = "GuildChannel";
    fn key(&self) -> ChannelId {
        self.id()
    }
}

impl ToJson for GuildChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.json_fields(&mut out);
        out.build()
    }
}

/// Its own form, so it does not fall back to [`GuildChannel`]'s through `Deref`: the message
/// fields included, `lastPinTimestamp` left out (only its subclasses set it).
impl ToJson for crate::structures::guild_textable_channel::GuildTextableChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.json_fields(&mut out, None);
        out.build()
    }
}
