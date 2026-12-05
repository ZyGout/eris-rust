//! `PCMOpusTransformer`: encodes 16-bit stereo 48 kHz PCM into Opus frames (Eris's
//! `PCMOpusTransformer`).

use std::fmt;
use std::sync::Arc;

use super::base_transformer::{BaseTransformer, Step, TransformOutput, Transformer, TransformerOptions};
use crate::error::{Error, Result};
use crate::util::opus::Opus;

/// A function that creates an Opus codec (Eris's `opusFactory`).
pub type OpusFactory = Arc<dyn Fn() -> Result<Opus> + Send + Sync>;

/// Options of a [`PcmOpusTransformer`].
#[derive(Clone)]
pub struct PcmOpusOptions {
    /// Creates the encoder.
    pub opus_factory: OpusFactory,
    /// Samples per channel of a frame (default 2880, 60 ms).
    pub frame_size: Option<usize>,
    /// Bytes of PCM per frame (default 11520: 2880 samples x 2 channels x 2 bytes).
    pub pcm_size: Option<usize>,
    /// The stream options.
    pub stream: TransformerOptions,
}

impl fmt::Debug for PcmOpusOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PcmOpusOptions")
            .field("frame_size", &self.frame_size)
            .field("pcm_size", &self.pcm_size)
            .finish_non_exhaustive()
    }
}

/// The PCM encoder. Its `Debug` leaves out the buffered PCM bytes (Eris's inspect skips its
/// `_remainder`).
pub struct PcmOpusTransformer {
    base: BaseTransformer,
    opus: Opus,
    frame_size: usize,
    pcm_size: usize,
    remainder: Vec<u8>,
}

impl std::fmt::Debug for PcmOpusTransformer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcmOpusTransformer")
            .field("base", &self.base)
            .field("opus", &self.opus)
            .field("frame_size", &self.frame_size)
            .field("pcm_size", &self.pcm_size)
            .field("remainder_len", &self.remainder.len())
            .finish()
    }
}

impl PcmOpusTransformer {
    /// An encoder from the factory, with the frame and PCM sizes (Eris's `|| default`).
    pub fn new(options: PcmOpusOptions) -> Result<Self> {
        // Eris's buffer of `pcmSize` bytes fails to allocate past Node's largest buffer.
        if options.pcm_size.is_some_and(|n| n > (1 << 31) - 1) {
            return Err(Error::Voice("Invalid PCM size: larger than a buffer may be".into()));
        }
        Ok(Self {
            base: BaseTransformer::new(options.stream),
            opus: (options.opus_factory)()?,
            frame_size: options.frame_size.filter(|n| *n != 0).unwrap_or(2880),
            pcm_size: options.pcm_size.filter(|n| *n != 0).unwrap_or(11520),
            remainder: Vec::new(),
        })
    }

    /// Samples per channel of a frame.
    pub fn frame_size(&self) -> usize {
        self.frame_size
    }

    /// Bytes of PCM per frame.
    pub fn pcm_size(&self) -> usize {
        self.pcm_size
    }
}

impl Transformer for PcmOpusTransformer {
    fn base(&self) -> &BaseTransformer {
        &self.base
    }

    fn transform(&mut self, chunk: &[u8], out: &mut TransformOutput) -> Result<Step> {
        let mut buf = std::mem::take(&mut self.remainder);
        buf.extend_from_slice(chunk);
        if buf.len() < self.pcm_size {
            self.remainder = buf;
            return Ok(Step::Next);
        }
        // Strict comparison, as Eris: the last frame stays for the next chunk or the end, even when
        // it is complete (the encoded output is the same).
        let mut index = 0;
        while index + self.pcm_size < buf.len() {
            out.packets
                .push(self.opus.encode(&buf[index..index + self.pcm_size], self.frame_size)?);
            index += self.pcm_size;
        }
        if index < buf.len() {
            self.remainder = buf[index..].to_vec();
        }
        Ok(Step::Held)
    }

    fn finish(&mut self, out: &mut TransformOutput) -> Result<()> {
        if !self.remainder.is_empty() {
            let mut frame = std::mem::take(&mut self.remainder);
            frame.resize(self.pcm_size, 0);
            out.packets.push(self.opus.encode(&frame, self.frame_size)?);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::opus::create_opus;

    fn factory() -> OpusFactory {
        Arc::new(|| create_opus(48000, 2, 64000))
    }

    fn tone(samples: usize) -> Vec<u8> {
        (0..samples)
            .flat_map(|i| {
                #[allow(clippy::cast_possible_truncation)]
                let v = ((i as f64 * 0.0576).sin() * 8000.0) as i16;
                [v.to_le_bytes(), v.to_le_bytes()].concat()
            })
            .collect()
    }

    // parity: PCMOpusTransformer.constructor:encoder, PCMOpusTransformer.constructor:frame-size, PCMOpusTransformer.constructor:pcm-size
    #[test]
    fn defaults() {
        let t = PcmOpusTransformer::new(PcmOpusOptions {
            opus_factory: factory(),
            frame_size: None,
            pcm_size: None,
            stream: TransformerOptions::default(),
        })
        .unwrap();
        assert_eq!((t.frame_size(), t.pcm_size()), (2880, 11520));
        // A frame larger than a buffer may be is refused, as Eris's allocation fails.
        assert!(
            PcmOpusTransformer::new(PcmOpusOptions {
                opus_factory: Arc::new(|| create_opus(48000, 2, 64000)),
                frame_size: None,
                pcm_size: Some(usize::MAX),
                stream: TransformerOptions::default(),
            })
            .is_err()
        );
        let failing: OpusFactory = Arc::new(|| create_opus(1, 2, 64000));
        assert!(
            PcmOpusTransformer::new(PcmOpusOptions {
                opus_factory: failing,
                frame_size: None,
                pcm_size: None,
                stream: TransformerOptions::default(),
            })
            .is_err()
        );
    }

    // parity: PCMOpusTransformer._transform:remainder, PCMOpusTransformer._transform:short, PCMOpusTransformer._transform:frames, PCMOpusTransformer._transform:hold-last, PCMOpusTransformer._transform:complete, PCMOpusTransformer._flush:pad, PCMOpusTransformer._flush:empty
    #[test]
    fn encodes_frames() {
        let mut t = PcmOpusTransformer::new(PcmOpusOptions {
            opus_factory: factory(),
            frame_size: Some(960),
            pcm_size: Some(3840),
            stream: TransformerOptions::default(),
        })
        .unwrap();
        let pcm = tone(960 * 3);
        let mut out = TransformOutput::default();
        // Short input waits.
        assert_eq!(t.transform(&pcm[..1000], &mut out).unwrap(), Step::Next);
        assert!(out.packets.is_empty());
        // Three frames in all: two are encoded, the last (complete) one is held.
        assert_eq!(t.transform(&pcm[1000..], &mut out).unwrap(), Step::Held);
        assert_eq!(out.packets.len(), 2);
        t.finish(&mut out).unwrap();
        assert_eq!(out.packets.len(), 3);
        // A partial frame is padded with zeros at the end.
        let mut t = PcmOpusTransformer::new(PcmOpusOptions {
            opus_factory: factory(),
            frame_size: Some(960),
            pcm_size: Some(3840),
            stream: TransformerOptions::default(),
        })
        .unwrap();
        let mut out = TransformOutput::default();
        t.transform(&pcm[..3840 + 100], &mut out).unwrap();
        t.finish(&mut out).unwrap();
        assert_eq!(out.packets.len(), 2);
        // Nothing left: nothing pushed.
        let mut out = TransformOutput::default();
        t.finish(&mut out).unwrap();
        assert!(out.packets.is_empty());
    }

    // parity: PCMOpusTransformer._destroy:free, PCMOpusTransformer._destroy:super
    #[test]
    fn dropping_frees_the_encoder() {
        let t = PcmOpusTransformer::new(PcmOpusOptions {
            opus_factory: factory(),
            frame_size: None,
            pcm_size: None,
            stream: TransformerOptions::default(),
        })
        .unwrap();
        // Destroying the stream is dropping it: the encoder goes with it.
        drop(t);
    }
}
