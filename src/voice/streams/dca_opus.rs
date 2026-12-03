//! `DCAOpusTransformer`: splits a DCA file (DCA0, or DCA1 with JSON metadata) into Opus packets
//! (Eris's `DCAOpusTransformer`).

use super::base_transformer::{BaseTransformer, Step, TransformOutput, Transformer, TransformerOptions};
use crate::error::{Error, Result};

/// The largest DCA1 metadata accepted (it is kept until complete).
const MAX_METADATA_SIZE: usize = 1024 * 1024;

/// The demuxer of DCA files.
#[derive(Debug)]
pub struct DcaOpusTransformer {
    base: BaseTransformer,
    remainder: Vec<u8>,
    /// Whether the header was read (Eris's `head`).
    head: bool,
}

impl Default for DcaOpusTransformer {
    fn default() -> Self {
        Self::new(TransformerOptions::default())
    }
}

impl DcaOpusTransformer {
    /// A demuxer with no remainder and no header seen yet.
    pub fn new(options: TransformerOptions) -> Self {
        Self {
            base: BaseTransformer::new(options),
            remainder: Vec::new(),
            head: false,
        }
    }

    /// Whether the header was read.
    pub fn head(&self) -> bool {
        self.head
    }

    /// Reads one length-prefixed packet (Eris's `process`); `None` when more data is needed.
    fn process(buf: &[u8], index: &mut usize, out: &mut TransformOutput) -> Result<Option<()>> {
        if buf.len() - *index < 2 {
            return Ok(None);
        }
        let length = i16::from_le_bytes([buf[*index], buf[*index + 1]]);
        let length =
            usize::try_from(length).map_err(|_| Error::Voice(format!("Invalid DCA packet length: {length}")))?;
        *index += 2;
        if buf.len() - *index < length {
            return Ok(None);
        }
        out.packets.push(buf[*index..*index + length].to_vec());
        *index += length;
        Ok(Some(()))
    }
}

impl Transformer for DcaOpusTransformer {
    fn base(&self) -> &BaseTransformer {
        &self.base
    }

    fn transform(&mut self, chunk: &[u8], out: &mut TransformOutput) -> Result<Step> {
        let mut buf = std::mem::take(&mut self.remainder);
        buf.extend_from_slice(chunk);
        let mut start = 0;
        if !self.head {
            if buf.len() < 4 {
                self.remainder = buf;
                return Ok(Step::Next);
            }
            if &buf[..3] != b"DCA" {
                // DCA0 (or no header): bare length-prefixed packets.
                self.head = true;
            } else if buf[3] == b'1' {
                if buf.len() < 8 {
                    self.remainder = buf;
                    return Ok(Step::Next);
                }
                let length = i32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
                let length = usize::try_from(length)
                    .ok()
                    .filter(|n| *n <= MAX_METADATA_SIZE)
                    .ok_or_else(|| Error::Voice(format!("Invalid DCA metadata length: {length}")))?;
                if buf.len() < 8 + length {
                    self.remainder = buf;
                    return Ok(Step::Next);
                }
                out.debug
                    .push(String::from_utf8_lossy(&buf[8..8 + length]).into_owned());
                start = 8 + length;
                self.head = true;
            } else {
                return Err(Error::Voice(format!(
                    "Unsupported DCA version: {}",
                    String::from_utf8_lossy(&buf[..4])
                )));
            }
        }
        let mut index = start;
        while index < buf.len() {
            let offset = index;
            if Self::process(&buf, &mut index, out)?.is_none() {
                self.remainder = buf[offset..].to_vec();
                return Ok(Step::Next);
            }
        }
        Ok(Step::Held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn framed(packets: &[&[u8]]) -> Vec<u8> {
        packets
            .iter()
            .flat_map(|p| {
                let mut v = i16::try_from(p.len()).unwrap().to_le_bytes().to_vec();
                v.extend_from_slice(p);
                v
            })
            .collect()
    }

    // parity: DCAOpusTransformer.constructor:state, DCAOpusTransformer._transform:dca0, DCAOpusTransformer.process:length, DCAOpusTransformer.process:push, DCAOpusTransformer._transform:complete
    #[test]
    fn dca0() {
        let mut t = DcaOpusTransformer::default();
        assert!(!t.head());
        let mut out = TransformOutput::default();
        let step = t.transform(&framed(&[b"abcd", b"xyz"]), &mut out).unwrap();
        assert!(t.head());
        assert_eq!(step, Step::Held);
        assert_eq!(out.packets, vec![b"abcd".to_vec(), b"xyz".to_vec()]);
    }

    // parity: DCAOpusTransformer._transform:dca1, DCAOpusTransformer._transform:header-wait, DCAOpusTransformer._transform:remainder, DCAOpusTransformer._transform:incomplete, DCAOpusTransformer.process:need-length, DCAOpusTransformer.process:need-packet
    #[test]
    fn dca1_in_pieces() {
        let meta = br#"{"dca":{"version":1}}"#;
        let mut file = b"DCA1".to_vec();
        file.extend_from_slice(&i32::try_from(meta.len()).unwrap().to_le_bytes());
        file.extend_from_slice(meta);
        file.extend(framed(&[b"first", b"second"]));
        let mut t = DcaOpusTransformer::default();
        let mut out = TransformOutput::default();
        let mut steps = Vec::new();
        for piece in file.chunks(3) {
            steps.push(t.transform(piece, &mut out).unwrap());
        }
        assert_eq!(out.debug, vec![String::from_utf8_lossy(meta).into_owned()]);
        assert_eq!(out.packets, vec![b"first".to_vec(), b"second".to_vec()]);
        assert_eq!(steps[0], Step::Next, "fewer than 4 header bytes wait");
        assert!(steps.contains(&Step::Held));
    }

    // parity: DCAOpusTransformer._transform:unsupported-version, DCAOpusTransformer.process:negative-length, DCAOpusTransformer._transform:metadata-length
    #[test]
    fn errors() {
        let mut t = DcaOpusTransformer::default();
        let err = t.transform(b"DCA2....", &mut TransformOutput::default()).unwrap_err();
        assert_eq!(err.to_string(), "Unsupported DCA version: DCA2");
        let mut t = DcaOpusTransformer::default();
        let mut data = (-3i16).to_le_bytes().to_vec();
        data.extend_from_slice(b"abc");
        let err = t.transform(&data, &mut TransformOutput::default()).unwrap_err();
        assert_eq!(err.to_string(), "Invalid DCA packet length: -3");
        let mut t = DcaOpusTransformer::default();
        let mut data = b"DCA1".to_vec();
        data.extend_from_slice(&(-5i32).to_le_bytes());
        let err = t.transform(&data, &mut TransformOutput::default()).unwrap_err();
        assert_eq!(err.to_string(), "Invalid DCA metadata length: -5");
        // Metadata of more than 1 MiB is refused instead of buffered.
        let mut t = DcaOpusTransformer::default();
        let mut data = b"DCA1".to_vec();
        data.extend_from_slice(&(2 * 1024 * 1024i32).to_le_bytes());
        let err = t.transform(&data, &mut TransformOutput::default()).unwrap_err();
        assert_eq!(err.to_string(), "Invalid DCA metadata length: 2097152");
    }
}
