//! The client: one handle that owns the REST API, the gateway connection and the cache.

mod gateway;
pub mod rest;
#[cfg(feature = "voice")]
mod voice;
#[cfg(feature = "voice")]
pub(crate) use voice::VoiceAction;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::Hash;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};

use crate::constants::{IMAGE_FORMATS, ImageSizeBoundaries, Intents};
use crate::error::{Error, Result};
use crate::events::Event;
use crate::gateway::{ShardManager, ShardManagerOptions, WsOptions};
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
use crate::types::presence::ClientPresence;
use crate::util::collection::Collection;
use rest::AllowedMentions;

/// Options of a [`Client`] (Eris's `ClientOptions`). Every field has Eris's default.
#[derive(Debug, Clone)]
pub struct ClientOptions {
    /// Which mentions of the messages the client sends ping by default (users and roles).
    pub allowed_mentions: AllowedMentions,
    /// Whether shards reconnect by themselves when their connection is lost, and whether
    /// [`Client::connect`] retries when the gateway URL cannot be fetched (default `true`).
    pub autoreconnect: bool,
    /// Whether the gateway sends zlib-stream compressed data (default `false`; needs the
    /// `compression` cargo feature).
    #[cfg(feature = "compression")]
    pub compress: bool,
    /// How long a shard may take to connect and receive HELLO, in milliseconds (default 30000).
    pub connection_timeout: u64,
    /// Default format of user avatars, guild icons and other images: `jpg`, `png`, `gif` or
    /// `webp` (default `jpg`).
    pub default_image_format: String,
    /// Default size of images: a power of two between 16 and 4096 (default 128).
    pub default_image_size: u64,
    /// Gateway events that are not processed at all, by name (`TYPING_START`...); nothing is
    /// disabled by default.
    pub disable_events: HashSet<String>,
    /// The first shard this client runs (default 0).
    pub first_shard_id: u32,
    /// Whether every member of every guild is requested once the guild arrives (default
    /// `false`; needs the `GUILD_MEMBERS` intent, and delays `ready`).
    pub get_all_users: bool,
    /// How long a shard waits for the next GUILD_CREATE before it turns ready, in milliseconds
    /// (default 2000).
    pub guild_create_timeout: u64,
    /// The intents (default every non-privileged one).
    pub intents: IntentsOption,
    /// Members count above which a guild only sends its online members (default 250).
    pub large_threshold: u64,
    /// The last shard this client runs (default `max_shards - 1`).
    pub last_shard_id: Option<u32>,
    /// Kept for Eris's option of the same name, which Eris documents but never reads (default
    /// `None`, Eris's `Infinity`).
    pub max_reconnect_attempts: Option<u64>,
    /// How many times a shard tries to resume its session before starting a new one (default
    /// 10).
    pub max_resume_attempts: u32,
    /// Number of shards (default 1).
    pub max_shards: MaxShards,
    /// Maximum number of messages cached per channel (default 100).
    pub message_limit: usize,
    /// Whether voice connections skip the Opus encoder check (default `false`; used by voice).
    pub opus_only: bool,
    /// How long [`Client::connect`] waits before retrying to fetch the gateway URL.
    pub reconnect_delay: ReconnectDelay,
    /// How long the gateway requests (members, soundboard sounds, channel info) wait for their
    /// answer, in milliseconds (default 15000).
    pub request_timeout: u64,
    /// Options of the REST handler (Eris's `rest`).
    pub rest: RestOptions,
    /// Whether the methods that only make sense without a gateway connection are enabled
    /// (Eris's `restMode`, default `false`).
    pub rest_mode: bool,
    /// Whether the bot's existing voice connections are taken over at startup (default
    /// `false`; used by voice).
    pub seed_voice_connections: bool,
    /// How many shards may identify at the same time (default: what Discord says).
    pub shard_concurrency: ShardConcurrency,
    /// Options of the gateway WebSocket (Eris's `ws`).
    pub ws: WsOptions,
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

/// How many shards may identify at the same time (Eris's `shardConcurrency`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShardConcurrency {
    /// What Discord says (`"auto"`, the session start limit of `GET /gateway/bot`).
    #[default]
    Auto,
    /// A fixed number.
    Count(u32),
}

/// The intents option (Eris's `intents`): a bitmask, or a list of intent names and bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntentsOption {
    /// A bitmask.
    Bits(Intents),
    /// A list, OR-ed together: names of `Constants.Intents` (`"guildMembers"`) and bits.
    List(Vec<IntentName>),
}

/// An element of an intents list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntentName {
    /// A name of `Constants.Intents` (`"guilds"`, `"guildMembers"`...).
    Name(String),
    /// Bits.
    Bits(u64),
}

impl Default for IntentsOption {
    fn default() -> Self {
        IntentsOption::Bits(Intents::ALL_NON_PRIVILEGED)
    }
}

impl From<Intents> for IntentsOption {
    fn from(intents: Intents) -> Self {
        IntentsOption::Bits(intents)
    }
}

impl IntentsOption {
    /// The bitmask: a list is OR-ed together; an unknown name is reported to `warn` (Eris
    /// emits `warn` with `Unknown intent: <name>`) and ignored.
    pub fn resolve(&self, mut warn: impl FnMut(String)) -> Intents {
        match self {
            IntentsOption::Bits(bits) => *bits,
            IntentsOption::List(list) => {
                let mut bits = Intents::empty();
                for intent in list {
                    match intent {
                        IntentName::Bits(n) => bits |= Intents::from_bits_retain(*n),
                        IntentName::Name(name) => match Intents::from_eris_name(name) {
                            Some(i) => bits |= i,
                            None => warn(format!("Unknown intent: {name}")),
                        },
                    }
                }
                bits
            }
        }
    }
}

/// The function that says how long [`Client::connect`] waits before its next try to fetch the
/// gateway URL (Eris's `reconnectDelay`, a `ReconnectDelayFunction`): it gets the last delay and
/// the number of tries so far, and returns milliseconds. The default is
/// `(attempts + 1)^0.7 * 20000`.
#[derive(Clone)]
pub struct ReconnectDelay(pub Arc<dyn Fn(f64, u32) -> f64 + Send + Sync>);

impl ReconnectDelay {
    /// The delay before the next try.
    pub fn delay(&self, last_delay: f64, attempts: u32) -> f64 {
        (self.0)(last_delay, attempts)
    }
}

impl Default for ReconnectDelay {
    fn default() -> Self {
        Self(Arc::new(|_last, attempts| {
            (f64::from(attempts) + 1.0).powf(0.7) * 20000.0
        }))
    }
}

impl fmt::Debug for ReconnectDelay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReconnectDelay")
    }
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            allowed_mentions: AllowedMentions::client_default(),
            autoreconnect: true,
            #[cfg(feature = "compression")]
            compress: false,
            connection_timeout: 30000,
            default_image_format: "jpg".to_string(),
            default_image_size: 128,
            disable_events: HashSet::new(),
            first_shard_id: 0,
            get_all_users: false,
            guild_create_timeout: 2000,
            intents: IntentsOption::default(),
            large_threshold: 250,
            last_shard_id: None,
            max_reconnect_attempts: None,
            max_resume_attempts: 10,
            max_shards: MaxShards::default(),
            message_limit: 100,
            opus_only: false,
            reconnect_delay: ReconnectDelay::default(),
            request_timeout: 15000,
            rest: RestOptions::default(),
            rest_mode: false,
            seed_voice_connections: false,
            shard_concurrency: ShardConcurrency::default(),
            ws: WsOptions::default(),
        }
    }
}

impl ClientOptions {
    /// Whether the gateway connection is compressed (always `false` without the `compression`
    /// feature).
    pub fn compress(&self) -> bool {
        #[cfg(feature = "compression")]
        {
            self.compress
        }
        #[cfg(not(feature = "compression"))]
        {
            false
        }
    }
}

/// The bot's application as READY gives it (Eris's `client.application`: `{ id, flags }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientApplication {
    /// The application.
    pub id: ApplicationId,
    /// Its public flags.
    pub flags: Option<u64>,
}

/// The gateway state of the client (the fields Eris keeps on the client).
#[derive(Debug)]
pub(crate) struct ClientState {
    pub ready: bool,
    pub start_time: i64,
    pub last_connect: i64,
    pub gateway_url: Option<String>,
    pub presence: ClientPresence,
    pub bot: bool,
    pub application: Option<ClientApplication>,
    pub last_reconnect_delay: f64,
    pub reconnect_attempts: u32,
    /// The last shard, once known (`lastShardID`, resolved for `maxShards: "auto"` at connect).
    pub last_shard_id: Option<u32>,
    /// Whether `maxShards: "auto"` was resolved by a connect: Eris then replaces the option with
    /// the count, so later connects keep it and do not ask Discord again.
    pub auto_shards_resolved: bool,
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

    pub(crate) fn remove(&self, key: &K) -> Option<V> {
        self.0.write().unwrap_or_else(PoisonError::into_inner).remove(key)
    }

    /// Every pair, sorted by key.
    pub(crate) fn entries(&self) -> Vec<(K, V)>
    where
        K: Ord,
    {
        let mut all: Vec<(K, V)> = self
            .0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(k, v)| (*k, *v))
            .collect();
        all.sort_by_key(|pair| pair.0);
        all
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
    /// The intents, resolved from the option.
    pub(crate) intents: Intents,
    /// The gateway state.
    pub(crate) state: Mutex<ClientState>,
    /// The shards.
    pub(crate) shards: ShardManager,
    /// The voice connections.
    #[cfg(feature = "voice")]
    pub(crate) voice_connections: crate::voice::VoiceConnectionManager,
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
    /// A client for a bot token, with Eris's checks on the options: the image format and size,
    /// and the `GUILD_MEMBERS` intent that `get_all_users` needs. An unknown intent name is
    /// ignored, with a `warn` event that no subscriber can receive yet (as in Eris, which emits
    /// it from its constructor).
    pub fn new(token: impl Into<String>, options: ClientOptions) -> Result<Self> {
        // Eris formats the default allowed mentions in its constructor, which throws on more
        // than 100 roles or users.
        crate::client::rest::messages::format_allowed_mentions(&options.allowed_mentions)?;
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
        let mut unknown_intents = Vec::new();
        let intents = options.intents.resolve(|w| unknown_intents.push(w));
        if options.get_all_users && !intents.contains(Intents::GUILD_MEMBERS) {
            return Err(Error::Invalid(
                "Cannot request all members without guildMembers intent".to_string(),
            ));
        }
        let shard_count = match options.max_shards {
            MaxShards::Auto => 0,
            MaxShards::Count(n) => n,
        };
        let last_shard_id = match (options.last_shard_id, options.max_shards) {
            (Some(last), _) => Some(last),
            // `maxShards - 1`: with 0 shards Eris's last shard is -1 and none is spawned.
            (None, MaxShards::Count(n)) => n.checked_sub(1),
            (None, MaxShards::Auto) => None,
        };
        let token: String = token.into();
        let bot = token.starts_with("Bot ");
        let rest = options.rest.clone();
        let concurrency = match options.shard_concurrency {
            ShardConcurrency::Count(n) => Some(n),
            ShardConcurrency::Auto => None,
        };
        let client = Self {
            inner: Arc::new_cyclic(|weak| ClientInner {
                shards: ShardManager::new(ClientRef(weak.clone()), ShardManagerOptions::from(concurrency)),
                intents,
                state: Mutex::new(ClientState {
                    ready: false,
                    start_time: 0,
                    last_connect: 0,
                    gateway_url: None,
                    presence: ClientPresence::default(),
                    bot,
                    application: None,
                    last_reconnect_delay: 0.0,
                    reconnect_attempts: 0,
                    last_shard_id,
                    auto_shards_resolved: false,
                }),
                token: RwLock::new(token),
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
                #[cfg(feature = "voice")]
                voice_connections: crate::voice::VoiceConnectionManager::new(),
            }),
        };
        // Eris's DM channels hold the very User objects of client.users, so a user update shows
        // in their recipients; the channels here hold copies, refreshed on each user update.
        let weak = Arc::downgrade(&client.inner);
        client.inner.users.on_update(move |user| {
            let Some(inner) = weak.upgrade() else { return };
            if let Some(channel_id) = inner.dm_channel_map.get(&user.id)
                && let Some(channel) = inner.dm_channels.get(&channel_id)
                && channel.recipients.has(&user.id)
            {
                channel.recipients.set((**user).clone());
            }
        });
        for warning in unknown_intents {
            client.warn(warning);
        }
        Ok(client)
    }

    /// The gateway state.
    pub(crate) fn state(&self) -> std::sync::MutexGuard<'_, ClientState> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The resolved intents.
    pub fn intents(&self) -> Intents {
        self.inner.intents
    }

    /// The shards (Eris's `shards`).
    pub fn shards(&self) -> &ShardManager {
        &self.inner.shards
    }

    /// Whether every shard is ready (Eris's `ready`).
    pub fn ready(&self) -> bool {
        self.state().ready
    }

    /// When the client turned ready (Unix milliseconds, 0 before; Eris's `startTime`).
    pub fn start_time(&self) -> i64 {
        self.state().start_time
    }

    /// Eris's `lastConnect`: 0, as Eris never sets it.
    pub fn last_connect(&self) -> i64 {
        self.state().last_connect
    }

    /// Milliseconds since the client turned ready, 0 before (Eris's `uptime`).
    pub fn uptime(&self) -> i64 {
        match self.start_time() {
            0 => 0,
            start => crate::util::latency::now_ms() - start,
        }
    }

    /// The gateway URL, once [`Client::connect`] fetched it (Eris's `gatewayURL`).
    pub fn gateway_url(&self) -> Option<String> {
        self.state().gateway_url.clone()
    }

    /// The presence the shards send (Eris's `presence`).
    pub fn presence(&self) -> ClientPresence {
        self.state().presence.clone()
    }

    /// Whether the token is a bot token (Eris's `bot`).
    pub fn bot(&self) -> bool {
        self.state().bot
    }

    /// The bot's application, once ready (Eris's `application`).
    pub fn application(&self) -> Option<ClientApplication> {
        self.state().application.clone()
    }

    /// The delay [`Client::connect`] last waited before retrying, in milliseconds (Eris's
    /// `lastReconnectDelay`).
    pub fn last_reconnect_delay(&self) -> f64 {
        self.state().last_reconnect_delay
    }

    /// How many times [`Client::connect`] retried (Eris's `reconnectAttempts`).
    pub fn reconnect_attempts(&self) -> u32 {
        self.state().reconnect_attempts
    }

    /// The number of shards, 0 while unknown (`maxShards: "auto"` before connecting).
    pub fn max_shards(&self) -> u32 {
        self.inner.shard_count.load(Ordering::Relaxed)
    }

    /// The id of the bot user, once known.
    pub(crate) fn user_id(&self) -> Option<UserId> {
        self.user().map(|u| u.id)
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

    /// A cached channel: a guild channel, a thread or a DM channel (Eris's `getChannel`). The id
    /// 0, which Eris refuses as falsy, finds nothing.
    pub fn get_channel(&self, id: ChannelId) -> Option<AnyChannel> {
        if id.get() == 0 {
            return None;
        }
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
        self.emit_shared(Arc::new(event));
    }

    /// Whether someone subscribed to the events (Eris checks for listeners before building some
    /// events).
    pub(crate) fn has_subscribers(&self) -> bool {
        !self
            .inner
            .subscribers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    /// Sends a shared event to every subscriber.
    pub(crate) fn emit_shared(&self, event: Arc<Event>) {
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
