//! Voice (Eris's `lib/voice/`), behind the `voice` cargo feature: voice connections with their
//! transport encryption and end-to-end encryption (DAVE), playback from files, URLs and streams
//! (through FFmpeg, or directly for Ogg, WebM, DCA and PCM), and voice receive.

pub mod emitter;
pub mod piper;
pub mod streams;

pub use piper::{AudioFormat, AudioSource, Piper, PiperEvent, PlayOptions};
