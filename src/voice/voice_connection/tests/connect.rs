//! Connecting: the voice server update, the handshake, the messages of the voice gateway and the
//! closes.

use std::time::Duration;

use serde_json::json;

use crate::gateway::test_support::MockAction;
use crate::id::{ChannelId, UserId};
use crate::voice::test_support::{
    BOT, CHANNEL, Connected, GUILD, KEY, SSRC, VoiceServer, connected, connection, drain, until,
};
use crate::voice::voice_connection::{EncryptionMode, VoiceConnectData, VoiceConnectionEvent, VoiceConnectionOptions};

fn debugs(events: &[std::sync::Arc<VoiceConnectionEvent>]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &**e {
            VoiceConnectionEvent::Debug(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn warns(events: &[std::sync::Arc<VoiceConnectionEvent>]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &**e {
            VoiceConnectionEvent::Warn(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn errors(events: &[std::sync::Arc<VoiceConnectionEvent>]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &**e {
            VoiceConnectionEvent::Error(err) => Some(err.to_string()),
            _ => None,
        })
        .collect()
}

// parity: VoiceConnection.connect:connecting, VoiceConnection.connect:channel, VoiceConnection.connect:endpoint, VoiceConnection.connect:debug-connection, VoiceConnection.connect:open, VoiceConnection.connect:open-identify, VoiceConnection.connect:json, VoiceConnection.connect:sequence, VoiceConnection.connect:ready-ssrc, VoiceConnection.connect:ready-mode, VoiceConnection.connect:ready-session, VoiceConnection.connect:ready-socket, VoiceConnection.connect:ip-discovery, VoiceConnection.connect:ip-discovery-answer, VoiceConnection.connect:session-description, VoiceConnection.connect:session-dave, VoiceConnection.connect:session-ready, VoiceConnection.connect:hello, VoiceConnection.connect:debug-secret
#[tokio::test]
async fn handshake() {
    let server = VoiceServer::start().await;
    let vc = connection(VoiceConnectionOptions::default());
    let mut events = vc.subscribe();
    vc.connect(server.data());
    assert!(vc.connecting());
    assert_eq!(vc.channel_id(), Some(ChannelId::new(CHANNEL)));
    assert_eq!(vc.endpoint().unwrap(), format!("ws://{}/?v=8", server.endpoint()));
    let mut socket = server.accept().await;
    assert_eq!(socket.path, "/?v=8");
    let (identify, client) = server.handshake(&mut socket, EncryptionMode::Aes256GcmRtpsize, 0).await;
    assert_eq!(
        identify,
        json!({ "op": 0, "d": {
            "server_id": GUILD.to_string(), "user_id": BOT.to_string(), "session_id": "session",
            "token": "voice-token", "max_dave_protocol_version": 1,
        }})
    );
    let mut seen = Vec::new();
    until(&mut events, |e| {
        seen.push(std::sync::Arc::new(e.clone()));
        matches!(e, VoiceConnectionEvent::Ready).then_some(())
    })
    .await;
    assert!(vc.ready() && !vc.connecting());
    assert_eq!(vc.ssrc(), Some(SSRC));
    assert_eq!(&vc.send_header()[8..12], &SSRC.to_be_bytes());
    // The first preferred mode the server offers.
    assert_eq!(vc.mode(), Some(EncryptionMode::Aes256GcmRtpsize));
    assert_eq!(vc.modes().len(), 3);
    assert_eq!(vc.udp_address(), Some(("127.0.0.1".into(), server.udp_port())));
    assert_eq!(vc.session_id().as_deref(), Some("session"));
    assert!(vc.has_secret() && vc.has_udp_socket() && vc.has_heartbeat() && !vc.has_connection_timeout());
    assert_eq!(vc.ws_sequence(), 3);
    assert_eq!(vc.dave_protocol_version(), 0);
    // READY is followed by a silence frame and speaking 0.
    let (silence, from) = server.recv_udp().await;
    let (header, payload) = loop {
        // The keep-alive of the heartbeat may come first.
        if silence.len() > 4 {
            break VoiceServer::open_rtp(EncryptionMode::Aes256GcmRtpsize, &silence).unwrap();
        }
        let (p, _) = server.recv_udp().await;
        if p.len() > 4 {
            break VoiceServer::open_rtp(EncryptionMode::Aes256GcmRtpsize, &p).unwrap();
        }
    };
    assert_eq!(from, client);
    assert_eq!(payload, [0xF8, 0xFF, 0xFE]);
    assert_eq!(&header[2..4], &1u16.to_be_bytes());
    let speaking = socket.recv_op(5).await;
    assert_eq!(speaking["d"], json!({ "speaking": 0, "delay": 0, "ssrc": SSRC }));
    seen.extend(drain(&mut events));
    let debug = debugs(&seen);
    // HELLO sent a heartbeat at once, acknowledging no sequence yet.
    assert!(
        debug
            .iter()
            .any(|d| d.starts_with("{\"op\":3,") && d.ends_with("\"seq_ack\":-1}}")),
        "{debug:?}"
    );
    assert!(
        debug
            .iter()
            .any(|d| d.starts_with("Connection: ") && d.contains("[REDACTED]") && !d.contains("voice-token"))
    );
    assert!(
        debug
            .iter()
            .any(|d| d == &format!("Connecting to UDP: 127.0.0.1:{}", server.udp_port()))
    );
    assert!(
        debug
            .iter()
            .any(|d| d.starts_with(&format!("Discovered IP: 127.0.0.1:{} (00020046", client.port())))
    );
    assert!(debug.iter().any(|d| d.starts_with("Rec: ")));
    // The session key is never printed.
    let description = debug
        .iter()
        .find(|d| d.starts_with("Rec: {\"op\":4"))
        .expect("SESSION_DESCRIPTION");
    assert!(description.contains("\"secret_key\":\"[REDACTED]\""), "{description}");
    let _ = KEY;
    // Nor the voice token, by the Debug form of the connect data.
    let data = crate::voice::VoiceConnectData {
        token: Some("voice-token".into()),
        ..Default::default()
    };
    let shown = format!("{data:?}");
    assert!(
        shown.contains("[REDACTED]") && !shown.contains("voice-token"),
        "{shown}"
    );
}

// parity: VoiceConnection.connect:no-endpoint, VoiceConnection.connect:malformed, VoiceConnection.connect:timeout
#[tokio::test(start_paused = true)]
async fn waits_and_refuses() {
    let vc = connection(VoiceConnectionOptions::default());
    let mut events = vc.subscribe();
    // Without endpoint, the connection waits for the next update (with its timeout armed).
    vc.connect(VoiceConnectData {
        endpoint: None,
        ..VoiceConnectData::default()
    });
    assert!(vc.connecting() && vc.has_connection_timeout() && !vc.has_ws());
    tokio::time::advance(Duration::from_millis(30_001)).await;
    let error = until(&mut events, |e| match e {
        VoiceConnectionEvent::Disconnect(Some(err)) => Some(err.to_string()),
        _ => None,
    })
    .await;
    assert_eq!(error, "Voice connection timeout");
    assert!(!vc.connecting());
    // A malformed update disconnects at once.
    vc.connect(VoiceConnectData {
        endpoint: Some("x:1".into()),
        token: Some("secret-token".into()),
        ..VoiceConnectData::default()
    });
    let error = until(&mut events, |e| match e {
        VoiceConnectionEvent::Disconnect(Some(err)) => Some(err.to_string()),
        _ => None,
    })
    .await;
    assert!(error.starts_with("Malformed voice server update: {"), "{error}");
    assert!(!error.contains("secret-token"));
    // Eris tests these for truth: an empty endpoint waits, an empty session is malformed.
    vc.connect(VoiceConnectData {
        endpoint: Some(String::new()),
        ..VoiceConnectData::default()
    });
    assert!(vc.connecting() && !vc.has_ws(), "waits for the next update");
    vc.connect(VoiceConnectData {
        endpoint: Some("x:1".into()),
        token: Some("t".into()),
        session_id: Some(String::new()),
        user_id: Some(crate::id::UserId::new(1)),
        ..VoiceConnectData::default()
    });
    let error = until(&mut events, |e| match e {
        VoiceConnectionEvent::Disconnect(Some(err)) => Some(err.to_string()),
        _ => None,
    })
    .await;
    assert!(error.starts_with("Malformed voice server update"), "{error}");
}

/// A server that offers no supported mode.
// parity: VoiceConnection.connect:ready-mode
#[tokio::test]
async fn no_supported_mode() {
    let server = VoiceServer::start().await;
    let vc = connection(VoiceConnectionOptions::default());
    let mut events = vc.subscribe();
    vc.connect(server.data());
    let mut socket = server.accept().await;
    socket.recv_op(0).await;
    socket.send(json!({ "op": 2, "d": { "ssrc": 1, "ip": "127.0.0.1", "port": 9, "modes": ["xsalsa20_poly1305"] }}));
    let error = until(&mut events, |e| match e {
        VoiceConnectionEvent::Disconnect(Some(err)) => Some(err.to_string()),
        _ => None,
    })
    .await;
    assert_eq!(
        error,
        "No supported voice encryption mode found. Available modes: xsalsa20_poly1305"
    );
}

// parity: VoiceConnection.connect:heartbeat-ack, VoiceConnection.connect:speaking, VoiceConnection.connect:clients-connect, VoiceConnection.connect:client-disconnect, VoiceConnection.connect:unknown-op, VoiceConnection.connect:invalid-json
#[tokio::test]
async fn gateway_messages() {
    let Connected {
        vc, socket, mut events, ..
    } = connected().await;
    drain(&mut events);
    let now = crate::util::latency::now_ms();
    socket.send(json!({ "op": 6, "d": { "t": now - 30 } }));
    let latency = until(&mut events, |e| match e {
        VoiceConnectionEvent::Pong(ms) => Some(*ms),
        _ => None,
    })
    .await;
    assert!((30..1000).contains(&latency));
    socket.send(json!({ "op": 6, "d": now - 5 }));
    until(&mut events, |e| {
        matches!(e, VoiceConnectionEvent::Pong(_)).then_some(())
    })
    .await;
    socket.send(json!({ "op": 5, "d": { "ssrc": 77, "user_id": "10", "speaking": 1 } }));
    let user = until(&mut events, |e| match e {
        VoiceConnectionEvent::SpeakingStart(u) => Some(*u),
        _ => None,
    })
    .await;
    assert_eq!(user, UserId::new(10));
    assert_eq!(vc.ssrc_user_map().get(&77), Some(&UserId::new(10)));
    socket.send(json!({ "op": 5, "d": { "ssrc": 77, "user_id": "10", "speaking": 0 } }));
    until(&mut events, |e| {
        matches!(e, VoiceConnectionEvent::SpeakingStop(u) if *u == UserId::new(10)).then_some(())
    })
    .await;
    socket.send(json!({ "op": 11, "d": { "user_ids": ["10", "11"] } }));
    let users = until(&mut events, |e| match e {
        VoiceConnectionEvent::UsersConnect(u) => Some(u.clone()),
        _ => None,
    })
    .await;
    assert_eq!(users, vec![UserId::new(10), UserId::new(11)]);
    socket.send(json!({ "op": 13, "d": { "user_id": "10" } }));
    until(&mut events, |e| {
        matches!(e, VoiceConnectionEvent::UserDisconnect(u) if *u == UserId::new(10)).then_some(())
    })
    .await;
    assert!(vc.ssrc_user_map().is_empty());
    socket.send(json!({ "op": 15, "d": { "any": 1 } }));
    let unknown = until(&mut events, |e| match e {
        VoiceConnectionEvent::Unknown(p) => Some(p.clone()),
        _ => None,
    })
    .await;
    assert_eq!(unknown["op"], 15);
    socket.act(MockAction::Send("{not json".into()));
    let error = until(&mut events, |e| match e {
        VoiceConnectionEvent::Error(err) => Some(err.to_string()),
        _ => None,
    })
    .await;
    assert!(error.starts_with("JSON error"), "{error}");
    assert!(vc.ready());
    let _ = warns(&[]);
    let _ = errors(&[]);
}
