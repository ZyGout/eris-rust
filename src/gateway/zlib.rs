//! The zlib-stream inflater of a compressed gateway connection (Eris uses `zlib-sync` or
//! `pako`): one zlib context for the whole connection, each message ending with a sync flush
//! (`00 00 FF FF`).

use flate2::{Decompress, FlushDecompress, Status};

/// The bytes that end every message of a zlib-stream connection.
pub(crate) const SUFFIX: [u8; 4] = [0x00, 0x00, 0xFF, 0xFF];

/// A streaming inflater (Eris's `_zlibSync`, created with 128 KiB chunks).
pub(crate) struct Inflater {
    context: Decompress,
    pending: Vec<u8>,
    chunk: usize,
}

impl std::fmt::Debug for Inflater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inflater")
            .field("pending", &self.pending.len())
            .finish()
    }
}

impl Inflater {
    /// A new inflater whose output grows by `chunk` bytes at a time.
    pub fn new(chunk: usize) -> Self {
        Self {
            context: Decompress::new(true),
            pending: Vec::new(),
            chunk,
        }
    }

    /// Adds data. When the data ends with the sync flush suffix, inflates everything pushed so
    /// far and returns the message; otherwise keeps it and returns `None`. A corrupt stream
    /// gives `Err` with the zlib code and message (Eris's `zlib error <code>: <message>`).
    pub fn push(&mut self, data: &[u8]) -> Option<Result<Vec<u8>, (i32, String)>> {
        self.pending.extend_from_slice(data);
        if data.len() < 4 || data[data.len() - 4..] != SUFFIX {
            return None;
        }
        let input = std::mem::take(&mut self.pending);
        Some(self.inflate(&input))
    }

    fn inflate(&mut self, input: &[u8]) -> Result<Vec<u8>, (i32, String)> {
        let mut out = Vec::with_capacity(self.chunk);
        let mut offset = 0;
        loop {
            if out.capacity() == out.len() {
                out.reserve(self.chunk);
            }
            let before_in = self.context.total_in();
            let status = self
                .context
                .decompress_vec(&input[offset..], &mut out, FlushDecompress::Sync)
                .map_err(|e| (-3, e.to_string()))?;
            offset += usize::try_from(self.context.total_in() - before_in).unwrap_or(0);
            match status {
                Status::StreamEnd => return Ok(out),
                Status::Ok | Status::BufError if offset >= input.len() && out.len() < out.capacity() => return Ok(out),
                Status::Ok | Status::BufError => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compress, Compression, FlushCompress};

    use super::*;

    fn compress_stream(messages: &[&str]) -> Vec<Vec<u8>> {
        let mut context = Compress::new(Compression::default(), true);
        messages
            .iter()
            .map(|m| {
                let mut out = Vec::with_capacity(m.len() + 64);
                context
                    .compress_vec(m.as_bytes(), &mut out, FlushCompress::Sync)
                    .expect("compress");
                out
            })
            .collect()
    }

    // parity: Shard._onWSMessage:zlib-flush, Shard._onWSMessage:zlib-partial
    #[test]
    fn inflates_a_shared_context_message_by_message() {
        let frames = compress_stream(&[r#"{"op":10}"#, r#"{"op":11}"#]);
        let mut inflater = Inflater::new(128 * 1024);
        assert!(frames.iter().all(|f| f.ends_with(&SUFFIX)));
        let first = inflater.push(&frames[0]).expect("complete").expect("valid");
        assert_eq!(first, br#"{"op":10}"#);
        // A message split in two: the first part waits for the rest.
        let (a, b) = frames[1].split_at(3);
        assert!(inflater.push(a).is_none());
        let second = inflater.push(b).expect("complete").expect("valid");
        assert_eq!(second, br#"{"op":11}"#);
    }

    // parity: Shard._onWSMessage:zlib-error
    #[test]
    fn a_corrupt_stream_is_an_error() {
        let mut inflater = Inflater::new(16);
        let mut garbage = Vec::new();
        garbage.write_all(&[0x78, 0x9c, 0xff, 0xff, 0xff]).unwrap();
        garbage.extend_from_slice(&SUFFIX);
        let err = inflater.push(&garbage).expect("complete").expect_err("corrupt");
        assert!(!err.1.is_empty());
    }

    #[test]
    fn large_messages_grow_the_output() {
        let big = "x".repeat(300_000);
        let frames = compress_stream(&[&big]);
        let mut inflater = Inflater::new(1024);
        let out = inflater.push(&frames[0]).expect("complete").expect("valid");
        assert_eq!(out.len(), big.len());
    }
}
