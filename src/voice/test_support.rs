//! A simulated voice server for the tests: the voice gateway (a mock WebSocket the test drives),
//! a UDP endpoint that answers IP discovery and exchanges encrypted RTP packets, and the DAVE
//! external sender (played with openmls, as Discord's voice server does).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use openmls::prelude::tls_codec::Serialize as _;
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;
use serde_json::{Value, json};
use tokio::net::UdpSocket;

use super::voice_connection::{
    EncryptionMode, VoiceConnectData, VoiceConnection, VoiceConnectionEvent, VoiceConnectionOptions,
};
use crate::gateway::test_support::{MockGateway, MockSocket};
use crate::id::{ChannelId, GuildId, UserId};

/// The secret key the server hands out.
pub(crate) const KEY: [u8; 32] = [7; 32];
/// The SSRC the server gives the bot.
pub(crate) const SSRC: u32 = 4242;
/// The bot user.
pub(crate) const BOT: u64 = 1;
/// The guild of the connections.
pub(crate) const GUILD: u64 = 100;
/// The voice channel.
pub(crate) const CHANNEL: u64 = 201;

pub(crate) struct VoiceServer {
    pub gateway: MockGateway,
    pub udp: Arc<UdpSocket>,
}

pub(crate) fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

impl VoiceServer {
    pub async fn start() -> Self {
        Self {
            gateway: MockGateway::start().await,
            udp: Arc::new(UdpSocket::bind("127.0.0.1:0").await.expect("bind")),
        }
    }

    /// The endpoint of a voice server update.
    pub fn endpoint(&self) -> String {
        format!("127.0.0.1:{}", self.gateway.port())
    }

    pub fn udp_port(&self) -> u16 {
        self.udp.local_addr().expect("address").port()
    }

    /// The data of a voice server update for this server.
    pub fn data(&self) -> VoiceConnectData {
        VoiceConnectData {
            channel_id: Some(ChannelId::new(CHANNEL)),
            endpoint: Some(self.endpoint()),
            token: Some("voice-token".into()),
            session_id: Some("session".into()),
            user_id: Some(UserId::new(BOT)),
        }
    }

    pub async fn accept(&self) -> MockSocket {
        self.gateway.accept().await
    }

    /// The next datagram (5 seconds at most).
    pub async fn recv_udp(&self) -> (Vec<u8>, SocketAddr) {
        let mut buf = vec![0u8; 4096];
        let (n, from) = tokio::time::timeout(Duration::from_secs(5), self.udp.recv_from(&mut buf))
            .await
            .expect("a datagram within 5 s")
            .expect("receive");
        buf.truncate(n);
        (buf, from)
    }

    /// Answers the next IP discovery request (type 2, the address and port of the client).
    pub async fn answer_discovery(&self) -> SocketAddr {
        loop {
            let (packet, from) = self.recv_udp().await;
            if packet.len() == 74 && packet[0..2] == [0, 1] {
                let mut answer = [0u8; 74];
                answer[0..2].copy_from_slice(&2u16.to_be_bytes());
                answer[2..4].copy_from_slice(&70u16.to_be_bytes());
                answer[4..8].copy_from_slice(&packet[4..8]);
                let ip = from.ip().to_string();
                answer[8..8 + ip.len()].copy_from_slice(ip.as_bytes());
                answer[72..74].copy_from_slice(&from.port().to_be_bytes());
                self.udp.send_to(&answer, from).await.expect("send");
                return from;
            }
        }
    }

    /// The handshake from IDENTIFY to SESSION_DESCRIPTION; returns the IDENTIFY and the address
    /// of the client.
    pub async fn handshake(
        &self,
        socket: &mut MockSocket,
        mode: EncryptionMode,
        dave_version: u16,
    ) -> (Value, SocketAddr) {
        let identify = socket.recv_op(0).await;
        socket.send(json!({ "op": 8, "d": { "heartbeat_interval": 45000.0 } }));
        // AES-256-GCM is preferred when offered; XChaCha20 is offered alone to be chosen.
        let modes = match mode {
            EncryptionMode::Aes256GcmRtpsize => {
                json!([
                    "aead_xchacha20_poly1305_rtpsize",
                    "aead_aes256_gcm_rtpsize",
                    "xsalsa20_poly1305"
                ])
            }
            EncryptionMode::XChaCha20Poly1305Rtpsize => json!(["aead_xchacha20_poly1305_rtpsize", "xsalsa20_poly1305"]),
        };
        socket.send(json!({ "op": 2, "d": {
            "ssrc": SSRC, "ip": "127.0.0.1", "port": self.udp_port(), "modes": modes,
        }}));
        let client = self.answer_discovery().await;
        let select = socket.recv_op(1).await;
        socket.send(json!({ "op": 4, "seq": 3, "d": {
            "mode": select["d"]["data"]["mode"].as_str().unwrap_or(mode.as_str()),
            "secret_key": KEY.to_vec(),
            "dave_protocol_version": dave_version,
        }}));
        (identify, client)
    }

    /// Sends an RTP packet with Opus payload to the client.
    pub async fn send_rtp(&self, to: SocketAddr, mode: EncryptionMode, packet: &RtpPacket) {
        let bytes = packet.seal(mode);
        self.udp.send_to(&bytes, to).await.expect("send");
    }

    /// Decrypts an RTP packet of the client: header, payload.
    pub fn open_rtp(mode: EncryptionMode, packet: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        let end = packet.len() - 4;
        let mut nonce = vec![0u8; mode.nonce_size()];
        nonce[..4].copy_from_slice(&packet[end..]);
        let payload = mode.open(&KEY, &nonce, &packet[..12], &packet[12..end])?;
        Some((packet[..12].to_vec(), payload))
    }
}

/// An RTP packet the server sends.
pub(crate) struct RtpPacket {
    pub sequence: u16,
    pub timestamp: u32,
    pub ssrc: u32,
    pub payload: Vec<u8>,
    pub csrcs: Vec<u32>,
    /// Extension data (4-byte words), carried in the encrypted part.
    pub extension: Option<Vec<u8>>,
    pub padding: u8,
    pub nonce: u32,
}

impl RtpPacket {
    pub fn new(sequence: u16, ssrc: u32, payload: &[u8]) -> Self {
        Self {
            sequence,
            timestamp: u32::from(sequence) * 960,
            ssrc,
            payload: payload.to_vec(),
            csrcs: Vec::new(),
            extension: None,
            padding: 0,
            nonce: u32::from(sequence),
        }
    }

    /// The bytes as the rtpsize modes encrypt them: header, CSRCs and extension header in clear.
    pub fn seal(&self, mode: EncryptionMode) -> Vec<u8> {
        let mut header = vec![0x80 | u8::try_from(self.csrcs.len()).unwrap(), 0x78];
        if self.extension.is_some() {
            header[0] |= 0x10;
        }
        if self.padding > 0 {
            header[0] |= 0x20;
        }
        header.extend_from_slice(&self.sequence.to_be_bytes());
        header.extend_from_slice(&self.timestamp.to_be_bytes());
        header.extend_from_slice(&self.ssrc.to_be_bytes());
        for c in &self.csrcs {
            header.extend_from_slice(&c.to_be_bytes());
        }
        let mut plain = Vec::new();
        if let Some(ext) = &self.extension {
            header.extend_from_slice(&[0xBE, 0xDE]);
            header.extend_from_slice(&u16::try_from(ext.len() / 4).unwrap().to_be_bytes());
            plain.extend_from_slice(ext);
        }
        plain.extend_from_slice(&self.payload);
        if self.padding > 0 {
            plain.extend(std::iter::repeat_n(0, usize::from(self.padding) - 1));
            plain.push(self.padding);
        }
        let mut nonce = vec![0u8; mode.nonce_size()];
        nonce[..4].copy_from_slice(&self.nonce.to_be_bytes());
        let sealed = mode.seal(&KEY, &nonce, &header, &plain).expect("seal");
        let mut out = header;
        out.extend(sealed);
        out.extend_from_slice(&nonce[..4]);
        out
    }
}

/// A connection to the simulated server.
pub(crate) fn connection(options: VoiceConnectionOptions) -> VoiceConnection {
    let vc = VoiceConnection::new(GuildId::new(GUILD), options);
    vc.set_insecure();
    vc
}

/// Waits for an event a function selects (5 seconds at most).
pub(crate) async fn until<T>(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<VoiceConnectionEvent>>,
    mut f: impl FnMut(&VoiceConnectionEvent) -> Option<T>,
) -> T {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let e = rx.recv().await.expect("the connection is alive");
            if let Some(r) = f(&e) {
                return r;
            }
        }
    })
    .await
    .expect("the event within 5 s")
}

/// The events received so far.
pub(crate) fn drain(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<VoiceConnectionEvent>>,
) -> Vec<Arc<VoiceConnectionEvent>> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        out.push(e);
    }
    out
}

/// A connected, ready connection with its server socket and client address.
pub(crate) struct Connected {
    pub server: VoiceServer,
    pub vc: VoiceConnection,
    pub socket: MockSocket,
    pub client: SocketAddr,
    pub events: tokio::sync::mpsc::UnboundedReceiver<Arc<VoiceConnectionEvent>>,
    /// The events until `ready`.
    pub seen: Vec<Arc<VoiceConnectionEvent>>,
}

pub(crate) async fn connected_with(
    options: VoiceConnectionOptions,
    mode: EncryptionMode,
    dave_version: u16,
) -> Connected {
    let server = VoiceServer::start().await;
    let vc = connection(options);
    let mut events = vc.subscribe();
    vc.connect(server.data());
    let mut socket = server.accept().await;
    let (_, client) = server.handshake(&mut socket, mode, dave_version).await;
    let mut seen = Vec::new();
    until(&mut events, |e| {
        seen.push(Arc::new(e.clone()));
        matches!(e, VoiceConnectionEvent::Ready).then_some(())
    })
    .await;
    Connected {
        server,
        vc,
        socket,
        client,
        events,
        seen,
    }
}

/// A ready connection without DAVE, with AES-256-GCM.
pub(crate) async fn connected() -> Connected {
    connected_with(VoiceConnectionOptions::default(), EncryptionMode::Aes256GcmRtpsize, 0).await
}

/// The voice server's DAVE external sender (openmls).
pub(crate) struct ExternalSender {
    provider: OpenMlsRustCrypto,
    group_id: GroupId,
    signer: SignatureKeyPair,
    sender: openmls::extensions::ExternalSender,
}

impl ExternalSender {
    /// The external sender of a channel's group.
    pub fn new(channel: u64) -> Self {
        let ciphersuite = Ciphersuite::MLS_128_DHKEMP256_AES128GCM_SHA256_P256;
        let signer = SignatureKeyPair::new(ciphersuite.signature_algorithm()).expect("key pair");
        let sender = openmls::extensions::ExternalSender::new(
            signer.public().into(),
            BasicCredential::new(vec![0x00, 0x01, 0x01, 0x00]).into(),
        );
        Self {
            provider: OpenMlsRustCrypto::default(),
            group_id: GroupId::from_slice(&channel.to_be_bytes()),
            signer,
            sender,
        }
    }

    /// The serialized sender (the payload of DAVE_MLS_EXTERNAL_SENDER).
    pub fn marshalled(&self) -> Vec<u8> {
        self.sender.tls_serialize_detached().expect("serialize")
    }

    /// An add proposal for a key package, at an epoch (the payload of DAVE_MLS_PROPOSALS after the
    /// operation byte).
    pub fn propose_add(&self, epoch: u64, key_package: &[u8]) -> Vec<u8> {
        let key_package = KeyPackageIn::tls_deserialize_exact_bytes(key_package)
            .expect("key package")
            .validate(self.provider.crypto(), ProtocolVersion::Mls10)
            .expect("valid key package");
        let message = ExternalProposal::new_add::<OpenMlsRustCrypto>(
            key_package,
            self.group_id.clone(),
            GroupEpoch::from(epoch),
            &self.signer,
            SenderExtensionIndex::new(0),
        )
        .expect("proposal");
        VLBytes::new(message.tls_serialize_detached().expect("serialize"))
            .tls_serialize_detached()
            .expect("serialize")
    }
}

impl ExternalSender {
    /// A remove proposal for the member at a leaf index, at an epoch.
    pub fn propose_remove(&self, epoch: u64, leaf: u32) -> Vec<u8> {
        let message = ExternalProposal::new_remove::<OpenMlsRustCrypto>(
            LeafNodeIndex::new(leaf),
            self.group_id.clone(),
            GroupEpoch::from(epoch),
            &self.signer,
            SenderExtensionIndex::new(0),
        )
        .expect("proposal");
        VLBytes::new(message.tls_serialize_detached().expect("serialize"))
            .tls_serialize_detached()
            .expect("serialize")
    }
}

/// A binary message of the voice server: sequence, opcode, payload.
pub(crate) fn binary(sequence: u16, op: u8, payload: &[u8]) -> Vec<u8> {
    let mut m = sequence.to_be_bytes().to_vec();
    m.push(op);
    m.extend_from_slice(payload);
    m
}

/// Splits the payload of DAVE_MLS_COMMIT_WELCOME into the commit and the welcome.
pub(crate) fn split_commit_welcome(data: &[u8]) -> (Vec<u8>, Option<Vec<u8>>) {
    use openmls::prelude::tls_codec::Deserialize as _;
    let mut cursor = data;
    MlsMessageIn::tls_deserialize(&mut cursor).expect("a commit");
    let commit_len = data.len() - cursor.len();
    let welcome = (!cursor.is_empty()).then(|| cursor.to_vec());
    (data[..commit_len].to_vec(), welcome)
}

/// The binary messages (hex decoded) a socket received, in order, skipping JSON ones.
pub(crate) async fn recv_binary(socket: &mut MockSocket) -> Vec<u8> {
    loop {
        let p = socket.recv().await;
        if let Some(h) = p.get("binary").and_then(Value::as_str) {
            return unhex(h);
        }
    }
}
