//! The shard's connection against a mock gateway: connecting, identifying, resuming, closing
//! and the close codes.

use std::time::Duration;

use serde_json::{Value, json};

use crate::client::{Client, ClientOptions};
use crate::events::{Event, ShardEvent};
use crate::gateway::test_support::*;
use crate::gateway::{DisconnectOptions, Reconnect, ShardStatus, WsOptions};

pub(super) fn ready_payload(session: &str, resume: &str) -> Value {
    json!({
        "op": 0, "s": 1, "t": "READY",
        "d": {
            "v": 10,
            "user": { "id": "1", "username": "bot", "discriminator": "0", "bot": true, "avatar": null },
            "guilds": [],
            "private_channels": [],
            "session_id": session,
            "resume_gateway_url": resume,
            "application": { "id": "7", "flags": 0 },
            "_trace": ["gateway-prd"],
        }
    })
}

fn hello(interval: u64) -> Value {
    json!({ "op": 10, "d": { "heartbeat_interval": interval, "_trace": ["gw"] } })
}

async fn connected(
    options: ClientOptions,
) -> (
    MockGateway,
    Client,
    crate::gateway::Shard,
    tokio::sync::mpsc::UnboundedReceiver<std::sync::Arc<Event>>,
    MockSocket,
) {
    let gateway = MockGateway::start().await;
    let client = Client::new("Bot test-token", options).unwrap();
    let mut events = client.subscribe();
    client.state().gateway_url = Some(gateway.url());
    client.shards().spawn(0).unwrap();
    let shard = (*client.shards().get(&0).unwrap()).clone();
    let socket = gateway.accept().await;
    wait_for(&mut events, |e| matches!(**e, Event::Connect { .. }).then_some(())).await;
    (gateway, client, shard, events, socket)
}

// parity: ShardManager.spawn:create, ShardManager.spawn:queue-disconnected, ShardManager.connect:queue, ShardManager.tryConnect:connect, Shard.connect:attempt, Shard.initializeWS:status, Shard.initializeWS:gateway-url, Shard._onWSOpen:status, Shard._onWSOpen:connect-event, Shard.onPacket:hello, Shard.onPacket:hello-event, Shard.identify:status, Shard.identify:payload, Shard.identify:properties, Shard.onPacket:dispatch, Shard.checkReady:ready, Shard._onWSMessage:json, Shard.sendWS:encoding, Shard.constructor:fields
#[tokio::test]
async fn a_shard_identifies_and_turns_ready() {
    let (_gateway, client, shard, mut events, mut socket) = connected(ClientOptions::default()).await;
    assert_eq!(socket.path, "/?v=10&encoding=json");
    assert_eq!(shard.id(), 0);
    assert!(shard.client().is_ok());
    assert_eq!(shard.connect_attempts(), 1);
    assert!(shard.connecting());
    assert!(shard.connect_timeout());
    assert_eq!(shard.status(), ShardStatus::Handshaking);
    socket.send(hello(45000));
    let identify = socket.recv_op(2).await;
    assert_eq!(
        identify["d"],
        json!({
            "token": "Bot test-token",
            "v": 10,
            "compress": false,
            "large_threshold": 250,
            "intents": 53575421,
            "properties": { "os": std::env::consts::OS.replace("windows", "win32").replace("macos", "darwin"), "browser": "eris-rust", "device": "eris-rust" },
            "presence": { "activities": null, "afk": false, "since": null, "status": "offline" },
        })
    );
    let hello_trace = wait_for(&mut events, |e| match &**e {
        Event::Hello { trace, shard_id: 0 } => Some(trace.clone()),
        _ => None,
    })
    .await;
    assert_eq!(hello_trace, Some(json!(["gw"])));
    assert_eq!(shard.status(), ShardStatus::Identifying);
    assert!(!shard.connecting());
    assert!(!shard.connect_timeout());
    assert_eq!(shard.heartbeat_interval(), Some(45000));
    assert_eq!(shard.discord_server_trace(), Some(json!(["gw"])));
    socket.send(ready_payload("session-1", "wss://resume.discord.gg"));
    wait_for(&mut events, |e| matches!(**e, Event::Ready).then_some(())).await;
    assert!(shard.ready() && client.ready());
    assert_eq!(shard.status(), ShardStatus::Ready);
    client.disconnect(DisconnectOptions::default());
    assert_eq!(socket.close_frame().await, Some((1000, "Eris: normal".to_string())));
}

// parity: Shard.initializeWS:ws-options
#[tokio::test]
async fn the_ws_options_reach_the_handshake() {
    let options = ClientOptions {
        ws: WsOptions {
            headers: vec![("x-test".to_string(), "yes".to_string())],
            handshake_timeout: Some(5000),
            agent: None,
        },
        ..Default::default()
    };
    let (_gateway, _client, _shard, _events, socket) = connected(options).await;
    assert!(socket.headers.iter().any(|(k, v)| k == "x-test" && v == "yes"));
}

// parity: Shard.connect:existing
#[tokio::test]
async fn connecting_twice_is_an_error() {
    let (_gateway, _client, shard, mut events, _socket) = connected(ClientOptions::default()).await;
    shard.connect().unwrap();
    let error = wait_for(&mut events, |e| match &**e {
        Event::Error { error, shard_id } => Some((error.to_string(), *shard_id)),
        _ => None,
    })
    .await;
    assert_eq!(error, ("Existing connection detected".to_string(), Some(0)));
    assert_eq!(shard.connect_attempts(), 1, "nothing else happened");
}

// parity: Shard.initializeWS:resume-url, Shard.onPacket:hello-resume, Shard.resume:payload, Shard.resume:status
#[tokio::test]
async fn a_shard_with_a_session_resumes_at_its_resume_url() {
    let gateway = MockGateway::start().await;
    let (client, shard, mut events) = test_shard();
    client.state().gateway_url = Some(gateway.url());
    shard.inner.set_session(Some("session-9".to_string()));
    shard.inner.state.lock().unwrap().resume_url = Some(gateway.url().replace("/?", "/resume?"));
    shard.inner.state.lock().unwrap().seq = 42;
    shard.connect().unwrap();
    let mut socket = gateway.accept().await;
    assert_eq!(socket.path, "/resume?v=10&encoding=json");
    socket.send(hello(45000));
    let resume = socket.recv_op(6).await;
    assert_eq!(
        resume["d"],
        json!({ "token": "Bot test-token", "session_id": "session-9", "seq": 42 })
    );
    assert_eq!(shard.status(), ShardStatus::Resuming);
    // Without resume URL, the shard warns and uses the gateway URL.
    shard
        .disconnect(
            DisconnectOptions {
                reconnect: Reconnect::Yes,
            },
            None,
        )
        .unwrap();
    shard.inner.state.lock().unwrap().resume_url = None;
    let _ = drain(&mut events);
    shard.connect().unwrap();
    let socket = gateway.accept().await;
    assert_eq!(socket.path, "/?v=10&encoding=json");
    let warned = warns(&drain(&mut events));
    assert!(warned.contains(&(
        "Resume url is not currently present. Discord may disconnect you quicker.".to_string(),
        None
    )));
}

// parity: Shard.initializeWS:connect-timeout, Shard.disconnect:auto-backoff
#[tokio::test]
async fn a_handshake_without_hello_times_out() {
    let gateway = MockGateway::start().await;
    let (client, shard, mut events) = test_shard_with(ClientOptions {
        connection_timeout: 100,
        ..Default::default()
    });
    client.state().gateway_url = Some(gateway.url());
    shard.connect().unwrap();
    let _socket = gateway.accept().await;
    let error = wait_for(&mut events, |e| match &**e {
        Event::Error { error, shard_id } => Some((error.to_string(), *shard_id)),
        _ => None,
    })
    .await;
    assert_eq!(error, ("Connection timeout".to_string(), Some(0)));
    let queued = wait_for(&mut events, |e| match &**e {
        Event::Debug { message, shard_id } if message.starts_with("Queueing reconnect") => {
            Some((message.clone(), *shard_id))
        }
        _ => None,
    })
    .await;
    assert_eq!(
        queued,
        ("Queueing reconnect in 1000ms | Attempt 1".to_string(), Some(0))
    );
    let next = shard.reconnect_interval();
    assert!((1000..=3000).contains(&next), "{next}");
    // The reconnection comes after the backoff.
    let _again = gateway.accept().await;
}

// parity: Shard.initializeWS:no-token
#[tokio::test]
async fn without_token_nothing_opens() {
    let (client, shard, mut events) = {
        let client = Client::new("", ClientOptions::default()).unwrap();
        let events = client.subscribe();
        let shard = (*client.shards().add(crate::gateway::Shard::new(0, &client), false)).clone();
        (client, shard, events)
    };
    client.state().gateway_url = Some("ws://127.0.0.1:9/".to_string());
    shard.connect().unwrap();
    settle().await;
    assert_eq!(shard.ws(), None, "no socket");
    assert!(shard.connecting(), "Eris leaves the shard connecting");
    assert!(
        all_events(&mut events).is_empty(),
        "disconnect returns at once without socket"
    );
}

// parity: Shard.disconnect:close-resume, Shard.disconnect:auto-resume, Shard.disconnect:listeners-removed, Shard.onPacket:reconnect
#[tokio::test]
async fn a_reconnect_request_keeps_the_session() {
    let (gateway, _client, shard, mut events, mut socket) = connected(ClientOptions::default()).await;
    socket.send(hello(45000));
    socket.recv_op(2).await;
    socket.send(ready_payload(
        "session-2",
        &gateway.url().replace("/?v=10&encoding=json", ""),
    ));
    wait_for(&mut events, |e| matches!(**e, Event::Ready).then_some(())).await;
    let _ = drain(&mut events);
    socket.send(json!({ "op": 7, "d": null }));
    assert_eq!(socket.close_frame().await, Some((4901, "Eris: reconnect".to_string())));
    // The shard resumes at once, on a new socket, without a second disconnect for the old one.
    let mut socket = gateway.accept().await;
    let all = drain(&mut events);
    assert!(debugs(&all).contains(&("Reconnecting due to server request".to_string(), Some(0))));
    assert!(debugs(&all).contains(&(
        "Immediately reconnecting for potential resume | Attempt 0".to_string(),
        Some(0)
    )));
    assert_eq!(
        all.iter()
            .filter(|e| matches!(***e, Event::ShardDisconnect { .. }))
            .count(),
        1
    );
    socket.send(hello(45000));
    let resume = socket.recv_op(6).await;
    assert_eq!(resume["d"]["session_id"], "session-2");
    socket.send(json!({ "op": 0, "s": 2, "t": "RESUMED", "d": {} }));
    wait_for(&mut events, |e| {
        matches!(**e, Event::ShardResume { shard_id: 0 }).then_some(())
    })
    .await;
    assert!(shard.ready());
}

/// Opens a shard, gives it a session, then lets the mock gateway close with `code`.
async fn closed_with(code: u16, reason: &str) -> (Vec<std::sync::Arc<Event>>, crate::gateway::Shard) {
    let (_gateway, _client, shard, mut events, socket) = connected(ClientOptions {
        autoreconnect: false,
        ..Default::default()
    })
    .await;
    shard.inner.set_session(Some("s".to_string()));
    shard.inner.state.lock().unwrap().seq = 5;
    socket.act(MockAction::Close(code, reason.to_string()));
    let events = collect_until(&mut events, |e| matches!(**e, Event::ShardDisconnect { .. })).await;
    (events, shard)
}

// parity: Shard._onWSClose:debug, Shard._onWSClose:clean, Shard._onWSClose:clean-debug, Shard._onWSClose:disconnect
#[tokio::test]
async fn a_clean_close_has_no_error() {
    let (events, shard) = closed_with(1000, "bye").await;
    assert!(errors(&events).is_empty());
    let debug = debugs(&events);
    assert!(debug.contains(&(
        r#"WS disconnected: {"code":1000,"reason":"bye","status":"handshaking"}"#.to_string(),
        None
    )));
    assert!(debug.contains(&("Clean WS close: 1000: bye".to_string(), Some(0))));
    assert_eq!(shard.status(), ShardStatus::Disconnected);
    assert_eq!(
        shard.session_id().as_deref(),
        Some("s"),
        "reconnect auto keeps the session"
    );
}

// parity: Shard._onWSClose:4001, Shard._onWSClose:4002, Shard._onWSClose:4003, Shard._onWSClose:4004, Shard._onWSClose:4005, Shard._onWSClose:4006-4009, Shard._onWSClose:4007, Shard._onWSClose:4008, Shard._onWSClose:4010, Shard._onWSClose:4011, Shard._onWSClose:4012, Shard._onWSClose:4013, Shard._onWSClose:4014, Shard._onWSClose:other, Shard._onWSClose:error-code
#[tokio::test]
async fn close_codes_map_to_errors() {
    // (code, message, session dropped, reconnect)
    let cases: &[(u16, &str, bool, bool)] = &[
        (4001, "Gateway received invalid OP code", false, true),
        (4002, "Gateway received invalid message", false, true),
        (4003, "Not authenticated", true, true),
        (4004, "Authentication failed", true, false),
        (4005, "Already authenticated", false, true),
        (4006, "Invalid session", true, true),
        (4007, "Invalid sequence number: 5", false, true),
        (4008, "Gateway connection was ratelimited", false, true),
        (4009, "Invalid session", true, true),
        (4010, "Invalid shard key", true, false),
        (4011, "Shard has too many guilds (>2500)", true, false),
        (4012, "Invalid API version", true, false),
        (4013, "Invalid intents specified", true, false),
        (4014, "Disallowed intents specified", true, false),
        (4999, "4999: odd", false, true),
    ];
    for &(code, message, dropped, reconnect) in cases {
        let (events, shard) = closed_with(code, "odd").await;
        let error = events
            .iter()
            .find_map(|e| match &**e {
                Event::ShardDisconnect { error, .. } => error.clone(),
                _ => None,
            })
            .expect("an error");
        assert_eq!(error.to_string(), message, "{code}");
        match &*error {
            crate::error::Error::Gateway(g) => assert_eq!(g.code, Some(code)),
            other => panic!("{other:?}"),
        }
        // A reconnecting close keeps the session unless the code drops it; a final one hard
        // resets the shard (session and sequence cleared).
        assert_eq!(shard.session_id().is_none(), dropped || !reconnect, "{code}");
        if !reconnect {
            assert_eq!(shard.seq(), 0, "{code}");
        }
        if code == 4007 {
            assert_eq!(shard.seq(), 0);
        }
        if code == 4004 {
            assert!(errors(&events).contains(&(
                "Invalid token: Discord refused it when identifying (4004)".to_string(),
                Some(0)
            )));
        }
    }
}

// parity: Shard._onWSClose:1006
#[tokio::test]
async fn a_dropped_connection_is_a_reset() {
    let (_gateway, _client, _shard, mut events, socket) = connected(ClientOptions {
        autoreconnect: false,
        ..Default::default()
    })
    .await;
    socket.act(MockAction::Drop);
    let events = collect_until(&mut events, |e| matches!(**e, Event::ShardDisconnect { .. })).await;
    let error = events.iter().find_map(|e| match &**e {
        Event::ShardDisconnect { error, .. } => Some(error.as_ref().map(ToString::to_string)),
        _ => None,
    });
    assert_eq!(error.flatten().as_deref(), Some("Connection reset by peer"));
    // Node's ws emits no error of its own for a socket that ends without a close frame: the
    // only error is the shard's "Connection reset by peer".
    assert_eq!(
        errors(&events).iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(),
        vec!["Connection reset by peer"]
    );
}

// parity: Shard._onWSClose:1006
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_socket_that_fails_at_once_still_reports_its_close() {
    // The connection task fails before its first await, so it may report before the shard has
    // stored the socket: the report must wait for it, not be taken for a dropped socket's.
    for _ in 0..20 {
        let (client, shard, mut events) = test_shard_with(ClientOptions {
            autoreconnect: false,
            connection_timeout: 60_000,
            ..Default::default()
        });
        client.state().gateway_url = Some("http://127.0.0.1:1/?v=10&encoding=json".to_string());
        shard.connect().unwrap();
        let events = collect_until(&mut events, |e| matches!(**e, Event::ShardDisconnect { .. })).await;
        assert!(
            errors(&events)
                .iter()
                .any(|(m, _)| m == "Unsupported gateway URL scheme http")
        );
        let error = events.iter().find_map(|e| match &**e {
            Event::ShardDisconnect { error, .. } => error.as_ref().map(ToString::to_string),
            _ => None,
        });
        assert_eq!(error.as_deref(), Some("Connection reset by peer"));
        assert!(!shard.connecting());
    }
}

// parity: Shard.initializeWS:connect-timeout
#[tokio::test]
async fn an_abandoned_handshake_closes_its_socket() {
    use tokio::io::AsyncReadExt;
    // A server that accepts the TCP connection but never answers the WebSocket handshake.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (client, shard, mut events) = test_shard_with(ClientOptions {
        autoreconnect: false,
        connection_timeout: 100,
        ..Default::default()
    });
    client.state().gateway_url = Some(format!("ws://127.0.0.1:{port}/?v=10&encoding=json"));
    shard.connect().unwrap();
    let (mut stream, _) = listener.accept().await.unwrap();
    let seen = collect_until(&mut events, |e| matches!(**e, Event::ShardDisconnect { .. })).await;
    // ws aborts the handshake with this error, which Eris's error listener still receives.
    let reported = tokio::time::timeout(Duration::from_secs(5), async {
        let mut all = seen;
        loop {
            if errors(&all)
                .iter()
                .any(|(m, _)| m == "WebSocket was closed before the connection was established")
            {
                return;
            }
            match events.recv().await {
                Some(e) => all.push(e),
                None => return,
            }
        }
    })
    .await;
    assert!(reported.is_ok(), "the abandoned handshake reports ws's error");
    // The shard gave up: the client side of the socket closes instead of waiting forever.
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        let mut buf = [0u8; 1024];
        loop {
            match stream.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "the abandoned handshake still holds its socket");
}

#[tokio::test]
async fn a_shard_started_before_the_gateway_url_can_connect_later() {
    let gateway = MockGateway::start().await;
    let (client, shard, mut events) = test_shard();
    shard.connect().unwrap();
    let errors = errors(&drain(&mut events));
    assert_eq!(
        errors,
        vec![(
            "The gateway URL is not known yet: Client::connect fetches it".to_string(),
            Some(0)
        )]
    );
    assert!(!shard.connecting());
    assert_eq!(shard.status(), ShardStatus::Disconnected);
    client.state().gateway_url = Some(gateway.url());
    client.shards().spawn(0).unwrap();
    let _socket = gateway.accept().await;
}

// parity: Shard._onWSClose:no-code
#[tokio::test]
async fn a_close_without_code_only_logs() {
    let (_client, shard, mut events) = test_shard();
    let _sent = attach(&shard);
    shard.inner.run(|c| c.on_ws_close(None, "gone"));
    let events = drain(&mut events);
    assert!(debugs(&events).contains(&("WS close: unknown code: gone".to_string(), Some(0))));
    assert!(debugs(&events).contains(&(
        r#"WS disconnected: {"reason":"gone","status":"disconnected"}"#.to_string(),
        None
    )));
    assert!(errors(&events).is_empty());
}

// parity: Shard.heartbeat:missing-ack, Shard.heartbeat:ack-reset, Shard.onPacket:heartbeat-ack
#[tokio::test]
async fn an_unacknowledged_heartbeat_reconnects() {
    let (_gateway, _client, shard, mut events, mut socket) = connected(ClientOptions::default()).await;
    socket.send(hello(60));
    socket.recv_op(2).await;
    socket.send(ready_payload("session-3", "wss://resume.discord.gg"));
    wait_for(&mut events, |e| matches!(**e, Event::Ready).then_some(())).await;
    // A heartbeat follows READY, then one per interval; acknowledging one measures the latency.
    socket.recv_op(1).await;
    socket.send(json!({ "op": 11 }));
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(shard.last_heartbeat_ack());
    assert!(shard.latency().is_some_and(|l| l >= 0));
    assert!(shard.last_heartbeat_received().is_some());
    // The next scheduled heartbeat clears the ack; without ack, the one after disconnects.
    socket.recv_op(1).await;
    let timeout = wait_for(&mut events, |e| match &**e {
        Event::Debug { message, shard_id } if message.starts_with("Heartbeat timeout; ") => {
            Some((message.clone(), *shard_id))
        }
        _ => None,
    })
    .await;
    assert_eq!(timeout.1, None);
    let state: Value = serde_json::from_str(timeout.0.trim_start_matches("Heartbeat timeout; ")).unwrap();
    assert_eq!(state["interval"], 60);
    assert_eq!(state["status"], "ready");
    let error = wait_for(&mut events, |e| match &**e {
        Event::ShardDisconnect { error, .. } => Some(error.as_ref().map(ToString::to_string)),
        _ => None,
    })
    .await;
    assert_eq!(
        error.as_deref(),
        Some("Server didn't acknowledge previous heartbeat, possible lost connection")
    );
}

// parity: Shard.initializeWS:zlib, Shard._onWSMessage:zlib-flush, Shard._onWSMessage:zlib-partial
#[cfg(feature = "compression")]
#[tokio::test]
async fn a_compressed_connection_inflates_the_stream() {
    use flate2::{Compress, Compression, FlushCompress};
    let gateway = MockGateway::start().await;
    let (client, shard, mut events) = test_shard_with(ClientOptions {
        compress: true,
        ..Default::default()
    });
    client.state().gateway_url = Some(gateway.url() + "&compress=zlib-stream");
    shard.connect().unwrap();
    let mut socket = gateway.accept().await;
    assert!(socket.path.ends_with("&compress=zlib-stream"));
    let mut context = Compress::new(Compression::default(), true);
    let mut frame = Vec::with_capacity(256);
    context
        .compress_vec(hello(45000).to_string().as_bytes(), &mut frame, FlushCompress::Sync)
        .unwrap();
    let (a, b) = frame.split_at(5);
    socket.act(MockAction::Binary(a.to_vec()));
    socket.act(MockAction::Binary(b.to_vec()));
    let identify = socket.recv_op(2).await;
    assert_eq!(identify["d"]["compress"], true);
    assert!(debugs(&drain(&mut events)).contains(&("Initializing zlib-sync-based compression".to_string(), None)));
}

// parity: Shard._onWSMessage:zlib-error
#[cfg(feature = "compression")]
#[tokio::test]
async fn a_corrupt_compressed_message_is_an_error() {
    let (client, shard, mut events) = test_shard_with(ClientOptions {
        compress: true,
        ..Default::default()
    });
    let _ = client;
    shard.inner.state.lock().unwrap().zlib = Some(crate::gateway::zlib::Inflater::new(1024));
    shard
        .inner
        .run(|c| c.on_ws_message(&[0x78, 0x9c, 0xff, 0xff, 0xff, 0x00, 0x00, 0xff, 0xff], true));
    let errors = errors(&drain(&mut events));
    assert_eq!(errors.len(), 1);
    assert!(errors[0].0.starts_with("zlib error -3: "), "{errors:?}");
    assert_eq!(errors[0].1, None);
}

// parity: Shard._onWSMessage:parse-error, Shard._onWSMessage:fragments
#[tokio::test]
async fn an_unreadable_message_is_an_error() {
    let (_gateway, _client, shard, mut events, socket) = connected(ClientOptions::default()).await;
    socket.act(MockAction::Send("{not json".to_string()));
    let error = wait_for(&mut events, |e| match &**e {
        Event::Error { error, shard_id } => Some((error.to_string(), *shard_id)),
        _ => None,
    })
    .await;
    assert!(error.0.starts_with("JSON error"), "{error:?}");
    assert_eq!(error.1, Some(0));
    assert_eq!(shard.status(), ShardStatus::Handshaking, "the shard stays open");
}

#[test]
fn urls_without_path_get_one() {
    use crate::gateway::connection::with_root_path;
    assert_eq!(
        with_root_path("wss://r.discord.gg?v=10&encoding=json"),
        "wss://r.discord.gg/?v=10&encoding=json"
    );
    assert_eq!(with_root_path("wss://r.discord.gg"), "wss://r.discord.gg/");
    assert_eq!(with_root_path("wss://g.discord.gg/?v=10"), "wss://g.discord.gg/?v=10");
}

// parity: Shard._onWSError:error
#[tokio::test]
async fn socket_errors_are_relayed() {
    let (_client, shard, mut events) = test_shard();
    let mut own_events = shard.subscribe();
    shard
        .inner
        .run(|c| c.on_ws_error(crate::error::GatewayError::new("boom").into()));
    assert_eq!(errors(&drain(&mut events)), vec![("boom".to_string(), Some(0))]);
    assert!(
        drain(&mut own_events)
            .iter()
            .any(|e| matches!(e, ShardEvent::Client(_)))
    );
}

#[tokio::test]
async fn heartbeat_intervals_clamp_like_set_interval() {
    // setInterval runs a delay below 1 ms or above 2^31 - 1 ms every 1 ms: no period can be zero
    // or overflow (which would panic the heartbeat task).
    for interval in [0.5, 1e30] {
        let (_client, shard, _events) = test_shard();
        shard
            .on_packet(serde_json::json!({ "op": 10, "d": { "heartbeat_interval": interval } }))
            .unwrap();
        assert_eq!(shard.inner.run(|c| c.st.heartbeat_interval_ms).unwrap(), Some(1));
        let _ = shard.disconnect(crate::gateway::shard::DisconnectOptions::default(), None);
    }
}
