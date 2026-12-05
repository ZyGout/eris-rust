//! Playback of a voice connection (Eris's `play`, `_send`, `pause`, `resume`, `stopPlaying`).

use super::{
    Ctx, FRAME_DURATION, FRAME_SIZE, PlaybackState, SILENCE_FRAME, TimerKind, VoiceConnection, VoiceConnectionEvent,
    now,
};
use crate::error::{Error, Result};
use crate::voice::piper::{AudioSource, PlayOptions};

impl VoiceConnection {
    /// Plays a resource (Eris's `play`): a file path, a URL, a byte stream or Opus packets. A
    /// shared connection, or one that is not ready, refuses; a source the player cannot encode
    /// emits `error` "Unable to encode source".
    pub fn play(&self, source: AudioSource, options: PlayOptions) -> Result<()> {
        if self.inner.shared {
            return Err(Error::Voice("Cannot play stream on shared voice connection".into()));
        }
        if !self.ready() {
            return Err(Error::Voice("Not ready yet".into()));
        }
        let options = options.resolved(super::SAMPLING_RATE, FRAME_DURATION, super::CHANNELS);
        let Some(piper) = self.piper() else {
            return Ok(());
        };
        // The player starts outside the lock: its errors reach hooks at once, and a hook may call
        // back into the connection.
        if !piper.encode(source, &options) {
            self.inner
                .events
                .emit(VoiceConnectionEvent::Error(std::sync::Arc::new(Error::Voice(
                    "Unable to encode source".into(),
                ))));
            return Ok(());
        }
        self.run(|ctx| ctx.start(options));
        Ok(())
    }

    /// Pauses sending audio (Eris's `pause`).
    pub fn pause(&self) {
        self.run(|ctx| ctx.pause());
    }

    /// Resumes sending audio (Eris's `resume`).
    pub fn resume(&self) {
        self.run(|ctx| ctx.resume());
    }

    /// Stops the playback (Eris's `stopPlaying`).
    pub fn stop_playing(&self) {
        self.run(|ctx| ctx.stop_playing());
    }

    /// Sets the volume of the current stream, when it plays with inline volume (Eris's
    /// `setVolume`).
    pub fn set_volume(&self, volume: f64) -> Result<()> {
        match self.piper() {
            Some(piper) => piper.set_volume(volume),
            None => Err(Error::Voice("Cannot set volume on shared voice connection".into())),
        }
    }

    /// Advances the RTP sequence number (shared streams).
    pub(crate) fn increment_sequence(&self) {
        self.run(|ctx| ctx.st.sequence = ctx.st.sequence.wrapping_add(1));
    }

    /// Advances the RTP timestamp (shared streams).
    pub(crate) fn increment_timestamp(&self, samples: u32) {
        self.run(|ctx| ctx.st.timestamp = ctx.st.timestamp.wrapping_add(samples));
    }
}

impl Ctx<'_> {
    /// The rest of Eris's `play`, once the player encodes.
    fn start(&mut self, options: PlayOptions) {
        self.st.ended = false;
        self.st.current = Some(PlaybackState {
            options,
            ..PlaybackState::default()
        });
        self.st.playing = true;
        self.emit(VoiceConnectionEvent::Start);
        // `play` checked readiness before starting the player, outside the lock: a disconnect
        // from another task in between found nothing to stop. Eris's disconnect then comes after
        // the play, and stops it.
        if !self.st.ready {
            self.stop_playing();
            return;
        }
        self.send_next();
    }

    /// Eris's `_send`: the next frame, or a buffering tick, or the end.
    pub(crate) fn send_next(&mut self) {
        let Some(piper) = self.piper() else {
            return;
        };
        if self.st.current.is_none() {
            return;
        }
        if !piper.encoding() && piper.data_packet_count() == 0 {
            self.stop_playing();
            return;
        }
        let current = self.st.current.as_ref().expect("checked");
        let duration = i64::from(current.options.frame_duration.unwrap_or(FRAME_DURATION));
        let frame_size = current.options.frame_size.unwrap_or(FRAME_SIZE);
        let timeout = current.options.voice_data_timeout.unwrap_or(2000);
        let packet = piper.get_data_packet();
        let current = self.st.current.as_mut().expect("checked");
        current.buffer.clone_from(&packet);
        let Some(packet) = packet else {
            #[allow(clippy::cast_precision_loss)]
            let waiting = timeout == -1 || (current.buffering_ticks as f64) < timeout as f64 / (4 * duration) as f64;
            if !waiting {
                self.stop_playing();
                return;
            }
            current.buffering_ticks += 1;
            let first = current.buffering_ticks == 1;
            current.paused_time += 4 * duration;
            if first {
                self.set_speaking(0, 0);
            }
            let advance = u32::try_from(3 * frame_size).unwrap_or(0);
            self.st.timestamp = self.st.timestamp.wrapping_add(advance);
            let delay = u64::try_from(4 * duration).unwrap_or(0);
            self.st.send_timer = Some(self.timer(delay, TimerKind::Send));
            return;
        };
        if current.start_time == 0 {
            current.start_time = now();
        }
        let buffered = current.buffering_ticks > 0;
        current.buffering_ticks = 0;
        if buffered {
            self.set_speaking(1, 0);
        }
        self.send_audio_frame(&packet, frame_size);
        let current = self.st.current.as_mut().expect("still playing");
        current.play_time += duration;
        let due = current.start_time + current.paused_time + current.play_time - now();
        let delay = u64::try_from(due.max(0)).unwrap_or(0);
        self.st.send_timer = Some(self.timer(delay, TimerKind::Send));
    }

    /// Eris's `pause`.
    pub(crate) fn pause(&mut self) {
        self.st.paused = true;
        self.set_speaking(0, 0);
        if let Some(current) = self.st.current.as_mut()
            && current.paused_timestamp == 0
        {
            current.paused_timestamp = now();
        }
        self.st.send_timer = None;
    }

    /// Eris's `resume`.
    pub(crate) fn resume(&mut self) {
        self.st.paused = false;
        if self.st.current.is_some() {
            self.set_speaking(1, 0);
            if let Some(current) = self.st.current.as_mut()
                && current.paused_timestamp != 0
            {
                current.paused_time += now() - current.paused_timestamp;
                current.paused_timestamp = 0;
            }
            self.send_next();
        } else {
            self.set_speaking(0, 0);
        }
    }

    /// Eris's `stopPlaying`; nothing happens before a first playback (Eris emits `end` then).
    pub(crate) fn stop_playing(&mut self) {
        if self.st.ended {
            return;
        }
        self.st.ended = true;
        self.st.send_timer = None;
        self.st.current = None;
        // The player stops (and drops its packets) once the lock is released: the pipeline current
        // now, not one a play on another thread starts meanwhile.
        self.stop_piper = Some(self.piper().map_or(0, |p| p.generation()));
        if self.st.secret.is_some() {
            for _ in 0..5 {
                self.send_audio_frame(&SILENCE_FRAME, FRAME_SIZE);
            }
        }
        self.st.playing = false;
        self.set_speaking(0, 0);
        self.emit(VoiceConnectionEvent::End);
    }
}
