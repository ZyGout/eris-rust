//! `VoiceConnection`: a connection to a voice server (Eris's `VoiceConnection`).
//!
//! As the [`Shard`], a connection is a handle whose state sits behind one lock: every entry point
//! (a user call, a message of its voice WebSocket or of its UDP socket, a timer) runs Eris's logic
//! with the lock held, and the events are emitted once it is released. The WebSocket and the UDP
//! socket report with a generation number, so the reports of a socket that was replaced are
//! ignored, as Eris compares its sockets.

mod crypto;
mod dave;
mod gateway;
mod playback;
mod transport;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

use davey::DaveSession;
use indexmap::IndexSet;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

pub use self::crypto::EncryptionMode;
use self::transport::UdpHandle;
use super::emitter::Emitter;
use super::piper::{Piper, PiperEvent, PlayOptions};
use super::voice_data_stream::{VoiceData, VoiceDataStream};
use crate::constants::{GatewayOpcode, VoiceOpcode};
use crate::error::{Error, Result};
use crate::gateway::Shard;
use crate::gateway::connection::WsHandle;
use crate::id::{ChannelId, GuildId, UserId};
use crate::util::opus::{Opus, create_opus};

/// The Opus silence frame, never end-to-end encrypted.
pub(crate) const SILENCE_FRAME: [u8; 3] = [0xF8, 0xFF, 0xFE];

/// An event of a voice connection (Eris's `VoiceEvents`).
#[derive(Debug, Clone)]
pub enum VoiceConnectionEvent {
    /// The voice WebSocket opened.
    Connect,
    /// More information about what happens.
    Debug(String),
    /// Something weird but non-breaking happened.
    Warn(String),
    /// An error; handle it.
    Error(Arc<Error>),
    /// The connection is ready to play and receive.
    Ready,
    /// The session resumed.
    Resumed,
    /// A heartbeat was acknowledged, with the latency in milliseconds.
    Pong(i64),
    /// A user began speaking.
    SpeakingStart(UserId),
    /// A user stopped speaking.
    SpeakingStop(UserId),
    /// Users connected to the voice channel.
    UsersConnect(Vec<UserId>),
    /// A user disconnected from the voice server.
    UserDisconnect(UserId),
    /// The connection disconnected, with the error if any.
    Disconnect(Option<Arc<Error>>),
    /// A playback started.
    Start,
    /// A playback finished.
    End,
    /// The voice gateway sent an unknown opcode.
    Unknown(Value),
    /// The end-to-end encryption of the call changed state: the transition and the DAVE protocol
    /// version after it (0 when the call is no longer end-to-end encrypted).
    DaveTransition {
        /// The transition.
        transition_id: u16,
        /// The protocol version.
        protocol_version: u16,
    },
}

/// Options of a voice connection (Eris's `VoiceConnectionOptions`).
#[derive(Clone, Default)]
pub struct VoiceConnectionOptions {
    /// Whether the connection plays a [`SharedStream`](super::SharedStream) instead of its own
    /// player.
    pub shared: bool,
    /// The shard that sends the voice state updates.
    pub shard: Option<Shard>,
    /// Whether the connection only plays Opus (no decoder for voice receive).
    pub opus_only: bool,
    /// Whether end-to-end encryption (DAVE) is enabled (default `true`).
    pub dave_encryption: Option<bool>,
    /// Consecutive end-to-end decryption failures from one user after which the DAVE session is
    /// recovered, 0 to never recover (default 36).
    pub decryption_failure_tolerance: Option<u32>,
}

impl fmt::Debug for VoiceConnectionOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VoiceConnectionOptions")
            .field("shared", &self.shared)
            .field("shard", &self.shard.as_ref().map(Shard::id))
            .field("opus_only", &self.opus_only)
            .field("dave_encryption", &self.dave_encryption)
            .field("decryption_failure_tolerance", &self.decryption_failure_tolerance)
            .finish()
    }
}

/// What a voice server update gives to connect (Eris's `VoiceConnectData`). Its `Debug` form
/// hides the token.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct VoiceConnectData {
    /// The voice channel.
    pub channel_id: Option<ChannelId>,
    /// The voice server (`host:port`); `None` while Discord allocates one.
    pub endpoint: Option<String>,
    /// The voice token.
    pub token: Option<String>,
    /// The session of the bot's voice state.
    pub session_id: Option<String>,
    /// The bot user.
    pub user_id: Option<UserId>,
}

impl fmt::Debug for VoiceConnectData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VoiceConnectData")
            .field("channel_id", &self.channel_id)
            .field("endpoint", &self.endpoint)
            .field("token", &self.token.as_ref().map(|_| "[REDACTED]"))
            .field("session_id", &self.session_id)
            .field("user_id", &self.user_id)
            .finish()
    }
}

impl VoiceConnectData {
    /// The JSON form, with the token redacted (Eris prints it).
    fn redacted_json(&self) -> String {
        json!({
            "channel_id": self.channel_id,
            "endpoint": self.endpoint,
            "token": self.token.as_ref().map(|_| "[REDACTED]"),
            "session_id": self.session_id,
            "user_id": self.user_id,
        })
        .to_string()
    }
}

/// The state of the current playback (Eris's `current`).
#[derive(Debug, Clone, Default)]
pub struct PlaybackState {
    /// When the first frame was sent (Unix milliseconds, 0 before).
    pub start_time: i64,
    /// How long the stream has played, in milliseconds.
    pub play_time: i64,
    /// When the current pause started, 0 when not paused.
    pub paused_timestamp: i64,
    /// How long the stream has been paused, in milliseconds.
    pub paused_time: i64,
    /// Ticks spent waiting for data.
    pub buffering_ticks: i64,
    /// The options of the stream.
    pub options: PlayOptions,
    /// The last packet sent.
    pub buffer: Option<Vec<u8>>,
}

/// A timer that does nothing once its slot holds another one, and stops when dropped.
pub(crate) struct Timer {
    id: u64,
    handle: JoinHandle<()>,
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl fmt::Debug for Timer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Timer({})", self.id)
    }
}

static IDS: AtomicU64 = AtomicU64::new(1);

/// What a timer does.
#[derive(Debug, Clone)]
pub(crate) enum TimerKind {
    /// The connection timeout.
    Connection,
    /// The IP discovery timeout.
    IpDiscovery,
    /// The heartbeat interval.
    Heartbeat,
    /// Connecting again 500 ms after a close or a replaced socket.
    Retry(VoiceConnectData),
    /// The next playback frame.
    Send,
}

/// The FFmpeg (or avconv) command and whether it encodes Opus (Eris's `converterCommand`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConverterCommand {
    /// The command, `None` when none was found.
    pub cmd: Option<String>,
    /// Whether its encoders include libopus.
    pub libopus: bool,
}

static CONVERTER: OnceLock<Mutex<ConverterCommand>> = OnceLock::new();

impl ConverterCommand {
    /// The command picked for the process (picked on first use).
    pub fn get() -> ConverterCommand {
        let lock = CONVERTER.get_or_init(|| Mutex::new(ConverterCommand::default()));
        let mut current = lock.lock().unwrap_or_else(PoisonError::into_inner);
        if current.cmd.is_none() {
            *current = Self::pick(&["./ffmpeg", "./avconv", "ffmpeg", "avconv"]);
        }
        current.clone()
    }

    /// Eris's `pickCommand`: the first candidate whose encoders include libopus, else the last one
    /// that ran (without libopus), else none.
    pub fn pick(candidates: &[&str]) -> ConverterCommand {
        let mut tentative = None;
        for command in candidates {
            let Ok(output) = std::process::Command::new(command).arg("-encoders").output() else {
                continue;
            };
            if !String::from_utf8_lossy(&output.stdout).contains("libopus") {
                tentative = Some((*command).to_string());
                continue;
            }
            return ConverterCommand {
                cmd: Some((*command).to_string()),
                libopus: true,
            };
        }
        ConverterCommand {
            cmd: tentative,
            libopus: false,
        }
    }
}

/// The state of a connection, behind its lock.
pub(crate) struct VcState {
    pub channel_id: Option<ChannelId>,
    pub paused: bool,
    pub speaking: u32,
    pub sequence: u16,
    pub timestamp: u32,
    pub ssrc_user_map: HashMap<u32, UserId>,
    pub connection_timeout: Option<Timer>,
    pub connecting: bool,
    pub reconnecting: bool,
    pub resuming: bool,
    pub ready: bool,
    pub session_id: Option<String>,
    pub token: Option<String>,
    pub ws_sequence: i64,
    pub dave_protocol_version: u16,
    pub dave_session: Option<DaveSession>,
    pub connected_users: IndexSet<UserId>,
    pub dave_decryption_failures: HashMap<UserId, u32>,
    pub dave_downgraded: bool,
    pub dave_external_sender: Option<Vec<u8>>,
    pub dave_last_decryption: i64,
    pub dave_last_decryption_user: Option<UserId>,
    pub dave_last_recovery: i64,
    pub dave_pending_transitions: HashMap<u16, u16>,
    pub dave_reinitializing: bool,
    pub dave_warned: bool,
    pub ip_discovery_timeout: Option<Timer>,
    pub last_transition_id: Option<u16>,
    pub nonce: u32,
    pub receive_nonce: bool,
    pub receive_socket: Option<u64>,
    pub send_nonce: Option<Vec<u8>>,
    pub user_id: Option<UserId>,
    pub send_header: [u8; 12],
    pub ws: Option<WsHandle>,
    pub ws_generation: u64,
    pub endpoint: Option<String>,
    pub endpoint_host: Option<String>,
    pub udp: Option<UdpHandle>,
    pub udp_generation: u64,
    pub udp_ip: Option<String>,
    pub udp_port: Option<u16>,
    pub ssrc: Option<u32>,
    pub modes: Vec<String>,
    pub mode: Option<EncryptionMode>,
    pub secret: Option<Vec<u8>>,
    pub heartbeat_interval: Option<Timer>,
    pub current: Option<PlaybackState>,
    pub send_timer: Option<Timer>,
    pub playing: bool,
    pub ended: bool,
    pub decoders: HashMap<Option<UserId>, Opus>,
    pub receive_stream_opus: Option<VoiceDataStream>,
    pub receive_stream_pcm: Option<VoiceDataStream>,
    pub retry_timer: Option<Timer>,
    pub connect_data: Option<VoiceConnectData>,
}

pub(crate) struct VcInner {
    pub id: GuildId,
    pub me: Weak<VcInner>,
    pub shard: Option<Shard>,
    pub shared: bool,
    pub opus_only: bool,
    pub dave_enabled: bool,
    pub decryption_failure_tolerance: u32,
    pub piper: Mutex<Option<Piper>>,
    pub state: Mutex<VcState>,
    pub events: Emitter<VoiceConnectionEvent>,
    /// The voice server is reached with `ws://` (tests).
    pub insecure: AtomicBool,
    /// The Opus bitrate of the next encoder (Eris's `bitrate`, read when an encoder is made).
    pub bitrate: Arc<std::sync::atomic::AtomicI32>,
}

/// A connection to a voice server (Eris's `VoiceConnection`). Cloning gives a handle to the same
/// connection.
#[derive(Clone)]
pub struct VoiceConnection {
    pub(crate) inner: Arc<VcInner>,
}

impl PartialEq for VoiceConnection {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

/// The context of an entry point: the state, plus the events to emit and the actions to run
/// once the lock is released.
pub(crate) struct Ctx<'a> {
    pub vc: &'a VcInner,
    pub st: MutexGuard<'a, VcState>,
    pub out: Vec<VoiceConnectionEvent>,
    /// Received voice to deliver to the receive streams.
    pub data: Vec<(VoiceDataStream, VoiceData)>,
    /// The pipeline the player stops once the lock is released (its events reach hooks at
    /// once, and a hook may call back into the connection): the one current when the playback
    /// stopped, so a playback started meanwhile on another thread is left alone.
    pub stop_piper: Option<u64>,
}

impl Ctx<'_> {
    pub fn emit(&mut self, event: VoiceConnectionEvent) {
        self.out.push(event);
    }

    pub fn debug(&mut self, message: impl Into<String>) {
        self.out.push(VoiceConnectionEvent::Debug(message.into()));
    }

    pub fn warn(&mut self, message: impl Into<String>) {
        self.out.push(VoiceConnectionEvent::Warn(message.into()));
    }

    pub fn error(&mut self, error: Error) {
        self.out.push(VoiceConnectionEvent::Error(Arc::new(error)));
    }

    /// A one-shot timer.
    pub fn timer(&self, ms: u64, kind: TimerKind) -> Timer {
        let id = IDS.fetch_add(1, Ordering::Relaxed);
        let weak = self.vc.me.clone();
        let deadline = tokio::time::Instant::now() + Duration::from_millis(ms);
        let handle = tokio::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            if let Some(vc) = weak.upgrade() {
                VoiceConnection { inner: vc }.fire(&kind, id);
            }
        });
        Timer { id, handle }
    }

    /// A repeating timer.
    pub fn interval(&self, ms: u64) -> Timer {
        let id = IDS.fetch_add(1, Ordering::Relaxed);
        let weak = self.vc.me.clone();
        let period = Duration::from_millis(ms.max(1));
        let start = tokio::time::Instant::now() + period;
        let handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval_at(start, period);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                interval.tick().await;
                let Some(vc) = weak.upgrade() else { break };
                if !(VoiceConnection { inner: vc }).fire(&TimerKind::Heartbeat, id) {
                    break;
                }
            }
        });
        Timer { id, handle }
    }

    /// The piper of an unshared connection.
    pub fn piper(&self) -> Option<Piper> {
        self.vc.piper.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Sends a JSON message on the voice WebSocket (Eris's `sendWS`), when it is open; the debug
    /// copy has the token redacted.
    pub fn send_ws(&mut self, op: VoiceOpcode, data: Value) {
        let Some(ws) = self
            .st
            .ws
            .clone()
            .filter(|ws| ws.ready_state() == crate::gateway::connection::OPEN)
        else {
            return;
        };
        let payload = json!({ "op": op.value(), "d": data });
        ws.send(payload.to_string());
        let mut shown = payload;
        if let Some(token) = shown.get_mut("d").and_then(|d| d.get_mut("token")) {
            *token = Value::String("[REDACTED]".into());
        }
        self.debug(shown.to_string());
    }

    /// Sends a binary message on the voice WebSocket (Eris's `sendWSBinary`): the opcode, then
    /// the data.
    pub fn send_ws_binary(&mut self, op: VoiceOpcode, data: &[u8]) {
        let Some(ws) = self
            .st
            .ws
            .clone()
            .filter(|ws| ws.ready_state() == crate::gateway::connection::OPEN)
        else {
            return;
        };
        let mut packet = Vec::with_capacity(data.len() + 1);
        packet.push(u8::try_from(op.value()).unwrap_or(0));
        packet.extend_from_slice(data);
        ws.send_binary(packet);
        self.debug(format!("Sent binary opcode {} ({} bytes)", op.value(), data.len()));
    }

    /// Sends a voice state update on the connection's shard (Eris's `updateVoiceState`).
    pub fn update_voice_state(&mut self, self_mute: bool, self_deaf: bool) {
        if let Some(shard) = &self.vc.shard {
            let _ = shard.send_ws(
                GatewayOpcode::VoiceStateUpdate,
                json!({
                    "guild_id": self.vc.id,
                    "channel_id": self.st.channel_id,
                    "self_mute": self_mute,
                    "self_deaf": self_deaf,
                }),
                false,
            );
        }
    }

    /// Sets the speaking flags and sends them (Eris's `setSpeaking`).
    pub fn set_speaking(&mut self, value: u32, delay: u64) {
        self.st.speaking = value;
        // Before READY the ssrc is undefined in Eris, so the key is left out.
        let mut payload = json!({ "speaking": value, "delay": delay });
        if let Some(ssrc) = self.st.ssrc {
            payload["ssrc"] = json!(ssrc);
        }
        self.send_ws(VoiceOpcode::Speaking, payload);
    }

    /// Eris's `disconnect`.
    pub fn disconnect(&mut self, error: Option<Error>, reconnecting: bool) {
        self.st.connecting = false;
        self.st.reconnecting = reconnecting;
        self.st.resuming = false;
        self.st.ready = false;
        self.st.connection_timeout = None;
        self.st.ip_discovery_timeout = None;
        if reconnecting {
            self.pause();
        } else {
            self.stop_playing();
        }
        self.st.heartbeat_interval = None;
        if !reconnecting {
            self.st.speaking = 0;
            self.st.timestamp = 0;
            self.st.sequence = 0;
            self.close_udp();
            // A final disconnect cancels a pending reconnect (Eris reconnects 500 ms later).
            self.st.retry_timer = None;
        }
        if let Some(ws) = self.st.ws.take() {
            if reconnecting {
                if ws.ready_state() == crate::gateway::connection::OPEN {
                    ws.close(4901, "Eris: reconnect");
                } else {
                    self.debug(format!("Terminating websocket (state: {})", ws.ready_state()));
                    ws.terminate();
                }
            } else {
                ws.close(1000, "Eris: normal");
            }
        }
        if reconnecting {
            if let Some(e) = error {
                self.error(e);
            }
        } else {
            self.st.channel_id = None;
            self.st.session_id = None;
            self.st.token = None;
            self.st.ws_sequence = -1;
            self.st.dave_protocol_version = 0;
            self.st.dave_session = None;
            self.st.connected_users.clear();
            self.st.dave_decryption_failures.clear();
            self.st.dave_external_sender = None;
            self.st.dave_last_decryption = 0;
            self.st.dave_last_decryption_user = None;
            self.st.dave_last_recovery = 0;
            self.st.dave_pending_transitions.clear();
            self.st.last_transition_id = None;
            self.update_voice_state(false, false);
            self.emit(VoiceConnectionEvent::Disconnect(error.map(Arc::new)));
        }
    }

    /// Switches the voice channel (Eris's `switchChannel`).
    pub fn switch_channel(&mut self, channel_id: Option<ChannelId>, reactive: bool) {
        if self.st.channel_id == channel_id {
            return;
        }
        self.st.channel_id = channel_id;
        if reactive {
            if self.st.reconnecting && channel_id.is_none() {
                self.disconnect(None, false);
            }
        } else {
            self.update_voice_state(false, false);
        }
    }
}

/// Now, in Unix milliseconds.
pub(crate) fn now() -> i64 {
    crate::util::latency::now_ms()
}

/// The state of a DAVE session (`VoiceDaveSession` of `index.d.ts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaveSessionState {
    /// Whether frames can be encrypted for the call (the group is formed).
    pub can_encrypt: bool,
    /// The DAVE protocol version of the session.
    pub protocol_version: u16,
    /// Whether the session is ready.
    pub ready: bool,
    /// The voice privacy code, once the group is formed.
    pub voice_privacy_code: Option<String>,
}

impl VoiceConnection {
    /// A connection for a guild (Eris's constructor): 48 kHz stereo, 20 ms frames, 64 kbit/s;
    /// an unshared connection gets its own player, whose errors it emits.
    pub fn new(id: GuildId, options: VoiceConnectionOptions) -> Self {
        let converter = (!options.shared).then(ConverterCommand::get);
        let inner = Arc::new_cyclic(|me| VcInner {
            id,
            me: me.clone(),
            shard: options.shard.clone(),
            shared: options.shared,
            opus_only: options.opus_only,
            dave_enabled: options.dave_encryption != Some(false),
            decryption_failure_tolerance: options.decryption_failure_tolerance.unwrap_or(36),
            piper: Mutex::new(None),
            state: Mutex::new(VcState::new()),
            events: Emitter::default(),
            insecure: AtomicBool::new(false),
            bitrate: Arc::new(std::sync::atomic::AtomicI32::new(BITRATE)),
        });
        if let Some(converter) = converter {
            let bitrate = Arc::clone(&inner.bitrate);
            let piper = Piper::new(
                converter.cmd.clone(),
                Arc::new(move || create_opus(SAMPLING_RATE, CHANNELS, bitrate.load(Ordering::Relaxed))),
            );
            if !converter.libopus {
                piper.set_libopus(false);
            }
            let weak = Arc::downgrade(&inner);
            piper.events().on(move |event| {
                if let (PiperEvent::Error(e), Some(vc)) = (event, weak.upgrade()) {
                    vc.events.emit(VoiceConnectionEvent::Error(Arc::clone(e)));
                }
            });
            *inner.piper.lock().unwrap_or_else(PoisonError::into_inner) = Some(piper);
        }
        Self { inner }
    }

    /// Runs `f` with the state locked, then emits the events it queued.
    pub(crate) fn run<R>(&self, f: impl FnOnce(&mut Ctx<'_>) -> R) -> R {
        let mut ctx = Ctx {
            vc: &self.inner,
            st: self.inner.state.lock().unwrap_or_else(PoisonError::into_inner),
            out: Vec::new(),
            data: Vec::new(),
            stop_piper: None,
        };
        let result = f(&mut ctx);
        let Ctx {
            st,
            out,
            data,
            stop_piper,
            ..
        } = ctx;
        drop(st);
        if let Some(generation) = stop_piper
            && let Some(piper) = self.piper()
        {
            piper.stop(None, Some(generation));
            piper.reset_packets_of(generation);
        }
        for event in out {
            self.inner.events.emit(event);
        }
        for (stream, packet) in data {
            stream.emit(packet);
        }
        result
    }

    /// A timer fired: runs it when it is still the current one; `false` stops an interval.
    pub(crate) fn fire(&self, kind: &TimerKind, id: u64) -> bool {
        self.run(|ctx| {
            let current = |t: &Option<Timer>| t.as_ref().is_some_and(|t| t.id == id);
            match kind {
                TimerKind::Connection => {
                    if current(&ctx.st.connection_timeout) {
                        ctx.st.connection_timeout = None;
                        if ctx.st.connecting {
                            ctx.disconnect(Some(Error::Voice("Voice connection timeout".into())), false);
                        }
                    }
                    false
                }
                TimerKind::IpDiscovery => {
                    if current(&ctx.st.ip_discovery_timeout) {
                        ctx.st.ip_discovery_timeout = None;
                        if ctx.st.udp.is_some() && !ctx.st.ready {
                            ctx.disconnect(Some(Error::Voice("Voice IP discovery timeout".into())), false);
                        }
                    }
                    false
                }
                TimerKind::Heartbeat => {
                    if current(&ctx.st.heartbeat_interval) {
                        ctx.heartbeat();
                        true
                    } else {
                        false
                    }
                }
                TimerKind::Retry(data) => {
                    if current(&ctx.st.retry_timer) {
                        ctx.st.retry_timer = None;
                        if !ctx.st.connecting && !ctx.st.ready {
                            ctx.connect(data.clone());
                        }
                    }
                    false
                }
                TimerKind::Send => {
                    if current(&ctx.st.send_timer) {
                        ctx.st.send_timer = None;
                        ctx.send_next();
                    }
                    false
                }
            }
        })
    }

    /// The events (Eris's `VoiceEvents`).
    pub fn events(&self) -> &Emitter<VoiceConnectionEvent> {
        &self.inner.events
    }

    /// A stream of the events.
    pub fn subscribe(&self) -> tokio::sync::mpsc::UnboundedReceiver<Arc<VoiceConnectionEvent>> {
        self.inner.events.subscribe()
    }

    fn st(&self) -> MutexGuard<'_, VcState> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The guild of the connection (Eris's `id`).
    pub fn id(&self) -> GuildId {
        self.inner.id
    }

    /// The sampling rate (48000).
    pub fn sampling_rate(&self) -> u32 {
        SAMPLING_RATE
    }

    /// The channel count (2).
    pub fn channels(&self) -> usize {
        CHANNELS
    }

    /// The frame duration in milliseconds (20).
    pub fn frame_duration(&self) -> u32 {
        FRAME_DURATION
    }

    /// The frame size in samples per channel (960).
    pub fn frame_size(&self) -> usize {
        FRAME_SIZE
    }

    /// The PCM size of a frame in bytes (3840).
    pub fn pcm_size(&self) -> usize {
        FRAME_SIZE * CHANNELS * 2
    }

    /// The Opus bitrate of the next playback (Eris's `bitrate`, 64000 by default).
    pub fn bitrate(&self) -> i32 {
        self.inner.bitrate.load(Ordering::Relaxed)
    }

    /// Sets the Opus bitrate (Eris's writable `bitrate`): the encoder of the next playback uses
    /// it; -1 is the highest rate and -1000 lets the encoder decide, as in libopus.
    pub fn set_bitrate(&self, bitrate: i32) {
        self.inner.bitrate.store(bitrate, Ordering::Relaxed);
    }

    /// Whether the connection plays a shared stream.
    pub fn shared(&self) -> bool {
        self.inner.shared
    }

    /// The shard of the connection.
    pub fn shard(&self) -> Option<&Shard> {
        self.inner.shard.as_ref()
    }

    /// Whether the connection only plays Opus.
    pub fn opus_only(&self) -> bool {
        self.inner.opus_only
    }

    /// Whether end-to-end encryption (DAVE) is enabled.
    pub fn dave_enabled(&self) -> bool {
        self.inner.dave_enabled
    }

    /// The consecutive decryption failures that trigger a DAVE recovery.
    pub fn decryption_failure_tolerance(&self) -> u32 {
        self.inner.decryption_failure_tolerance
    }

    /// The player, for an unshared connection (Eris's `piper`).
    pub fn piper(&self) -> Option<Piper> {
        self.inner.piper.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The voice channel (Eris's `channelID`).
    pub fn channel_id(&self) -> Option<ChannelId> {
        self.st().channel_id
    }

    /// Whether the connection is connecting.
    pub fn connecting(&self) -> bool {
        self.st().connecting
    }

    /// Whether the connection waits to reconnect.
    pub fn reconnecting(&self) -> bool {
        self.st().reconnecting
    }

    /// Whether the connection is resuming its session.
    pub fn resuming(&self) -> bool {
        self.st().resuming
    }

    /// Whether the connection is ready.
    pub fn ready(&self) -> bool {
        self.st().ready
    }

    /// Whether the playback is paused.
    pub fn paused(&self) -> bool {
        self.st().paused
    }

    /// Whether something is playing.
    pub fn playing(&self) -> bool {
        self.st().playing
    }

    /// Whether the last playback ended.
    pub fn ended(&self) -> bool {
        self.st().ended
    }

    /// The speaking flags sent last.
    pub fn speaking(&self) -> u32 {
        self.st().speaking
    }

    /// The RTP sequence number.
    pub fn sequence(&self) -> u16 {
        self.st().sequence
    }

    /// The RTP timestamp.
    pub fn timestamp(&self) -> u32 {
        self.st().timestamp
    }

    /// The SSRC of the connection, once READY.
    pub fn ssrc(&self) -> Option<u32> {
        self.st().ssrc
    }

    /// The users of the SSRCs seen in SPEAKING messages.
    pub fn ssrc_user_map(&self) -> HashMap<u32, UserId> {
        self.st().ssrc_user_map.clone()
    }

    /// The voice session.
    pub fn session_id(&self) -> Option<String> {
        self.st().session_id.clone()
    }

    /// Whether a voice token is known (the token itself is not exposed).
    pub fn has_token(&self) -> bool {
        self.st().token.is_some()
    }

    /// The sequence number of the last numbered voice gateway message (Eris's `wsSequence`).
    pub fn ws_sequence(&self) -> i64 {
        self.st().ws_sequence
    }

    /// The voice gateway URL.
    pub fn endpoint(&self) -> Option<String> {
        self.st().endpoint.clone()
    }

    /// The transport encryption mode (Eris's `mode`).
    pub fn mode(&self) -> Option<EncryptionMode> {
        self.st().mode
    }

    /// The modes the voice server offered (Eris's `modes`).
    pub fn modes(&self) -> Vec<String> {
        self.st().modes.clone()
    }

    /// Whether the session key is known (Eris's `secret`; the key itself is not exposed).
    pub fn has_secret(&self) -> bool {
        self.st().secret.is_some()
    }

    /// The RTP header template (Eris's `sendHeader`).
    pub fn send_header(&self) -> [u8; 12] {
        self.st().send_header
    }

    /// The address of the voice server's UDP endpoint (Eris's `udpIP` and `udpPort`).
    pub fn udp_address(&self) -> Option<(String, u16)> {
        let st = self.st();
        Some((st.udp_ip.clone()?, st.udp_port?))
    }

    /// Whether a UDP socket is open (Eris's `udpSocket`).
    pub fn has_udp_socket(&self) -> bool {
        self.st().udp.is_some()
    }

    /// Whether a voice WebSocket exists (Eris's `ws`).
    pub fn has_ws(&self) -> bool {
        self.st().ws.is_some()
    }

    /// Whether the heartbeat runs (Eris's `heartbeatInterval`).
    pub fn has_heartbeat(&self) -> bool {
        self.st().heartbeat_interval.is_some()
    }

    /// Whether the connection timeout is armed (Eris's `connectionTimeout`).
    pub fn has_connection_timeout(&self) -> bool {
        self.st().connection_timeout.is_some()
    }

    /// The DAVE protocol version of the call, 0 when it is not end-to-end encrypted.
    pub fn dave_protocol_version(&self) -> u16 {
        self.st().dave_protocol_version
    }

    /// Whether a DAVE session exists (Eris's `daveSession`).
    pub fn has_dave_session(&self) -> bool {
        self.st().dave_session.is_some()
    }

    /// The state of the DAVE session (Eris's `daveSession`, `VoiceDaveSession` of `index.d.ts`),
    /// `None` when the call is not end-to-end encrypted. Until it `can_encrypt`, the frames
    /// sent are dropped.
    pub fn dave_session(&self) -> Option<DaveSessionState> {
        let st = self.st();
        let session = st.dave_session.as_ref()?;
        Some(DaveSessionState {
            can_encrypt: session.can_encrypt(),
            protocol_version: session.protocol_version().get(),
            ready: session.is_ready(),
            voice_privacy_code: session
                .voice_privacy_code()
                .filter(|c| !c.is_empty())
                .map(str::to_string),
        })
    }

    /// The users that decoders exist for (Eris's `opus` map).
    pub fn decoder_users(&self) -> Vec<Option<UserId>> {
        self.st().decoders.keys().copied().collect()
    }

    /// The current playback (Eris's `current`).
    pub fn current(&self) -> Option<PlaybackState> {
        self.st().current.clone()
    }

    /// The Opus receive stream, if any (Eris's `receiveStreamOpus`).
    pub fn receive_stream_opus(&self) -> Option<VoiceDataStream> {
        self.st().receive_stream_opus.clone()
    }

    /// The PCM receive stream, if any (Eris's `receiveStreamPCM`).
    pub fn receive_stream_pcm(&self) -> Option<VoiceDataStream> {
        self.st().receive_stream_pcm.clone()
    }

    /// The voice privacy code of an end-to-end encrypted call, matching the Discord client's.
    pub fn voice_privacy_code(&self) -> Option<String> {
        self.st()
            .dave_session
            .as_ref()
            .and_then(DaveSession::voice_privacy_code)
            .filter(|c| !c.is_empty())
            .map(str::to_string)
    }

    /// The volume of the player (Eris's `volume`); `None` for a shared connection (Eris throws).
    pub fn volume(&self) -> Option<f64> {
        self.piper().map(|p| p.volume_level())
    }

    /// The verification code of a user in the end-to-end encrypted call (Eris's
    /// `getVerificationCode`, which returns a promise). The key derivation (scrypt) is slow: it
    /// runs on a blocking thread, without the connection's lock, so playback and receive go on.
    pub async fn get_verification_code(&self, user_id: UserId) -> Result<String> {
        let fingerprints = {
            let st = self.st();
            let Some(session) = st.dave_session.as_ref() else {
                return Err(Error::Voice("The call is not end-to-end encrypted".into()));
            };
            session
                .get_key_fingerprint_pair(0, user_id.get())
                .map_err(|e| Error::Voice(e.to_string()))?
        };
        tokio::task::spawn_blocking(move || {
            let output =
                davey::pairwise_fingerprints_internal(fingerprints).map_err(|e| Error::Voice(e.to_string()))?;
            davey::generate_displayable_code_internal(&output, 45, 5).map_err(|e| Error::Voice(e.to_string()))
        })
        .await
        .map_err(|e| Error::Voice(e.to_string()))?
    }

    /// Connects with a voice server update (Eris's `connect`).
    pub fn connect(&self, data: VoiceConnectData) {
        self.run(|ctx| ctx.connect(data));
    }

    /// Disconnects (Eris's `disconnect`): with `reconnecting`, the session is kept for a reconnect;
    /// otherwise the bot leaves the channel and `disconnect` is emitted.
    pub fn disconnect(&self, error: Option<Error>, reconnecting: bool) {
        self.run(|ctx| ctx.disconnect(error, reconnecting));
    }

    /// Sends a heartbeat (Eris's `heartbeat`).
    pub fn heartbeat(&self) {
        self.run(|ctx| ctx.heartbeat());
    }

    /// Sends a JSON message on the voice WebSocket (Eris's `sendWS`).
    pub fn send_ws(&self, op: VoiceOpcode, data: Value) {
        self.run(|ctx| ctx.send_ws(op, data));
    }

    /// Sends a binary message on the voice WebSocket (Eris's `sendWSBinary`).
    pub fn send_ws_binary(&self, op: VoiceOpcode, data: &[u8]) {
        self.run(|ctx| ctx.send_ws_binary(op, data));
    }

    /// Sets the speaking flags (Eris's `setSpeaking`; Eris sends a boolean as given, the port
    /// sends the flags).
    pub fn set_speaking(&self, value: u32, delay: u64) {
        self.run(|ctx| ctx.set_speaking(value, delay));
    }

    /// Switches the voice channel of the same guild (Eris's `switchChannel`); `reactive` when
    /// Discord reported the change.
    pub fn switch_channel(&self, channel_id: Option<ChannelId>, reactive: bool) {
        self.run(|ctx| ctx.switch_channel(channel_id, reactive));
    }

    /// Updates the bot's voice state (Eris's `updateVoiceState`).
    pub fn update_voice_state(&self, self_mute: bool, self_deaf: bool) {
        self.run(|ctx| ctx.update_voice_state(self_mute, self_deaf));
    }

    /// Frees the decoders, the player and the receive streams (Eris's `_destroy`).
    pub(crate) fn destroy(&self) {
        let piper = self.inner.piper.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(p) = piper {
            p.reset();
        }
        let mut st = self.st();
        st.decoders.clear();
        st.receive_stream_opus = None;
        st.receive_stream_pcm = None;
    }

    /// Eris's `toJSON`: the public state, never the secret key, the token or the session.
    pub fn to_json(&self) -> Value {
        let volume = self.volume();
        let st = self.st();
        json!({
            "channelID": st.channel_id,
            "connecting": st.connecting,
            "current": st.current.as_ref().map(|c| json!({
                "startTime": c.start_time,
                "playTime": c.play_time,
                "pausedTimestamp": c.paused_timestamp,
                "pausedTime": c.paused_time,
                "bufferingTicks": c.buffering_ticks,
                "options": c.options.to_json(),
                // A Buffer is written by JSON.stringify as { type: "Buffer", data: [...] }.
                "buffer": c.buffer.as_ref().map(|b| json!({ "type": "Buffer", "data": b })),
            })),
            "daveProtocolVersion": st.dave_protocol_version,
            "id": self.inner.id,
            "mode": st.mode.map(EncryptionMode::as_str),
            "paused": st.paused,
            "playing": st.playing,
            "ready": st.ready,
            "volume": volume,
        })
    }

    /// Makes the voice server reachable with `ws://` (the simulated server of the tests).
    #[cfg(test)]
    pub(crate) fn set_insecure(&self) {
        self.inner.insecure.store(true, Ordering::Relaxed);
    }
}

/// `[VoiceConnection <channel id>]`, Eris's `toString`.
impl fmt::Display for VoiceConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.channel_id() {
            Some(c) => write!(f, "[VoiceConnection {c}]"),
            None => f.write_str("[VoiceConnection null]"),
        }
    }
}

/// The public state, without the secret key or the token (Eris's inspection form).
impl fmt::Debug for VoiceConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let st = self.st();
        f.debug_struct("VoiceConnection")
            .field("id", &self.inner.id)
            .field("channel_id", &st.channel_id)
            .field("connecting", &st.connecting)
            .field("ready", &st.ready)
            .field("playing", &st.playing)
            .field("mode", &st.mode)
            .field("dave_protocol_version", &st.dave_protocol_version)
            .finish_non_exhaustive()
    }
}

pub(crate) const SAMPLING_RATE: u32 = 48000;
pub(crate) const CHANNELS: usize = 2;
pub(crate) const FRAME_DURATION: u32 = 20;
pub(crate) const FRAME_SIZE: usize = 960;
pub(crate) const BITRATE: i32 = 64000;

impl VcState {
    fn new() -> Self {
        let mut send_header = [0u8; 12];
        send_header[0] = 0x80;
        send_header[1] = 0x78;
        Self {
            channel_id: None,
            paused: true,
            speaking: 0,
            sequence: 0,
            timestamp: 0,
            ssrc_user_map: HashMap::new(),
            connection_timeout: None,
            connecting: false,
            reconnecting: false,
            resuming: false,
            ready: false,
            session_id: None,
            token: None,
            ws_sequence: -1,
            dave_protocol_version: 0,
            dave_session: None,
            connected_users: IndexSet::new(),
            dave_decryption_failures: HashMap::new(),
            dave_downgraded: false,
            dave_external_sender: None,
            dave_last_decryption: 0,
            dave_last_decryption_user: None,
            dave_last_recovery: 0,
            dave_pending_transitions: HashMap::new(),
            dave_reinitializing: false,
            dave_warned: false,
            ip_discovery_timeout: None,
            last_transition_id: None,
            nonce: 0,
            receive_nonce: false,
            receive_socket: None,
            send_nonce: None,
            user_id: None,
            send_header,
            ws: None,
            ws_generation: 0,
            endpoint: None,
            endpoint_host: None,
            udp: None,
            udp_generation: 0,
            udp_ip: None,
            udp_port: None,
            ssrc: None,
            modes: Vec::new(),
            mode: None,
            secret: None,
            heartbeat_interval: None,
            current: None,
            send_timer: None,
            playing: false,
            ended: true,
            decoders: HashMap::new(),
            receive_stream_opus: None,
            receive_stream_pcm: None,
            retry_timer: None,
            connect_data: None,
        }
    }
}

/// The users DAVE recognises: the connected users and the bot (Eris's `_recognizedUsers`).
pub(crate) fn recognized_users(st: &VcState) -> Vec<u64> {
    let mut users: Vec<u64> = st.connected_users.iter().map(|u| u.get()).collect();
    if let Some(me) = st.user_id {
        users.push(me.get());
    }
    users
}
