//! The UDP side of a voice connection: the socket, IP discovery, sending encrypted audio frames
//! and receiving voice (Eris's `sendUDPPacket`, `_sendAudioFrame`, `_onUDPMessage`...).

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::Arc;

use davey::MediaType;
use serde_json::json;
use tokio::net::UdpSocket;
use tokio::task::AbortHandle;

use super::crypto::EncryptionMode;
use super::{Ctx, SILENCE_FRAME, TimerKind, VoiceConnection, now};
use crate::constants::VoiceOpcode;
use crate::error::{Error, Result};
use crate::id::UserId;
use crate::util::opus::create_opus;
use crate::voice::voice_data_stream::{VoiceData, VoiceDataStream, VoiceDataType};

/// The RTP header size.
pub(crate) const RTP_HEADER_SIZE: usize = 12;
/// The AEAD tag size.
pub(crate) const AUTH_TAG_SIZE: usize = 16;
/// The nonce suffix appended to each packet.
pub(crate) const NONCE_SUFFIX_SIZE: usize = 4;
/// The NAT keep-alive packet sent with each heartbeat.
pub(crate) const UDP_KEEP_ALIVE: [u8; 4] = [0x80, 0xC8, 0x00, 0x00];
/// How long IP discovery may take.
const IP_DISCOVERY_TIMEOUT: u64 = 10_000;
/// DAVE: no recovery more often than this, and others decrypting this recently means the
/// session is fine.
pub(crate) const DAVE_RECOVERY_INTERVAL: i64 = 10_000;

/// The UDP socket of a connection.
pub(crate) struct UdpHandle {
    /// The socket for sending: a non-blocking clone, which sends at once (tokio's `try_send_to`
    /// refuses until its reactor has seen the socket writable).
    pub sender: std::net::UdpSocket,
    pub generation: u64,
    pub target: SocketAddr,
    /// The mode chosen at READY, sent with SELECT_PROTOCOL once the IP is discovered.
    pub selected_mode: EncryptionMode,
    /// Whether the IP discovery answer is still awaited.
    pub discovering: bool,
    task: AbortHandle,
}

impl Drop for UdpHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Whether a frame is DAVE encrypted (it ends with the 0xFAFA marker).
pub(crate) fn is_dave_frame(frame: &[u8]) -> bool {
    frame.len() > 2 && frame[frame.len() - 1] == 0xFA && frame[frame.len() - 2] == 0xFA
}

/// Whether a frame is the Opus silence frame (never end-to-end encrypted).
pub(crate) fn is_silence_frame(frame: &[u8]) -> bool {
    frame == SILENCE_FRAME
}

impl VoiceConnection {
    /// A datagram of a UDP socket arrived.
    pub(crate) fn on_udp_message(&self, generation: u64, from: SocketAddr, data: &[u8]) {
        self.run(|ctx| ctx.on_udp_message(generation, from, data));
    }

    /// A UDP socket failed.
    pub(crate) fn on_udp_error(&self, generation: u64, error: Error) {
        self.run(|ctx| ctx.on_udp_error(generation, error));
    }

    /// A UDP socket closed.
    pub(crate) fn on_udp_close(&self, generation: u64, error: Option<Error>) {
        self.run(|ctx| ctx.on_udp_close(generation, error));
    }

    /// Sends an Opus frame with the next sequence number and timestamp (Eris's
    /// `sendAudioFrame`; `frame_size` defaults to the connection's 960 samples).
    pub fn send_audio_frame(&self, frame: &[u8], frame_size: Option<usize>) {
        self.run(|ctx| ctx.send_audio_frame(frame, frame_size.unwrap_or(super::FRAME_SIZE)));
    }

    /// Sends a raw packet through the UDP socket (Eris's `sendUDPPacket`); dropped without
    /// socket.
    pub fn send_udp_packet(&self, packet: &[u8]) {
        self.run(|ctx| ctx.send_udp_packet(packet));
    }

    /// The stream of received voice of a type (Eris's `receive`), created on first use; receiving
    /// starts when the first stream is created.
    pub fn receive(&self, kind: VoiceDataType) -> VoiceDataStream {
        self.run(|ctx| ctx.receive(kind))
    }

    /// Starts listening to the UDP socket for voice (Eris's `registerReceiveEventHandler`).
    pub fn register_receive_event_handler(&self) {
        self.run(|ctx| ctx.register_receive_event_handler());
    }

    /// Sends an already encoded frame with the current counters (Eris's `_sendAudioFrame`), for
    /// shared streams.
    pub(crate) fn send_frame(&self, frame: &[u8]) {
        self.run(|ctx| ctx.send_frame(frame));
    }
}

impl Ctx<'_> {
    /// Opens the UDP socket for the server address (Eris's `Dgram.createSocket`).
    pub(crate) fn open_udp(&mut self, ip: &str, port: u16, mode: EncryptionMode) -> Result<()> {
        let target = (ip, port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| Error::Voice(format!("Invalid voice server address: {ip}:{port}")))?;
        let bind = if target.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
        let std_socket = std::net::UdpSocket::bind(bind)?;
        std_socket.set_nonblocking(true)?;
        let sender = std_socket.try_clone()?;
        let socket = Arc::new(UdpSocket::from_std(std_socket)?);
        self.st.udp_generation += 1;
        let generation = self.st.udp_generation;
        let weak = self.vc.me.clone();
        let reader = Arc::clone(&socket);
        let task = tokio::spawn(async move {
            // The largest UDP payload: no datagram is cut short (Windows would fail the read).
            let mut buf = vec![0u8; 65_536];
            loop {
                match reader.recv_from(&mut buf).await {
                    Ok((n, from)) => match weak.upgrade() {
                        Some(vc) => VoiceConnection { inner: vc }.on_udp_message(generation, from, &buf[..n]),
                        None => return,
                    },
                    // What libuv ignores on Windows: an ICMP "port unreachable" (WSAECONNRESET) or
                    // "TTL expired" (WSAENETRESET, 10052), an oversized datagram (WSAEMSGSIZE,
                    // 10040); and a spurious wake-up. Keep reading.
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::WouldBlock
                        ) || matches!(e.raw_os_error(), Some(10040 | 10052)) => {}
                    Err(e) => {
                        if let Some(vc) = weak.upgrade() {
                            let vc = VoiceConnection { inner: vc };
                            vc.on_udp_error(generation, e.into());
                            vc.on_udp_close(generation, None);
                        }
                        return;
                    }
                }
            }
        })
        .abort_handle();
        self.st.udp = Some(UdpHandle {
            sender,
            generation,
            target,
            selected_mode: mode,
            discovering: true,
            task,
        });
        Ok(())
    }

    /// Sends the IP discovery request and arms its timeout.
    pub(crate) fn start_ip_discovery(&mut self) {
        self.st.ip_discovery_timeout = Some(self.timer(IP_DISCOVERY_TIMEOUT, TimerKind::IpDiscovery));
        let mut request = [0u8; 74];
        request[0..2].copy_from_slice(&1u16.to_be_bytes());
        request[2..4].copy_from_slice(&70u16.to_be_bytes());
        request[4..8].copy_from_slice(&self.st.ssrc.unwrap_or(0).to_be_bytes());
        self.send_udp_packet(&request);
    }

    fn on_udp_message(&mut self, generation: u64, from: SocketAddr, data: &[u8]) {
        let ssrc = self.st.ssrc.unwrap_or(0);
        let Some(udp) = self.st.udp.as_mut().filter(|u| u.generation == generation) else {
            return;
        };
        // Only the voice server is heard (Eris takes any datagram).
        if from != udp.target {
            return;
        }
        if udp.discovering {
            // The answer: type 2, length 70, our SSRC; anything else is not it.
            if data.len() != 74 || data[0..4] != [0, 2, 0, 70] || data[4..8] != ssrc.to_be_bytes() {
                return;
            }
            udp.discovering = false;
            let mode = udp.selected_mode;
            self.ip_discovered(data, mode);
        }
        if self.st.receive_socket == Some(generation) {
            self.on_rtp(data);
        }
    }

    /// The IP discovery answer: the external address (ASCII from byte 8 to the first zero byte)
    /// and port (last 2 bytes), then SELECT_PROTOCOL.
    fn ip_discovered(&mut self, packet: &[u8], mode: EncryptionMode) {
        self.st.ip_discovery_timeout = None;
        let end = packet.iter().skip(8).position(|b| *b == 0).map(|i| i + 8);
        let (Some(end), true) = (end, packet.len() >= 10) else {
            // Eris loops forever on an answer without zero byte.
            self.disconnect(Some(Error::Voice("Voice IP discovery failed".into())), false);
            return;
        };
        let local_ip = String::from_utf8_lossy(&packet[8..end]).into_owned();
        let local_port = u16::from_be_bytes([packet[packet.len() - 2], packet[packet.len() - 1]]);
        let hex: String = packet.iter().map(|b| format!("{b:02x}")).collect();
        self.debug(format!("Discovered IP: {local_ip}:{local_port} ({hex})"));
        self.send_ws(
            VoiceOpcode::SelectProtocol,
            json!({
                "protocol": "udp",
                "data": { "address": local_ip, "port": local_port, "mode": mode.as_str() },
            }),
        );
    }

    fn on_udp_error(&mut self, generation: u64, error: Error) {
        if self.st.udp.as_ref().is_none_or(|u| u.generation != generation) {
            return;
        }
        let message = error.to_string();
        self.error(Error::Voice(message.clone()));
        if self.st.ready || self.st.connecting {
            self.disconnect(Some(error), false);
        }
    }

    fn on_udp_close(&mut self, generation: u64, error: Option<Error>) {
        if self.st.udp.as_ref().is_none_or(|u| u.generation != generation) {
            return;
        }
        if let Some(e) = &error {
            self.warn(format!("Voice UDP close: {e}"));
        }
        if self.st.ready || self.st.connecting {
            self.disconnect(error, false);
        }
    }

    /// Eris's `_closeUDP`: the socket is forgotten, then closed (closing cannot fail in Rust).
    pub(crate) fn close_udp(&mut self) {
        self.st.udp = None;
    }

    /// Eris's `sendUDPPacket`. Eris passes no callback: Node's dgram then emits a failed address
    /// lookup on the socket (a target of the other address family), which Eris reports as
    /// `error`, but drops every failed send (unreachable network, refused, full buffer, no route,
    /// oversized) without an event; one would otherwise fire for every frame of a playback during
    /// an outage.
    pub(crate) fn send_udp_packet(&mut self, packet: &[u8]) {
        let Some(udp) = &self.st.udp else {
            return;
        };
        let socket_v6 = udp.sender.local_addr().map(|a| a.is_ipv6());
        if socket_v6.is_ok_and(|v6| v6 != udp.target.is_ipv6()) {
            let target = udp.target;
            self.error(Error::Voice(format!(
                "Cannot send to {target}: not the address family of the socket"
            )));
            return;
        }
        let _ = udp.sender.send_to(packet, udp.target);
    }

    /// Eris's `heartbeat`: HEARTBEAT { t, seq_ack }, and the UDP keep-alive.
    pub(crate) fn heartbeat(&mut self) {
        let seq = self.st.ws_sequence;
        self.send_ws(VoiceOpcode::Heartbeat, json!({ "t": now(), "seq_ack": seq }));
        if self.st.udp.is_some() {
            self.send_udp_packet(&UDP_KEEP_ALIVE);
        }
    }

    /// Eris's `sendAudioFrame`.
    pub(crate) fn send_audio_frame(&mut self, frame: &[u8], frame_size: usize) {
        self.st.timestamp = self.st.timestamp.wrapping_add(u32::try_from(frame_size).unwrap_or(0));
        self.st.sequence = self.st.sequence.wrapping_add(1);
        self.send_frame(frame);
    }

    /// Eris's `_sendAudioFrame`: DAVE encryption in an end-to-end encrypted call, then the RTP
    /// header, the transport encryption and the nonce suffix.
    pub(crate) fn send_frame(&mut self, frame: &[u8]) {
        let (Some(mode), Some(secret)) = (self.st.mode, self.st.secret.clone()) else {
            return;
        };
        if self.st.send_nonce.is_none() {
            return;
        }
        let mut frame = frame.to_vec();
        let e2ee = self.st.dave_protocol_version != 0 && !self.st.dave_downgraded;
        if e2ee && !is_silence_frame(&frame) {
            // Frames are dropped until they can be encrypted, never to leak unencrypted audio
            // (Eris sends them unencrypted when the call expects DAVE but has no session).
            let Some(session) = self.st.dave_session.as_mut() else {
                return;
            };
            if !session.is_ready() || !session.can_encrypt() {
                return;
            }
            match session.encrypt_opus(&frame) {
                Ok(encrypted) => frame = encrypted.into_owned(),
                Err(e) => {
                    self.warn(format!("Failed to end-to-end encrypt audio frame: {e}"));
                    return;
                }
            }
        }
        // Written into the connection's own header, as Eris's `sendHeader`: its getter shows the
        // counters of the last frame sent.
        let sequence = self.st.sequence.to_be_bytes();
        let timestamp = self.st.timestamp.to_be_bytes();
        self.st.send_header[2..4].copy_from_slice(&sequence);
        self.st.send_header[4..8].copy_from_slice(&timestamp);
        let header = self.st.send_header;
        self.st.nonce = self.st.nonce.wrapping_add(1);
        let counter = self.st.nonce.to_be_bytes();
        let Some(nonce) = self.st.send_nonce.as_mut() else {
            return;
        };
        nonce[..4].copy_from_slice(&counter);
        let nonce = nonce.clone();
        match mode.seal(&secret, &nonce, &header, &frame) {
            Ok(sealed) => {
                let mut packet = Vec::with_capacity(RTP_HEADER_SIZE + sealed.len() + NONCE_SUFFIX_SIZE);
                packet.extend_from_slice(&header);
                packet.extend_from_slice(&sealed);
                packet.extend_from_slice(&nonce[..NONCE_SUFFIX_SIZE]);
                self.send_udp_packet(&packet);
            }
            Err(e) => self.error(e),
        }
    }

    /// Eris's `_decryptPacket`: the 4-byte suffix padded to the mode's nonce, the header as
    /// additional data.
    pub(crate) fn decrypt_packet(&self, msg: &[u8], header_size: usize) -> Option<Vec<u8>> {
        let end = msg.len().checked_sub(NONCE_SUFFIX_SIZE)?;
        if end < header_size + AUTH_TAG_SIZE {
            return None;
        }
        let mode = self.st.mode?;
        let secret = self.st.secret.as_ref()?;
        let mut nonce = vec![0u8; mode.nonce_size()];
        nonce[..NONCE_SUFFIX_SIZE].copy_from_slice(&msg[end..]);
        mode.open(secret, &nonce, &msg[..header_size], &msg[header_size..end])
    }

    /// Eris's `_onUDPMessage`: a voice packet from the server.
    pub(crate) fn on_rtp(&mut self, msg: &[u8]) {
        if !self.st.receive_nonce
            || msg.len() < RTP_HEADER_SIZE + AUTH_TAG_SIZE + NONCE_SUFFIX_SIZE
            || msg[1] != 0x78
            || msg[0] >> 6 != 2
        {
            return;
        }
        let has_padding = msg[0] & 0b10_0000 != 0;
        let has_extension = msg[0] & 0b1_0000 != 0;
        let header_size = RTP_HEADER_SIZE + usize::from(msg[0] & 0b1111) * 4 + if has_extension { 4 } else { 0 };
        let Some(mut data) = self.decrypt_packet(msg, header_size) else {
            self.warn("Failed to decrypt received packet");
            return;
        };
        if has_padding
            && let Some(&pad) = data.last()
            && usize::from(pad) <= data.len()
        {
            data.truncate(data.len() - usize::from(pad));
        }
        if has_extension {
            let words = usize::from(u16::from_be_bytes([msg[header_size - 2], msg[header_size - 1]]));
            data = data.get(words * 4..).unwrap_or_default().to_vec();
        }
        if data.is_empty() {
            return;
        }
        let ssrc = u32::from_be_bytes([msg[8], msg[9], msg[10], msg[11]]);
        let user = self.st.ssrc_user_map.get(&ssrc).copied();
        if self.st.dave_session.is_some() && !is_silence_frame(&data) {
            match self.dave_decrypt(user, data) {
                Some(d) => data = d,
                None => return,
            }
        } else if self.st.dave_protocol_version != 0 && !self.st.dave_downgraded && is_dave_frame(&data) {
            // End-to-end encrypted without a session: the frame cannot be read.
            return;
        }
        let timestamp = u32::from_be_bytes([msg[4], msg[5], msg[6], msg[7]]);
        let sequence = u16::from_be_bytes([msg[2], msg[3]]);
        if let Some(stream) = self.st.receive_stream_opus.clone() {
            self.data.push((
                stream,
                VoiceData {
                    data: data.clone(),
                    user_id: user,
                    timestamp,
                    sequence,
                },
            ));
        }
        if let Some(stream) = self.st.receive_stream_pcm.clone() {
            // Packets of unknown users share one decoder (Eris behavior).
            let decoder = match self.st.decoders.entry(user) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    match create_opus(super::SAMPLING_RATE, super::CHANNELS, super::BITRATE) {
                        Ok(d) => e.insert(d),
                        Err(_) => return,
                    }
                }
            };
            match decoder.decode(&data) {
                Ok(pcm) => self.data.push((
                    stream,
                    VoiceData {
                        data: pcm,
                        user_id: user,
                        timestamp,
                        sequence,
                    },
                )),
                Err(_) => self.warn("Failed to decode received packet"),
            }
        }
    }

    /// Eris's `receive`.
    pub(crate) fn receive(&mut self, kind: VoiceDataType) -> VoiceDataStream {
        let (mine, other) = match kind {
            VoiceDataType::Pcm => (&self.st.receive_stream_pcm, &self.st.receive_stream_opus),
            VoiceDataType::Opus => (&self.st.receive_stream_opus, &self.st.receive_stream_pcm),
        };
        if let Some(stream) = mine {
            return stream.clone();
        }
        let first = other.is_none();
        let stream = VoiceDataStream::new(kind);
        match kind {
            VoiceDataType::Pcm => self.st.receive_stream_pcm = Some(stream.clone()),
            VoiceDataType::Opus => self.st.receive_stream_opus = Some(stream.clone()),
        }
        if first {
            self.register_receive_event_handler();
        }
        stream
    }

    /// Eris's `registerReceiveEventHandler`.
    pub(crate) fn register_receive_event_handler(&mut self) {
        let Some(generation) = self.st.udp.as_ref().map(|u| u.generation) else {
            return;
        };
        if self.st.receive_socket == Some(generation) {
            return;
        }
        self.st.receive_socket = Some(generation);
    }

    /// Eris's `_daveDecrypt`: a frame through the DAVE session, or `None` to drop it.
    pub(crate) fn dave_decrypt(&mut self, user: Option<UserId>, data: Vec<u8>) -> Option<Vec<u8>> {
        let version = self.st.dave_protocol_version;
        let downgraded = self.st.dave_downgraded;
        let active = self.dave_active();
        let session = self.st.dave_session.as_mut()?;
        if !session.is_ready() {
            if version != 0 && !downgraded {
                return None;
            }
            return Some(data);
        }
        let user = user?;
        if active || session.can_passthrough(user.get()) {
            match super::dave::guarded(|| session.decrypt(user.get(), MediaType::AUDIO, &data)) {
                Ok(plain) => {
                    if !self.st.dave_decryption_failures.is_empty() {
                        self.st.dave_decryption_failures.remove(&user);
                        self.st.dave_last_decryption = now();
                        self.st.dave_last_decryption_user = Some(user);
                    }
                    Some(plain)
                }
                Err(e) => {
                    self.dave_decrypt_failed(user, &e, active);
                    None
                }
            }
        } else if is_dave_frame(&data) {
            None
        } else {
            Some(data)
        }
    }

    fn dave_decrypt_failed(&mut self, user: UserId, message: &str, active: bool) {
        if !active {
            self.debug(format!(
                "Failed to decrypt end-to-end encrypted packet from {user} (session downgraded)"
            ));
            return;
        }
        if self.st.dave_reinitializing || !self.st.dave_pending_transitions.is_empty() {
            self.debug(format!(
                "Failed to decrypt end-to-end encrypted packet from {user} (session transitioning)"
            ));
            return;
        }
        let failures = self.st.dave_decryption_failures.get(&user).copied().unwrap_or(0) + 1;
        self.st.dave_decryption_failures.insert(user, failures);
        self.debug(format!(
            "Failed to decrypt end-to-end encrypted packet from {user} ({failures} consecutive failures): {message}"
        ));
        let tolerance = self.vc.decryption_failure_tolerance;
        if let Some(last) = self.st.last_transition_id
            && tolerance > 0
            && failures > tolerance
        {
            let now = now();
            let others_decrypt = self.st.dave_last_decryption_user != Some(user)
                && now - self.st.dave_last_decryption < DAVE_RECOVERY_INTERVAL;
            if !others_decrypt && now - self.st.dave_last_recovery >= DAVE_RECOVERY_INTERVAL {
                self.warn(format!(
                    "Failed to decrypt {failures} consecutive end-to-end encrypted packets from {user}: {message}"
                ));
                self.st.dave_last_recovery = now;
                self.recover_from_invalid_transition(last);
            }
        }
    }
}
