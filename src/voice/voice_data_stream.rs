//! `VoiceDataStream`: the incoming voice data of one type (Eris's `VoiceDataStream`).

use std::fmt;
use std::sync::Arc;

use super::emitter::Emitter;
use crate::id::UserId;

/// The type of the received data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VoiceDataType {
    /// Opus packets as received.
    Opus,
    /// Decoded 16-bit stereo 48 kHz PCM.
    Pcm,
}

impl VoiceDataType {
    /// Eris's name of the type.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Opus => "opus",
            Self::Pcm => "pcm",
        }
    }
}

/// A received voice packet (Eris's `data` event: `data, userID, timestamp, sequence`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceData {
    /// The Opus frame or the decoded PCM.
    pub data: Vec<u8>,
    /// Who sent it, once a SPEAKING message mapped its SSRC.
    pub user_id: Option<UserId>,
    /// The RTP timestamp.
    pub timestamp: u32,
    /// The RTP sequence number.
    pub sequence: u16,
}

/// The stream of received voice data of one type. Cloning gives a handle to the same stream.
#[derive(Clone)]
pub struct VoiceDataStream(Arc<(VoiceDataType, Emitter<VoiceData>)>);

impl fmt::Debug for VoiceDataStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VoiceDataStream").field("type", &self.0.0).finish()
    }
}

impl PartialEq for VoiceDataStream {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl VoiceDataStream {
    /// A stream of a type (Eris's constructor).
    pub fn new(kind: VoiceDataType) -> Self {
        Self(Arc::new((kind, Emitter::default())))
    }

    /// The type of the data (Eris's `type`).
    pub fn kind(&self) -> VoiceDataType {
        self.0.0
    }

    /// The received packets (Eris's `data` events).
    pub fn events(&self) -> &Emitter<VoiceData> {
        &self.0.1
    }

    /// A stream of the received packets.
    pub fn subscribe(&self) -> tokio::sync::mpsc::UnboundedReceiver<Arc<VoiceData>> {
        self.0.1.subscribe()
    }

    pub(crate) fn emit(&self, data: VoiceData) {
        self.0.1.emit(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // parity: VoiceDataStream.constructor:type, VoiceDataStream.constructor:emitter
    #[test]
    fn stream() {
        let s = VoiceDataStream::new(VoiceDataType::Pcm);
        assert_eq!(s.kind(), VoiceDataType::Pcm);
        assert_eq!(s.kind().as_str(), "pcm");
        assert_eq!(VoiceDataType::Opus.as_str(), "opus");
        let mut rx = s.subscribe();
        let data = VoiceData {
            data: vec![1, 2],
            user_id: Some(UserId::new(5)),
            timestamp: 9,
            sequence: 3,
        };
        s.emit(data.clone());
        assert_eq!(*rx.try_recv().unwrap(), data);
    }
}
