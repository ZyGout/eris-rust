//! `SharedStream`: one audio source played to several voice connections at once (Eris's
//! `SharedStream`).

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use indexmap::IndexMap;
use tokio::task::JoinHandle;

use super::emitter::Emitter;
use super::piper::{AudioSource, Piper, PiperEvent, PlayOptions};
use super::voice_connection::{
    BITRATE, CHANNELS, ConverterCommand, FRAME_DURATION, FRAME_SIZE, PlaybackState, SAMPLING_RATE, VoiceConnection,
    VoiceConnectionEvent, now,
};
use crate::error::{Error, Result};
use crate::id::GuildId;
use crate::util::opus::create_opus;

/// An event of a [`SharedStream`].
#[derive(Debug, Clone)]
pub enum SharedStreamEvent {
    /// The player failed (Eris's `error`), or a source could not be encoded.
    Error(Arc<Error>),
    /// A stream started playing.
    Start,
    /// The stream ended or was stopped.
    End,
}

/// The frame timer: dropping it cancels it.
struct SendTimer {
    id: u64,
    handle: JoinHandle<()>,
}

impl Drop for SendTimer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

struct StreamMember {
    connection: VoiceConnection,
    /// The hook that gives a connection the speaking state once ready.
    ready_hook: Option<u64>,
}

struct StreamState {
    connections: IndexMap<GuildId, StreamMember>,
    ended: bool,
    playing: bool,
    speaking: bool,
    current: Option<PlaybackState>,
    timer: Option<SendTimer>,
    next_timer: u64,
    /// Changes with each play and stop: a tick acts only on the playback it was computed for.
    playback: u64,
    /// The pipeline of the current playback: ending it stops and empties that one only, never
    /// one a `play` started meanwhile on another thread.
    pipeline: Option<u64>,
}

struct StreamInner {
    me: Weak<StreamInner>,
    piper: Piper,
    events: Emitter<SharedStreamEvent>,
    state: Mutex<StreamState>,
    /// The Opus bitrate of the next encoder (Eris's `bitrate`).
    bitrate: Arc<std::sync::atomic::AtomicI32>,
    /// Eris's writable `samplingRate`, `frameDuration` and `channels`: the defaults of the next
    /// playback and of its encoder.
    audio: Arc<StreamAudio>,
}

/// The audio defaults of a stream, read by the encoder factory too.
struct StreamAudio {
    sampling_rate: std::sync::atomic::AtomicU32,
    frame_duration: std::sync::atomic::AtomicU32,
    channels: std::sync::atomic::AtomicUsize,
}

impl StreamAudio {
    fn get(&self) -> (u32, u32, usize) {
        use std::sync::atomic::Ordering::Relaxed;
        (
            self.sampling_rate.load(Relaxed),
            self.frame_duration.load(Relaxed),
            self.channels.load(Relaxed),
        )
    }
}

/// One audio source played to several voice connections at once (Eris's `SharedStream`).
/// Cloning gives a handle to the same stream.
#[derive(Clone)]
pub struct SharedStream {
    inner: Arc<StreamInner>,
}

impl fmt::Debug for SharedStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let st = self.state();
        f.debug_struct("SharedStream")
            .field("connections", &st.connections.keys().collect::<Vec<_>>())
            .field("ended", &st.ended)
            .field("playing", &st.playing)
            .field("speaking", &st.speaking)
            .field("current", &st.current)
            .finish_non_exhaustive()
    }
}

impl Default for SharedStream {
    fn default() -> Self {
        Self::new()
    }
}

/// What a frame tick does once the stream's lock is released.
enum Tick {
    Stop(u64),
    Frame {
        playback: u64,
        delay: u64,
        connections: Vec<VoiceConnection>,
        timestamps: u32,
        speaking: Option<bool>,
        packet: Option<Vec<u8>>,
    },
}

impl SharedStream {
    /// A stream with its own player and Opus encoder (48 kHz stereo, 64 kbit/s), using the
    /// converter of the machine; the player's errors are the stream's.
    pub fn new() -> Self {
        let converter = ConverterCommand::get();
        let bitrate = Arc::new(std::sync::atomic::AtomicI32::new(BITRATE));
        let audio = Arc::new(StreamAudio {
            sampling_rate: std::sync::atomic::AtomicU32::new(SAMPLING_RATE),
            frame_duration: std::sync::atomic::AtomicU32::new(FRAME_DURATION),
            channels: std::sync::atomic::AtomicUsize::new(CHANNELS),
        });
        let (encoder_bitrate, encoder_audio) = (Arc::clone(&bitrate), Arc::clone(&audio));
        let piper = Piper::new(
            converter.cmd.clone(),
            Arc::new(move || {
                let (rate, _, channels) = encoder_audio.get();
                create_opus(
                    rate,
                    channels,
                    encoder_bitrate.load(std::sync::atomic::Ordering::Relaxed),
                )
            }),
        );
        if !converter.libopus {
            piper.set_libopus(false);
        }
        let inner = Arc::new_cyclic(|me| StreamInner {
            me: me.clone(),
            piper,
            bitrate,
            audio,
            events: Emitter::default(),
            state: Mutex::new(StreamState {
                connections: IndexMap::new(),
                ended: true,
                playing: false,
                speaking: false,
                current: None,
                timer: None,
                next_timer: 0,
                playback: 0,
                pipeline: None,
            }),
        });
        let weak = Arc::downgrade(&inner);
        inner.piper.events().on(move |event| {
            if let (PiperEvent::Error(e), Some(stream)) = (event, weak.upgrade()) {
                stream.events.emit(SharedStreamEvent::Error(Arc::clone(e)));
            }
        });
        Self { inner }
    }

    fn state(&self) -> MutexGuard<'_, StreamState> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The events.
    pub fn events(&self) -> &Emitter<SharedStreamEvent> {
        &self.inner.events
    }

    /// A stream of the events.
    pub fn subscribe(&self) -> tokio::sync::mpsc::UnboundedReceiver<Arc<SharedStreamEvent>> {
        self.inner.events.subscribe()
    }

    /// The player.
    pub fn piper(&self) -> &Piper {
        &self.inner.piper
    }

    /// The Opus bitrate of the next playback (Eris's `bitrate`, 64000 by default).
    pub fn bitrate(&self) -> i32 {
        self.inner.bitrate.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Sets the Opus bitrate (Eris's writable `bitrate`): the encoder of the next playback uses
    /// it; -1 is the highest rate and -1000 lets the encoder decide, as in libopus.
    pub fn set_bitrate(&self, bitrate: i32) {
        self.inner.bitrate.store(bitrate, std::sync::atomic::Ordering::Relaxed);
    }

    /// The default sampling rate of the next playback and of its encoder (Eris's
    /// `samplingRate`, 48000).
    pub fn sampling_rate(&self) -> u32 {
        self.inner.audio.get().0
    }

    /// Sets the default sampling rate (Eris's writable `samplingRate`).
    pub fn set_sampling_rate(&self, rate: u32) {
        self.inner
            .audio
            .sampling_rate
            .store(rate, std::sync::atomic::Ordering::Relaxed);
    }

    /// The default frame duration of the next playback, in milliseconds (Eris's `frameDuration`,
    /// 20).
    pub fn frame_duration(&self) -> u32 {
        self.inner.audio.get().1
    }

    /// Sets the default frame duration (Eris's writable `frameDuration`).
    pub fn set_frame_duration(&self, duration: u32) {
        self.inner
            .audio
            .frame_duration
            .store(duration, std::sync::atomic::Ordering::Relaxed);
    }

    /// The channel count of the next playback and of its encoder (Eris's `channels`, 2).
    pub fn channels(&self) -> usize {
        self.inner.audio.get().2
    }

    /// Sets the channel count (Eris's writable `channels`).
    pub fn set_channels(&self, channels: usize) {
        self.inner
            .audio
            .channels
            .store(channels, std::sync::atomic::Ordering::Relaxed);
    }

    /// The connections the stream plays to.
    pub fn voice_connections(&self) -> Vec<VoiceConnection> {
        self.state()
            .connections
            .values()
            .map(|m| m.connection.clone())
            .collect()
    }

    /// Whether the stream ended.
    pub fn ended(&self) -> bool {
        self.state().ended
    }

    /// Whether a stream is playing.
    pub fn playing(&self) -> bool {
        self.state().playing
    }

    /// Whether the stream is speaking.
    pub fn speaking(&self) -> bool {
        self.state().speaking
    }

    /// The current playback.
    pub fn current(&self) -> Option<PlaybackState> {
        self.state().current.clone()
    }

    /// The volume of the inline volume transformer (Eris's `volume`).
    pub fn volume(&self) -> f64 {
        self.inner.piper.volume_level()
    }

    /// Adds a connection (Eris's `add`; a connection of a guild already in the stream is kept):
    /// a ready connection gets the stream's speaking state at once, another one once ready.
    pub fn add(&self, connection: VoiceConnection) -> VoiceConnection {
        let (connection, hooked) = {
            let mut st = self.state();
            let member = st.connections.entry(connection.id()).or_insert(StreamMember {
                connection,
                ready_hook: None,
            });
            (member.connection.clone(), member.ready_hook.is_some())
        };
        if hooked {
            return connection;
        }
        // The hook is registered before readiness is read, so a connection turning ready on its
        // own task in between still gets the speaking state (twice at worst, the same value).
        // It runs once the connection's ready handling is done: the stream's state comes after
        // the connection's own SPEAKING 0, so a stream that plays keeps speaking (Eris sends them
        // in the other order, and its connection ends silent).
        // Weak handles: the hook lives in the connection, which must not keep itself alive.
        let weak = self.inner.me.clone();
        let target = Arc::downgrade(&connection.inner);
        let id = connection.id();
        let hook = connection.events().once(move |event| {
            if !matches!(event, VoiceConnectionEvent::Ready) {
                return false;
            }
            if let Some(inner) = weak.upgrade() {
                let stream = SharedStream { inner };
                // Spent: a later add of this connection, not ready again, hooks anew (Eris
                // registers a once listener on every add).
                if let Some(member) = stream.state().connections.get_mut(&id) {
                    member.ready_hook = None;
                }
                if let Some(target) = target.upgrade() {
                    VoiceConnection { inner: target }.set_speaking(u32::from(stream.speaking()), 0);
                }
            }
            true
        });
        // Stored before readiness is read: the hook, if it fires from now on, clears it.
        if let Some(member) = self.state().connections.get_mut(&id) {
            member.ready_hook = Some(hook);
        }
        if connection.ready() {
            connection.events().off(hook);
            if let Some(member) = self.state().connections.get_mut(&id)
                && member.ready_hook == Some(hook)
            {
                member.ready_hook = None;
            }
            connection.set_speaking(u32::from(self.speaking()), 0);
        }
        connection
    }

    fn unhook(member: StreamMember) {
        if let Some(hook) = member.ready_hook {
            member.connection.events().off(hook);
        }
    }

    /// Removes a connection (Eris's `remove`) and returns it.
    pub fn remove(&self, connection: &VoiceConnection) -> Option<VoiceConnection> {
        let member = self.state().connections.shift_remove(&connection.id())?;
        let connection = member.connection.clone();
        Self::unhook(member);
        Some(connection)
    }

    /// Plays a resource to every connection (Eris's `play`); a source the player cannot encode
    /// emits `error` "Unable to encode source".
    pub fn play(&self, source: AudioSource, options: PlayOptions) {
        let (rate, duration, channels) = self.inner.audio.get();
        let options = options.resolved(rate, duration, channels);
        if !self.inner.piper.encode(source, &options) {
            self.inner.events.emit(SharedStreamEvent::Error(Arc::new(Error::Voice(
                "Unable to encode source".into(),
            ))));
            return;
        }
        {
            let mut st = self.state();
            st.ended = false;
            st.current = Some(PlaybackState {
                options,
                ..PlaybackState::default()
            });
            st.playing = true;
            st.playback += 1;
            st.pipeline = Some(self.inner.piper.generation());
            // A tick of an earlier playback, if one is pending, is cancelled: this one starts
            // its own.
            st.timer = None;
        }
        self.inner.events.emit(SharedStreamEvent::Start);
        self.send_next();
    }

    /// Sets the speaking state of the stream and of every connection, when it changes (Eris's
    /// `setSpeaking`).
    pub fn set_speaking(&self, value: bool) {
        let connections = {
            let mut st = self.state();
            if st.speaking == value {
                return;
            }
            st.speaking = value;
            st.connections
                .values()
                .map(|m| m.connection.clone())
                .collect::<Vec<_>>()
        };
        for connection in connections {
            connection.set_speaking(u32::from(value), 0);
        }
    }

    /// Sets the volume, when the stream plays with inline volume (Eris's `setVolume`).
    pub fn set_volume(&self, volume: f64) -> Result<()> {
        self.inner.piper.set_volume(volume)
    }

    /// Stops the playback (Eris's `stopPlaying`); nothing when it already ended.
    pub fn stop_playing(&self) {
        self.stop_playback(None);
    }

    /// Stops the playback, only if it is still `playback` when one is given (a tick that found
    /// the end must not stop a playback started meanwhile).
    fn stop_playback(&self, playback: Option<u64>) {
        let pipeline = {
            let mut st = self.state();
            if st.ended || playback.is_some_and(|p| p != st.playback) {
                return;
            }
            st.playback += 1;
            st.ended = true;
            st.timer = None;
            st.current = None;
            st.playing = false;
            st.pipeline.take()
        };
        match pipeline {
            Some(generation) => {
                self.inner.piper.stop(None, Some(generation));
                self.inner.piper.reset_packets_of(generation);
            }
            None => {
                self.inner.piper.stop(None, None);
                self.inner.piper.reset_packets();
            }
        }
        self.set_speaking(false);
        self.inner.events.emit(SharedStreamEvent::End);
    }

    /// Eris's `_incrementSequences`: every connection's RTP sequence advances by one.
    pub(crate) fn increment_sequences(connections: &[VoiceConnection]) {
        for connection in connections {
            connection.increment_sequence();
        }
    }

    /// Eris's `_incrementTimestamps`: every connection's RTP timestamp advances.
    pub(crate) fn increment_timestamps(connections: &[VoiceConnection], samples: u32) {
        for connection in connections {
            connection.increment_timestamp(samples);
        }
    }

    fn schedule(&self, st: &mut StreamState, delay: u64) {
        st.next_timer += 1;
        let id = st.next_timer;
        let weak = self.inner.me.clone();
        let deadline = tokio::time::Instant::now() + Duration::from_millis(delay);
        let handle = tokio::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            if let Some(inner) = weak.upgrade() {
                SharedStream { inner }.fire(id);
            }
        });
        st.timer = Some(SendTimer { id, handle });
    }

    fn fire(&self, id: u64) {
        {
            let mut st = self.state();
            if st.timer.as_ref().is_none_or(|t| t.id != id) {
                return;
            }
            // This runs in the timer's task, which completes without awaiting again.
            st.timer = None;
        }
        self.send_next();
    }

    /// Eris's `_send`: advances every connection's counters, then sends the next packet to the
    /// ready connections, waits for data, or ends the playback.
    pub(crate) fn send_next(&self) {
        let piper = &self.inner.piper;
        let tick = {
            let mut st = self.state();
            if st.current.is_none() {
                return;
            }
            let playback = st.playback;
            if !piper.encoding() && piper.data_packet_count() == 0 {
                Tick::Stop(playback)
            } else {
                let connections: Vec<VoiceConnection> = st.connections.values().map(|m| m.connection.clone()).collect();
                let current = st.current.as_mut().expect("checked");
                let duration = i64::from(current.options.frame_duration.unwrap_or(FRAME_DURATION));
                let frame_size = current.options.frame_size.unwrap_or(FRAME_SIZE);
                let timeout = current.options.voice_data_timeout.unwrap_or(2000);
                let mut timestamps = u32::try_from(frame_size).unwrap_or(0);
                let packet = piper.get_data_packet();
                current.buffer.clone_from(&packet);
                let mut speaking = None;
                let mut stop = false;
                let mut wait = None;
                if packet.is_some() {
                    if current.start_time == 0 {
                        current.start_time = now();
                    }
                    if current.buffering_ticks > 0 {
                        current.buffering_ticks = 0;
                        speaking = Some(true);
                    }
                } else {
                    #[allow(clippy::cast_precision_loss)]
                    let waiting =
                        timeout == -1 || (current.buffering_ticks as f64) < timeout as f64 / (4 * duration) as f64;
                    if !waiting {
                        stop = true;
                    } else {
                        current.buffering_ticks += 1;
                        if current.buffering_ticks == 1 {
                            speaking = Some(false);
                        } else {
                            current.paused_time += 4 * duration;
                            timestamps = timestamps.wrapping_add(u32::try_from(3 * frame_size).unwrap_or(0));
                            wait = Some(u64::try_from(4 * duration).unwrap_or(0));
                        }
                    }
                }
                if stop {
                    Self::increment_timestamps(&connections, timestamps);
                    Self::increment_sequences(&connections);
                    Tick::Stop(playback)
                } else {
                    if wait.is_none() {
                        current.play_time += duration;
                    }
                    let delay = wait.unwrap_or_else(|| {
                        let due = current.start_time + current.paused_time + current.play_time - now();
                        u64::try_from(due.max(0)).unwrap_or(0)
                    });
                    Tick::Frame {
                        playback,
                        delay,
                        connections,
                        timestamps,
                        speaking,
                        packet: if wait.is_some() { None } else { packet },
                    }
                }
            }
        };
        match tick {
            Tick::Stop(playback) => self.stop_playback(Some(playback)),
            Tick::Frame {
                playback,
                delay,
                connections,
                timestamps,
                speaking,
                packet,
            } => {
                // A stop (or another play) from another thread since the tick was decided: this
                // playback is over, and its frame is not sent (Eris's stop and tick never meet).
                {
                    let st = self.state();
                    if st.current.is_none() || st.playback != playback {
                        return;
                    }
                }
                // The counters advance on every tick, before the frame is sent.
                Self::increment_timestamps(&connections, timestamps);
                Self::increment_sequences(&connections);
                if let Some(value) = speaking {
                    self.set_speaking(value);
                }
                if let Some(packet) = packet {
                    for connection in connections.iter().filter(|c| c.ready()) {
                        connection.send_frame(&packet);
                    }
                }
                // The next tick is scheduled once this one is done, as Eris's _send schedules
                // itself last: two ticks never overlap. Not for a playback stopped or replaced
                // meanwhile.
                let mut st = self.state();
                if st.current.is_some() && st.playback == playback && st.timer.is_none() {
                    self.schedule(&mut st, delay);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
