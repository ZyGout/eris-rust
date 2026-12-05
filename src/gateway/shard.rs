//! `Shard`: one gateway connection (Eris's `Shard`).
//!
//! A shard is a cheap handle. Its state sits behind one lock, taken by every entry point (a
//! method called by the user, a message or a close of the WebSocket, a timer) for the whole of
//! Eris's logic, so the shard behaves as Eris's single-threaded one does. The timers carry a
//! number and do nothing once their slot holds another one, which is how Eris's `clearTimeout`
//! and `clearInterval` are ported.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};
use std::time::Duration;

use indexmap::IndexMap;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::client::{Client, ClientRef};
use crate::constants::{GATEWAY_VERSION, GatewayOpcode, Intents};
use crate::error::{Error, GatewayError, Result};
use crate::events::{ChannelInfo, Event, RawPacket, ShardEvent};
use crate::gateway::connection::{self, CLOSED, OPEN, WsHandle, WsListener};
use crate::id::GuildId;
use crate::structures::guild::Guild;
use crate::structures::member::Member;
use crate::structures::soundboard_sound::SoundboardSound;
use crate::types::presence::{ActivityPartial, ClientPresence, Status};
use crate::util::bucket::{Bucket, BucketOptions};
use crate::util::collection::Cached;
use crate::util::latency::now_ms;

/// The connection status of a shard (Eris's `status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShardStatus {
    /// Not connected (`disconnected`).
    #[default]
    Disconnected,
    /// Opening the WebSocket (`connecting`).
    Connecting,
    /// WebSocket open, waiting for HELLO (`handshaking`).
    Handshaking,
    /// IDENTIFY sent (`identifying`).
    Identifying,
    /// RESUME sent (`resuming`).
    Resuming,
    /// READY or RESUMED received (`ready`).
    Ready,
}

impl ShardStatus {
    /// Eris's name of the status.
    pub fn as_str(self) -> &'static str {
        match self {
            ShardStatus::Disconnected => "disconnected",
            ShardStatus::Connecting => "connecting",
            ShardStatus::Handshaking => "handshaking",
            ShardStatus::Identifying => "identifying",
            ShardStatus::Resuming => "resuming",
            ShardStatus::Ready => "ready",
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => ShardStatus::Connecting,
            2 => ShardStatus::Handshaking,
            3 => ShardStatus::Identifying,
            4 => ShardStatus::Resuming,
            5 => ShardStatus::Ready,
            _ => ShardStatus::Disconnected,
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            ShardStatus::Disconnected => 0,
            ShardStatus::Connecting => 1,
            ShardStatus::Handshaking => 2,
            ShardStatus::Identifying => 3,
            ShardStatus::Resuming => 4,
            ShardStatus::Ready => 5,
        }
    }
}

impl fmt::Display for ShardStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether and how a disconnected shard reconnects (Eris's `options.reconnect`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reconnect {
    /// Do not reconnect and forget the session (`false`, or no option).
    #[default]
    No,
    /// Keep the session for a later reconnection, without reconnecting (`true`).
    Yes,
    /// Reconnect by itself (`"auto"`), when the `autoreconnect` client option allows it.
    Auto,
}

/// The options of [`Shard::disconnect`] and [`Client::disconnect`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DisconnectOptions {
    /// Whether and how to reconnect.
    pub reconnect: Reconnect,
}

/// The options of [`Shard::request_guild_members`] (Eris's `RequestGuildMembersOptions`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequestGuildMembersOptions {
    /// Maximum number of members (0, every member, by default).
    pub limit: Option<u64>,
    /// Whether to get the presences too (needs the `GUILD_PRESENCES` intent).
    pub presences: Option<bool>,
    /// The start of the usernames to look for (`""`, every member, when neither this nor
    /// `user_ids` is given; needs the `GUILD_MEMBERS` intent).
    pub query: Option<String>,
    /// How long to wait for the members, in milliseconds (the `request_timeout` client option
    /// by default).
    pub timeout: Option<u64>,
    /// The ids of the members to get (at most 100; Eris's `userIDs`).
    pub user_ids: Option<Vec<crate::id::UserId>>,
}

/// The options of [`Shard::request_channel_info`] (Eris's `GuildChannelInfoOptions`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuildChannelInfoOptions {
    /// The fields to get: `status` and/or `voice_start_time` (both by default).
    pub fields: Option<Vec<String>>,
    /// How long to wait for the answer, in milliseconds (the `request_timeout` client option by
    /// default).
    pub timeout: Option<u64>,
}

/// The options of [`Shard::request_guild_soundboard_sounds`] (Eris's
/// `RequestGuildSoundboardSoundsOptions`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequestGuildSoundboardSoundsOptions {
    /// The guilds (Eris's `guildIDs`).
    pub guild_ids: Vec<GuildId>,
    /// How long to wait for the sounds, in milliseconds (the `request_timeout` client option by
    /// default).
    pub timeout: Option<u64>,
}

/// The sounds of each requested guild, `None` for a guild that did not answer in time.
pub type GuildSoundboardSounds = IndexMap<GuildId, Option<Vec<Arc<SoundboardSound>>>>;

/// The guild ids of a members request: one id, or a list (the batched requests of
/// `get_all_users` without intents).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GuildIds {
    One(GuildId),
    Many(Vec<GuildId>),
}

impl GuildIds {
    fn to_json(&self) -> Value {
        match self {
            GuildIds::One(id) => Value::String(id.to_string()),
            GuildIds::Many(ids) => Value::Array(ids.iter().map(|i| Value::String(i.to_string())).collect()),
        }
    }
}

static TIMER_IDS: AtomicU64 = AtomicU64::new(1);

/// A scheduled callback of the shard; dropping it cancels it.
pub(crate) struct Timer {
    pub(crate) id: u64,
    handle: JoinHandle<()>,
}

impl fmt::Debug for Timer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Timer({})", self.id)
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

/// What a timer does when it fires.
#[derive(Debug, Clone)]
pub(crate) enum TimerKind {
    Connect,
    GuildCreate,
    Heartbeat,
    Members(String),
    ChannelInfo(GuildId),
    Sounds(String),
}

/// A pending members request (Eris's `RequestMembersPromise`).
pub(crate) struct PendingMembers {
    pub(crate) members: Vec<Arc<Member>>,
    pub(crate) tx: Option<oneshot::Sender<Vec<Arc<Member>>>>,
    pub(crate) timer: Option<Timer>,
}

impl PendingMembers {
    pub(crate) fn resolve(mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(std::mem::take(&mut self.members));
        }
    }
}

/// A pending channel info request (Eris's `RequestChannelInfoPromise`).
pub(crate) struct PendingChannelInfo {
    pub(crate) tx: Option<oneshot::Sender<Vec<ChannelInfo>>>,
    pub(crate) timer: Option<Timer>,
}

impl PendingChannelInfo {
    pub(crate) fn resolve(mut self, channels: Vec<ChannelInfo>) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(channels);
        }
    }
}

/// A pending soundboard request (Eris's `RequestSoundboardSoundsPromise`).
pub(crate) struct PendingSounds {
    pub(crate) sounds: GuildSoundboardSounds,
    pub(crate) tx: Option<oneshot::Sender<GuildSoundboardSounds>>,
    pub(crate) timer: Option<Timer>,
}

impl PendingSounds {
    pub(crate) fn resolve(mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(std::mem::take(&mut self.sounds));
        }
    }
}

/// The state of a shard (the fields of Eris's `Shard`).
pub(crate) struct ShardState {
    pub(crate) connect_attempts: u32,
    pub(crate) connect_timeout: Option<Timer>,
    pub(crate) discord_server_trace: Option<Value>,
    pub(crate) get_all_users_count: IndexMap<GuildId, bool>,
    pub(crate) get_all_users_length: usize,
    pub(crate) get_all_users_queue: Vec<GuildId>,
    pub(crate) global_bucket: Arc<Bucket>,
    pub(crate) guild_create_timeout: Option<Timer>,
    pub(crate) heartbeat_interval: Option<Timer>,
    pub(crate) heartbeat_interval_ms: Option<u64>,
    pub(crate) last_heartbeat_ack: bool,
    pub(crate) last_heartbeat_received: Option<i64>,
    pub(crate) last_heartbeat_sent: Option<i64>,
    pub(crate) latency: Option<i64>,
    pub(crate) pre_ready: bool,
    pub(crate) presence: ClientPresence,
    pub(crate) presence_update_bucket: Arc<Bucket>,
    pub(crate) reconnect_interval: u64,
    pub(crate) request_channel_info: IndexMap<GuildId, Vec<PendingChannelInfo>>,
    pub(crate) request_members: IndexMap<String, PendingMembers>,
    pub(crate) request_soundboard_sounds: IndexMap<String, PendingSounds>,
    pub(crate) resume_url: Option<String>,
    pub(crate) seq: u64,
    pub(crate) token: String,
    pub(crate) generation: u64,
    #[cfg(feature = "compression")]
    pub(crate) zlib: Option<super::zlib::Inflater>,
}

fn new_buckets() -> (Arc<Bucket>, Arc<Bucket>) {
    (
        Bucket::new(
            120,
            60000,
            BucketOptions {
                reserved_tokens: 5,
                ..Default::default()
            },
        ),
        Bucket::new(5, 20000, BucketOptions::default()),
    )
}

impl ShardState {
    fn new(presence: ClientPresence, token: String) -> Self {
        let (global_bucket, presence_update_bucket) = new_buckets();
        Self {
            connect_attempts: 0,
            connect_timeout: None,
            discord_server_trace: None,
            get_all_users_count: IndexMap::new(),
            get_all_users_length: 1,
            get_all_users_queue: Vec::new(),
            global_bucket,
            guild_create_timeout: None,
            heartbeat_interval: None,
            heartbeat_interval_ms: None,
            last_heartbeat_ack: true,
            last_heartbeat_received: None,
            last_heartbeat_sent: None,
            latency: None,
            pre_ready: false,
            presence,
            presence_update_bucket,
            reconnect_interval: 1000,
            request_channel_info: IndexMap::new(),
            request_members: IndexMap::new(),
            request_soundboard_sounds: IndexMap::new(),
            resume_url: None,
            seq: 0,
            token,
            generation: 0,
            #[cfg(feature = "compression")]
            zlib: None,
        }
    }
}

/// The shared part of a shard.
pub(crate) struct ShardInner {
    pub(crate) id: u32,
    pub(crate) client: ClientRef,
    pub(crate) state: Mutex<ShardState>,
    pub(crate) ready: AtomicBool,
    pub(crate) connecting: AtomicBool,
    status: AtomicU8,
    pub(crate) session_id: Mutex<Option<String>>,
    pub(crate) ws: Mutex<Option<WsHandle>>,
    subscribers: RwLock<Vec<mpsc::UnboundedSender<ShardEvent>>>,
    me: Weak<ShardInner>,
}

/// A gateway connection (Eris's `Shard`). Cloning it is cheap: clones are the same shard.
#[derive(Clone)]
pub struct Shard {
    pub(crate) inner: Arc<ShardInner>,
}

impl fmt::Debug for Shard {
    /// The public state, without the token.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shard")
            .field("id", &self.id())
            .field("status", &self.status())
            .field("ready", &self.ready())
            .field("connecting", &self.connecting())
            .field("session_id", &self.session_id())
            .field("seq", &self.seq())
            .field("latency", &self.latency())
            .finish_non_exhaustive()
    }
}

/// `[Shard id]`, Eris's `toString`.
impl fmt::Display for Shard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[Shard {}]", self.id())
    }
}

impl Cached for Shard {
    type Key = u32;
    const NAME: &'static str = "Shard";
    fn key(&self) -> u32 {
        self.inner.id
    }
}

/// An action that needs the shard's lock released (it may call back into this shard).
pub(crate) enum After {
    QueueConnect,
    ReadyPacket,
    /// A voice connection action: voice connections send on the shard while locked, so they
    /// are only called once the shard's lock is released.
    #[cfg(feature = "voice")]
    Voice(crate::client::VoiceAction),
}

/// Eris's shard logic, run with the shard's state locked.
pub(crate) struct Core<'a> {
    pub(crate) shard: &'a Arc<ShardInner>,
    pub(crate) st: &'a mut ShardState,
    pub(crate) client: &'a Client,
    after: Vec<After>,
}

impl ShardInner {
    /// Runs Eris's logic with the state locked, then the actions that need it released. `None`
    /// when the client is gone.
    pub(crate) fn run<R>(self: &Arc<Self>, f: impl FnOnce(&mut Core<'_>) -> R) -> Option<R> {
        let client = self.client.get()?;
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut core = Core {
            shard: self,
            st: &mut guard,
            client: &client,
            after: Vec::new(),
        };
        let result = f(&mut core);
        let after = std::mem::take(&mut core.after);
        drop(guard);
        for action in after {
            match action {
                After::QueueConnect => client.shards().connect(Shard {
                    inner: Arc::clone(self),
                }),
                After::ReadyPacket => client.shards().ready_packet(self.id),
                #[cfg(feature = "voice")]
                After::Voice(action) => client.run_voice_action(action),
            }
        }
        Some(result)
    }

    pub(crate) fn status(&self) -> ShardStatus {
        ShardStatus::from_u8(self.status.load(Ordering::SeqCst))
    }

    pub(crate) fn set_status(&self, status: ShardStatus) {
        self.status.store(status.to_u8(), Ordering::SeqCst);
    }

    pub(crate) fn session(&self) -> Option<String> {
        self.session_id.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn set_session(&self, session: Option<String>) {
        *self.session_id.lock().unwrap_or_else(PoisonError::into_inner) = session;
    }

    pub(crate) fn ws(&self) -> Option<WsHandle> {
        self.ws.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set_ws(&self, ws: Option<WsHandle>) {
        *self.ws.lock().unwrap_or_else(PoisonError::into_inner) = ws;
    }

    /// Sends a shard event to the shard's subscribers.
    pub(crate) fn notify(&self, event: ShardEvent) {
        self.subscribers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|s| s.send(event.clone()).is_ok());
    }

    fn has_subscribers(&self) -> bool {
        !self
            .subscribers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    /// A timer fired; whether it is still scheduled (for the heartbeat interval).
    fn fire(self: &Arc<Self>, kind: TimerKind, id: u64) -> bool {
        self.run(|core| core.on_timer(kind, id)).unwrap_or(false)
    }

    /// Runs `f` for a report of the socket `generation`, if it is still the shard's socket.
    /// The check happens under the state lock: `initialize_ws` opens the socket and stores it
    /// in one locked section, so a socket that reports at once (an invalid URL fails before
    /// its first await) waits until it is stored instead of being taken for a dropped one.
    fn with_current(self: &Arc<Self>, generation: u64, f: impl FnOnce(&mut Core<'_>)) {
        self.run(|core| {
            if core.shard.ws().is_some_and(|ws| ws.generation == generation) {
                f(core);
            }
        });
    }
}

impl WsListener for ShardInner {
    fn on_open(&self, generation: u64) {
        if let Some(me) = self.me.upgrade() {
            me.with_current(generation, |c| c.on_ws_open());
        }
    }

    fn on_message(&self, generation: u64, data: Vec<u8>, binary: bool) {
        if let Some(me) = self.me.upgrade() {
            me.with_current(generation, |c| c.on_ws_message(&data, binary));
        }
    }

    fn on_error(&self, _generation: u64, error: Error) {
        // Eris keeps its error listener on a socket it dropped.
        if let Some(me) = self.me.upgrade() {
            me.run(|c| c.on_ws_error(error));
        }
    }

    fn on_close(&self, generation: u64, code: Option<u16>, reason: String) {
        if let Some(me) = self.me.upgrade() {
            me.with_current(generation, |c| c.on_ws_close(code, &reason));
        }
    }
}

/// The platform name as Node.js gives it (`process.platform`).
fn platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

/// A request nonce: the time and a random suffix, as Eris builds it.
pub(crate) fn nonce() -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let suffix: String = (0..11)
        .map(|_| DIGITS[fastrand::usize(..DIGITS.len())] as char)
        .collect();
    format!("{}0.{suffix}", now_ms())
}

impl Core<'_> {
    // ------------------------------------------------------------------ events

    /// Emits an event on the client and on the shard (Eris's `Shard.emit`).
    pub(crate) fn emit(&self, event: Event) {
        let event = Arc::new(event);
        self.client.emit_shared(Arc::clone(&event));
        self.shard.notify(ShardEvent::Client(event));
    }

    /// Emits `debug`, with the shard id when `with_id`.
    pub(crate) fn debug(&self, message: impl Into<String>, with_id: bool) {
        self.emit(Event::Debug {
            message: message.into(),
            shard_id: with_id.then_some(self.shard.id),
        });
    }

    /// Emits `warn`, with the shard id when `with_id`.
    pub(crate) fn warn(&self, message: impl Into<String>, with_id: bool) {
        self.emit(Event::Warn {
            message: message.into(),
            shard_id: with_id.then_some(self.shard.id),
        });
    }

    /// Emits `error`, with the shard id when `with_id`.
    pub(crate) fn error(&self, error: Arc<Error>, with_id: bool) {
        self.emit(Event::Error {
            error,
            shard_id: with_id.then_some(self.shard.id),
        });
    }

    /// Whether anyone listens to the shard's events (Eris checks for listeners before building
    /// some events).
    pub(crate) fn has_listeners(&self) -> bool {
        self.client.has_subscribers() || self.shard.has_subscribers()
    }

    pub(crate) fn shard_ready(&self) {
        self.shard.notify(ShardEvent::Ready);
        self.client.shards().on_shard_ready(self.client, self.shard.id);
    }

    pub(crate) fn shard_resume(&self) {
        self.shard.notify(ShardEvent::Resume);
        self.client.shards().on_shard_resume(self.client, self.shard.id);
    }

    pub(crate) fn shard_disconnect(&self, error: Option<Arc<Error>>) {
        self.shard.notify(ShardEvent::Disconnect { error: error.clone() });
        self.client
            .shards()
            .on_shard_disconnect(self.client, error, self.shard.id);
    }

    // ------------------------------------------------------------------ flags

    pub(crate) fn id(&self) -> u32 {
        self.shard.id
    }

    pub(crate) fn ready(&self) -> bool {
        self.shard.ready.load(Ordering::SeqCst)
    }

    pub(crate) fn set_ready(&self, ready: bool) {
        self.shard.ready.store(ready, Ordering::SeqCst);
    }

    pub(crate) fn connecting(&self) -> bool {
        self.shard.connecting.load(Ordering::SeqCst)
    }

    fn set_connecting(&self, connecting: bool) {
        self.shard.connecting.store(connecting, Ordering::SeqCst);
    }

    pub(crate) fn status(&self) -> ShardStatus {
        self.shard.status()
    }

    pub(crate) fn set_status(&self, status: ShardStatus) {
        self.shard.set_status(status);
    }

    pub(crate) fn session(&self) -> Option<String> {
        self.shard.session()
    }

    pub(crate) fn set_session(&self, session: Option<String>) {
        self.shard.set_session(session);
    }

    pub(crate) fn intents(&self) -> Intents {
        self.client.intents()
    }

    // ------------------------------------------------------------------ timers

    pub(crate) fn timer(&self, ms: u64, kind: TimerKind) -> Timer {
        let id = TIMER_IDS.fetch_add(1, Ordering::Relaxed);
        let weak = self.shard.me.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            if let Some(shard) = weak.upgrade() {
                shard.fire(kind, id);
            }
        });
        Timer { id, handle }
    }

    fn interval(&self, ms: u64) -> Timer {
        let id = TIMER_IDS.fetch_add(1, Ordering::Relaxed);
        let weak = self.shard.me.clone();
        let period = Duration::from_millis(ms);
        let handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                interval.tick().await;
                match weak.upgrade() {
                    Some(shard) if shard.fire(TimerKind::Heartbeat, id) => {}
                    _ => break,
                }
            }
        });
        Timer { id, handle }
    }

    fn on_timer(&mut self, kind: TimerKind, id: u64) -> bool {
        let matches = |t: &Option<Timer>| t.as_ref().is_some_and(|t| t.id == id);
        match kind {
            TimerKind::Connect => {
                if matches(&self.st.connect_timeout) && self.connecting() {
                    self.disconnect(Reconnect::Auto, Some(GatewayError::new("Connection timeout").into()));
                }
                false
            }
            TimerKind::GuildCreate => {
                if matches(&self.st.guild_create_timeout) {
                    self.check_ready();
                }
                false
            }
            TimerKind::Heartbeat => {
                if !matches(&self.st.heartbeat_interval) {
                    return false;
                }
                self.heartbeat(true);
                matches(&self.st.heartbeat_interval)
            }
            TimerKind::Members(nonce) => {
                if self.st.request_members.get(&nonce).is_some_and(|r| matches(&r.timer))
                    && let Some(request) = self.st.request_members.shift_remove(&nonce)
                {
                    request.resolve();
                }
                false
            }
            TimerKind::ChannelInfo(guild) => {
                if let Some(requests) = self.st.request_channel_info.get_mut(&guild)
                    && let Some(at) = requests.iter().position(|r| matches(&r.timer))
                {
                    let request = requests.remove(at);
                    if requests.is_empty() {
                        self.st.request_channel_info.shift_remove(&guild);
                    }
                    request.resolve(Vec::new());
                }
                false
            }
            TimerKind::Sounds(nonce) => {
                if self
                    .st
                    .request_soundboard_sounds
                    .get(&nonce)
                    .is_some_and(|r| matches(&r.timer))
                    && let Some(request) = self.st.request_soundboard_sounds.shift_remove(&nonce)
                {
                    request.resolve();
                }
                false
            }
        }
    }

    // ------------------------------------------------------------------ Eris's methods

    /// Eris's `checkReady`.
    pub(crate) fn check_ready(&mut self) {
        if self.ready() {
            return;
        }
        if !self.st.get_all_users_queue.is_empty() {
            let queue = std::mem::take(&mut self.st.get_all_users_queue);
            if let Err(e) = self.request_guild_members(GuildIds::Many(queue), &RequestGuildMembersOptions::default()) {
                self.error(Arc::new(e), true);
            }
            self.st.get_all_users_length = 1;
            return;
        }
        if self.st.get_all_users_count.is_empty() {
            self.set_ready(true);
            self.shard_ready();
        }
    }

    /// Eris's `connect`.
    pub(crate) fn connect(&mut self) {
        if self.shard.ws().is_some_and(|ws| ws.ready_state() != CLOSED) {
            self.error(Arc::new(GatewayError::new("Existing connection detected").into()), true);
            return;
        }
        self.st.connect_attempts += 1;
        self.set_connecting(true);
        self.initialize_ws();
    }

    /// Eris's `createGuild`.
    /// Defers an action until the shard's lock is released.
    #[cfg(feature = "voice")]
    pub(crate) fn defer(&mut self, action: After) {
        self.after.push(action);
    }

    /// A handle on this shard.
    #[cfg(feature = "voice")]
    pub(crate) fn shard_handle(&self) -> Shard {
        Shard {
            inner: Arc::clone(self.shard),
        }
    }

    pub(crate) fn create_guild(&mut self, data: &Value) -> Result<Arc<Guild>> {
        let id: GuildId = crate::util::json::id(data, "id").unwrap_or_default();
        self.client.inner.guild_shard_map.insert(id, self.shard.id);
        let guild = self.client.guilds().add(Guild::new(data, self.client), true);
        #[cfg(feature = "voice")]
        self.seed_voice_connection(&guild, data);
        let member_count = guild.member_count.unwrap_or(0);
        if self.client.options().get_all_users && (guild.members.len() as u64) < member_count {
            let presences = self.intents().contains(Intents::GUILD_PRESENCES);
            self.get_guild_members(
                guild.id,
                RequestGuildMembersOptions {
                    presences: Some(presences),
                    ..Default::default()
                },
            )?;
        }
        Ok(guild)
    }

    /// Eris's `disconnect`.
    pub(crate) fn disconnect(&mut self, reconnect: Reconnect, error: Option<Error>) {
        let Some(ws) = self.shard.ws() else {
            return;
        };
        self.st.heartbeat_interval = None;
        self.st.heartbeat_interval_ms = None;
        if ws.ready_state() != CLOSED {
            if reconnect != Reconnect::No && self.session().is_some() {
                if ws.ready_state() == OPEN {
                    ws.close(4901, "Eris: reconnect");
                } else {
                    self.debug(format!("Terminating websocket (state: {})", ws.ready_state()), true);
                    ws.terminate();
                }
            } else {
                ws.close(1000, "Eris: normal");
            }
        }
        self.shard.set_ws(None);
        self.reset();
        let error = error.map(Arc::new);
        if let Some(e) = &error {
            self.error(Arc::clone(e), true);
        }
        self.shard_disconnect(error);
        if self.session().is_some() && self.st.connect_attempts >= self.client.options().max_resume_attempts {
            self.debug(
                format!(
                    "Automatically invalidating session due to excessive resume attempts | Attempt {}",
                    self.st.connect_attempts
                ),
                true,
            );
            self.set_session(None);
            self.st.resume_url = None;
        }
        if reconnect == Reconnect::Auto && self.client.options().autoreconnect {
            if self.session().is_some() {
                self.debug(
                    format!(
                        "Immediately reconnecting for potential resume | Attempt {}",
                        self.st.connect_attempts
                    ),
                    true,
                );
                self.after.push(After::QueueConnect);
            } else {
                let delay = self.st.reconnect_interval;
                self.debug(
                    format!("Queueing reconnect in {delay}ms | Attempt {}", self.st.connect_attempts),
                    true,
                );
                let shard = Arc::downgrade(self.shard);
                let client = self.client.handle();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    if let (Some(client), Some(inner)) = (client.get(), shard.upgrade()) {
                        client.shards().connect(Shard { inner });
                    }
                });
                let next = (delay as f64 * (fastrand::f64() * 2.0 + 1.0)).round();
                self.st.reconnect_interval = (next as u64).min(30000);
            }
        } else if reconnect == Reconnect::No {
            self.hard_reset();
        }
    }

    /// Eris's `editAFK`.
    pub(crate) fn edit_afk(&mut self, afk: bool) {
        self.st.presence.afk = afk;
        self.send_status_update();
    }

    /// Eris's `editStatus`.
    pub(crate) fn edit_status(&mut self, status: Option<Status>, activities: Option<Vec<ActivityPartial>>) {
        if let Some(status) = status.filter(|s| !s.as_str().is_empty()) {
            self.st.presence.status = status;
        }
        if let Some(activities) = activities {
            self.st.presence.activities = Some(activities);
        }
        self.send_status_update();
    }

    /// Eris's `getGuildMembers`.
    pub(crate) fn get_guild_members(&mut self, guild_id: GuildId, options: RequestGuildMembersOptions) -> Result<()> {
        if self.st.get_all_users_count.contains_key(&guild_id) {
            return Err(Error::Invalid(
                "Cannot request all members while an existing request is processing".to_string(),
            ));
        }
        self.st.get_all_users_count.insert(guild_id, true);
        if !self.intents().is_empty() {
            if !self.intents().contains(Intents::GUILD_MEMBERS) {
                return Err(Error::Invalid(
                    "Cannot request all members without guildMembers intent".to_string(),
                ));
            }
            self.request_guild_members(GuildIds::Many(vec![guild_id]), &options)?;
        } else {
            let len = guild_id.to_string().len();
            if self.st.get_all_users_length + 3 + len > 4048 {
                let queue = std::mem::replace(&mut self.st.get_all_users_queue, vec![guild_id]);
                self.request_guild_members(GuildIds::Many(queue), &RequestGuildMembersOptions::default())?;
                self.st.get_all_users_length = 1 + len + 3;
            } else {
                self.st.get_all_users_queue.push(guild_id);
                self.st.get_all_users_length += len + 3;
            }
        }
        Ok(())
    }

    /// Eris's `hardReset`.
    pub(crate) fn hard_reset(&mut self) {
        self.reset();
        self.st.seq = 0;
        self.set_session(None);
        self.st.resume_url = None;
        self.st.reconnect_interval = 1000;
        self.st.connect_attempts = 0;
        self.shard.set_ws(None);
        self.st.heartbeat_interval = None;
        self.st.heartbeat_interval_ms = None;
        self.st.guild_create_timeout = None;
        let (global, presence) = new_buckets();
        self.st.global_bucket = global;
        self.st.presence_update_bucket = presence;
        self.st.presence = self.client.presence();
        self.st.token = self.client.token();
    }

    /// Eris's `heartbeat`.
    pub(crate) fn heartbeat(&mut self, normal: bool) {
        if matches!(self.status(), ShardStatus::Resuming | ShardStatus::Identifying) {
            return;
        }
        if normal {
            if !self.st.last_heartbeat_ack {
                let state = json!({
                    "lastReceived": self.st.last_heartbeat_received,
                    "lastSent": self.st.last_heartbeat_sent,
                    "interval": self.st.heartbeat_interval_ms,
                    "status": self.status().as_str(),
                    "timestamp": now_ms(),
                });
                self.debug(format!("Heartbeat timeout; {state}"), false);
                self.disconnect(
                    Reconnect::Auto,
                    Some(
                        GatewayError::new("Server didn't acknowledge previous heartbeat, possible lost connection")
                            .into(),
                    ),
                );
                return;
            }
            self.st.last_heartbeat_ack = false;
        }
        self.st.last_heartbeat_sent = Some(now_ms());
        self.send_ws(GatewayOpcode::Heartbeat, json!(self.st.seq), true);
    }

    /// Eris's `identify`.
    pub(crate) fn identify(&mut self) {
        self.set_status(ShardStatus::Identifying);
        let options = self.client.options();
        let mut identify = json!({
            "token": self.st.token,
            "v": GATEWAY_VERSION,
            "compress": options.compress(),
            "large_threshold": options.large_threshold,
            "intents": self.intents().bits(),
            // browser and device name the library: Eris sends "Eris", this crate its own name.
            "properties": {
                "os": platform(),
                "browser": "eris-rust",
                "device": "eris-rust",
            },
        });
        let max_shards = self.client.max_shards();
        if max_shards > 1 {
            identify["shard"] = json!([self.shard.id, max_shards]);
        }
        if !self.st.presence.status.as_str().is_empty() {
            identify["presence"] = serde_json::to_value(&self.st.presence).unwrap_or(Value::Null);
        }
        self.send_ws(GatewayOpcode::Identify, identify, false);
    }

    /// Eris's `initializeWS`.
    pub(crate) fn initialize_ws(&mut self) {
        if self.st.token.is_empty() {
            self.disconnect(Reconnect::No, Some(GatewayError::new("Token not specified").into()));
            return;
        }
        self.set_status(ShardStatus::Connecting);
        #[cfg(feature = "compression")]
        if self.client.options().compress() {
            self.debug("Initializing zlib-sync-based compression", false);
            self.st.zlib = Some(super::zlib::Inflater::new(128 * 1024));
        }
        let gateway = self.client.gateway_url();
        let url = if self.session().is_some() {
            if self.st.resume_url.is_none() {
                self.warn(
                    "Resume url is not currently present. Discord may disconnect you quicker.",
                    false,
                );
            }
            self.st.resume_url.clone().or(gateway)
        } else {
            gateway
        };
        let Some(url) = url else {
            // Eris would throw on `new WebSocket(undefined)`; the shard goes back to disconnected
            // so a later `Client::connect` can connect it.
            self.set_connecting(false);
            self.set_status(ShardStatus::Disconnected);
            #[cfg(feature = "compression")]
            {
                self.st.zlib = None;
            }
            self.error(
                Arc::new(GatewayError::new("The gateway URL is not known yet: Client::connect fetches it").into()),
                true,
            );
            return;
        };
        self.st.generation += 1;
        let listener: Weak<dyn WsListener> = self.shard.me.clone();
        let ws = connection::open(url, self.client.options().ws.clone(), self.st.generation, listener);
        self.shard.set_ws(Some(ws));
        self.st.connect_timeout = Some(self.timer(self.client.options().connection_timeout, TimerKind::Connect));
    }

    /// Eris's `onPacket`.
    pub(crate) fn on_packet(&mut self, mut packet: Value) -> Result<()> {
        if self.has_listeners() {
            self.emit(Event::RawWs {
                packet: RawPacket::from_value(&packet),
                shard_id: self.shard.id,
            });
        }
        if let Some(s) = packet.get("s").and_then(Value::as_u64).filter(|s| *s != 0) {
            if s > self.st.seq + 1 && self.shard.ws().is_some() && self.status() != ShardStatus::Resuming {
                self.warn(format!("Non-consecutive sequence ({} -> {s})", self.st.seq), true);
            }
            self.st.seq = s;
        }
        let op = packet.get("op").and_then(Value::as_u64).map(GatewayOpcode::from_value);
        match op {
            Some(GatewayOpcode::Dispatch) => {
                let t = packet.get("t").and_then(Value::as_str).unwrap_or("").to_string();
                if !self.client.options().disable_events.contains(&t) {
                    self.ws_event(&t, &mut packet)?;
                }
            }
            Some(GatewayOpcode::Heartbeat) => self.heartbeat(false),
            Some(GatewayOpcode::InvalidSession) => {
                self.st.seq = 0;
                self.set_session(None);
                self.st.resume_url = None;
                self.warn("Invalid session, reidentifying!", true);
                self.identify();
            }
            Some(GatewayOpcode::Reconnect) => {
                self.debug("Reconnecting due to server request", true);
                self.disconnect(Reconnect::Auto, None);
            }
            Some(GatewayOpcode::Hello) => {
                let d = packet.get("d").cloned().unwrap_or(Value::Null);
                let interval = d.get("heartbeat_interval").and_then(Value::as_f64).unwrap_or(0.0);
                if interval > 0.0 {
                    // setInterval clamps a delay below 1 ms or above 2^31 - 1 ms to 1 ms: no
                    // value can make a zero or overflowing period.
                    let ms = if (1.0..=2_147_483_647.0).contains(&interval) {
                        interval as u64
                    } else {
                        1
                    };
                    self.st.heartbeat_interval = Some(self.interval(ms));
                    self.st.heartbeat_interval_ms = Some(ms);
                }
                self.st.discord_server_trace = d.get("_trace").cloned();
                self.set_connecting(false);
                self.st.connect_timeout = None;
                if self.session().is_some() {
                    self.resume();
                } else {
                    self.identify();
                    self.heartbeat(false);
                }
                self.emit(Event::Hello {
                    trace: d.get("_trace").cloned(),
                    shard_id: self.shard.id,
                });
            }
            Some(GatewayOpcode::HeartbeatAck) => {
                self.st.last_heartbeat_ack = true;
                let received = now_ms();
                self.st.last_heartbeat_received = Some(received);
                self.st.latency = Some(received - self.st.last_heartbeat_sent.unwrap_or(0));
            }
            _ => self.emit(Event::Unknown {
                packet: RawPacket::from_value(&packet),
                shard_id: Some(self.shard.id),
            }),
        }
        Ok(())
    }

    /// Eris's `requestChannelInfo`.
    pub(crate) fn request_channel_info(
        &mut self,
        guild_id: GuildId,
        options: &GuildChannelInfoOptions,
    ) -> oneshot::Receiver<Vec<ChannelInfo>> {
        let fields = options
            .fields
            .clone()
            .unwrap_or_else(|| vec!["status".to_string(), "voice_start_time".to_string()]);
        self.send_ws(
            GatewayOpcode::RequestChannelInfo,
            json!({ "guild_id": guild_id.to_string(), "fields": fields }),
            false,
        );
        let (tx, rx) = oneshot::channel();
        let timeout = options
            .timeout
            .filter(|t| *t > 0)
            .unwrap_or(self.client.options().request_timeout);
        let timer = self.timer(timeout, TimerKind::ChannelInfo(guild_id));
        self.st
            .request_channel_info
            .entry(guild_id)
            .or_default()
            .push(PendingChannelInfo {
                tx: Some(tx),
                timer: Some(timer),
            });
        rx
    }

    /// Eris's `requestGuildMembers`.
    pub(crate) fn request_guild_members(
        &mut self,
        guild_ids: GuildIds,
        options: &RequestGuildMembersOptions,
    ) -> Result<oneshot::Receiver<Vec<Arc<Member>>>> {
        let nonce = nonce();
        let mut query = options.query.clone();
        let user_ids = options.user_ids.clone();
        if user_ids.is_none() && query.as_deref().is_none_or(str::is_empty) {
            query = Some(String::new());
        }
        let intents = self.intents();
        if query.as_deref().is_none_or(str::is_empty)
            && user_ids.is_none()
            && !intents.is_empty()
            && !intents.contains(Intents::GUILD_MEMBERS)
        {
            return Err(Error::Invalid(
                "Cannot request all members without guildMembers intent".to_string(),
            ));
        }
        if options.presences == Some(true) && !intents.is_empty() && !intents.contains(Intents::GUILD_PRESENCES) {
            return Err(Error::Invalid(
                "Cannot request members presences without guildPresences intent".to_string(),
            ));
        }
        if user_ids.as_ref().is_some_and(|u| u.len() > 100) {
            return Err(Error::Invalid(
                "Cannot request more than 100 users by their ID".to_string(),
            ));
        }
        let mut payload = serde_json::Map::new();
        payload.insert("guild_id".into(), guild_ids.to_json());
        payload.insert("limit".into(), json!(options.limit.unwrap_or(0)));
        if let Some(ids) = &user_ids {
            payload.insert(
                "user_ids".into(),
                Value::Array(ids.iter().map(|i| Value::String(i.to_string())).collect()),
            );
        }
        if let Some(query) = &query {
            payload.insert("query".into(), Value::String(query.clone()));
        }
        payload.insert("nonce".into(), Value::String(nonce.clone()));
        if let Some(presences) = options.presences {
            payload.insert("presences".into(), Value::Bool(presences));
        }
        self.send_ws(GatewayOpcode::RequestGuildMembers, Value::Object(payload), false);
        let (tx, rx) = oneshot::channel();
        let timeout = options
            .timeout
            .filter(|t| *t > 0)
            .unwrap_or(self.client.options().request_timeout);
        let timer = self.timer(timeout, TimerKind::Members(nonce.clone()));
        self.st.request_members.insert(
            nonce,
            PendingMembers {
                members: Vec::new(),
                tx: Some(tx),
                timer: Some(timer),
            },
        );
        Ok(rx)
    }

    /// Eris's `requestGuildSoundboardSounds`.
    pub(crate) fn request_guild_soundboard_sounds(
        &mut self,
        options: &RequestGuildSoundboardSoundsOptions,
    ) -> oneshot::Receiver<GuildSoundboardSounds> {
        let sounds: GuildSoundboardSounds = options.guild_ids.iter().map(|g| (*g, None)).collect();
        let nonce = nonce();
        let ids: Vec<String> = options.guild_ids.iter().map(ToString::to_string).collect();
        self.send_ws(
            GatewayOpcode::RequestSoundboardSounds,
            json!({ "guild_ids": ids }),
            false,
        );
        let (tx, rx) = oneshot::channel();
        let timeout = options
            .timeout
            .filter(|t| *t > 0)
            .unwrap_or(self.client.options().request_timeout);
        let timer = self.timer(timeout, TimerKind::Sounds(nonce.clone()));
        self.st.request_soundboard_sounds.insert(
            nonce,
            PendingSounds {
                sounds,
                tx: Some(tx),
                timer: Some(timer),
            },
        );
        rx
    }

    /// Eris's `reset`. Pending member requests resolve with the members received so far and
    /// pending soundboard requests with what they received (Eris resolves the first with a count
    /// and leaves the second unsettled).
    pub(crate) fn reset(&mut self) {
        self.set_connecting(false);
        self.set_ready(false);
        self.st.pre_ready = false;
        for (_, request) in std::mem::take(&mut self.st.request_members) {
            request.resolve();
        }
        for (_, requests) in std::mem::take(&mut self.st.request_channel_info) {
            for request in requests {
                request.resolve(Vec::new());
            }
        }
        for (_, request) in std::mem::take(&mut self.st.request_soundboard_sounds) {
            request.resolve();
        }
        self.st.get_all_users_count.clear();
        self.st.get_all_users_queue.clear();
        self.st.get_all_users_length = 1;
        self.st.latency = None;
        self.st.last_heartbeat_ack = true;
        self.st.last_heartbeat_received = None;
        self.st.last_heartbeat_sent = None;
        self.set_status(ShardStatus::Disconnected);
        self.st.connect_timeout = None;
    }

    /// Eris's `restartGuildCreateTimeout`.
    pub(crate) fn restart_guild_create_timeout(&mut self) {
        self.st.guild_create_timeout = None;
        if !self.ready() {
            if self.client.unavailable_guilds().is_empty() {
                self.check_ready();
                return;
            }
            self.st.guild_create_timeout =
                Some(self.timer(self.client.options().guild_create_timeout, TimerKind::GuildCreate));
        }
    }

    /// Eris's `resume`.
    pub(crate) fn resume(&mut self) {
        self.set_status(ShardStatus::Resuming);
        self.send_ws(
            GatewayOpcode::Resume,
            json!({
                "token": self.st.token,
                "session_id": self.session(),
                "seq": self.st.seq,
            }),
            false,
        );
    }

    /// Eris's `sendStatusUpdate`.
    pub(crate) fn send_status_update(&mut self) {
        let presence = &self.st.presence;
        let since = (presence.status == Status::Idle).then(now_ms);
        let data = json!({
            "activities": presence.activities,
            "afk": presence.afk,
            "since": since,
            "status": presence.status,
        });
        self.send_ws(GatewayOpcode::PresenceUpdate, data, false);
    }

    /// Eris's `sendWS`: queues a command in the rate limit buckets; it is sent when every
    /// bucket allows it, if the socket is still open then.
    pub(crate) fn send_ws(&mut self, op: GatewayOpcode, data: Value, priority: bool) {
        if !self.shard.ws().is_some_and(|ws| ws.ready_state() == OPEN) {
            return;
        }
        let presence = op == GatewayOpcode::PresenceUpdate;
        let send = Arc::new(QueuedCommand {
            shard: self.shard.me.clone(),
            op,
            data: Mutex::new(Some(data)),
            calls: AtomicU8::new(0),
            wait_for: if presence { 2 } else { 1 },
        });
        if presence {
            let s = Arc::clone(&send);
            self.st
                .presence_update_bucket
                .queue(Box::new(move || s.call()), priority);
        }
        let s = Arc::clone(&send);
        self.st.global_bucket.queue(Box::new(move || s.call()), priority);
    }

    // ------------------------------------------------------------------ the socket

    /// Eris's `_onWSClose`.
    pub(crate) fn on_ws_close(&mut self, code: Option<u16>, reason: &str) {
        let mut state = serde_json::Map::new();
        if let Some(code) = code {
            state.insert("code".into(), json!(code));
        }
        state.insert("reason".into(), json!(reason));
        state.insert("status".into(), json!(self.status().as_str()));
        self.debug(format!("WS disconnected: {}", Value::Object(state)), false);
        let code = code.filter(|c| *c != 0);
        let mut err: Option<String> = match code {
            None | Some(1000) => None,
            Some(c) => Some(format!("{c}: {reason}")),
        };
        let mut reconnect = Reconnect::Auto;
        match code {
            Some(code) => {
                let clean = if code == 1000 { "Clean" } else { "Unclean" };
                self.debug(format!("{clean} WS close: {code}: {reason}"), true);
                let mut drop_session = false;
                match code {
                    4001 => err = Some("Gateway received invalid OP code".into()),
                    4002 => err = Some("Gateway received invalid message".into()),
                    4003 => {
                        err = Some("Not authenticated".into());
                        drop_session = true;
                    }
                    4004 => {
                        err = Some("Authentication failed".into());
                        drop_session = true;
                        reconnect = Reconnect::No;
                        self.error(
                            Arc::new(
                                GatewayError::new("Invalid token: Discord refused it when identifying (4004)").into(),
                            ),
                            true,
                        );
                    }
                    4005 => err = Some("Already authenticated".into()),
                    4006 | 4009 => {
                        err = Some("Invalid session".into());
                        drop_session = true;
                    }
                    4007 => {
                        err = Some(format!("Invalid sequence number: {}", self.st.seq));
                        self.st.seq = 0;
                    }
                    4008 => err = Some("Gateway connection was ratelimited".into()),
                    4010..=4014 => {
                        err = Some(
                            match code {
                                4010 => "Invalid shard key",
                                4011 => "Shard has too many guilds (>2500)",
                                4012 => "Invalid API version",
                                4013 => "Invalid intents specified",
                                _ => "Disallowed intents specified",
                            }
                            .into(),
                        );
                        drop_session = true;
                        reconnect = Reconnect::No;
                    }
                    1006 => err = Some("Connection reset by peer".into()),
                    _ if code != 1000 && !reason.is_empty() => err = Some(format!("{code}: {reason}")),
                    _ => {}
                }
                if drop_session {
                    self.set_session(None);
                    self.st.resume_url = None;
                }
            }
            None => self.debug(format!("WS close: unknown code: {reason}"), true),
        }
        let error = err.map(|message| Error::Gateway(GatewayError { message, code }));
        self.disconnect(reconnect, error);
    }

    /// Eris's `_onWSError`.
    pub(crate) fn on_ws_error(&mut self, error: Error) {
        self.error(Arc::new(error), true);
    }

    /// Eris's `_onWSMessage`.
    pub(crate) fn on_ws_message(&mut self, data: &[u8], binary: bool) {
        let _ = binary;
        #[cfg(feature = "compression")]
        if self.client.options().compress() {
            let Some(inflater) = self.st.zlib.as_mut() else {
                return;
            };
            match inflater.push(data) {
                None => return,
                Some(Err((code, message))) => {
                    self.error(
                        Arc::new(GatewayError::new(format!("zlib error {code}: {message}")).into()),
                        false,
                    );
                    return;
                }
                Some(Ok(inflated)) => {
                    self.parse_and_handle(&inflated);
                    return;
                }
            }
        }
        self.parse_and_handle(data);
    }

    fn parse_and_handle(&mut self, data: &[u8]) {
        let result = serde_json::from_slice::<Value>(data)
            .map_err(Error::from)
            .and_then(|packet| self.on_packet(packet));
        if let Err(e) = result {
            self.error(Arc::new(e), true);
        }
    }

    /// Eris's `_onWSOpen`.
    pub(crate) fn on_ws_open(&mut self) {
        self.set_status(ShardStatus::Handshaking);
        self.emit(Event::Connect {
            shard_id: self.shard.id,
        });
        self.st.last_heartbeat_ack = true;
    }

    /// Asks for the shard manager to note that this shard identified (READY or RESUMED).
    pub(crate) fn ready_packet(&mut self) {
        self.after.push(After::ReadyPacket);
    }
}

/// A command queued in the rate limit buckets: sent at the call of the last bucket.
struct QueuedCommand {
    shard: Weak<ShardInner>,
    op: GatewayOpcode,
    data: Mutex<Option<Value>>,
    calls: AtomicU8,
    wait_for: u8,
}

impl QueuedCommand {
    fn call(&self) {
        if self.calls.fetch_add(1, Ordering::SeqCst) + 1 < self.wait_for {
            return;
        }
        let Some(shard) = self.shard.upgrade() else {
            return;
        };
        let Some(ws) = shard.ws().filter(|ws| ws.ready_state() == OPEN) else {
            return;
        };
        let Some(mut data) = self.data.lock().unwrap_or_else(PoisonError::into_inner).take() else {
            return;
        };
        ws.send(json!({ "op": self.op.value(), "d": data }).to_string());
        if let Some(obj) = data.as_object_mut()
            && obj.get("token").is_some_and(crate::util::json::is_truthy)
        {
            obj.shift_remove("token");
        }
        if let Some(client) = shard.client.get() {
            let event = Arc::new(Event::Debug {
                message: json!({ "op": self.op.value(), "d": data }).to_string(),
                shard_id: Some(shard.id),
            });
            client.emit_shared(Arc::clone(&event));
            shard.notify(ShardEvent::Client(event));
        }
    }
}

impl RawPacket {
    /// The packet of a received payload (an `op` that is not a number reads as `u64::MAX`).
    pub(crate) fn from_value(packet: &Value) -> Self {
        RawPacket {
            op: packet.get("op").and_then(Value::as_u64).unwrap_or(u64::MAX),
            d: packet.get("d").cloned(),
            s: packet.get("s").and_then(Value::as_u64),
            t: packet.get("t").and_then(Value::as_str).map(str::to_string),
        }
    }
}

impl Shard {
    /// A shard of the client, hard-reset (Eris's constructor, public in `index.d.ts`). The
    /// client creates its shards itself ([`Client::connect`](crate::Client::connect)); a shard
    /// made here is not in its shard manager until added to it. Unlike Eris, where only the
    /// shards its manager spawned relay their events, such a shard reports to the client like
    /// the others: its ready, resume and disconnect events reach the client and count toward
    /// its ready state.
    pub fn new(id: u32, client: &Client) -> Self {
        let inner = Arc::new_cyclic(|me| ShardInner {
            id,
            client: client.handle(),
            state: Mutex::new(ShardState::new(client.presence(), client.token())),
            ready: AtomicBool::new(false),
            connecting: AtomicBool::new(false),
            status: AtomicU8::new(ShardStatus::Disconnected.to_u8()),
            session_id: Mutex::new(None),
            ws: Mutex::new(None),
            subscribers: RwLock::new(Vec::new()),
            me: me.clone(),
        });
        let shard = Shard { inner };
        shard.inner.run(|c| c.hard_reset());
        shard
    }

    fn run<R>(&self, f: impl FnOnce(&mut Core<'_>) -> R) -> Result<R> {
        self.inner.run(f).ok_or(Error::ClientDropped)
    }

    fn state<R>(&self, f: impl FnOnce(&ShardState) -> R) -> R {
        f(&self.inner.state.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The events of this shard: the ones it emits for the client, plus its own `ready`,
    /// `resume` and `disconnect` (Eris's `on`, `once` and `off`: drop the receiver to stop).
    pub fn subscribe(&self) -> mpsc::UnboundedReceiver<ShardEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.inner
            .subscribers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(tx);
        rx
    }

    /// The id.
    pub fn id(&self) -> u32 {
        self.inner.id
    }

    /// The connection status.
    pub fn status(&self) -> ShardStatus {
        self.inner.status()
    }

    /// Whether the shard is ready.
    pub fn ready(&self) -> bool {
        self.inner.ready.load(Ordering::SeqCst)
    }

    /// Whether the shard is connecting.
    pub fn connecting(&self) -> bool {
        self.inner.connecting.load(Ordering::SeqCst)
    }

    /// Whether the shard processed READY.
    pub fn pre_ready(&self) -> bool {
        self.state(|s| s.pre_ready)
    }

    /// The session, once identified (Eris's `sessionID`).
    pub fn session_id(&self) -> Option<String> {
        self.inner.session()
    }

    /// The URL to resume the session at (Eris's `resumeURL`).
    pub fn resume_url(&self) -> Option<String> {
        self.state(|s| s.resume_url.clone())
    }

    /// The last sequence number received.
    pub fn seq(&self) -> u64 {
        self.state(|s| s.seq)
    }

    /// Milliseconds between the last heartbeat and its acknowledgement; `None` before the
    /// first one (Eris's `Infinity`).
    pub fn latency(&self) -> Option<i64> {
        self.state(|s| s.latency)
    }

    /// Whether the last heartbeat was acknowledged.
    pub fn last_heartbeat_ack(&self) -> bool {
        self.state(|s| s.last_heartbeat_ack)
    }

    /// When Discord last acknowledged a heartbeat (Unix milliseconds).
    pub fn last_heartbeat_received(&self) -> Option<i64> {
        self.state(|s| s.last_heartbeat_received)
    }

    /// When the last heartbeat was sent (Unix milliseconds).
    pub fn last_heartbeat_sent(&self) -> Option<i64> {
        self.state(|s| s.last_heartbeat_sent)
    }

    /// The Discord servers the connection went through (Eris's `discordServerTrace`).
    pub fn discord_server_trace(&self) -> Option<Value> {
        self.state(|s| s.discord_server_trace.clone())
    }

    /// How many times the shard tried to connect since its last READY.
    pub fn connect_attempts(&self) -> u32 {
        self.state(|s| s.connect_attempts)
    }

    /// How long the next reconnection without session waits, in milliseconds.
    pub fn reconnect_interval(&self) -> u64 {
        self.state(|s| s.reconnect_interval)
    }

    /// The presence this shard sends.
    pub fn presence(&self) -> ClientPresence {
        self.state(|s| s.presence.clone())
    }

    /// Whether a connection timeout is armed (Eris's `connectTimeout`).
    pub fn connect_timeout(&self) -> bool {
        self.state(|s| s.connect_timeout.is_some())
    }

    /// Whether the wait for the next GUILD_CREATE is armed (Eris's `guildCreateTimeout`).
    pub fn guild_create_timeout(&self) -> bool {
        self.state(|s| s.guild_create_timeout.is_some())
    }

    /// The heartbeat period, while heartbeating (Eris's `heartbeatInterval`).
    pub fn heartbeat_interval(&self) -> Option<u64> {
        self.state(|s| s.heartbeat_interval.as_ref().and(s.heartbeat_interval_ms))
    }

    /// The rate limit bucket of every gateway command (120 per minute, 5 kept for heartbeats).
    pub fn global_bucket(&self) -> Arc<Bucket> {
        self.state(|s| Arc::clone(&s.global_bucket))
    }

    /// The rate limit bucket of presence updates (5 per 20 seconds).
    pub fn presence_update_bucket(&self) -> Arc<Bucket> {
        self.state(|s| Arc::clone(&s.presence_update_bucket))
    }

    /// The guilds whose members are being requested for `get_all_users` (Eris's
    /// `getAllUsersCount`).
    pub fn get_all_users_count(&self) -> Vec<GuildId> {
        self.state(|s| s.get_all_users_count.keys().copied().collect())
    }

    /// The guilds waiting to be requested together without intents (Eris's
    /// `getAllUsersQueue`).
    pub fn get_all_users_queue(&self) -> Vec<GuildId> {
        self.state(|s| s.get_all_users_queue.clone())
    }

    /// The size of the batched request being built (Eris's `getAllUsersLength`).
    pub fn get_all_users_length(&self) -> usize {
        self.state(|s| s.get_all_users_length)
    }

    /// The nonces of the pending members requests (Eris's `requestMembersPromise`).
    pub fn request_members_promise(&self) -> Vec<String> {
        self.state(|s| s.request_members.keys().cloned().collect())
    }

    /// The guilds with pending channel info requests, and how many (Eris's
    /// `requestChannelInfoPromise`).
    pub fn request_channel_info_promise(&self) -> HashMap<GuildId, usize> {
        self.state(|s| s.request_channel_info.iter().map(|(g, r)| (*g, r.len())).collect())
    }

    /// The nonces of the pending soundboard requests (Eris's
    /// `requestSoundboardSoundsPromise`).
    pub fn request_soundboard_sounds_promise(&self) -> Vec<String> {
        self.state(|s| s.request_soundboard_sounds.keys().cloned().collect())
    }

    /// Whether a WebSocket is open or opening (Eris's `ws`), and its state.
    pub fn ws(&self) -> Option<u8> {
        self.inner.ws().map(|ws| ws.ready_state())
    }

    /// The client of the shard.
    pub fn client(&self) -> Result<Client> {
        self.inner.client.require()
    }

    /// Connects (Eris's `connect`); an open socket emits `error` with `Existing connection
    /// detected` instead. Needs a tokio runtime.
    pub fn connect(&self) -> Result<()> {
        self.run(|c| c.connect())
    }

    /// Disconnects (Eris's `disconnect`): closes the socket, then reconnects, keeps the session
    /// or forgets it, as `options` says. `error` is emitted as the cause.
    pub fn disconnect(&self, options: DisconnectOptions, error: Option<Error>) -> Result<()> {
        self.run(|c| c.disconnect(options.reconnect, error))
    }

    /// Sets the AFK flag of this shard's presence and sends it (Eris's `editAFK`).
    pub fn edit_afk(&self, afk: bool) -> Result<()> {
        self.run(|c| c.edit_afk(afk))
    }

    /// Sets the status and activities of this shard's presence and sends it (Eris's
    /// `editStatus`): `None` keeps the current value, an empty list removes the activities.
    pub fn edit_status(&self, status: Option<Status>, activities: Option<Vec<ActivityPartial>>) -> Result<()> {
        self.run(|c| c.edit_status(status, activities))
    }

    /// Requests members over the gateway and returns those Discord sends (Eris's
    /// `requestGuildMembers`): every member without query nor ids, the members whose name
    /// starts with the query, or the given ids. Resolves with what arrived when the timeout
    /// runs out.
    pub async fn request_guild_members(
        &self,
        guild_id: GuildId,
        options: RequestGuildMembersOptions,
    ) -> Result<Vec<Arc<Member>>> {
        let rx = self.run(|c| c.request_guild_members(GuildIds::One(guild_id), &options))??;
        Ok(rx.await.unwrap_or_default())
    }

    /// Requests the ephemeral data of a guild's channels (voice status and start time) and
    /// returns it, or an empty list when the timeout runs out (Eris's `requestChannelInfo`).
    pub async fn request_channel_info(
        &self,
        guild_id: GuildId,
        options: GuildChannelInfoOptions,
    ) -> Result<Vec<ChannelInfo>> {
        let rx = self.run(|c| c.request_channel_info(guild_id, &options))?;
        Ok(rx.await.unwrap_or_default())
    }

    /// Requests the soundboard sounds of guilds and returns them per guild once every guild
    /// answered, or what arrived when the timeout runs out (Eris's
    /// `requestGuildSoundboardSounds`).
    pub async fn request_guild_soundboard_sounds(
        &self,
        options: RequestGuildSoundboardSoundsOptions,
    ) -> Result<GuildSoundboardSounds> {
        let rx = self.run(|c| c.request_guild_soundboard_sounds(&options))?;
        Ok(rx.await.unwrap_or_default())
    }

    /// Sends a gateway command through the rate limit buckets (Eris's `sendWS`); `priority`
    /// uses the tokens kept for heartbeats. Nothing is sent unless the socket is open.
    pub fn send_ws(&self, op: GatewayOpcode, data: Value, priority: bool) -> Result<()> {
        self.run(|c| c.send_ws(op, data, priority))
    }

    /// Marks the shard ready once no member request is pending (Eris's `checkReady`).
    pub fn check_ready(&self) -> Result<()> {
        self.run(|c| c.check_ready())
    }

    /// Caches a guild of the gateway (Eris's `createGuild`).
    pub fn create_guild(&self, data: &Value) -> Result<Arc<Guild>> {
        self.run(|c| c.create_guild(data))?
    }

    /// Requests every member of a guild for `get_all_users` (Eris's `getGuildMembers`).
    pub fn get_guild_members(&self, guild_id: GuildId, options: RequestGuildMembersOptions) -> Result<()> {
        self.run(|c| c.get_guild_members(guild_id, options))?
    }

    /// Resets the connection, the session and the rate limits (Eris's `hardReset`).
    pub fn hard_reset(&self) -> Result<()> {
        self.run(|c| c.hard_reset())
    }

    /// Sends a heartbeat; `normal` checks that the previous one was acknowledged (Eris's
    /// `heartbeat`).
    pub fn heartbeat(&self, normal: bool) -> Result<()> {
        self.run(|c| c.heartbeat(normal))
    }

    /// Sends IDENTIFY (Eris's `identify`).
    pub fn identify(&self) -> Result<()> {
        self.run(|c| c.identify())
    }

    /// Opens the WebSocket (Eris's `initializeWS`).
    pub fn initialize_ws(&self) -> Result<()> {
        self.run(|c| c.initialize_ws())
    }

    /// Handles a gateway packet as if it came from the socket (Eris's `onPacket`).
    pub fn on_packet(&self, packet: Value) -> Result<()> {
        self.run(|c| c.on_packet(packet))?
    }

    /// Resets the connection state (Eris's `reset`).
    pub fn reset(&self) -> Result<()> {
        self.run(|c| c.reset())
    }

    /// Restarts the wait for the next GUILD_CREATE (Eris's `restartGuildCreateTimeout`).
    pub fn restart_guild_create_timeout(&self) -> Result<()> {
        self.run(|c| c.restart_guild_create_timeout())
    }

    /// Sends RESUME (Eris's `resume`).
    pub fn resume(&self) -> Result<()> {
        self.run(|c| c.resume())
    }

    /// Sends this shard's presence (Eris's `sendStatusUpdate`).
    pub fn send_status_update(&self) -> Result<()> {
        self.run(|c| c.send_status_update())
    }

    /// Handles a dispatch packet as if it came from the socket (Eris's `wsEvent`).
    pub fn ws_event(&self, mut packet: Value) -> Result<()> {
        let t = packet.get("t").and_then(Value::as_str).unwrap_or("").to_string();
        self.run(|c| c.ws_event(&t, &mut packet))?
    }

    /// Eris's `toJSON` (the token is never included).
    pub fn to_json(&self) -> Value {
        let session = self.session_id();
        let (ready, connecting, status, id) = (self.ready(), self.connecting(), self.status(), self.id());
        let mut out = self.state(|s| {
            json!({
                "connectAttempts": s.connect_attempts,
                "connecting": connecting,
                "discordServerTrace": s.discord_server_trace,
                "getAllUsersCount": s.get_all_users_count.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>(),
                "getAllUsersLength": s.get_all_users_length,
                "getAllUsersQueue": s.get_all_users_queue.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "lastHeartbeatAck": s.last_heartbeat_ack,
                "lastHeartbeatReceived": s.last_heartbeat_received,
                "lastHeartbeatSent": s.last_heartbeat_sent,
                "latency": s.latency,
                "preReady": s.pre_ready,
                "ready": ready,
                "reconnectInterval": s.reconnect_interval,
                "seq": s.seq,
                "sessionID": session,
                "status": status.as_str(),
            })
        });
        // Base.toJSON writes the id and createdAt first when the id is truthy (every shard but 0;
        // createdAt of a small number is the Discord epoch), and skips the trace until a HELLO
        // sets it.
        let mut map = serde_json::Map::new();
        if id != 0 {
            map.insert("id".into(), json!(id));
            map.insert(
                "createdAt".into(),
                json!(crate::structures::base::Base::get_created_at(u64::from(id))),
            );
        }
        if let Some(fields) = out.as_object_mut() {
            for (key, value) in std::mem::take(fields) {
                if !(key == "discordServerTrace" && value.is_null()) {
                    map.insert(key, value);
                }
            }
        }
        Value::Object(map)
    }
}

#[cfg(test)]
mod tests;
