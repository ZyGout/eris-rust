//! `Piper`: turns an audio source into a queue of Opus packets (Eris's `Piper`).
//!
//! A pipeline is a task that reads the source (a file, a URL, a byte stream, or the output of an
//! FFmpeg converter), runs the chunks through the transformers and queues the Opus packets they
//! push. The last transformer holds its steps while the queue is full (Eris's `manualCB`), so the
//! source is read as fast as the packets are played.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use http_body_util::BodyExt;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;

use super::emitter::Emitter;
use super::streams::{
    BaseTransformer, ConverterOptions, DcaOpusTransformer, OggOpusTransformer, OpusFactory, PcmOpusOptions,
    PcmOpusTransformer, Step, TransformOutput, Transformer, TransformerOptions, VolumeTransformer, WebmOpusTransformer,
    ffmpeg::{ffmpeg_ogg_args, ffmpeg_pcm_args},
    ffmpeg_duplex::{FfmpegDuplex, FfmpegOptions},
    volume::check_volume,
};
use crate::error::{Error, Result};
use crate::rest::HttpAgent;
use crate::util::opus::Opus;

/// The format of a resource (Eris's `format` option).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioFormat {
    /// DCA (DCA0 or DCA1).
    Dca,
    /// Ogg Opus.
    Ogg,
    /// WebM Opus.
    Webm,
    /// 16-bit stereo PCM.
    Pcm,
    /// A stream of Opus packets.
    OpusPackets,
    /// Any other value, which Eris refuses with `Unrecognized format`.
    Unknown(String),
}

/// What to play (Eris's `resource`): a file path or URL, a byte stream, or Opus packets.
pub enum AudioSource {
    /// A file path, or an `http://` or `https://` URL.
    Resource(String),
    /// A byte stream.
    Reader(Box<dyn AsyncRead + Send + Unpin>),
    /// Opus packets, one per item (format [`AudioFormat::OpusPackets`]).
    Packets(mpsc::Receiver<Vec<u8>>),
}

impl fmt::Debug for AudioSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resource(r) => f.debug_tuple("Resource").field(r).finish(),
            Self::Reader(_) => f.write_str("Reader"),
            Self::Packets(_) => f.write_str("Packets"),
        }
    }
}

impl From<&str> for AudioSource {
    fn from(s: &str) -> Self {
        Self::Resource(s.to_string())
    }
}

impl From<String> for AudioSource {
    fn from(s: String) -> Self {
        Self::Resource(s)
    }
}

/// Options of a playback (Eris's `play` options); `play` fills the defaults that are left
/// `None` from the connection or stream (20 ms frames at 48 kHz, 2000 ms of voice data timeout).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayOptions {
    /// FFmpeg arguments after `-i`.
    pub encoder_args: Vec<String>,
    /// The format of the resource; `None` lets FFmpeg detect it.
    pub format: Option<AudioFormat>,
    /// The Opus frame duration of the resource, in milliseconds (default 20).
    pub frame_duration: Option<u32>,
    /// The Opus frame size, in samples per channel (default: sampling rate x duration).
    pub frame_size: Option<usize>,
    /// Whether the volume can change during playback (costs CPU).
    pub inline_volume: bool,
    /// FFmpeg arguments before `-i`.
    pub input_args: Vec<String>,
    /// The PCM frame size in bytes for the `pcm` format (default: frame size x 2 x channels).
    pub pcm_size: Option<usize>,
    /// The sampling rate of the resource (default 48000).
    pub sampling_rate: Option<u32>,
    /// How long to wait for data before stopping, in milliseconds; -1 waits forever (default
    /// 2000).
    pub voice_data_timeout: Option<i64>,
}

impl AudioFormat {
    /// Eris's name of the format (`"dca"`, `"ogg"`, `"webm"`, `"pcm"`, `"opusPackets"`).
    pub fn as_str(&self) -> &str {
        match self {
            Self::Dca => "dca",
            Self::Ogg => "ogg",
            Self::Webm => "webm",
            Self::Pcm => "pcm",
            Self::OpusPackets => "opusPackets",
            Self::Unknown(name) => name,
        }
    }
}

impl PlayOptions {
    /// Eris's `current.options` in a connection's JSON form.
    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "format": self.format.as_ref().map(AudioFormat::as_str),
            "voiceDataTimeout": self.voice_data_timeout,
            "inlineVolume": self.inline_volume,
            "inputArgs": self.input_args,
            "encoderArgs": self.encoder_args,
            "samplingRate": self.sampling_rate,
            "frameDuration": self.frame_duration,
            "frameSize": self.frame_size,
            "pcmSize": self.pcm_size,
        })
    }

    /// The options with Eris's defaults for a sampling rate, frame duration and channel count.
    pub(crate) fn resolved(mut self, sampling_rate: u32, frame_duration: u32, channels: usize) -> Self {
        self.voice_data_timeout = Some(self.voice_data_timeout.unwrap_or(2000));
        let rate = self.sampling_rate.filter(|r| *r != 0).unwrap_or(sampling_rate);
        self.sampling_rate = Some(rate);
        let duration = self.frame_duration.filter(|d| *d != 0).unwrap_or(frame_duration);
        self.frame_duration = Some(duration);
        let frame_size = self
            .frame_size
            .filter(|s| *s != 0)
            .unwrap_or((rate as usize).saturating_mul(duration as usize) / 1000);
        self.frame_size = Some(frame_size);
        // Saturates: a size this large is refused by `encode`, as Node refuses such a Buffer.
        self.pcm_size = Some(
            self.pcm_size
                .filter(|s| *s != 0)
                .unwrap_or(frame_size.saturating_mul(2).saturating_mul(channels)),
        );
        self
    }
}

/// The largest buffer Node allocates (`buffer.constants.MAX_LENGTH` on 32-bit builds, 2^31 - 1),
/// past which a frame size is refused.
const MAX_PCM_SIZE: usize = (1 << 31) - 1;

/// An event of a [`Piper`].
#[derive(Debug, Clone)]
pub enum PiperEvent {
    /// A pipeline failed, or a playback could not start.
    Error(Arc<Error>),
    /// Encoding started.
    Start,
    /// Encoding stopped.
    Stop,
}

/// The volume transformer of an inline volume pipeline, shared with the [`Piper`] so the volume
/// changes while it plays.
#[derive(Debug, Clone)]
struct SharedVolume {
    transformer: Arc<Mutex<VolumeTransformer>>,
    base: BaseTransformer,
}

impl SharedVolume {
    fn new(transformer: VolumeTransformer) -> Self {
        let base = transformer.base().clone();
        Self {
            transformer: Arc::new(Mutex::new(transformer)),
            base,
        }
    }
}

impl Transformer for SharedVolume {
    fn base(&self) -> &BaseTransformer {
        &self.base
    }

    fn transform(&mut self, chunk: &[u8], out: &mut TransformOutput) -> Result<Step> {
        self.transformer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .transform(chunk, out)
    }
}

/// The running pipeline.
struct Pipeline {
    generation: u64,
    task: Option<AbortHandle>,
    /// The last transformer, which holds its steps (Eris's `_endStream`).
    end_stream: Option<BaseTransformer>,
}

struct PiperState {
    data_packets: VecDeque<Vec<u8>>,
    data_packet_max: usize,
    data_packet_min: usize,
    encoding: bool,
    libopus: bool,
    opus: Option<Opus>,
    volume_level: f64,
    volume: Option<Arc<Mutex<VolumeTransformer>>>,
    pipeline: Option<Pipeline>,
    generation: u64,
    /// An encode is building its pipeline: Eris checks and installs in one synchronous call,
    /// so a second encode meanwhile is refused too.
    starting: bool,
}

struct PiperInner {
    state: Mutex<PiperState>,
    events: Emitter<PiperEvent>,
    converter_command: Option<String>,
    opus_factory: OpusFactory,
}

/// The last handle dropped while playing: the pipeline task stops (and its converter with it),
/// as nothing would read its packets anymore.
impl Drop for PiperInner {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(PoisonError::into_inner);
        if let Some(Pipeline { task: Some(task), .. }) = state.pipeline.take() {
            task.abort();
        }
    }
}

/// The audio pipeline of a voice connection or a shared stream (Eris's `Piper`). Cloning gives
/// a handle to the same pipeline.
#[derive(Clone)]
pub struct Piper(Arc<PiperInner>);

impl fmt::Debug for Piper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.state();
        f.debug_struct("Piper")
            .field("converter_command", &self.0.converter_command)
            .field("data_packet_count", &s.data_packets.len())
            .field("encoding", &s.encoding)
            .field("libopus", &s.libopus)
            .field("volume_level", &s.volume_level)
            .finish_non_exhaustive()
    }
}

/// What the pipeline reads.
enum Input {
    /// Bytes (a file, a URL, a stream, or the output of the converter).
    Bytes(ByteInput),
    /// Opus packets.
    Packets(mpsc::Receiver<Vec<u8>>),
}

enum ByteInput {
    File(String),
    Url(String),
    Reader(Box<dyn AsyncRead + Send + Unpin>),
    /// An FFmpeg converter, with its arguments and what feeds its stdin (nothing when FFmpeg
    /// reads the resource itself).
    Converter {
        command: String,
        args: Vec<String>,
        feed: Option<Box<ByteInput>>,
    },
}

impl Piper {
    /// A pipeline with a converter command (FFmpeg or avconv, `None` when none was found) and an
    /// Opus codec factory: no stream, an empty queue (marks 30 and 15), not encoding, volume 1.
    pub fn new(converter_command: Option<String>, opus_factory: OpusFactory) -> Self {
        Self(Arc::new(PiperInner {
            state: Mutex::new(PiperState {
                data_packets: VecDeque::new(),
                data_packet_max: 30,
                data_packet_min: 15,
                encoding: false,
                libopus: true,
                opus: None,
                volume_level: 1.0,
                volume: None,
                pipeline: None,
                generation: 0,
                starting: false,
            }),
            events: Emitter::default(),
            converter_command,
            opus_factory,
        }))
    }

    fn state(&self) -> MutexGuard<'_, PiperState> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The events (Eris's `error`, `start` and `stop`).
    pub fn events(&self) -> &Emitter<PiperEvent> {
        &self.0.events
    }

    fn error(&self, error: Error) {
        self.0.events.emit(PiperEvent::Error(Arc::new(error)));
    }

    /// The converter command (Eris's `converterCommand`).
    pub fn converter_command(&self) -> Option<&str> {
        self.0.converter_command.as_deref()
    }

    /// The Opus codec factory (Eris's `opusFactory`).
    pub fn opus_factory(&self) -> &OpusFactory {
        &self.0.opus_factory
    }

    /// The number of queued Opus packets (Eris's `dataPacketCount`).
    pub fn data_packet_count(&self) -> usize {
        self.state().data_packets.len()
    }

    /// Whether a pipeline runs (Eris's `encoding`).
    pub fn encoding(&self) -> bool {
        self.state().encoding
    }

    /// Whether the converter can encode Opus itself (Eris's `libopus`).
    pub fn libopus(&self) -> bool {
        self.state().libopus
    }

    /// Sets whether the converter can encode Opus.
    pub fn set_libopus(&self, libopus: bool) {
        self.state().libopus = libopus;
    }

    /// Eris's `opus`: the codec of its retransform branch, which is never used, so `None`
    /// until [`Piper::reset_packets`] (Eris never creates it either).
    pub fn has_opus(&self) -> bool {
        self.state().opus.is_some()
    }

    /// The inline volume (Eris's `volumeLevel`).
    pub fn volume_level(&self) -> f64 {
        self.state().volume_level
    }

    /// The queue marks (high, low).
    pub fn data_packet_marks(&self) -> (usize, usize) {
        let s = self.state();
        (s.data_packet_max, s.data_packet_min)
    }

    /// Queues an Opus packet from the end of the pipeline (Eris's `addDataPacket`). Below the
    /// high mark, the held step of the last transformer is released on the next tick.
    pub fn add_data_packet(&self, packet: Vec<u8>) {
        self.add_packet_of(None, packet);
    }

    /// Queues a packet of the pipeline `generation`: a pipeline stopped or replaced meanwhile
    /// (still running on another thread) adds nothing (Eris detaches its end stream at once).
    fn add_packet_of(&self, generation: Option<u64>, packet: Vec<u8>) {
        let release = {
            let mut s = self.state();
            if !s.encoding {
                return;
            }
            if let Some(g) = generation
                && s.pipeline.as_ref().is_none_or(|p| p.generation != g)
            {
                return;
            }
            s.data_packets.push_back(packet);
            let below = s.data_packets.len() < s.data_packet_max;
            s.pipeline
                .as_ref()
                .and_then(|p| p.end_stream.clone())
                .filter(|end| below && end.manual_cb())
        };
        if let Some(end) = release {
            tokio::spawn(async move {
                if end.manual_cb() {
                    end.transform_cb();
                }
            });
        }
    }

    /// Takes the next Opus packet (Eris's `getDataPacket`); below the low mark, the held step is
    /// released so the pipeline produces more.
    pub fn get_data_packet(&self) -> Option<Vec<u8>> {
        let (packet, release) = {
            let mut s = self.state();
            let below = s.data_packets.len() < s.data_packet_min;
            let release = s
                .pipeline
                .as_ref()
                .and_then(|p| p.end_stream.clone())
                .filter(|end| below && end.manual_cb());
            (s.data_packets.pop_front(), release)
        };
        if let Some(end) = release {
            end.transform_cb();
        }
        packet
    }

    /// Tears the pipeline down (Eris's `reset`): the task stops, the converter is killed, and
    /// there is no end stream and no volume transformer anymore.
    pub fn reset(&self) {
        let pipeline = {
            let mut s = self.state();
            s.volume = None;
            s.pipeline.take()
        };
        if let Some(Pipeline { task: Some(task), .. }) = pipeline {
            task.abort();
        }
    }

    /// Drops the queued packets and the Opus codec (Eris's `resetPackets`).
    pub fn reset_packets(&self) {
        let mut s = self.state();
        s.opus = None;
        s.data_packets.clear();
    }

    /// The number of the latest pipeline (0 before the first).
    pub(crate) fn generation(&self) -> u64 {
        self.state().generation
    }

    /// Drops the queued packets, unless a pipeline newer than `generation` started (its packets
    /// stay).
    pub(crate) fn reset_packets_of(&self, generation: u64) {
        let mut s = self.state();
        if s.generation == generation {
            s.opus = None;
            s.data_packets.clear();
        }
    }

    /// Sets the inline volume (Eris's `setVolume`): kept for the next pipeline and applied to a
    /// running volume transformer. An invalid level is refused at once.
    pub fn set_volume(&self, volume: f64) -> Result<()> {
        check_volume(volume)?;
        let transformer = {
            let mut s = self.state();
            s.volume_level = volume;
            s.volume.clone()
        };
        if let Some(t) = transformer {
            t.lock().unwrap_or_else(PoisonError::into_inner).set_volume(volume)?;
        }
        Ok(())
    }

    /// Stops the pipeline (Eris's `stop`), with an error to report. `generation` is the pipeline
    /// that asks (Eris's `source`): an older pipeline's end is ignored.
    pub fn stop(&self, error: Option<Error>, generation: Option<u64>) {
        if let Some(g) = generation
            && self.state().pipeline.as_ref().is_none_or(|p| p.generation != g)
        {
            return;
        }
        if let Some(e) = error {
            self.error(e);
        }
        // Checked again with the teardown, in one lock: a pipeline started meanwhile (from the
        // error's listeners or another thread) is not torn down for the old one's end.
        let (pipeline, stopped) = {
            let mut s = self.state();
            match &s.pipeline {
                None => return,
                Some(p) if generation.is_some_and(|g| g != p.generation) => return,
                Some(_) => {}
            }
            s.volume = None;
            let pipeline = s.pipeline.take();
            (pipeline, std::mem::replace(&mut s.encoding, false))
        };
        if let Some(Pipeline { task: Some(task), .. }) = pipeline {
            task.abort();
        }
        if stopped {
            self.0.events.emit(PiperEvent::Stop);
        }
    }

    /// Builds the pipeline for a source and starts encoding (Eris's `encode`); `false` (with an
    /// `error` event) when it cannot start.
    pub fn encode(&self, source: AudioSource, options: &PlayOptions) -> bool {
        {
            let mut s = self.state();
            if s.encoding || s.pipeline.is_some() || s.starting {
                drop(s);
                self.error(Error::Voice("Already encoding".to_string()));
                return false;
            }
            s.starting = true;
        }
        // The slot is released whatever way this returns.
        struct Starting<'a>(&'a Piper);
        impl Drop for Starting<'_> {
            fn drop(&mut self) {
                self.0.state().starting = false;
            }
        }
        let _starting = Starting(self);
        let fail = |piper: &Piper, message: &str| {
            piper.error(Error::Voice(message.to_string()));
            piper.reset();
            false
        };
        // A frame larger than Node allows a Buffer (Eris's allocation throws a RangeError).
        if options.pcm_size.is_some_and(|s| s > MAX_PCM_SIZE) || options.frame_size.is_some_and(|s| s > MAX_PCM_SIZE) {
            return fail(self, "Invalid frame size: larger than a buffer may be");
        }
        let format = options.format.clone();
        let raw_format = matches!(
            format,
            Some(AudioFormat::Dca | AudioFormat::Ogg | AudioFormat::Webm | AudioFormat::Pcm)
        );
        // The resource: read by the pipeline, or handed to the converter.
        let mut resource: Option<String> = None;
        let input = match source {
            AudioSource::Resource(_) | AudioSource::Reader(_) if format == Some(AudioFormat::OpusPackets) => {
                return fail(self, "Invalid source type");
            }
            AudioSource::Packets(_) if format != Some(AudioFormat::OpusPackets) => {
                return fail(self, "Invalid source type");
            }
            AudioSource::Packets(rx) => Some(Input::Packets(rx)),
            AudioSource::Resource(r) if raw_format => {
                if r.starts_with("http://") || r.starts_with("https://") {
                    Some(Input::Bytes(ByteInput::Url(r)))
                } else {
                    if let Err(e) = std::fs::metadata(&r) {
                        let message = if e.kind() == std::io::ErrorKind::NotFound {
                            "That file does not exist."
                        } else {
                            "An error occured trying to access that file."
                        };
                        return fail(self, message);
                    }
                    Some(Input::Bytes(ByteInput::File(r)))
                }
            }
            AudioSource::Resource(r) => {
                resource = Some(r);
                None
            }
            AudioSource::Reader(reader) => Some(Input::Bytes(ByteInput::Reader(reader))),
        };
        let (volume_level, libopus) = {
            let mut s = self.state();
            s.data_packet_max = 30;
            s.data_packet_min = 15;
            (s.volume_level, s.libopus)
        };
        let converter = |pcm: bool, input: Option<Input>, resource: Option<String>| -> Option<Result<ByteInput>> {
            let command = self.0.converter_command.clone()?;
            let options = ConverterOptions {
                command: Some(command.clone()),
                input: resource,
                input_args: options.input_args.clone(),
                encoder_args: options.encoder_args.clone(),
                format: (format == Some(AudioFormat::Pcm)).then(|| "pcm".to_string()),
                frame_duration: options.frame_duration,
                sampling_rate: None,
            };
            let args = if pcm {
                ffmpeg_pcm_args(&options)
            } else {
                ffmpeg_ogg_args(&options)
            };
            let feed = match input {
                Some(Input::Bytes(b)) => Some(Box::new(b)),
                _ => None,
            };
            Some(args.map(|(command, args)| ByteInput::Converter { command, args, feed }))
        };
        let pcm_encoder = || {
            PcmOpusTransformer::new(PcmOpusOptions {
                opus_factory: Arc::clone(&self.0.opus_factory),
                frame_size: options.frame_size,
                pcm_size: options.pcm_size,
                stream: TransformerOptions::default(),
            })
        };
        let no_converter = "FFmpeg/avconv was not found on this system. Playback of this audio format is impossible";
        let mut volume = None;
        let (input, chain): (Input, Vec<Box<dyn Transformer>>) = match &format {
            Some(AudioFormat::OpusPackets) => (input.expect("packets"), Vec::new()),
            Some(AudioFormat::Dca) => (input.expect("bytes"), vec![Box::new(DcaOpusTransformer::default())]),
            Some(AudioFormat::Ogg) => (input.expect("bytes"), vec![Box::new(OggOpusTransformer::default())]),
            Some(AudioFormat::Webm) => (input.expect("bytes"), vec![Box::new(WebmOpusTransformer::default())]),
            None | Some(AudioFormat::Pcm) => {
                // The Opus encoder is made only for the paths that encode PCM here (Eris builds
                // the PCMOpusTransformer only there; the libopus path never calls the factory).
                let encoder = || match pcm_encoder() {
                    Ok(e) => Some(e),
                    Err(e) => {
                        self.error(e);
                        self.reset();
                        None
                    }
                };
                if options.inline_volume {
                    let input = if format.is_none() {
                        match converter(true, input, resource) {
                            None => return fail(self, no_converter),
                            Some(Err(e)) => {
                                self.error(e);
                                return false;
                            }
                            Some(Ok(c)) => Input::Bytes(c),
                        }
                    } else {
                        input.expect("bytes")
                    };
                    let mut transformer = VolumeTransformer::default();
                    if let Err(e) = transformer.set_volume(volume_level) {
                        self.error(e);
                        return false;
                    }
                    let Some(encoder) = encoder() else { return false };
                    let shared = SharedVolume::new(transformer);
                    volume = Some(Arc::clone(&shared.transformer));
                    let mut s = self.state();
                    s.data_packet_max = 1;
                    s.data_packet_min = 4;
                    drop(s);
                    (input, vec![Box::new(shared), Box::new(encoder)])
                } else if libopus {
                    match converter(false, input, resource) {
                        None => return fail(self, no_converter),
                        Some(Err(e)) => {
                            self.error(e);
                            return false;
                        }
                        Some(Ok(c)) => (Input::Bytes(c), vec![Box::new(OggOpusTransformer::default())]),
                    }
                } else if format == Some(AudioFormat::Pcm)
                    && options.input_args.is_empty()
                    && options.encoder_args.is_empty()
                {
                    // Raw PCM without converter arguments is encoded here: Eris passes it
                    // through FFmpeg without its input format, which FFmpeg cannot probe.
                    let Some(encoder) = encoder() else { return false };
                    (input.expect("bytes"), vec![Box::new(encoder)])
                } else {
                    // With input or encoder arguments (to resample or filter the PCM), FFmpeg
                    // runs with them, as in Eris.
                    let Some(encoder) = encoder() else { return false };
                    match converter(true, input, resource) {
                        None => return fail(self, no_converter),
                        Some(Err(e)) => {
                            self.error(e);
                            return false;
                        }
                        Some(Ok(c)) => (Input::Bytes(c), vec![Box::new(encoder)]),
                    }
                }
            }
            Some(AudioFormat::Unknown(_)) => return fail(self, "Unrecognized format"),
        };
        let end_stream = chain.last().map(|t| t.base().clone());
        if let Some(end) = &end_stream {
            end.set_manual_cb(true);
        }
        let generation = {
            let mut s = self.state();
            s.generation += 1;
            s.volume = volume;
            s.pipeline = Some(Pipeline {
                generation: s.generation,
                task: None,
                end_stream: end_stream.clone(),
            });
            s.encoding = true;
            s.generation
        };
        // Start comes first, as Eris emits it inside encode, before any end of the pipeline.
        self.0.events.emit(PiperEvent::Start);
        let weak = Arc::downgrade(&self.0);
        let mut s = self.state();
        // A listener of Start may have stopped it already: then nothing runs.
        if let Some(p) = s.pipeline.as_mut().filter(|p| p.generation == generation) {
            p.task = Some(tokio::spawn(drive(weak, generation, input, chain, end_stream)).abort_handle());
        }
        true
    }
}

/// The pipeline task.
async fn drive(
    piper: Weak<PiperInner>,
    generation: u64,
    input: Input,
    mut chain: Vec<Box<dyn Transformer>>,
    end_stream: Option<BaseTransformer>,
) {
    let handle = || piper.upgrade().map(Piper);
    let outcome = match input {
        Input::Packets(mut rx) => {
            while let Some(packet) = rx.recv().await {
                let Some(p) = handle() else { return };
                p.add_packet_of(Some(generation), packet);
            }
            Ok(())
        }
        Input::Bytes(bytes) => run_bytes(&handle, generation, bytes, &mut chain, end_stream.as_ref()).await,
    };
    if let Some(p) = handle() {
        p.stop(outcome.err(), Some(generation));
    }
}

/// A task aborted when dropped.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The error of the converter's source, once it fails; pending while it feeds or after it ended
/// well.
async fn source_error(failed: &mut Option<oneshot::Receiver<std::io::Error>>) -> std::io::Error {
    if let Some(rx) = failed.as_mut() {
        match rx.await {
            Ok(e) => return e,
            Err(_) => *failed = None,
        }
    }
    std::future::pending().await
}

/// Reads a byte input through the transformers until its end.
async fn run_bytes(
    handle: &impl Fn() -> Option<Piper>,
    generation: u64,
    input: ByteInput,
    chain: &mut [Box<dyn Transformer>],
    end_stream: Option<&BaseTransformer>,
) -> Result<()> {
    let mut converter: Option<FfmpegDuplex> = None;
    // The feed task stops with the pipeline, even when its source stalls.
    let mut feed_task: Option<AbortOnDrop<()>> = None;
    // A read error of the converter's source stops the playback at once with it, as the source's
    // `error` event does in Eris (`stop(e)` kills FFmpeg).
    let mut source_failed: Option<oneshot::Receiver<std::io::Error>> = None;
    let mut reader = match input {
        ByteInput::Converter { command, args, feed } => {
            let mut duplex = FfmpegDuplex::create(command, &args, &FfmpegOptions::default())?;
            let writer = duplex.take_writer();
            if let (Some(feed), Some(mut writer)) = (feed, writer) {
                let mut feed = open(*feed).await?;
                let (failed_tx, failed_rx) = oneshot::channel();
                source_failed = Some(failed_rx);
                feed_task = Some(AbortOnDrop(tokio::spawn(async move {
                    // The converter may stop reading: its stdin errors are ignored, as in Eris.
                    let mut buf = vec![0u8; 16 * 1024];
                    loop {
                        match feed.read(&mut buf).await {
                            Ok(0) => break,
                            Ok(n) => {
                                if writer.write_all(&buf[..n]).await.is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                let _ = failed_tx.send(e);
                                return;
                            }
                        }
                    }
                    let _ = writer.shutdown().await;
                })));
            }
            let reader = duplex.take_reader();
            converter = Some(duplex);
            match reader {
                Some(r) => Box::new(r) as Box<dyn AsyncRead + Send + Unpin>,
                None => return Ok(()),
            }
        }
        other => open(other).await?,
    };
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = tokio::select! {
            biased;
            e = source_error(&mut source_failed) => {
                if let Some(duplex) = converter.as_mut() {
                    duplex.kill();
                }
                return Err(e.into());
            }
            n = reader.read(&mut buf) => n?,
        };
        if n == 0 {
            break;
        }
        let (packets, step) = transform_through(chain, vec![buf[..n].to_vec()]);
        let Some(piper) = handle() else { return Ok(()) };
        // Node drops a zero-length push on a byte stream: an empty frame of a demuxer is not
        // sent (it would shift the timing by one frame).
        for packet in packets.into_iter().filter(|p| !p.is_empty()) {
            piper.add_packet_of(Some(generation), packet);
        }
        drop(piper);
        // The packets read before an error are played, then the error stops the pipeline.
        let step = step?;
        if step == Some(Step::Held)
            && let Some(end) = end_stream
        {
            let (tx, rx) = oneshot::channel();
            end.set_transform_cb(move || {
                let _ = tx.send(());
            });
            tokio::select! {
                biased;
                e = source_error(&mut source_failed) => {
                    if let Some(duplex) = converter.as_mut() {
                        duplex.kill();
                    }
                    return Err(e.into());
                }
                released = rx => {
                    if released.is_err() {
                        return Ok(());
                    }
                }
            }
        }
    }
    // A source error that came before the converter's end wins, as Eris stops on it first.
    if let Some(Ok(e)) = source_failed.as_mut().map(oneshot::Receiver::try_recv) {
        return Err(e.into());
    }
    if let Some(mut duplex) = converter {
        duplex.wait().await?;
    }
    // The converter is done: the playback ends now, and its source goes with the feed task
    // (Eris's reset destroys it), whether or not it still had something to give.
    drop(feed_task);
    // The end of the input: each transformer flushes, its output going through the next ones.
    let mut packets = Vec::new();
    for i in 0..chain.len() {
        let mut out = TransformOutput::default();
        chain[i].finish(&mut out)?;
        let (more, _) = transform_chain(&mut chain[i + 1..], &out.packets.concat())?;
        if i + 1 == chain.len() {
            packets.extend(out.packets);
        } else if !out.packets.is_empty() {
            packets.extend(more);
        }
    }
    if let Some(piper) = handle() {
        for packet in packets.into_iter().filter(|p| !p.is_empty()) {
            piper.add_packet_of(Some(generation), packet);
        }
    }
    Ok(())
}

/// Runs a chunk through the transformers: the packets of the last one, and its last step (`None`
/// without transformers, where the chunk itself is the output).
fn transform_chain(chain: &mut [Box<dyn Transformer>], chunk: &[u8]) -> Result<(Vec<Vec<u8>>, Option<Step>)> {
    let (packets, step) = transform_through(chain, vec![chunk.to_vec()]);
    step.map(|step| (packets, step))
}

/// Runs pieces through the transformers. When one fails, what it produced before failing still
/// goes through the rest and is returned with the error, as Eris pushes it before the error.
fn transform_through(
    chain: &mut [Box<dyn Transformer>],
    mut data: Vec<Vec<u8>>,
) -> (Vec<Vec<u8>>, Result<Option<Step>>) {
    let mut step = None;
    for i in 0..chain.len() {
        let mut out = TransformOutput::default();
        for piece in &data {
            match chain[i].transform(piece, &mut out) {
                Ok(s) => step = Some(s),
                Err(e) => {
                    let (packets, _) = transform_through(&mut chain[i + 1..], out.packets);
                    return (packets, Err(e));
                }
            }
        }
        data = out.packets;
    }
    (data, Ok(step))
}

/// Opens a byte input that is not a converter.
async fn open(input: ByteInput) -> Result<Box<dyn AsyncRead + Send + Unpin>> {
    Ok(match input {
        ByteInput::File(path) => Box::new(tokio::fs::File::open(path).await?),
        ByteInput::Url(url) => http_reader(&url).await?,
        ByteInput::Reader(reader) => reader,
        ByteInput::Converter { .. } => return Err(Error::Voice("Invalid source type".to_string())),
    })
}

/// A URL as Node's parser sends it: the characters it percent-encodes (a space, `"`, `<`, `>`,
/// `` ` ``, `{`, `}`), which a strict URI parser refuses, are encoded. Credentials in the URL
/// are not turned into Basic authorization as Node does.
fn node_url(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.trim().chars() {
        match c {
            ' ' => out.push_str("%20"),
            '"' => out.push_str("%22"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '`' => out.push_str("%60"),
            '{' => out.push_str("%7B"),
            '}' => out.push_str("%7D"),
            c => out.push(c),
        }
    }
    out
}

/// Streams the body of a GET request (the HTTP status is not checked, as in Eris).
async fn http_reader(url: &str) -> Result<Box<dyn AsyncRead + Send + Unpin>> {
    let client = HttpAgent::build(None);
    let request = hyper::Request::get(node_url(url))
        .body(crate::rest::request_handler::ActiveBody::empty())
        .map_err(|e| Error::Request(format!("Invalid URL {url}: {e}")))?;
    let response = client
        .request(request)
        .await
        .map_err(|e| Error::Request(format!("Request to {url} failed: {e}")))?;
    // A failure of the download reaches the reader as an error, as Eris's response stream emits
    // error: the track does not end as if the file were complete.
    let (tx, rx) = mpsc::channel(4);
    let mut body = response.into_body();
    tokio::spawn(async move {
        while let Some(frame) = body.frame().await {
            let item = match frame {
                Ok(frame) => match frame.into_data() {
                    Ok(data) => Ok(data),
                    Err(_) => continue,
                },
                Err(e) => Err(std::io::Error::other(format!("Download of the source failed: {e}"))),
            };
            let failed = item.is_err();
            if tx.send(item).await.is_err() || failed {
                return;
            }
        }
    });
    Ok(Box::new(BodyReader {
        rx,
        chunk: bytes::Bytes::new(),
    }))
}

/// The body of a download read as bytes, with its errors.
struct BodyReader {
    rx: mpsc::Receiver<std::io::Result<bytes::Bytes>>,
    chunk: bytes::Bytes,
}

impl AsyncRead for BodyReader {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        use std::task::Poll;
        loop {
            if !self.chunk.is_empty() {
                let n = buf.remaining().min(self.chunk.len());
                buf.put_slice(&self.chunk[..n]);
                self.chunk = self.chunk.slice(n..);
                return Poll::Ready(Ok(()));
            }
            match self.rx.poll_recv(cx) {
                Poll::Ready(Some(Ok(data))) => self.chunk = data,
                Poll::Ready(Some(Err(e))) => return Poll::Ready(Err(e)),
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
