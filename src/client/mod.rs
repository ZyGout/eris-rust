//! The client: one handle that owns the REST API, the gateway connection and the cache.

pub mod rest;

use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, PoisonError, RwLock, Weak};

use crate::constants::{IMAGE_FORMATS, ImageSizeBoundaries};
use crate::error::{Error, Result};
use crate::events::Event;
use crate::id::{ApplicationId, ChannelId, GuildId, UserId};
use crate::rest::endpoints;
use crate::rest::{RequestHandler, RestOptions};
use crate::structures::channel::AnyChannel;
use crate::structures::dm_channel::DmChannel;
use crate::structures::extended_user::ExtendedUser;
use crate::structures::guild::Guild;
use crate::structures::unavailable_guild::UnavailableGuild;
use crate::structures::user::User;
use crate::structures::voice_state::VoiceState;
use crate::util::collection::Collection;
use rest::AllowedMentions;

/// Options of a [`Client`] (Eris's `ClientOptions`). Every field has Eris's default.
#[derive(Debug, Clone)]
pub struct ClientOptions {
    /// Default format of user avatars, guild icons and other images: `jpg`, `png`, `gif` or
    /// `webp` (default `jpg`).
    pub default_image_format: String,
    /// Default size of images: a power of two between 16 and 4096 (default 128).
    pub default_image_size: u64,
    /// Maximum number of messages cached per channel (default 100).
    pub message_limit: usize,
    /// Number of shards (default 1).
    pub max_shards: MaxShards,
    /// Options of the REST handler (Eris's `rest`).
    pub rest: RestOptions,
    /// Which mentions of the messages the client sends ping by default (users and roles).
    pub allowed_mentions: AllowedMentions,
    /// Whether the methods that only make sense without a gateway connection are enabled
    /// (Eris's `restMode`, default `false`).
    pub rest_mode: bool,
}

/// How many shards the client runs (Eris's `maxShards`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaxShards {
    /// As many as Discord recommends (`"auto"`), known once the gateway answers.
    Auto,
    /// A fixed number.
    Count(u32),
}

impl Default for MaxShards {
    fn default() -> Self {
        MaxShards::Count(1)
    }
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            default_image_format: "jpg".to_string(),
            default_image_size: 128,
            message_limit: 100,
            max_shards: MaxShards::default(),
            rest: RestOptions::default(),
            allowed_mentions: AllowedMentions::client_default(),
            rest_mode: false,
        }
    }
}

/// A map between ids shared by the client (Eris's `channelGuildMap` and friends).
pub(crate) struct IdMap<K, V>(RwLock<HashMap<K, V>>);

impl<K: Eq + Hash + Copy, V: Copy> IdMap<K, V> {
    fn new() -> Self {
        Self(RwLock::new(HashMap::new()))
    }

    pub(crate) fn get(&self, key: &K) -> Option<V> {
        self.0.read().unwrap_or_else(PoisonError::into_inner).get(key).copied()
    }

    pub(crate) fn insert(&self, key: K, value: V) {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, value);
    }
}

pub(crate) struct ClientInner {
    /// The token sent as the `Authorization` header (`Bot ` is prepended by `get_bot_gateway`).
    pub(crate) token: RwLock<String>,
    pub(crate) request_handler: RequestHandler,
    /// The id of the bot's application, known once ready.
    pub(crate) application_id: RwLock<Option<ApplicationId>>,
    pub(crate) options: ClientOptions,
    pub(crate) users: Collection<User>,
    pub(crate) guilds: Collection<Guild>,
    pub(crate) dm_channels: Collection<DmChannel>,
    pub(crate) unavailable_guilds: Collection<UnavailableGuild>,
    pub(crate) channel_guild_map: IdMap<ChannelId, GuildId>,
    pub(crate) thread_guild_map: IdMap<ChannelId, GuildId>,
    pub(crate) guild_shard_map: IdMap<GuildId, u32>,
    pub(crate) dm_channel_map: IdMap<UserId, ChannelId>,
    /// The shard count in use, 0 while unknown (`MaxShards::Auto` before the gateway answers).
    pub(crate) shard_count: AtomicU32,
    pub(crate) user: RwLock<Option<Arc<ExtendedUser>>>,
    pub(crate) subscribers: RwLock<Vec<tokio::sync::mpsc::UnboundedSender<Arc<Event>>>>,
}

/// The client. Cloning it is cheap: clones share the same connection and cache.
#[derive(Clone)]
pub struct Client {
    pub(crate) inner: Arc<ClientInner>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("options", &self.inner.options)
            .finish_non_exhaustive()
    }
}

/// The client handle kept by every structure built by the client, as Eris's `_client`. It is a
/// weak reference: structures cached by the client do not keep it alive.
#[derive(Clone, Default)]
pub struct ClientRef(Weak<ClientInner>);

impl fmt::Debug for ClientRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClientRef")
    }
}

impl ClientRef {
    /// The client, while it exists.
    pub fn get(&self) -> Option<Client> {
        self.0.upgrade().map(|inner| Client { inner })
    }

    /// The client, or [`Error::ClientDropped`].
    pub fn require(&self) -> Result<Client> {
        self.get().ok_or(Error::ClientDropped)
    }
}

impl Client {
    /// A client for a bot token, with Eris's checks on the image options.
    pub fn new(token: impl Into<String>, options: ClientOptions) -> Result<Self> {
        if !IMAGE_FORMATS.contains(&options.default_image_format.to_lowercase().as_str()) {
            return Err(Error::Invalid(format!(
                "Invalid default image format: {}",
                options.default_image_format
            )));
        }
        let size = options.default_image_size;
        if !(ImageSizeBoundaries::MINIMUM..=ImageSizeBoundaries::MAXIMUM).contains(&size) || !size.is_power_of_two() {
            return Err(Error::Invalid(format!("Invalid default image size: {size}")));
        }
        let shard_count = match options.max_shards {
            MaxShards::Auto => 0,
            MaxShards::Count(n) => n,
        };
        let rest = options.rest.clone();
        Ok(Self {
            inner: Arc::new_cyclic(|weak| ClientInner {
                token: RwLock::new(token.into()),
                request_handler: RequestHandler::new(ClientRef(weak.clone()), rest),
                application_id: RwLock::new(None),
                options,
                users: Collection::new(None),
                guilds: Collection::new(None),
                dm_channels: Collection::new(None),
                unavailable_guilds: Collection::new(None),
                channel_guild_map: IdMap::new(),
                thread_guild_map: IdMap::new(),
                guild_shard_map: IdMap::new(),
                dm_channel_map: IdMap::new(),
                shard_count: AtomicU32::new(shard_count),
                user: RwLock::new(None),
                subscribers: RwLock::new(Vec::new()),
            }),
        })
    }

    /// The token sent as the `Authorization` header.
    pub(crate) fn token(&self) -> String {
        self.inner.token.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The REST request handler (Eris's `requestHandler`).
    pub fn request_handler(&self) -> &RequestHandler {
        &self.inner.request_handler
    }

    /// The handle structures keep.
    pub(crate) fn handle(&self) -> ClientRef {
        ClientRef(Arc::downgrade(&self.inner))
    }

    /// The options.
    pub fn options(&self) -> &ClientOptions {
        &self.inner.options
    }

    /// Cached users.
    pub fn users(&self) -> &Collection<User> {
        &self.inner.users
    }

    /// Cached guilds.
    pub fn guilds(&self) -> &Collection<Guild> {
        &self.inner.guilds
    }

    /// Cached DM channels.
    pub fn dm_channels(&self) -> &Collection<DmChannel> {
        &self.inner.dm_channels
    }

    /// A cached channel: a guild channel, a thread or a DM channel (Eris's `getChannel`).
    pub fn get_channel(&self, id: ChannelId) -> Option<AnyChannel> {
        if let Some(guild) = self.channel_guild_id(id).and_then(|g| self.guilds().get(&g)) {
            return guild.channels.get(&id).map(|c| (*c).clone());
        }
        if let Some(guild) = self.thread_guild_id(id).and_then(|g| self.guilds().get(&g)) {
            return guild.threads.get(&id).map(|t| AnyChannel::from((*t).clone()));
        }
        self.dm_channels().get(&id).map(|c| AnyChannel::Dm((*c).clone()))
    }

    /// The cached voice state of a member of a cached guild.
    pub(crate) fn guild_voice_state(&self, guild: GuildId, user: UserId) -> Option<VoiceState> {
        self.guilds().get(&guild)?.voice_states.get(&user).map(|v| (*v).clone())
    }

    /// A stream of the client's events. Every subscriber receives every event, in order;
    /// nothing is dropped while the receiver exists.
    pub fn subscribe(&self) -> tokio::sync::mpsc::UnboundedReceiver<Arc<Event>> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.inner
            .subscribers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(tx);
        rx
    }

    /// Sends an event to every subscriber (closed subscriptions are forgotten).
    pub(crate) fn emit(&self, event: Event) {
        let event = Arc::new(event);
        self.inner
            .subscribers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|s| s.send(Arc::clone(&event)).is_ok());
    }

    /// Emits a `warn` event.
    pub(crate) fn warn(&self, message: String) {
        self.emit(Event::Warn {
            message,
            shard_id: None,
        });
    }

    /// Emits a `debug` event.
    pub(crate) fn debug(&self, message: String, shard_id: Option<u32>) {
        self.emit(Event::Debug { message, shard_id });
    }

    /// Guilds that are unavailable (outage, or not received yet).
    pub fn unavailable_guilds(&self) -> &Collection<UnavailableGuild> {
        &self.inner.unavailable_guilds
    }

    /// The guild of a cached guild channel (Eris's `channelGuildMap`).
    pub fn channel_guild_id(&self, channel: ChannelId) -> Option<GuildId> {
        self.inner.channel_guild_map.get(&channel)
    }

    /// The guild of a cached thread (Eris's `threadGuildMap`).
    pub fn thread_guild_id(&self, thread: ChannelId) -> Option<GuildId> {
        self.inner.thread_guild_map.get(&thread)
    }

    /// The shard of a cached guild (Eris's `guildShardMap`).
    pub fn guild_shard_id(&self, guild: GuildId) -> Option<u32> {
        self.inner.guild_shard_map.get(&guild)
    }

    /// The shard a guild belongs to: the mapped one when set and non-zero, otherwise
    /// `(id >> 22) % shard count`, and 0 while the shard count is unknown.
    pub(crate) fn shard_of_guild(&self, guild: GuildId) -> u32 {
        if let Some(shard) = self.guild_shard_id(guild).filter(|s| *s != 0) {
            return shard;
        }
        match self.inner.shard_count.load(Ordering::Relaxed) {
            0 => 0,
            count => u32::try_from((guild.get() >> 22) % u64::from(count)).unwrap_or(0),
        }
    }

    /// The DM channel cached for a user (Eris's `dmChannelMap`).
    pub fn dm_channel_id(&self, user: UserId) -> Option<ChannelId> {
        self.inner.dm_channel_map.get(&user)
    }

    /// The bot user, once known.
    pub fn user(&self) -> Option<Arc<ExtendedUser>> {
        self.inner.user.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// A CDN image URL with a format and size, falling back to the client defaults
    /// (Eris's `_formatImage`).
    pub(crate) fn format_image(&self, url: &str, format: Option<&str>, size: Option<u64>) -> String {
        let format = match format {
            Some(f) if IMAGE_FORMATS.contains(&f.to_lowercase().as_str()) => f.to_string(),
            _ if url.contains("/a_") => "gif".to_string(),
            _ => self.inner.options.default_image_format.clone(),
        };
        let size = match size {
            Some(s)
                if (ImageSizeBoundaries::MINIMUM..=ImageSizeBoundaries::MAXIMUM).contains(&s)
                    && s.is_power_of_two() =>
            {
                s
            }
            _ => self.inner.options.default_image_size,
        };
        format!("{}{url}.{format}?size={size}", endpoints::CDN_URL)
    }
}

#[cfg(test)]
mod tests;
