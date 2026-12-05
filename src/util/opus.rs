//! The Opus codec (Eris's `lib/util/Opus.js`), with the pure Rust `opus-pure` encoder and
//! decoder: no native library and no WebAssembly module to load.

use std::fmt;

use opus_pure::{Application, MAX_PACKET_BYTES, OpusDecoder, OpusEncoder};

use crate::error::{Error, Result};

/// The largest Opus frame, in samples per channel (120 ms at 48 kHz).
const MAX_FRAME_SAMPLES: usize = 5760;

/// An Opus encoder and decoder for one stream, reading and writing 16-bit little-endian
/// interleaved PCM, as Eris's `@discordjs/opus` encoder objects.
pub struct Opus {
    encoder: OpusEncoder,
    decoder: Option<OpusDecoder>,
    sampling_rate: i32,
    channels: usize,
    /// OPUS_AUTO: the rate follows each frame's size, as libopus computes it.
    auto_bitrate: bool,
}

impl fmt::Debug for Opus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opus")
            .field("sampling_rate", &self.sampling_rate)
            .field("channels", &self.channels)
            .field("bitrate", &self.encoder.bitrate_bps)
            .finish()
    }
}

impl Opus {
    /// The bitrate of the encoder, in bits per second.
    pub fn bitrate(&self) -> i32 {
        self.encoder.bitrate_bps
    }

    /// Encodes one frame of `frame_size` samples per channel from 16-bit little-endian PCM.
    pub fn encode(&mut self, pcm: &[u8], frame_size: usize) -> Result<Vec<u8>> {
        if frame_size == 0 || frame_size > MAX_FRAME_SAMPLES {
            return Err(Error::Voice(format!(
                "Opus encoding failed: invalid frame size {frame_size}"
            )));
        }
        if self.auto_bitrate {
            self.encoder.bitrate_bps = auto_bitrate(self.sampling_rate, self.channels, frame_size);
        }
        let samples: Vec<i16> = pcm.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
        let mut out = vec![0u8; MAX_PACKET_BYTES];
        let n = self
            .encoder
            .encode_s16(&samples, frame_size, &mut out)
            .map_err(|e| Error::Voice(format!("Opus encoding failed: {e}")))?;
        out.truncate(n);
        Ok(out)
    }

    /// Decodes one Opus packet into 16-bit little-endian PCM (the decoder is created on first
    /// use).
    pub fn decode(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        let decoder = match &mut self.decoder {
            Some(d) => d,
            None => self.decoder.insert(
                OpusDecoder::new(self.sampling_rate, self.channels)
                    .map_err(|e| Error::Voice(format!("Opus decoder failed: {e}")))?,
            ),
        };
        let mut pcm = vec![0i16; MAX_FRAME_SAMPLES * self.channels];
        let n = decoder
            .decode_s16(packet, MAX_FRAME_SAMPLES, &mut pcm)
            .map_err(|e| Error::Voice(format!("Opus decoding failed: {e}")))?;
        Ok(pcm[..n * self.channels].iter().flat_map(|s| s.to_le_bytes()).collect())
    }
}

/// An Opus codec for a sampling rate and a channel count, with a bitrate (Eris's `createOpus`).
/// The codec is compiled in, so there is nothing to load and no "No opus encoder found" case;
/// an invalid rate or channel count is an error.
pub fn create_opus(sampling_rate: u32, channels: usize, bitrate: i32) -> Result<Opus> {
    let rate =
        i32::try_from(sampling_rate).map_err(|_| Error::Voice(format!("Invalid sampling rate: {sampling_rate}")))?;
    let mut encoder = OpusEncoder::new(rate, channels, Application::Audio)
        .map_err(|e| Error::Voice(format!("Opus encoder failed: {e}")))?;
    // libopus's sentinels, which Eris's encoders take: OPUS_BITRATE_MAX (-1) is the highest
    // rate (the encoder clamps it), OPUS_AUTO (-1000) the rate libopus picks itself,
    // 60 * Fs / frame_size + Fs * channels, for the 20 ms frames voice sends; any other rate of 0
    // or less is refused at once (libopus fails), not frame after frame.
    match bitrate {
        -1 => encoder.bitrate_bps = i32::MAX,
        -1000 => encoder.bitrate_bps = auto_bitrate(rate, channels, usize::try_from(rate / 50).unwrap_or(960)),
        b if b <= 0 => return Err(Error::Voice(format!("Invalid bitrate: {b}"))),
        b => encoder.bitrate_bps = b,
    }
    Ok(Opus {
        encoder,
        decoder: None,
        sampling_rate: rate,
        channels,
        auto_bitrate: bitrate == -1000,
    })
}

/// libopus's OPUS_AUTO rate for a frame: 60 * Fs / frame_size + Fs * channels.
fn auto_bitrate(rate: i32, channels: usize, frame_size: usize) -> i32 {
    let frame = i32::try_from(frame_size.max(1)).unwrap_or(i32::MAX);
    let channels = i32::try_from(channels).unwrap_or(i32::MAX);
    rate.saturating_mul(60)
        .checked_div(frame)
        .unwrap_or(0)
        .saturating_add(rate.saturating_mul(channels))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 440 Hz stereo tone, as 16-bit little-endian PCM.
    pub(crate) fn tone(samples: usize) -> Vec<u8> {
        (0..samples)
            .flat_map(|i| {
                let v = ((i as f64 * 440.0 * std::f64::consts::TAU / 48000.0).sin() * 8000.0) as i16;
                [v.to_le_bytes(), v.to_le_bytes()].concat()
            })
            .collect()
    }

    // parity: exports.createOpus:lazy-load, exports.createOpus:native-first, exports.createOpus:no-encoder-throws, exports.createOpus:bitrate-set
    #[test]
    fn encodes_and_decodes() {
        let mut opus = create_opus(48000, 2, 64000).unwrap();
        assert_eq!(opus.bitrate(), 64000);
        let packet = opus.encode(&tone(960), 960).unwrap();
        assert!(!packet.is_empty() && packet.len() < 400);
        let pcm = opus.decode(&packet).unwrap();
        assert_eq!(pcm.len(), 960 * 2 * 2);
        // The silence frame decodes to 20 ms of zeros (on a fresh decoder).
        let silence = create_opus(48000, 2, 64000)
            .unwrap()
            .decode(&[0xF8, 0xFF, 0xFE])
            .unwrap();
        assert_eq!(silence.len(), 960 * 4);
        assert!(silence.iter().all(|b| *b == 0));
        // The codec is compiled in: only invalid parameters fail.
        assert!(create_opus(44100, 2, 64000).is_err());
        assert!(create_opus(48000, 3, 64000).is_err());
        // The sentinels of libopus; another rate of 0 or less is refused.
        assert!(create_opus(48000, 2, -1).is_ok() && create_opus(48000, 2, -1000).is_ok());
        // OPUS_AUTO is libopus's own choice for 20 ms frames: 60 * 48000 / 960 + 48000 * 2.
        assert_eq!(create_opus(48000, 2, -1000).unwrap().encoder.bitrate_bps, 99_000);
        // It follows each frame's size: 97 kb/s for 60 ms frames, 108 kb/s for 5 ms ones.
        let mut auto = create_opus(48000, 2, -1000).unwrap();
        let _ = auto.encode(&tone(2880), 2880);
        assert_eq!(auto.bitrate(), 97_000);
        let _ = auto.encode(&tone(240), 240);
        assert_eq!(auto.bitrate(), 108_000);
        // A frame size past the largest Opus frame is refused, not overflowed.
        assert!(auto.encode(&[], usize::MAX / 2).is_err());
        assert!(create_opus(48000, 2, 0).is_err() && create_opus(48000, 2, -5).is_err());
        let mut max = create_opus(48000, 2, -1).unwrap();
        assert!(max.encode(&tone(960), 960).is_ok());
    }
}
