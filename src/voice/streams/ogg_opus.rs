//! `OggOpusTransformer`: splits an Ogg Opus stream into Opus packets (Eris's
//! `OggOpusTransformer`).

use super::base_transformer::{BaseTransformer, Step, TransformOutput, Transformer, TransformerOptions};
use crate::error::{Error, Result};

/// The largest packet kept across pages; a larger one is dropped (an Opus audio packet is far
/// smaller, only a tags packet with pictures may be larger).
const MAX_PENDING: usize = 1024 * 1024;

/// How many streams may keep an unfinished packet before the Opus stream is known.
const MAX_STREAMS: usize = 4;

/// The demuxer of Ogg Opus streams.
#[derive(Debug)]
pub struct OggOpusTransformer {
    base: BaseTransformer,
    remainder: Vec<u8>,
    /// The serial number of the Opus logical stream, once its head is seen.
    bitstream: Option<u32>,
    /// The Opus head packet, as text (Eris's `head`).
    head: Option<String>,
    /// Per stream serial: the start of a packet continued on the next page of that stream, and
    /// whether it outgrew [`MAX_PENDING`] (it is then dropped). Each stream of a file keeps its
    /// own, so the pages of two streams are never joined.
    pending: std::collections::HashMap<u32, (Vec<u8>, bool)>,
}

impl Default for OggOpusTransformer {
    fn default() -> Self {
        Self::new(TransformerOptions::default())
    }
}

/// What reading one page gave.
enum Page {
    /// More data is needed.
    NeedMore,
    /// The page was read.
    Read,
}

impl OggOpusTransformer {
    /// A demuxer with no remainder, no stream and no head yet.
    pub fn new(options: TransformerOptions) -> Self {
        Self {
            base: BaseTransformer::new(options),
            remainder: Vec::new(),
            bitstream: None,
            head: None,
            pending: std::collections::HashMap::new(),
        }
    }

    /// The Opus head packet, as text, once seen.
    pub fn head(&self) -> Option<&str> {
        self.head.as_deref()
    }

    /// Reads one page (Eris's `process`).
    fn process(&mut self, buf: &[u8], index: &mut usize, out: &mut TransformOutput) -> Result<Page> {
        if buf.len() - *index <= 26 {
            return Ok(Page::NeedMore);
        }
        let magic = &buf[*index..*index + 4];
        if magic != b"OggS" {
            return Err(Error::Voice(format!(
                "Invalid OGG magic string: {}",
                String::from_utf8_lossy(magic)
            )));
        }
        let type_flag = buf[*index + 5];
        let continued = type_flag & 1 != 0;
        let bitstream = u32::from_be_bytes([buf[*index + 14], buf[*index + 15], buf[*index + 16], buf[*index + 17]]);
        // Once the Opus stream is known, the pages of the other streams are skipped whole: their
        // packets are dropped anyway, and nothing of them is kept.
        let foreign = self.bitstream.is_some_and(|b| b != bitstream);
        let has_pending = self
            .pending
            .get(&bitstream)
            .is_some_and(|(pending, overflow)| !pending.is_empty() || *overflow);
        if continued && !has_pending && type_flag == 1 && !foreign {
            return Err(Error::Voice("OGG continued page not supported".to_string()));
        }
        *index += 26;
        let segment_count = usize::from(buf[*index]);
        if buf.len() - *index - 1 < segment_count {
            return Ok(Page::NeedMore);
        }
        // Packet sizes from the lacing values: 255 extends a packet, a smaller value ends it; a
        // trailing run of 255 is a packet continued on the next page.
        let mut segments = Vec::new();
        let mut size = 0usize;
        let mut total = 0usize;
        for i in 0..segment_count {
            let byte = usize::from(buf[*index + 1 + i]);
            if byte < 255 {
                segments.push(size + byte);
                size = 0;
            } else {
                size += byte;
            }
            total += byte;
        }
        let trailing = size;
        let body = *index + 1 + segment_count;
        if buf.len() - body < total {
            return Ok(Page::NeedMore);
        }
        if foreign {
            *index = body + total;
            return Ok(Page::Read);
        }
        *index = body;
        let (mut pending, mut overflow) = self.pending.remove(&bitstream).unwrap_or_default();
        if !continued {
            // A packet left unfinished by the previous page of this stream is lost.
            pending.clear();
            overflow = false;
        }
        let mut first = true;
        for segment in segments {
            let mut packet = buf[*index..*index + segment].to_vec();
            *index += segment;
            if first && continued && (!pending.is_empty() || overflow) {
                let mut joined = std::mem::take(&mut pending);
                joined.extend_from_slice(&packet);
                packet = joined;
                if std::mem::take(&mut overflow) || packet.len() > MAX_PENDING {
                    out.debug
                        .push(format!("Dropped an Ogg packet larger than {MAX_PENDING} bytes"));
                    first = false;
                    continue;
                }
            }
            first = false;
            self.packet(packet, bitstream, out);
        }
        if trailing > 0 {
            let part = &buf[*index..*index + trailing];
            if !(first && continued) {
                pending.clear();
                overflow = false;
            }
            if !overflow {
                if pending.len() + part.len() > MAX_PENDING {
                    // Too large to be an audio packet: its bytes are not kept.
                    pending.clear();
                    overflow = true;
                } else {
                    pending.extend_from_slice(part);
                }
            }
            *index += trailing;
        }
        // Before the Opus head, a few streams may each keep an unfinished packet; a file with
        // more cannot make this grow (a crafted file could open thousands of streams).
        if (!pending.is_empty() || overflow) && (self.pending.len() < MAX_STREAMS || self.bitstream.is_some()) {
            self.pending.insert(bitstream, (pending, overflow));
        }
        if let Some(selected) = self.bitstream {
            self.pending.retain(|serial, _| *serial == selected);
        }
        Ok(Page::Read)
    }

    /// Handles one complete packet of a page.
    fn packet(&mut self, packet: Vec<u8>, bitstream: u32, out: &mut TransformOutput) {
        let tag = String::from_utf8_lossy(&packet[..packet.len().min(8)]).into_owned();
        if self.head.is_some() {
            if tag == "OpusTags" {
                out.debug.push(String::from_utf8_lossy(&packet).into_owned());
            } else if Some(bitstream) == self.bitstream {
                out.packets.push(packet);
            }
        } else if tag == "OpusHead" {
            self.bitstream = Some(bitstream);
            let head = String::from_utf8_lossy(&packet).into_owned();
            out.debug.push(head.clone());
            self.head = Some(head);
        } else {
            out.debug.push(format!("Invalid codec: {tag}"));
        }
    }
}

impl Transformer for OggOpusTransformer {
    fn base(&self) -> &BaseTransformer {
        &self.base
    }

    fn transform(&mut self, chunk: &[u8], out: &mut TransformOutput) -> Result<Step> {
        let mut buf = std::mem::take(&mut self.remainder);
        buf.extend_from_slice(chunk);
        let mut index = 0;
        while index < buf.len() {
            let offset = index;
            match self.process(&buf, &mut index, out)? {
                Page::Read => {}
                Page::NeedMore => {
                    self.remainder = buf[offset..].to_vec();
                    return Ok(Step::Next);
                }
            }
        }
        Ok(Step::Held)
    }

    fn finish(&mut self, _out: &mut TransformOutput) -> Result<()> {
        if self.bitstream.is_none() {
            return Err(Error::Voice("No Opus stream was found".to_string()));
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An Ogg page: header type, serial number and packets (each split into lacing values).
    pub(crate) fn page(type_flag: u8, serial: u32, lacing: &[u8], body: &[u8]) -> Vec<u8> {
        let mut p = b"OggS".to_vec();
        p.push(0);
        p.push(type_flag);
        p.extend_from_slice(&[0; 8]);
        p.extend_from_slice(&serial.to_be_bytes());
        p.extend_from_slice(&[0; 8]);
        p.push(u8::try_from(lacing.len()).unwrap());
        p.extend_from_slice(lacing);
        p.extend_from_slice(body);
        p
    }

    /// A page holding whole packets.
    pub(crate) fn packets_page(serial: u32, packets: &[&[u8]]) -> Vec<u8> {
        let mut lacing = Vec::new();
        let mut body = Vec::new();
        for p in packets {
            let mut n = p.len();
            while n >= 255 {
                lacing.push(255);
                n -= 255;
            }
            lacing.push(u8::try_from(n).unwrap());
            body.extend_from_slice(p);
        }
        page(0, serial, &lacing, &body)
    }

    pub(crate) fn opus_head() -> Vec<u8> {
        let mut h = b"OpusHead".to_vec();
        h.extend_from_slice(&[1, 2, 0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0]);
        h
    }

    fn run(t: &mut OggOpusTransformer, chunks: &[&[u8]]) -> (TransformOutput, Vec<Step>) {
        let mut out = TransformOutput::default();
        let steps = chunks.iter().map(|c| t.transform(c, &mut out).unwrap()).collect();
        (out, steps)
    }

    #[test]
    fn each_stream_keeps_its_own_continued_packet() {
        // Stream 5 starts a packet of 300 bytes (255 + 45) that continues on its next page;
        // a page of stream 9 comes in between and must neither clear nor extend it.
        let mut t = OggOpusTransformer::default();
        let mut stream = packets_page(5, &[&opus_head()]);
        stream.extend(page(0, 5, &[255], &[1u8; 255]));
        stream.extend(packets_page(9, &[b"other"]));
        stream.extend(page(1, 5, &[45, 3], &[[2u8; 45].as_slice(), b"end"].concat()));
        let (out, _) = run(&mut t, &[&stream]);
        let mut joined = vec![1u8; 255];
        joined.extend_from_slice(&[2u8; 45]);
        assert_eq!(out.packets, vec![joined, b"end".to_vec()]);
    }

    #[test]
    fn many_streams_cannot_grow_the_kept_packets() {
        // Before the Opus head, at most a few streams keep an unfinished packet; after it, only
        // the Opus stream does.
        let mut t = OggOpusTransformer::default();
        let mut stream = Vec::new();
        for serial in 0..100 {
            stream.extend(page(0, serial, &[255], &[1u8; 255]));
        }
        let _ = run(&mut t, &[&stream]);
        assert!(t.pending.len() <= MAX_STREAMS);
        let mut stream = packets_page(500, &[&opus_head()]);
        stream.extend(page(0, 501, &[255], &[1u8; 255]));
        let _ = run(&mut t, &[&stream]);
        assert!(t.pending.keys().all(|serial| *serial == 500));
    }

    // parity: OggOpusTransformer.constructor:state, OggOpusTransformer.process:head, OggOpusTransformer.process:tags, OggOpusTransformer.process:packets, OggOpusTransformer.process:lacing, OggOpusTransformer._transform:complete
    #[test]
    fn demuxes_opus_packets() {
        let mut t = OggOpusTransformer::default();
        assert!(t.head().is_none());
        let big = vec![7u8; 300];
        let mut stream = packets_page(5, &[&opus_head()]);
        stream.extend(packets_page(5, &[b"OpusTags\x00\x00"]));
        stream.extend(packets_page(5, &[b"aaa", &big]));
        // Another logical stream is ignored.
        stream.extend(packets_page(9, &[b"zzz"]));
        let (out, steps) = run(&mut t, &[&stream]);
        assert_eq!(steps, vec![Step::Held]);
        assert_eq!(out.packets, vec![b"aaa".to_vec(), big]);
        assert!(out.debug[0].starts_with("OpusHead"));
        assert!(out.debug[1].starts_with("OpusTags"));
        assert!(t.head().unwrap().starts_with("OpusHead"));
        assert!(t.finish(&mut TransformOutput::default()).is_ok());
    }

    // parity: OggOpusTransformer.process:need-header, OggOpusTransformer.process:need-segments, OggOpusTransformer.process:need-body, OggOpusTransformer._transform:remainder, OggOpusTransformer._transform:incomplete
    #[test]
    fn waits_for_whole_pages() {
        let mut stream = packets_page(5, &[&opus_head()]);
        stream.extend(packets_page(5, &[b"one", b"two"]));
        // Fed byte by byte, every cut point (header, segment table, body) waits for more.
        let mut t = OggOpusTransformer::default();
        let mut out = TransformOutput::default();
        let mut steps = Vec::new();
        for b in &stream {
            steps.push(t.transform(std::slice::from_ref(b), &mut out).unwrap());
        }
        assert_eq!(out.packets, vec![b"one".to_vec(), b"two".to_vec()]);
        assert_eq!(steps.iter().filter(|s| **s == Step::Held).count(), 2);
        assert_eq!(*steps.last().unwrap(), Step::Held);
        assert_eq!(steps[0], Step::Next);
    }

    // parity: OggOpusTransformer.process:magic, OggOpusTransformer.process:continued-page, OggOpusTransformer.process:invalid-codec, OggOpusTransformer._transform:error
    #[test]
    fn errors() {
        let mut t = OggOpusTransformer::default();
        let mut bad = packets_page(5, &[b"x"]);
        bad[..4].copy_from_slice(b"OggX");
        let err = t.transform(&bad, &mut TransformOutput::default()).unwrap_err();
        assert_eq!(err.to_string(), "Invalid OGG magic string: OggX");
        let mut t = OggOpusTransformer::default();
        let err = t
            .transform(&page(1, 5, &[3], b"abc"), &mut TransformOutput::default())
            .unwrap_err();
        assert_eq!(err.to_string(), "OGG continued page not supported");
        // Before the head, other packets are reported as invalid codecs.
        let mut t = OggOpusTransformer::default();
        let mut out = TransformOutput::default();
        t.transform(&packets_page(5, &[b"Vorbis!!data"]), &mut out).unwrap();
        assert_eq!(out.debug, vec!["Invalid codec: Vorbis!!"]);
        assert!(out.packets.is_empty());
    }

    // parity: OggOpusTransformer.process:spanning-packet, OggOpusTransformer.process:max-packet
    #[test]
    fn joins_packets_spanning_pages() {
        let mut t = OggOpusTransformer::default();
        let mut stream = packets_page(5, &[&opus_head()]);
        let long: Vec<u8> = (0..300u32).map(|i| u8::try_from(i % 251).unwrap()).collect();
        // The first page ends inside the packet (a lacing value of 255), the next one continues it.
        stream.extend(page(0, 5, &[255], &long[..255]));
        stream.extend(page(1, 5, &[45, 2], &[&long[255..], b"ok".as_slice()].concat()));
        let (out, _) = run(&mut t, &[&stream]);
        assert_eq!(out.packets, vec![long, b"ok".to_vec()]);
        // A packet spanning pages past 1 MiB is dropped, without being kept.
        let mut t = OggOpusTransformer::default();
        let mut stream = packets_page(5, &[&opus_head()]);
        let full = vec![255u8; 255];
        let chunk = vec![1u8; 255 * 255];
        stream.extend(page(0, 5, &full, &chunk));
        for _ in 0..20 {
            stream.extend(page(1, 5, &full, &chunk));
        }
        stream.extend(page(1, 5, &[3, 2], b"endok"));
        let (out, _) = run(&mut t, &[&stream]);
        assert!(t.pending.values().all(|(p, _)| p.len() <= MAX_PENDING));
        assert_eq!(out.packets, vec![b"ok".to_vec()]);
        assert_eq!(
            out.debug.last().unwrap(),
            "Dropped an Ogg packet larger than 1048576 bytes"
        );
    }

    // parity: OggOpusTransformer._final:no-opus, OggOpusTransformer._final:end
    #[test]
    fn final_check() {
        let mut t = OggOpusTransformer::default();
        assert_eq!(
            t.finish(&mut TransformOutput::default()).unwrap_err().to_string(),
            "No Opus stream was found"
        );
        let mut t = OggOpusTransformer::default();
        t.transform(&packets_page(0, &[&opus_head()]), &mut TransformOutput::default())
            .unwrap();
        // A serial number of 0 is a stream like any other.
        assert!(t.finish(&mut TransformOutput::default()).is_ok());
    }
}
