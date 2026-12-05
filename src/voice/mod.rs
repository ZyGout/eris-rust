//! Voice (Eris's `lib/voice/`), behind the `voice` cargo feature: voice connections with their
//! transport encryption and end-to-end encryption (DAVE), playback from files, URLs and streams
//! (through FFmpeg, or directly for Ogg, WebM, DCA and PCM), and voice receive.

pub mod emitter;
pub mod piper;
pub mod shared_stream;
pub mod streams;
#[cfg(test)]
pub(crate) mod test_support;
pub mod voice_connection;
pub mod voice_connection_manager;
pub mod voice_data_stream;

pub use piper::{AudioFormat, AudioSource, Piper, PiperEvent, PlayOptions};
pub use shared_stream::{SharedStream, SharedStreamEvent};
pub use voice_connection::{
    ConverterCommand, DaveSessionState, EncryptionMode, PlaybackState, VoiceConnectData, VoiceConnection,
    VoiceConnectionEvent, VoiceConnectionOptions,
};
pub use voice_connection_manager::{JoinVoiceChannelOptions, VoiceConnectionManager, VoiceServerUpdateData};
pub use voice_data_stream::{VoiceData, VoiceDataStream, VoiceDataType};
