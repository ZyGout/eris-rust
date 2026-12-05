//! The voice WebSocket of a connection: connecting, identifying or resuming, and the JSON
//! messages of the voice gateway (Eris's `connect` and its socket listeners).

use serde_json::{Value, json};

use super::crypto::EncryptionMode;
use super::{Ctx, SILENCE_FRAME, TimerKind, VcInner, VoiceConnectData, VoiceConnection, VoiceConnectionEvent, now};
use crate::constants::{VOICE_VERSION, VoiceOpcode};
use crate::error::Error;
use crate::gateway::connection::{self, CLOSED, WsListener, WsOptions};
use crate::id::UserId;

/// The voice gateway URL of an endpoint (`host[:port]`), and its host: `wss://` without the
/// default ports 443 and 80, with `?v=<VOICE_VERSION>`.
pub(crate) fn endpoint_url(endpoint: &str, insecure: bool) -> (String, String) {
    let (host, port) = match endpoint.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => (h, Some(p)),
        _ => (endpoint, None),
    };
    let port = port.filter(|p| *p != "443" && *p != "80");
    let scheme = if insecure { "ws" } else { "wss" };
    let authority = match port {
        Some(p) => format!("{host}:{p}"),
        None => host.to_string(),
    };
    (format!("{scheme}://{authority}/?v={VOICE_VERSION}"), host.to_string())
}

fn uint(v: &Value, key: &str) -> Option<u64> {
    let v = v.get(key)?;
    v.as_u64().or_else(|| v.as_f64().map(|f| f as u64))
}

fn user(v: &Value, key: &str) -> Option<UserId> {
    crate::util::json::id(v, key)
}

impl Ctx<'_> {
    /// Eris's `connect`.
    pub(crate) fn connect(&mut self, data: VoiceConnectData) {
        self.st.connecting = true;
        if self.st.ws.as_ref().is_some_and(|ws| ws.ready_state() != CLOSED) {
            self.disconnect(None, true);
            self.st.retry_timer = Some(self.timer(500, TimerKind::Retry(data)));
            return;
        }
        let timeout = self
            .vc
            .shard
            .as_ref()
            .and_then(|s| s.client().ok())
            .map_or(30_000, |c| c.options().connection_timeout);
        self.st.connection_timeout = Some(self.timer(timeout, TimerKind::Connection));
        // Eris tests these for truth: an empty string is missing.
        let Some(endpoint) = data.endpoint.clone().filter(|e| !e.is_empty()) else {
            // Wait for the next voice server update.
            return;
        };
        if data.token.as_deref().is_none_or(str::is_empty)
            || data.session_id.as_deref().is_none_or(str::is_empty)
            || data.user_id.is_none()
        {
            let message = format!("Malformed voice server update: {}", data.redacted_json());
            self.disconnect(Some(Error::Voice(message)), false);
            return;
        }
        self.st.channel_id = data.channel_id;
        self.st.user_id = data.user_id;
        let last_host = self.st.endpoint_host.clone();
        let insecure = self.vc.insecure.load(std::sync::atomic::Ordering::Relaxed);
        let (url, host) = endpoint_url(&endpoint, insecure);
        self.st.resuming = self.st.reconnecting
            && self.st.udp.is_some()
            && data.session_id == self.st.session_id
            && data.token == self.st.token
            && last_host.as_deref() == Some(host.as_str());
        self.st.ws_generation += 1;
        let listener: std::sync::Weak<dyn WsListener> = self.vc.me.clone();
        let ws = connection::open(url.clone(), WsOptions::default(), self.st.ws_generation, listener);
        self.st.ws = Some(ws);
        self.st.endpoint = Some(url);
        self.st.endpoint_host = Some(host);
        self.debug(format!("Connection: {}", data.redacted_json()));
        self.st.connect_data = Some(data);
    }

    fn current_ws(&self, generation: u64) -> bool {
        self.st.ws.as_ref().is_some_and(|ws| ws.generation == generation)
    }

    fn on_open(&mut self, generation: u64) {
        if !self.current_ws(generation) {
            return;
        }
        self.emit(VoiceConnectionEvent::Connect);
        self.st.connection_timeout = None;
        let data = self.st.connect_data.clone().unwrap_or_default();
        if self.st.resuming {
            self.debug(format!("Resuming session (sequence {})", self.st.ws_sequence));
            let seq = self.st.ws_sequence;
            self.send_ws(
                VoiceOpcode::Resume,
                json!({
                    "server_id": self.vc.id,
                    "session_id": data.session_id,
                    "token": data.token,
                    "seq_ack": seq,
                }),
            );
        } else {
            self.close_udp();
            self.st.connected_users.clear();
            self.st.dave_decryption_failures.clear();
            self.st.ws_sequence = -1;
            if !self.vc.dave_enabled && !self.st.dave_warned {
                self.st.dave_warned = true;
                self.warn(
                    "End-to-end encryption (DAVE protocol) is not available. Discord will refuse the connection for channels requiring it",
                );
            }
            let max_version = if self.vc.dave_enabled {
                davey::DAVE_PROTOCOL_VERSION
            } else {
                0
            };
            self.send_ws(
                VoiceOpcode::Identify,
                json!({
                    "server_id": self.vc.id,
                    "user_id": data.user_id,
                    "session_id": data.session_id,
                    "token": data.token,
                    "max_dave_protocol_version": max_version,
                }),
            );
        }
    }

    fn on_message(&mut self, generation: u64, data: &[u8], binary: bool) {
        if !self.current_ws(generation) {
            return;
        }
        if binary {
            self.handle_binary(data);
            return;
        }
        let packet: Value = match serde_json::from_slice(data) {
            Ok(p) => p,
            Err(e) => {
                // Eris throws out of the socket handler.
                self.error(Error::Json(e));
                return;
            }
        };
        if self.vc.events.has_listeners() {
            // The session key is never printed (Eris prints it).
            let mut shown = packet.clone();
            if let Some(key) = shown.get_mut("d").and_then(|d| d.get_mut("secret_key")) {
                *key = Value::String("[REDACTED]".into());
            }
            self.debug(format!("Rec: {shown}"));
        }
        if let Some(seq) = packet.get("seq").and_then(Value::as_i64) {
            self.st.ws_sequence = seq;
        }
        let d = packet.get("d").cloned().unwrap_or(Value::Null);
        let op = packet.get("op").and_then(Value::as_u64).map(VoiceOpcode::from_value);
        match op {
            Some(VoiceOpcode::Ready) => self.on_ready(&d),
            Some(VoiceOpcode::Resumed) => {
                self.st.connecting = false;
                self.st.reconnecting = false;
                self.st.resuming = false;
                self.st.ready = true;
                self.emit(VoiceConnectionEvent::Resumed);
                self.resume();
            }
            Some(VoiceOpcode::SessionDescription) => self.on_session_description(&d),
            Some(VoiceOpcode::HeartbeatAck) => {
                let sent = if d.is_object() {
                    d.get("t").and_then(Value::as_i64)
                } else {
                    d.as_i64()
                };
                self.emit(VoiceConnectionEvent::Pong(now() - sent.unwrap_or(0)));
            }
            Some(VoiceOpcode::Speaking) => {
                let (Some(ssrc), Some(user)) = (uint(&d, "ssrc"), user(&d, "user_id")) else {
                    return;
                };
                if let Ok(ssrc) = u32::try_from(ssrc) {
                    self.st.ssrc_user_map.insert(ssrc, user);
                }
                let speaking = d
                    .get("speaking")
                    .is_some_and(|s| s.as_u64().map_or(s.as_bool() == Some(true), |n| n != 0));
                self.emit(if speaking {
                    VoiceConnectionEvent::SpeakingStart(user)
                } else {
                    VoiceConnectionEvent::SpeakingStop(user)
                });
            }
            Some(VoiceOpcode::Hello) => {
                let ms = uint(&d, "heartbeat_interval").unwrap_or(41_250);
                self.st.heartbeat_interval = Some(self.interval(ms));
                self.heartbeat();
            }
            Some(VoiceOpcode::ClientsConnect) => {
                let users: Vec<UserId> = d
                    .get("user_ids")
                    .and_then(Value::as_array)
                    .map(|ids| {
                        ids.iter()
                            .filter_map(|v| v.as_str().and_then(|s| s.parse().ok()))
                            .map(UserId::new)
                            .collect()
                    })
                    .unwrap_or_default();
                for u in &users {
                    self.st.connected_users.insert(*u);
                }
                self.emit(VoiceConnectionEvent::UsersConnect(users));
            }
            Some(VoiceOpcode::ClientDisconnect) => {
                let Some(user) = user(&d, "user_id") else {
                    return;
                };
                self.st.decoders.remove(&Some(user));
                self.st.connected_users.shift_remove(&user);
                self.st.dave_decryption_failures.remove(&user);
                self.st.ssrc_user_map.retain(|_, u| *u != user);
                self.emit(VoiceConnectionEvent::UserDisconnect(user));
            }
            Some(VoiceOpcode::DavePrepareTransition) => {
                let id = uint(&d, "transition_id")
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or(0);
                let version = uint(&d, "protocol_version")
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or(0);
                self.dave_prepare_transition(id, version);
            }
            Some(VoiceOpcode::DaveExecuteTransition) => {
                let id = uint(&d, "transition_id")
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or(0);
                self.execute_dave_transition(id);
            }
            Some(VoiceOpcode::DavePrepareEpoch) => {
                let version = uint(&d, "protocol_version")
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or(0);
                self.dave_prepare_epoch(uint(&d, "epoch").unwrap_or(0), version);
            }
            _ => self.emit(VoiceConnectionEvent::Unknown(packet)),
        }
    }

    /// READY (op 2): the SSRC, the mode, the UDP address, then IP discovery.
    fn on_ready(&mut self, d: &Value) {
        let ssrc = uint(d, "ssrc").and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        self.st.ssrc = Some(ssrc);
        self.st.send_header[8..12].copy_from_slice(&ssrc.to_be_bytes());
        let modes: Vec<String> = d
            .get("modes")
            .and_then(Value::as_array)
            .map(|m| m.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        self.st.modes = modes.clone();
        let Some(mode) = EncryptionMode::AVAILABLE
            .into_iter()
            .find(|m| modes.iter().any(|n| n == m.as_str()))
        else {
            let message = format!(
                "No supported voice encryption mode found. Available modes: {}",
                modes.join(", ")
            );
            self.disconnect(Some(Error::Voice(message)), false);
            return;
        };
        let ip = d.get("ip").and_then(Value::as_str).unwrap_or_default().to_string();
        let port = uint(d, "port").and_then(|p| u16::try_from(p).ok()).unwrap_or(0);
        self.st.udp_ip = Some(ip.clone());
        self.st.udp_port = Some(port);
        let data = self.st.connect_data.clone().unwrap_or_default();
        self.st.session_id = data.session_id;
        self.st.token = data.token;
        self.debug(format!("Connecting to UDP: {ip}:{port}"));
        if let Err(e) = self.open_udp(&ip, port, mode) {
            let message = e.to_string();
            self.error(Error::Voice(message));
            self.disconnect(Some(e), false);
            return;
        }
        self.start_ip_discovery();
    }

    /// SESSION_DESCRIPTION (op 4): the mode and the key, the DAVE version, then ready.
    fn on_session_description(&mut self, d: &Value) {
        let mode = d
            .get("mode")
            .and_then(Value::as_str)
            .and_then(EncryptionMode::from_name)
            .unwrap_or(EncryptionMode::XChaCha20Poly1305Rtpsize);
        self.st.mode = Some(mode);
        self.st.secret = d.get("secret_key").and_then(Value::as_array).map(|k| {
            k.iter()
                .filter_map(Value::as_u64)
                .map(|b| u8::try_from(b).unwrap_or(0))
                .collect()
        });
        self.st.nonce = 0;
        self.st.receive_nonce = true;
        self.st.send_nonce = Some(vec![0; mode.nonce_size()]);
        let version = uint(d, "dave_protocol_version")
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or(0);
        self.st.dave_protocol_version = version;
        self.st.dave_downgraded = version == 0;
        self.st.connecting = false;
        self.st.reconnecting = false;
        self.st.resuming = false;
        self.st.ready = true;
        self.reinit_dave_session();
        // Audio establishes the socket (for voice receive).
        self.send_audio_frame(&SILENCE_FRAME, super::FRAME_SIZE);
        self.emit(VoiceConnectionEvent::Ready);
        self.resume();
        if self.st.receive_stream_opus.is_some() || self.st.receive_stream_pcm.is_some() {
            self.register_receive_event_handler();
        }
    }

    fn on_ws_error(&mut self, generation: u64, error: Error) {
        if self.current_ws(generation) {
            self.error(error);
        }
    }

    fn on_close(&mut self, generation: u64, code: Option<u16>, reason: &str) {
        if !self.current_ws(generation) {
            return;
        }
        let code_value = code.unwrap_or(0);
        let mut error =
            (code_value != 0 && code_value != 1000).then(|| Error::Voice(format!("{code_value}: {reason}")));
        self.warn(format!("Voice WS close {code_value}: {reason}"));
        if !(self.st.connecting || self.st.ready) {
            return;
        }
        let mut data = self.st.connect_data.clone().unwrap_or_default();
        let mut reconnecting = true;
        let resumable = code_value == 0 || code_value < 4000 || code_value == 4015;
        match code_value {
            1000 | 4004 | 4006 | 4016 | 4021 => reconnecting = false,
            4017 => {
                reconnecting = false;
                let hint = if self.vc.dave_enabled {
                    ""
                } else {
                    " (end-to-end encryption is disabled by the daveEncryption option)"
                };
                error = Some(Error::Voice(format!("{code_value}: {reason}{hint}")));
            }
            4014 | 4022 => {
                if self.st.channel_id.is_some() {
                    data.endpoint = None;
                    error = None;
                } else {
                    reconnecting = false;
                }
            }
            _ if resumable => error = None,
            _ => {}
        }
        self.disconnect(error, reconnecting);
        if reconnecting {
            if !resumable {
                // The session can't be resumed.
                self.st.session_id = None;
                self.st.token = None;
                self.st.ws_sequence = -1;
                self.close_udp();
            }
            self.st.connect_data = Some(data.clone());
            self.st.retry_timer = Some(self.timer(500, TimerKind::Retry(data)));
        }
    }
}

impl WsListener for VcInner {
    fn on_open(&self, generation: u64) {
        if let Some(vc) = self.me.upgrade() {
            VoiceConnection { inner: vc }.run(|ctx| ctx.on_open(generation));
        }
    }

    fn on_message(&self, generation: u64, data: Vec<u8>, binary: bool) {
        if let Some(vc) = self.me.upgrade() {
            VoiceConnection { inner: vc }.run(|ctx| ctx.on_message(generation, &data, binary));
        }
    }

    fn on_error(&self, generation: u64, error: Error) {
        if let Some(vc) = self.me.upgrade() {
            VoiceConnection { inner: vc }.run(|ctx| ctx.on_ws_error(generation, error));
        }
    }

    fn on_close(&self, generation: u64, code: Option<u16>, reason: String) {
        if let Some(vc) = self.me.upgrade() {
            VoiceConnection { inner: vc }.run(|ctx| ctx.on_close(generation, code, &reason));
        }
    }
}
