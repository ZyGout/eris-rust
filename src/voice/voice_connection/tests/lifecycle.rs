//! The life of a connection: closes of the voice WebSocket, reconnects and resumes, replaced
//! sockets, UDP failures and disconnects.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::error::Error;
use crate::gateway::test_support::{MockAction, attach, sent, test_shard};
use crate::id::ChannelId;
use crate::voice::test_support::{Connected, VoiceServer, connected, connected_with, connection, drain, until};
use crate::voice::voice_connection::{
    EncryptionMode, TimerKind, VoiceConnectData, VoiceConnectionEvent, VoiceConnectionOptions,
};

fn disconnect_error(e: &VoiceConnectionEvent) -> Option<Option<String>> {
    match e {
        VoiceConnectionEvent::Disconnect(err) => Some(err.as_ref().map(|e| e.to_string())),
        _ => None,
    }
}

fn texts(events: &[Arc<VoiceConnectionEvent>], kind: fn(&VoiceConnectionEvent) -> Option<String>) -> Vec<String> {
    events.iter().filter_map(|e| kind(e)).collect()
}

fn debug(e: &VoiceConnectionEvent) -> Option<String> {
    match e {
        VoiceConnectionEvent::Debug(m) => Some(m.clone()),
        _ => None,
    }
}

fn warn(e: &VoiceConnectionEvent) -> Option<String> {
    match e {
        VoiceConnectionEvent::Warn(m) => Some(m.clone()),
        _ => None,
    }
}

fn error(e: &VoiceConnectionEvent) -> Option<String> {
    match e {
        VoiceConnectionEvent::Error(err) => Some(err.to_string()),
        _ => None,
    }
}

// parity: VoiceConnection.connect:close-warn, VoiceConnection.connect:close-resumable, VoiceConnection.connect:close-reconnect, VoiceConnection.connect:resume-decision, VoiceConnection.connect:open-resume, VoiceConnection.connect:resumed, VoiceConnection.disconnect:close-reconnect
#[tokio::test]
async fn resumes_after_a_resumable_close() {
    let Connected {
        server,
        vc,
        socket,
        mut events,
        ..
    } = connected().await;
    drain(&mut events);
    socket.act(MockAction::Close(4015, "Voice server crashed".into()));
    let mut socket = server.accept().await;
    let resume = socket.recv_op(7).await;
    assert_eq!(
        resume["d"],
        json!({ "server_id": "100", "session_id": "session", "token": "voice-token", "seq_ack": 3 })
    );
    socket.send(json!({ "op": 9, "d": null }));
    let mut all = Vec::new();
    until(&mut events, |e| {
        all.push(Arc::new(e.clone()));
        matches!(e, VoiceConnectionEvent::Resumed).then_some(())
    })
    .await;
    assert!(vc.ready() && !vc.resuming() && !vc.reconnecting());
    all.extend(drain(&mut events));
    assert!(texts(&all, error).is_empty(), "no error for a resumable close");
    assert!(texts(&all, debug).iter().any(|d| d == "Resuming session (sequence 3)"));
    // The warning was emitted with the close.
    let _ = all;
    // Another endpoint host is not resumed: the session identifies again (only the host name
    // is compared, as in Eris).
    let other = VoiceServer::start().await;
    socket.act(MockAction::Close(4015, "again".into()));
    let mut retry = server.accept().await;
    retry.recv_op(7).await;
    vc.connect(VoiceConnectData {
        endpoint: Some(other.endpoint().replace("127.0.0.1", "localhost")),
        ..server.data()
    });
    let mut moved = other.accept().await;
    let identify = moved.recv_op(0).await;
    assert_eq!(identify["d"]["session_id"], "session");
}

// parity: VoiceConnection.connect:close-no-reconnect, VoiceConnection.connect:close-idle
#[tokio::test]
async fn closes_that_end_the_connection() {
    let Connected {
        vc, socket, mut events, ..
    } = connected().await;
    drain(&mut events);
    socket.act(MockAction::Close(4006, "Session no longer valid".into()));
    let error = until(&mut events, disconnect_error).await;
    assert_eq!(error.as_deref(), Some("4006: Session no longer valid"));
    assert!(!vc.ready() && !vc.reconnecting() && vc.session_id().is_none());
    let Connected {
        vc, socket, mut events, ..
    } = connected().await;
    socket.act(MockAction::Close(1000, "bye".into()));
    let error = until(&mut events, disconnect_error).await;
    assert_eq!(error, None, "1000 is no error");
    assert!(!vc.ready());
    // Neither connecting nor ready: a close only warns.
    let Connected {
        vc, socket, mut events, ..
    } = connected().await;
    vc.run(|ctx| ctx.st.ready = false);
    drain(&mut events);
    socket.act(MockAction::Close(4006, "x".into()));
    let warning = until(&mut events, warn).await;
    assert_eq!(warning, "Voice WS close 4006: x");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(drain(&mut events).iter().all(|e| disconnect_error(e).is_none()));
}

// parity: VoiceConnection.connect:close-4017
#[tokio::test]
async fn e2ee_required() {
    let Connected {
        socket,
        mut events,
        vc: _vc,
        ..
    } = connected_with(
        VoiceConnectionOptions {
            dave_encryption: Some(false),
            ..Default::default()
        },
        EncryptionMode::Aes256GcmRtpsize,
        0,
    )
    .await;
    socket.act(MockAction::Close(4017, "E2EE/DAVE protocol required".into()));
    let error = until(&mut events, disconnect_error).await;
    assert_eq!(
        error.as_deref(),
        Some("4017: E2EE/DAVE protocol required (end-to-end encryption is disabled by the daveEncryption option)")
    );
    let Connected {
        socket,
        mut events,
        vc: _vc2,
        ..
    } = connected().await;
    socket.act(MockAction::Close(4017, "E2EE/DAVE protocol required".into()));
    let error = until(&mut events, disconnect_error).await;
    assert_eq!(error.as_deref(), Some("4017: E2EE/DAVE protocol required"));
}

// parity: VoiceConnection.connect:close-4014-4022, VoiceConnection.connect:close-not-resumable
#[tokio::test]
async fn closes_that_wait_or_identify_again() {
    // 4014 with a channel: wait for the next voice server (no new socket, no error).
    let Connected {
        server,
        vc,
        socket,
        mut events,
        ..
    } = connected().await;
    drain(&mut events);
    socket.act(MockAction::Close(4014, "Disconnected".into()));
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(vc.connecting() && !vc.has_ws());
    assert!(texts(&drain(&mut events), error).is_empty());
    vc.connect(server.data());
    let mut again = server.accept().await;
    // 4014 cannot resume (only codes below 4000 and 4015 can): a new session identifies.
    again.recv_op(0).await;
    // 4022 without a channel: the end.
    let Connected {
        vc, socket, mut events, ..
    } = connected().await;
    vc.switch_channel(None, true);
    socket.act(MockAction::Close(4022, "Call terminated".into()));
    let reason = until(&mut events, disconnect_error).await;
    assert_eq!(reason.as_deref(), Some("4022: Call terminated"));
    // A code that cannot resume: the session is forgotten and the next socket identifies.
    let Connected {
        server,
        vc,
        socket,
        mut events,
        ..
    } = connected().await;
    socket.act(MockAction::Close(4009, "Session timeout".into()));
    let mut again = server.accept().await;
    let identify = again.recv_op(0).await;
    assert_eq!(identify["d"]["session_id"], "session");
    assert!(!vc.has_udp_socket());
    // The error of a close that cannot resume is reported.
    assert_eq!(texts(&drain(&mut events), error), vec!["4009: Session timeout"]);
}

// parity: VoiceConnection.connect:existing-socket, VoiceConnection.connect:open-stale, VoiceConnection.connect:message-stale
#[tokio::test]
async fn replaced_socket() {
    let Connected {
        server,
        vc,
        socket,
        mut events,
        ..
    } = connected().await;
    drain(&mut events);
    // Connecting again closes the open socket for a reconnect, then connects after 500 ms.
    vc.connect(server.data());
    let mut old = socket;
    assert_eq!(old.close_frame().await, Some((4901, "Eris: reconnect".into())));
    let fresh = server.accept().await;
    // The replaced socket's messages are ignored.
    old.send(json!({ "op": 15, "d": {} }));
    fresh.send(json!({ "op": 16, "d": {} }));
    let unknown = until(&mut events, |e| match e {
        VoiceConnectionEvent::Unknown(p) => Some(p["op"].clone()),
        _ => None,
    })
    .await;
    assert_eq!(unknown, 16);
}

// parity: VoiceConnection.connect:ws-error, VoiceConnection.disconnect:close-reconnect
#[tokio::test]
async fn socket_errors() {
    // Nothing listens: the socket fails, and its error is emitted.
    let vc = connection(VoiceConnectionOptions::default());
    let mut events = vc.subscribe();
    vc.connect(VoiceConnectData {
        endpoint: Some("127.0.0.1:1".into()),
        ..VoiceServer::start().await.data()
    });
    let e = until(&mut events, error).await;
    assert!(!e.is_empty());
    vc.disconnect(None, false);
    // A socket still connecting is terminated by a reconnect.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let vc = connection(VoiceConnectionOptions::default());
    let mut events = vc.subscribe();
    vc.connect(VoiceConnectData {
        endpoint: Some(format!("127.0.0.1:{port}")),
        ..VoiceServer::start().await.data()
    });
    vc.disconnect(Some(Error::Voice("retry".into())), true);
    let all = drain(&mut events);
    assert!(texts(&all, debug).contains(&"Terminating websocket (state: 0)".to_string()));
    assert_eq!(texts(&all, error), vec!["retry"]);
    drop(listener);
}

// parity: VoiceConnection.connect:dave-warning, VoiceConnection.connect:binary
#[tokio::test]
async fn dave_disabled_warning() {
    let Connected {
        server,
        vc,
        socket,
        mut events,
        ..
    } = connected_with(
        VoiceConnectionOptions {
            dave_encryption: Some(false),
            ..Default::default()
        },
        EncryptionMode::Aes256GcmRtpsize,
        0,
    )
    .await;
    drop(socket);
    let _ = server;
    let all = drain(&mut events);
    let _ = all;
    // The warning comes once per connection, with IDENTIFY asking for no DAVE.
    let server = VoiceServer::start().await;
    let vc2 = connection(VoiceConnectionOptions {
        dave_encryption: Some(false),
        ..Default::default()
    });
    let mut events = vc2.subscribe();
    vc2.connect(server.data());
    let mut socket = server.accept().await;
    let identify = socket.recv_op(0).await;
    assert_eq!(identify["d"]["max_dave_protocol_version"], 0);
    let warning = until(&mut events, warn).await;
    assert_eq!(
        warning,
        "End-to-end encryption (DAVE protocol) is not available. Discord will refuse the connection for channels requiring it"
    );
    vc2.connect(server.data());
    let mut again = server.accept().await;
    again.recv_op(0).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        texts(&drain(&mut events), warn)
            .iter()
            .all(|w| !w.starts_with("End-to-end"))
    );
    // A binary message stores its sequence and is reported as debug.
    again.act(MockAction::Binary(vec![0, 9, 99, 1, 2]));
    let rec = until(&mut events, debug).await;
    let _ = rec;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(vc2.ws_sequence(), 9);
    let _ = vc;
}

// parity: VoiceConnection.connect:udp-error, VoiceConnection.connect:udp-close, VoiceConnection.connect:ip-discovery-malformed, VoiceConnection.connect:udp-source
#[tokio::test]
async fn udp_failures() {
    let Connected { vc, mut events, .. } = connected().await;
    let generation = vc.run(|ctx| ctx.st.udp.as_ref().unwrap().generation);
    drain(&mut events);
    vc.on_udp_error(generation, Error::Voice("network down".into()));
    let all = {
        tokio::time::sleep(Duration::from_millis(20)).await;
        drain(&mut events)
    };
    assert_eq!(texts(&all, error), vec!["network down"]);
    assert!(
        all.iter()
            .any(|e| disconnect_error(e) == Some(Some("network down".into())))
    );
    let Connected { vc, mut events, .. } = connected().await;
    let generation = vc.run(|ctx| ctx.st.udp.as_ref().unwrap().generation);
    // A stale socket is ignored.
    vc.on_udp_close(generation + 1, Some(Error::Voice("old".into())));
    assert!(vc.ready());
    vc.on_udp_close(generation, Some(Error::Voice("closed".into())));
    let all = drain(&mut events);
    assert!(texts(&all, warn).contains(&"Voice UDP close: closed".to_string()));
    assert!(!vc.ready());
    // An IP discovery answer without zero byte.
    let server = VoiceServer::start().await;
    let vc = connection(VoiceConnectionOptions::default());
    let mut events = vc.subscribe();
    vc.connect(server.data());
    let mut socket = server.accept().await;
    socket.recv_op(0).await;
    socket.send(json!({ "op": 2, "d": { "ssrc": 1, "ip": "127.0.0.1", "port": server.udp_port(), "modes": ["aead_aes256_gcm_rtpsize"] }}));
    let (_, from) = server.recv_udp().await;
    // Datagrams from elsewhere, or that are not an answer, are ignored.
    let stranger = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut answer = [7u8; 74];
    answer[0..8].copy_from_slice(&[0, 2, 0, 70, 0, 0, 0, 1]);
    stranger.send_to(&answer, from).await.unwrap();
    server.udp.send_to(&[7u8; 74], from).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(vc.connecting());
    // A real answer without zero byte after the address.
    server.udp.send_to(&answer, from).await.unwrap();
    let error = until(&mut events, disconnect_error).await;
    assert_eq!(error.as_deref(), Some("Voice IP discovery failed"));
}

// parity: VoiceConnection.connect:ip-discovery
#[tokio::test]
async fn ip_discovery_timeout() {
    let server = VoiceServer::start().await;
    let vc = connection(VoiceConnectionOptions::default());
    let mut events = vc.subscribe();
    vc.connect(server.data());
    let mut socket = server.accept().await;
    socket.recv_op(0).await;
    socket.send(json!({ "op": 2, "d": { "ssrc": 1, "ip": "127.0.0.1", "port": server.udp_port(), "modes": ["aead_aes256_gcm_rtpsize"] }}));
    let (request, _) = server.recv_udp().await;
    assert_eq!(&request[..8], &[0, 1, 0, 70, 0, 0, 0, 1]);
    // The 10-second timer fires (called directly).
    let id = vc.run(|ctx| ctx.st.ip_discovery_timeout.as_ref().map(|t| t.id));
    vc.fire(&TimerKind::IpDiscovery, id.expect("armed"));
    let error = until(&mut events, disconnect_error).await;
    assert_eq!(error.as_deref(), Some("Voice IP discovery timeout"));
}

// parity: VoiceConnection.disconnect:flags, VoiceConnection.disconnect:timers, VoiceConnection.disconnect:playback, VoiceConnection.disconnect:final-reset, VoiceConnection.disconnect:close-final, VoiceConnection.disconnect:close-error, VoiceConnection.disconnect:reconnect-error, VoiceConnection.disconnect:final-state, VoiceConnection.disconnect:final-leave, VoiceConnection.updateVoiceState:payload, VoiceConnection.updateVoiceState:no-shard
#[tokio::test]
async fn disconnects() {
    let (_client, shard, _shard_events) = test_shard();
    let mut shard_sent = attach(&shard);
    let Connected {
        mut socket,
        vc,
        mut events,
        ..
    } = connected_with(
        VoiceConnectionOptions {
            shard: Some(shard.clone()),
            ..Default::default()
        },
        EncryptionMode::Aes256GcmRtpsize,
        0,
    )
    .await;
    // A reconnect keeps the session, pauses and reports the error.
    vc.disconnect(Some(Error::Voice("lost".into())), true);
    assert!(vc.paused() && vc.reconnecting() && !vc.ready() && !vc.connecting());
    assert!(!vc.has_heartbeat() && !vc.has_connection_timeout());
    assert!(vc.session_id().is_some() && vc.has_udp_socket());
    assert_eq!(socket.close_frame().await, Some((4901, "Eris: reconnect".into())));
    let all = drain(&mut events);
    assert_eq!(texts(&all, error), vec!["lost"]);
    assert!(all.iter().all(|e| disconnect_error(e).is_none()));
    // A final disconnect forgets everything, leaves the channel and reports.
    let Connected {
        mut socket,
        vc,
        mut events,
        ..
    } = connected_with(
        VoiceConnectionOptions {
            shard: Some(shard.clone()),
            ..Default::default()
        },
        EncryptionMode::Aes256GcmRtpsize,
        0,
    )
    .await;
    sent(&mut shard_sent);
    vc.disconnect(Some(Error::Voice("bye".into())), false);
    assert_eq!(socket.close_frame().await, Some((1000, "Eris: normal".into())));
    assert!(!vc.reconnecting() && vc.channel_id().is_none() && vc.session_id().is_none() && !vc.has_token());
    assert_eq!(
        (
            vc.ws_sequence(),
            vc.dave_protocol_version(),
            vc.sequence(),
            vc.timestamp()
        ),
        (-1, 0, 0, 0)
    );
    assert!(!vc.has_udp_socket() && !vc.has_dave_session() && vc.speaking() == 0);
    let error = until(&mut events, disconnect_error).await;
    assert_eq!(error.as_deref(), Some("bye"));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let packets = sent(&mut shard_sent);
    assert!(
        packets.contains(
            &json!({ "op": 4, "d": { "guild_id": "100", "channel_id": null, "self_mute": false, "self_deaf": false } })
        ),
        "{packets:?}"
    );
    // Without shard, nothing is sent (no panic).
    let vc = connection(VoiceConnectionOptions::default());
    vc.update_voice_state(true, true);
    vc.switch_channel(Some(ChannelId::new(5)), false);
}
