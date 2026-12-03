//! `WebmOpusTransformer`: splits a WebM (Matroska) Opus stream into Opus packets (Eris's
//! `WebmOpusTransformer`).

use std::fmt::Write as _;

use super::base_transformer::{BaseTransformer, Step, TransformOutput, Transformer, TransformerOptions};
use crate::error::{Error, Result};

/// The track type of audio tracks.
const TRACKTYPE_AUDIO: u8 = 2;

/// The largest element whose content is kept to be read; larger ones, and every unknown
/// element, are skipped without being buffered.
const MAX_LEAF_SIZE: u64 = 1024 * 1024;

/// Whether the reader expects an element id or its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Tag,
    Content,
}

/// What an element is: a master (children follow), a leaf of some type, or unknown (skipped).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TagType {
    Master,
    Leaf,
    Unknown,
}

/// An element being read.
#[derive(Debug, Clone)]
struct Tag {
    name: &'static str,
    kind: TagType,
    /// Where the element ends, in bytes from the start; `None` for an unknown (live) size.
    end: Option<u64>,
    size: u64,
}

/// Element events (Eris's `TAG_TYPE_START`, `TAG_TYPE_TAG`, `TAG_TYPE_END`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Start,
    Tag,
    End,
}

/// The known elements: name and kind.
fn schema(id: &[u8]) -> Option<(&'static str, TagType)> {
    use TagType::{Leaf, Master};
    Some(match id {
        [0xAE] => ("TrackEntry", Master),
        [0xD7] => ("TrackNumber", Leaf),
        [0x86] => ("CodecID", Leaf),
        [0x83] => ("TrackType", Leaf),
        [0x16, 0x54, 0xAE, 0x6B] => ("Tracks", Master),
        [0x63, 0xA2] => ("CodecPrivate", Leaf),
        [0xA3] => ("SimpleBlock", Leaf),
        [0x1A, 0x45, 0xDF, 0xA3] => ("EBML", Master),
        [0x18, 0x53, 0x80, 0x67] => ("Segment", Master),
        [0x11, 0x4D, 0x9B, 0x74] => ("SeekHead", Master),
        [0x15, 0x49, 0xA9, 0x66] => ("Info", Master),
        [0xE1] => ("Audio", Master),
        [0x1F, 0x43, 0xB6, 0x75] => ("Cluster", Master),
        _ => return None,
    })
}

/// A track being read, and the audio track once found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WebmTrack {
    /// The track number (first byte of its content).
    pub number: Option<u8>,
    /// The track type (first byte of its content).
    pub kind: Option<u8>,
}

/// The Opus head of the audio track (Eris's `codecData`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpusCodecData {
    /// Version.
    pub version: u8,
    /// Channels.
    pub channel_count: u8,
    /// Samples to skip at the start.
    pub pre_skip: u16,
    /// Sample rate of the original input.
    pub input_sample_rate: u32,
    /// Output gain.
    pub output_gain: u16,
    /// Channel mapping family.
    pub mapping_family: u8,
}

/// The demuxer of WebM Opus streams.
#[derive(Debug)]
pub struct WebmOpusTransformer {
    base: BaseTransformer,
    tag_stack: Vec<Tag>,
    state: State,
    /// Bytes consumed so far.
    total: u64,
    remainder: Vec<u8>,
    /// Bytes of the current element still to skip.
    skipping: Option<u64>,
    parsing_track: Option<WebmTrack>,
    first_audio_track: Option<WebmTrack>,
    codec_data: Option<OpusCodecData>,
}

impl Default for WebmOpusTransformer {
    fn default() -> Self {
        Self::new(TransformerOptions::default())
    }
}

/// The length of a variable-size integer from its first byte (Eris's `getVIntLength`): `Ok(None)`
/// when more data is needed, `Err` with the debug message when it is invalid.
fn vint_length(buf: &[u8], index: usize) -> std::result::Result<Option<usize>, String> {
    let Some(first) = buf.get(index) else {
        // The chunk ends exactly here: wait (Eris reads past the end and reports it as invalid).
        return Ok(None);
    };
    let Some(length) = (1..=8).find(|l| first & (1 << (8 - l)) != 0) else {
        let mut hex = String::new();
        for b in &buf[index..buf.len().min(index + 9)] {
            let _ = write!(hex, "{b:02x}");
        }
        return Err(format!("Error: VInt length 9 | {hex}"));
    };
    if index + length > buf.len() {
        return Ok(None);
    }
    Ok(Some(length))
}

impl WebmOpusTransformer {
    /// A demuxer with an empty element stack, reading an element id.
    pub fn new(options: TransformerOptions) -> Self {
        Self {
            base: BaseTransformer::new(options),
            tag_stack: Vec::new(),
            state: State::Tag,
            total: 0,
            remainder: Vec::new(),
            skipping: None,
            parsing_track: None,
            first_audio_track: None,
            codec_data: None,
        }
    }

    /// The audio track, once found.
    pub fn first_audio_track(&self) -> Option<WebmTrack> {
        self.first_audio_track
    }

    /// The Opus head of the audio track, once read.
    pub fn codec_data(&self) -> Option<OpusCodecData> {
        self.codec_data
    }

    /// Handles one element event (Eris's `process`).
    fn process(&mut self, event: Event, tag: &Tag, data: &[u8], out: &mut TransformOutput) -> Result<()> {
        if event == Event::Tag {
            if tag.name == "SimpleBlock" {
                // Before the audio track is known, blocks are skipped (Eris throws).
                if let Some(track) = self.first_audio_track
                    && data.first().map(|b| b & 0xF) == track.number
                {
                    out.packets.push(data.get(4..).unwrap_or_default().to_vec());
                    return Ok(());
                }
                if self.first_audio_track.is_none() {
                    return Ok(());
                }
            }
            if tag.name == "CodecPrivate" {
                let head = String::from_utf8_lossy(&data[..data.len().min(8)]).into_owned();
                if head != "OpusHead" || data.len() < 19 {
                    return Err(Error::Voice(format!("Invalid codec: {head}")));
                }
                self.codec_data = Some(OpusCodecData {
                    version: data[8],
                    channel_count: data[9],
                    pre_skip: u16::from_le_bytes([data[10], data[11]]),
                    input_sample_rate: u32::from_le_bytes([data[12], data[13], data[14], data[15]]),
                    output_gain: u16::from_le_bytes([data[16], data[17]]),
                    mapping_family: data[18],
                });
                return Ok(());
            }
        }
        if self.first_audio_track.is_none() {
            if tag.name == "TrackEntry" {
                match event {
                    Event::Start => self.parsing_track = Some(WebmTrack::default()),
                    Event::End => {
                        if let Some(track) = self.parsing_track.take()
                            && track.number.is_some_and(|n| n != 0)
                            && track.kind == Some(TRACKTYPE_AUDIO)
                        {
                            self.first_audio_track = Some(track);
                        }
                    }
                    Event::Tag => {}
                }
                return Ok(());
            }
            if let Some(track) = &mut self.parsing_track {
                if tag.name == "TrackNumber" {
                    track.number = data.first().copied();
                    return Ok(());
                }
                if tag.name == "TrackType" {
                    track.kind = data.first().copied();
                    return Ok(());
                }
            }
            if event == Event::End && tag.name == "Tracks" {
                return Err(Error::Voice("No audio track".to_string()));
            }
        }
        Ok(())
    }

    /// Reads the content of the current element (Eris's `readContent`); `false` when more data
    /// is needed.
    fn read_content(&mut self, buf: &[u8], index: &mut usize, out: &mut TransformOutput) -> Result<bool> {
        let tag = self.tag_stack.last().cloned().expect("a tag is open");
        if tag.kind == TagType::Master {
            self.process(Event::Start, &tag, &[], out)?;
            self.state = State::Tag;
            return Ok(true);
        }
        if self.skipping.is_none() && (tag.kind == TagType::Unknown || tag.size > MAX_LEAF_SIZE) {
            if tag.kind != TagType::Unknown {
                out.debug
                    .push(format!("Skipped a {} element of {} bytes", tag.name, tag.size));
            }
            self.skipping = Some(tag.size);
        }
        if let Some(remaining) = self.skipping {
            let available = (buf.len() - *index) as u64;
            let taken = remaining.min(available);
            *index += usize::try_from(taken).expect("at most the buffer length");
            self.total += taken;
            if taken < remaining {
                self.skipping = Some(remaining - taken);
                return Ok(false);
            }
            self.skipping = None;
            self.state = State::Tag;
            self.tag_stack.pop();
        } else {
            let size = usize::try_from(tag.size).expect("at most MAX_LEAF_SIZE");
            if buf.len() - *index < size {
                return Ok(false);
            }
            let data = buf[*index..*index + size].to_vec();
            *index += size;
            self.total += tag.size;
            self.state = State::Tag;
            self.tag_stack.pop();
            self.process(Event::Tag, &tag, &data, out)?;
        }
        while let Some(top) = self.tag_stack.last() {
            // An unknown size closes as soon as a child ends (Eris behavior).
            if top.end.is_some_and(|end| self.total < end) {
                break;
            }
            let top = self.tag_stack.pop().expect("checked");
            self.process(Event::End, &top, &[], out)?;
        }
        Ok(true)
    }

    /// Reads an element id and size (Eris's `readTag`); `false` when more data is needed. An
    /// invalid integer is reported as debug, then fails the stream (Eris keeps the bytes and
    /// stalls, buffering the rest of the stream).
    fn read_tag(&mut self, buf: &[u8], index: &mut usize, out: &mut TransformOutput) -> Result<bool> {
        let invalid = |out: &mut TransformOutput, debug: String| {
            out.debug.push(debug.clone());
            Err(Error::Voice(debug.trim_start_matches("Error: ").to_string()))
        };
        let tag_size = match vint_length(buf, *index) {
            Ok(Some(n)) => n,
            Ok(None) => return Ok(false),
            Err(debug) => return invalid(out, debug),
        };
        let size_length = match vint_length(buf, *index + tag_size) {
            Ok(Some(n)) => n,
            Ok(None) => return Ok(false),
            Err(debug) => return invalid(out, debug),
        };
        let id = &buf[*index..*index + tag_size];
        let (name, kind) = schema(id).unwrap_or(("unknown", TagType::Unknown));
        *index += tag_size;
        let marker_bits = 8 - size_length;
        let mut value = u64::from(buf[*index] & ((1u8 << marker_bits).wrapping_sub(1)));
        for i in 1..size_length {
            value = (value << 8) | u64::from(buf[*index + i]);
        }
        // All value bits set is the unknown (live) size, at every length.
        let unknown = value == (1u64 << (7 * size_length)) - 1;
        let start = self.total + tag_size as u64;
        let end = (!unknown).then(|| start + value + size_length as u64);
        *index += size_length;
        self.total += (tag_size + size_length) as u64;
        self.state = State::Content;
        self.tag_stack.push(Tag {
            name,
            kind,
            end,
            size: value,
        });
        Ok(true)
    }
}

impl Transformer for WebmOpusTransformer {
    fn base(&self) -> &BaseTransformer {
        &self.base
    }

    fn transform(&mut self, chunk: &[u8], out: &mut TransformOutput) -> Result<Step> {
        let mut buf = std::mem::take(&mut self.remainder);
        buf.extend_from_slice(chunk);
        let mut index = 0;
        while index < buf.len() {
            if self.state == State::Tag && !self.read_tag(&buf, &mut index, out)? {
                break;
            }
            if self.state == State::Content && !self.read_content(&buf, &mut index, out)? {
                break;
            }
        }
        if index < buf.len() {
            self.remainder = buf[index..].to_vec();
        }
        Ok(Step::Held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An element: id bytes, then the size as a variable integer of `size_len` bytes.
    fn element(id: &[u8], content: &[u8], size_len: usize) -> Vec<u8> {
        let mut v = id.to_vec();
        let size = content.len() as u64;
        let mut bytes = Vec::new();
        for i in (0..size_len).rev() {
            bytes.push(u8::try_from((size >> (8 * i)) & 0xFF).unwrap());
        }
        bytes[0] |= 1 << (8 - size_len);
        v.extend(bytes);
        v.extend_from_slice(content);
        v
    }

    fn opus_head() -> Vec<u8> {
        let mut h = b"OpusHead".to_vec();
        h.extend_from_slice(&[1, 2, 0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0]);
        h
    }

    /// A WebM stream with an audio track `track`, its Opus head and blocks.
    fn stream(track: u8, blocks: &[&[u8]]) -> Vec<u8> {
        let mut entry = element(&[0xD7], &[track], 1);
        entry.extend(element(&[0x83], &[TRACKTYPE_AUDIO], 1));
        entry.extend(element(&[0x63, 0xA2], &opus_head(), 1));
        let tracks = element(&[0x16, 0x54, 0xAE, 0x6B], &element(&[0xAE], &entry, 1), 2);
        let mut cluster = Vec::new();
        for b in blocks {
            let mut block = vec![0x80 | track, 0, 0, 0x80];
            block.extend_from_slice(b);
            cluster.extend(element(&[0xA3], &block, 2));
        }
        let mut segment = tracks;
        segment.extend(element(&[0x1F, 0x43, 0xB6, 0x75], &cluster, 4));
        let mut out = element(&[0x1A, 0x45, 0xDF, 0xA3], &[], 1);
        out.extend(element(&[0x18, 0x53, 0x80, 0x67], &segment, 8));
        out
    }

    // parity: WebmOpusTransformer.constructor:state, WebmOpusTransformer.process:simple-block, WebmOpusTransformer.process:codec-data, WebmOpusTransformer.process:track-entry, WebmOpusTransformer.readContent:master, WebmOpusTransformer.readContent:leaf, WebmOpusTransformer.readTag:schema, WebmOpusTransformer.readTag:size, WebmOpusTransformer.getVIntLength:length, WebmOpusTransformer._transform:complete
    #[test]
    fn demuxes_blocks() {
        let mut t = WebmOpusTransformer::default();
        assert!(t.first_audio_track().is_none());
        let mut out = TransformOutput::default();
        let step = t.transform(&stream(1, &[b"one", b"two"]), &mut out).unwrap();
        assert_eq!(step, Step::Held);
        assert_eq!(out.packets, vec![b"one".to_vec(), b"two".to_vec()]);
        assert_eq!(
            t.first_audio_track(),
            Some(WebmTrack {
                number: Some(1),
                kind: Some(2)
            })
        );
        let codec = t.codec_data().unwrap();
        assert_eq!((codec.version, codec.channel_count, codec.pre_skip), (1, 2, 312));
        assert_eq!(codec.input_sample_rate, 48000);
    }

    // parity: WebmOpusTransformer.readContent:need-more, WebmOpusTransformer.readTag:need-more, WebmOpusTransformer.getVIntLength:need-more, WebmOpusTransformer._transform:remainder, WebmOpusTransformer.getVIntLength:past-end
    #[test]
    fn byte_by_byte() {
        let data = stream(2, &[b"aaa", b"bbbb"]);
        let mut t = WebmOpusTransformer::default();
        let mut out = TransformOutput::default();
        for b in &data {
            t.transform(std::slice::from_ref(b), &mut out).unwrap();
        }
        assert_eq!(out.packets, vec![b"aaa".to_vec(), b"bbbb".to_vec()]);
        // Ending exactly after an element id never reports an invalid integer.
        assert!(out.debug.is_empty(), "{:?}", out.debug);
    }

    // parity: WebmOpusTransformer.getVIntLength:invalid, WebmOpusTransformer.process:codec-private, WebmOpusTransformer.process:no-audio, WebmOpusTransformer.process:simple-block-before-tracks
    #[test]
    fn errors() {
        let mut t = WebmOpusTransformer::default();
        let mut out = TransformOutput::default();
        let err = t.transform(&[0x00, 0x01, 0x02], &mut out).unwrap_err();
        assert_eq!(out.debug, vec!["Error: VInt length 9 | 000102"]);
        assert_eq!(err.to_string(), "VInt length 9 | 000102");
        // A codec other than Opus.
        let mut t = WebmOpusTransformer::default();
        let err = t
            .transform(&element(&[0x63, 0xA2], b"VorbisXXXXXXXXXXXXXXX", 1), &mut out)
            .unwrap_err();
        assert_eq!(err.to_string(), "Invalid codec: VorbisXX");
        // Tracks without an audio track.
        let mut entry = element(&[0xD7], &[1], 1);
        entry.extend(element(&[0x83], &[1], 1));
        let tracks = element(&[0x16, 0x54, 0xAE, 0x6B], &element(&[0xAE], &entry, 1), 2);
        let mut t = WebmOpusTransformer::default();
        assert_eq!(
            t.transform(&tracks, &mut out).unwrap_err().to_string(),
            "No audio track"
        );
        // A block before the tracks is skipped.
        let mut t = WebmOpusTransformer::default();
        let mut out = TransformOutput::default();
        t.transform(&element(&[0xA3], &[0x81, 0, 0, 0x80, 9], 1), &mut out)
            .unwrap();
        assert!(out.packets.is_empty());
    }

    // parity: WebmOpusTransformer.readTag:unknown-size, WebmOpusTransformer.readTag:large-size, WebmOpusTransformer.readContent:unknown-size-close, WebmOpusTransformer.readContent:skip
    #[test]
    fn sizes() {
        // An unknown size in 1-byte form (0xFF) opens a live master.
        let mut live = vec![0x18, 0x53, 0x80, 0x67, 0xFF];
        let mut entry = element(&[0xD7], &[1], 1);
        entry.extend(element(&[0x83], &[TRACKTYPE_AUDIO], 1));
        live.extend(element(&[0x16, 0x54, 0xAE, 0x6B], &element(&[0xAE], &entry, 1), 1));
        let mut block = vec![0x81, 0, 0, 0x80];
        block.extend_from_slice(b"live");
        live.extend(element(&[0xA3], &block, 1));
        let mut t = WebmOpusTransformer::default();
        let mut out = TransformOutput::default();
        t.transform(&live, &mut out).unwrap();
        assert_eq!(out.packets, vec![b"live".to_vec()]);
        // A 9 MiB unknown element is skipped with its 64-bit size, then the next one is read.
        let big = vec![0u8; 9 * 1024 * 1024];
        let mut data = element(&[0xEC], &big, 4);
        data.extend(element(&[0xA3], &block, 1));
        let mut t = WebmOpusTransformer {
            first_audio_track: Some(WebmTrack {
                number: Some(1),
                kind: Some(2),
            }),
            ..WebmOpusTransformer::default()
        };
        let mut out = TransformOutput::default();
        for piece in data.chunks(64 * 1024) {
            t.transform(piece, &mut out).unwrap();
            // Skipped content is not buffered.
            assert!(t.remainder.len() < 64 * 1024);
        }
        assert_eq!(out.packets, vec![b"live".to_vec()]);
        assert!(out.debug.is_empty());
        // A known element larger than 1 MiB is skipped too, with a debug message.
        let mut huge = vec![0x81, 0, 0, 0x80];
        huge.resize(2 * 1024 * 1024, 7);
        let mut data = element(&[0xA3], &huge, 4);
        data.extend(element(&[0xA3], &block, 1));
        let mut out = TransformOutput::default();
        t.transform(&data, &mut out).unwrap();
        assert_eq!(out.packets, vec![b"live".to_vec()]);
        assert_eq!(out.debug, vec!["Skipped a SimpleBlock element of 2097152 bytes"]);
    }
}
