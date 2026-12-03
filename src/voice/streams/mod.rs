//! The audio streams of the voice player (Eris's `lib/voice/streams/`): demuxers that split Ogg,
//! WebM and DCA files into Opus packets, the volume transformer, the PCM encoder and the FFmpeg
//! converters.

pub mod base_transformer;
pub mod dca_opus;
pub mod ffmpeg;
pub mod ffmpeg_duplex;
pub mod ogg_opus;
pub mod pcm_opus;
pub mod volume;
pub mod webm_opus;

pub use base_transformer::{BaseTransformer, Step, TransformOutput, Transformer, TransformerOptions};
pub use dca_opus::DcaOpusTransformer;
pub use ffmpeg::{ConverterOptions, ffmpeg_ogg_transformer, ffmpeg_pcm_transformer};
pub use ffmpeg_duplex::{FfmpegDuplex, FfmpegExit, FfmpegOptions};
pub use ogg_opus::OggOpusTransformer;
pub use pcm_opus::{OpusFactory, PcmOpusOptions, PcmOpusTransformer};
pub use volume::VolumeTransformer;
pub use webm_opus::{OpusCodecData, WebmOpusTransformer, WebmTrack};
