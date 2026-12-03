//! The transport encryption of voice packets: the two `rtpsize` AEAD modes Discord offers.

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::XChaCha20Poly1305;

use crate::error::{Error, Result};

/// The transport encryption mode of a connection (Eris's `mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EncryptionMode {
    /// `aead_aes256_gcm_rtpsize`: AES-256-GCM, 12-byte nonce.
    Aes256GcmRtpsize,
    /// `aead_xchacha20_poly1305_rtpsize`: XChaCha20-Poly1305, 24-byte nonce.
    XChaCha20Poly1305Rtpsize,
}

impl EncryptionMode {
    /// The modes the port supports, in order of preference (Eris's
    /// `getAvailableEncryptionModes`: both are compiled in).
    pub const AVAILABLE: [EncryptionMode; 2] = [Self::Aes256GcmRtpsize, Self::XChaCha20Poly1305Rtpsize];

    /// Discord's name of the mode.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Aes256GcmRtpsize => "aead_aes256_gcm_rtpsize",
            Self::XChaCha20Poly1305Rtpsize => "aead_xchacha20_poly1305_rtpsize",
        }
    }

    /// The mode of a Discord name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::AVAILABLE.into_iter().find(|m| m.as_str() == name)
    }

    /// The nonce size of the mode.
    pub fn nonce_size(self) -> usize {
        match self {
            Self::Aes256GcmRtpsize => 12,
            Self::XChaCha20Poly1305Rtpsize => 24,
        }
    }

    /// Encrypts with the header as additional data: the ciphertext followed by the 16-byte tag.
    pub(crate) fn seal(self, key: &[u8], nonce: &[u8], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
        let payload = Payload { msg: plaintext, aad };
        let failed = |_| Error::Voice("Voice packet encryption failed".into());
        match self {
            Self::Aes256GcmRtpsize => Aes256Gcm::new_from_slice(key)
                .map_err(|_| Error::Voice("Invalid voice secret key".into()))?
                .encrypt(
                    nonce.try_into().map_err(|_| Error::Voice("Invalid nonce".into()))?,
                    payload,
                )
                .map_err(failed),
            Self::XChaCha20Poly1305Rtpsize => XChaCha20Poly1305::new_from_slice(key)
                .map_err(|_| Error::Voice("Invalid voice secret key".into()))?
                .encrypt(
                    nonce.try_into().map_err(|_| Error::Voice("Invalid nonce".into()))?,
                    payload,
                )
                .map_err(failed),
        }
    }

    /// Decrypts ciphertext and tag with the header as additional data; `None` when it does not
    /// authenticate.
    pub(crate) fn open(self, key: &[u8], nonce: &[u8], aad: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
        let payload = Payload { msg: ciphertext, aad };
        match self {
            Self::Aes256GcmRtpsize => Aes256Gcm::new_from_slice(key)
                .ok()?
                .decrypt(nonce.try_into().ok()?, payload)
                .ok(),
            Self::XChaCha20Poly1305Rtpsize => XChaCha20Poly1305::new_from_slice(key)
                .ok()?
                .decrypt(nonce.try_into().ok()?, payload)
                .ok(),
        }
    }
}
