//! The voice connection manager with the simulated voice server: joins settled by a voice server
//! update and the connection's events, timeouts, leave and switch.

use std::time::Duration;

use super::{JoinVoiceChannelOptions, VoiceConnectionManager, VoiceServerUpdateData};
use crate::error::Result;
use crate::gateway::test_support::MockSocket;
use crate::id::{ChannelId, GuildId, UserId};
use crate::voice::test_support::{BOT, CHANNEL, GUILD, VoiceServer, connection};
use crate::voice::{EncryptionMode, VoiceConnection, VoiceConnectionOptions};

fn guild() -> GuildId {
    GuildId::new(GUILD)
}

fn update(server: &VoiceServer) -> VoiceServerUpdateData {
    VoiceServerUpdateData {
        guild_id: guild(),
        endpoint: Some(server.endpoint()),
        token: Some("voice-token".into()),
        session_id: Some("session".into()),
        user_id: Some(UserId::new(BOT)),
        shard: None,
    }
}

fn manager() -> VoiceConnectionManager {
    let manager = VoiceConnectionManager::new();
    manager.set_insecure();
    manager
}

/// Starts a join in the background and waits until it is pending.
async fn spawn_join(
    manager: &VoiceConnectionManager,
    channel: u64,
    options: JoinVoiceChannelOptions,
) -> tokio::task::JoinHandle<Result<VoiceConnection>> {
    let pending = manager.pending_guilds().len();
    let m = manager.clone();
    let join = tokio::spawn(async move { m.join(guild(), ChannelId::new(channel), options).await });
    for _ in 0..100 {
        if manager.pending_guilds().len() > pending || join.is_finished() {
            break;
        }
        tokio::task::yield_now().await;
    }
    join
}

async fn joined(join: tokio::task::JoinHandle<Result<VoiceConnection>>) -> Result<VoiceConnection> {
    tokio::time::timeout(Duration::from_secs(5), join)
        .await
        .expect("the join settles within 5 s")
        .expect("the join task")
}

/// The handshake of a connection the manager created, up to ready.
async fn handshake(server: &VoiceServer) -> MockSocket {
    let mut socket = server.accept().await;
    server.handshake(&mut socket, EncryptionMode::Aes256GcmRtpsize, 0).await;
    socket
}

// parity: VoiceConnectionManager.constructor:class, VoiceConnectionManager.constructor:pending, VoiceConnectionManager.toString:format, VoiceConnectionManager.toJSON:props, VoiceConnectionManager.leave:none, VoiceConnectionManager.switch:none, VoiceConnectionManager.voiceServerUpdate:ignored
#[tokio::test]
async fn empty_manager() {
    let manager = VoiceConnectionManager::new();
    assert_eq!((manager.len(), manager.values().len()), (0, 0));
    assert!(manager.is_empty());
    assert!(manager.pending_guilds().is_empty());
    assert_eq!(manager.to_string(), "[VoiceConnectionManager]");
    assert_eq!(manager.to_json(), serde_json::json!({ "pendingGuilds": {} }));
    // Nothing to leave or switch.
    manager.leave(guild());
    manager.switch(guild(), ChannelId::new(5));
    // A voice server update without connection nor pending join is ignored.
    manager.voice_server_update(VoiceServerUpdateData {
        guild_id: guild(),
        endpoint: Some("127.0.0.1:1".into()),
        ..Default::default()
    });
    assert!(manager.get(guild()).is_none());
    // Added connections are kept by guild.
    let vc = manager.add(connection(VoiceConnectionOptions::default()));
    assert_eq!(manager.get(guild()).map(|c| c.id()), Some(vc.id()));
    assert_eq!(
        format!("{manager:?}"),
        "VoiceConnectionManager { connections: [GuildId(100)], pending: [] }"
    );
}

// parity: VoiceConnectionManager.join:pending, VoiceConnectionManager.join:options-default, VoiceConnectionManager.voiceServerUpdate:clear-timeout, VoiceConnectionManager.voiceServerUpdate:create, VoiceConnectionManager.voiceServerUpdate:connect, VoiceConnectionManager.voiceServerUpdate:ready, VoiceConnectionManager.voiceServerUpdate:settle-once, VoiceConnectionManager.join:second-join, VoiceConnectionManager.toJSON:props
#[tokio::test]
async fn join_through_a_voice_server_update() {
    let server = VoiceServer::start().await;
    let manager = manager();
    let options = JoinVoiceChannelOptions {
        dave_encryption: Some(false),
        decryption_failure_tolerance: Some(5),
        opus_only: Some(true),
        ..Default::default()
    };
    let first = spawn_join(&manager, 9, JoinVoiceChannelOptions::default()).await;
    // A second join of the same guild takes over the pending join: its channel and options.
    let second = spawn_join(&manager, CHANNEL, options).await;
    assert_eq!(manager.pending_guilds(), vec![(guild(), ChannelId::new(CHANNEL))]);
    let json = manager.to_json();
    assert_eq!(json["pendingGuilds"]["100"]["channelID"], CHANNEL.to_string());
    assert_eq!(json["pendingGuilds"]["100"]["options"]["opusOnly"], true);
    assert!(manager.get(guild()).is_none(), "no connection before the voice server");
    // The voice server answers: the connection is created with the options and connects.
    manager.voice_server_update(update(&server));
    let vc = manager.get(guild()).expect("a connection");
    assert!(vc.opus_only() && !vc.dave_enabled() && !vc.shared());
    assert_eq!(vc.decryption_failure_tolerance(), 5);
    assert_eq!(vc.channel_id(), Some(ChannelId::new(CHANNEL)));
    // A second update before ready only reconnects; the join settles once.
    let mut stale = server.accept().await;
    let _ = stale.recv_op(0).await;
    manager.voice_server_update(update(&server));
    assert_eq!(stale.close_frame().await, Some((4901, "Eris: reconnect".into())));
    let mut socket = server.accept().await;
    let (identify, _) = server.handshake(&mut socket, EncryptionMode::Aes256GcmRtpsize, 0).await;
    assert_eq!(identify["d"]["server_id"], GUILD.to_string());
    assert_eq!(identify["d"]["user_id"], BOT.to_string());
    assert_eq!(identify["d"]["session_id"], "session");
    assert_eq!(identify["d"]["token"], "voice-token");
    let a = joined(first).await.expect("the first join resolves");
    let b = joined(second).await.expect("the second join resolves");
    assert!(a.ready() && a.id() == b.id());
    assert!(manager.pending_guilds().is_empty(), "the join is forgotten");
    assert_eq!(manager.to_json()["pendingGuilds"], serde_json::json!({}));
}

// parity: VoiceConnectionManager.join:timeout, VoiceConnectionManager.join:second-join
#[tokio::test(start_paused = true)]
async fn join_timeout() {
    let manager = manager();
    let first = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    let second = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    tokio::time::advance(Duration::from_millis(9_999)).await;
    assert!(!first.is_finished());
    tokio::time::advance(Duration::from_millis(2)).await;
    for join in [first, second] {
        let error = join.await.unwrap().unwrap_err();
        assert_eq!(error.to_string(), "Voice connection timeout");
    }
    assert!(manager.pending_guilds().is_empty());
}

// parity: VoiceConnectionManager.voiceServerUpdate:no-timeout-after, VoiceConnectionManager.voiceServerUpdate:disconnect
#[tokio::test]
async fn no_timeout_once_the_voice_server_answered() {
    let server = VoiceServer::start().await;
    let manager = manager();
    let join = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    manager.voice_server_update(update(&server));
    let mut socket = server.accept().await;
    let _ = socket.recv_op(0).await;
    // Past the 10 seconds, the join still waits for the connection.
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(11)).await;
    tokio::time::resume();
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert!(!join.is_finished());
    assert_eq!(manager.pending_guilds().len(), 1);
    // A disconnect rejects it with the disconnect error.
    socket.act(crate::gateway::test_support::MockAction::Close(
        4006,
        "Session no longer valid".into(),
    ));
    let error = joined(join).await.unwrap_err();
    assert_eq!(error.to_string(), "4006: Session no longer valid");
    assert!(manager.pending_guilds().is_empty());
}

// parity: VoiceConnectionManager.voiceServerUpdate:error, VoiceConnection.disconnect:cancel-retry
#[tokio::test]
async fn an_error_rejects_the_join() {
    let server = VoiceServer::start().await;
    let manager = manager();
    let join = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    manager.voice_server_update(update(&server));
    let mut socket = server.accept().await;
    let _ = socket.recv_op(0).await;
    // A close that reconnects with an error: the connection emits it, the join disconnects it.
    let vc = manager.get(guild()).unwrap();
    let mut events = vc.subscribe();
    socket.act(crate::gateway::test_support::MockAction::Close(
        4001,
        "Unknown opcode".into(),
    ));
    let error = joined(join).await.unwrap_err();
    assert_eq!(error.to_string(), "4001: Unknown opcode");
    crate::voice::test_support::until(&mut events, |e| {
        matches!(e, crate::voice::VoiceConnectionEvent::Disconnect(None)).then_some(())
    })
    .await;
    assert!(vc.channel_id().is_none(), "disconnected for good");
    // The reconnect the close scheduled is cancelled (Eris reconnects after 500 ms).
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(!vc.connecting() && !vc.has_ws());
}

// parity: VoiceConnectionManager.join:existing, VoiceConnectionManager.join:existing-ready, VoiceConnectionManager.join:existing-wait, VoiceConnectionManager.switch:switch
#[tokio::test]
async fn join_with_an_existing_connection() {
    let server = VoiceServer::start().await;
    let manager = manager();
    let join = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    manager.voice_server_update(update(&server));
    // A join while the connection connects waits for its ready.
    let wait = spawn_join(&manager, 202, JoinVoiceChannelOptions::default()).await;
    let _socket = handshake(&server).await;
    let vc = joined(join).await.unwrap();
    assert_eq!(joined(wait).await.unwrap().id(), vc.id());
    assert_eq!(vc.channel_id(), Some(ChannelId::new(202)), "switched to the channel");
    // Ready: a join resolves at once, after switching.
    let again = manager
        .join(guild(), ChannelId::new(203), JoinVoiceChannelOptions::default())
        .await
        .unwrap();
    assert_eq!(again.channel_id(), Some(ChannelId::new(203)));
    manager.switch(guild(), ChannelId::new(204));
    assert_eq!(vc.channel_id(), Some(ChannelId::new(204)));
}

// parity: VoiceConnectionManager.join:existing-wait
#[tokio::test]
async fn an_existing_connection_that_disconnects() {
    let server = VoiceServer::start().await;
    let manager = manager();
    let join = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    manager.voice_server_update(update(&server));
    let _socket = server.accept().await;
    let wait = spawn_join(&manager, 202, JoinVoiceChannelOptions::default()).await;
    manager.get(guild()).unwrap().disconnect(None, false);
    assert_eq!(joined(wait).await.unwrap_err().to_string(), "Disconnected");
    assert_eq!(joined(join).await.unwrap_err().to_string(), "Disconnected");
}

// parity: VoiceConnectionManager.leave:leave
#[tokio::test]
async fn leave() {
    let server = VoiceServer::start().await;
    let manager = manager();
    let join = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    manager.voice_server_update(update(&server));
    let mut socket = handshake(&server).await;
    let vc = joined(join).await.unwrap();
    manager.leave(guild());
    assert_eq!(socket.close_frame().await, Some((1000, "Eris: normal".into())));
    assert!(manager.get(guild()).is_none() && manager.is_empty());
    assert!(!vc.ready() && vc.channel_id().is_none());
    assert!(vc.piper().is_none(), "destroyed");
}

#[tokio::test]
async fn a_join_right_after_a_leave_waits_for_its_own_update() {
    // Eris settles the pending join inside the disconnect leave() emits, so a join made next
    // starts afresh; here too, without waiting for any task.
    let server = VoiceServer::start().await;
    let manager = manager();
    let first = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    manager.voice_server_update(update(&server));
    let mut socket = server.accept().await;
    let _ = socket.recv_op(0).await;
    manager.leave(guild());
    assert!(manager.pending_guilds().is_empty(), "settled by the leave itself");
    let second = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    assert_eq!(manager.pending_guilds().len(), 1, "a pending join of its own");
    assert!(joined(first).await.is_err());
    assert!(!second.is_finished(), "it waits for its own voice server update");
    second.abort();
}

#[tokio::test]
async fn add_keeps_the_existing_connection() {
    // Collection.add without replace returns the item already there.
    let manager = manager();
    let first = manager.add(connection(VoiceConnectionOptions::default()));
    let second = manager.add(connection(VoiceConnectionOptions::default()));
    assert!(first == second);
    assert_eq!(manager.len(), 1);
    // The Collection methods Eris's manager inherits.
    assert!(manager.has(guild()) && manager.keys() == vec![guild()]);
    assert!(manager.find(|c| c.id() == guild()).is_some());
    assert_eq!(manager.filter(|c| c.ready()).len(), 0);
    assert!(manager.remove(guild()).is_some_and(|c| c == first));
    assert!(manager.is_empty() && manager.remove(guild()).is_none());
}

#[tokio::test]
async fn a_dropped_join_still_disconnects_its_connection_on_error() {
    // Eris's join attaches `once` listeners; a promise cannot be cancelled, so they act whatever
    // the caller does. Here the join future is dropped, and the error still disconnects.
    let server = VoiceServer::start().await;
    let manager = manager();
    let join = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    manager.voice_server_update(update(&server));
    let _socket = handshake(&server).await;
    let vc = joined(join).await.unwrap();
    // The connection is not ready again (a reconnection), so a join waits for it.
    vc.run(|ctx| ctx.st.ready = false);
    let wait = spawn_join(&manager, 202, JoinVoiceChannelOptions::default()).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    wait.abort();
    let _ = wait.await;
    vc.events()
        .emit(crate::voice::VoiceConnectionEvent::Error(std::sync::Arc::new(
            crate::error::Error::Voice("boom".into()),
        )));
    assert!(vc.channel_id().is_none(), "disconnected by the join's hook");
}

#[tokio::test]
async fn a_join_after_its_connection_was_removed_starts_over() {
    // The voice server answered the first join, then its connection left the manager: nothing
    // can settle that entry any more. A new join starts over, as Eris writes a fresh entry.
    let server = VoiceServer::start().await;
    let manager = manager();
    let first = spawn_join(&manager, CHANNEL, JoinVoiceChannelOptions::default()).await;
    manager.voice_server_update(update(&server));
    let _first_socket = server.accept().await;
    let removed = manager.remove(guild()).expect("the connection");
    let second = spawn_join(&manager, 202, JoinVoiceChannelOptions::default()).await;
    assert_eq!(joined(first).await.unwrap_err().to_string(), "Disconnected");
    manager.voice_server_update(update(&server));
    let _second_socket = handshake(&server).await;
    let vc = joined(second).await.unwrap();
    assert_eq!(vc.channel_id(), Some(ChannelId::new(202)));
    assert!(manager.pending_guilds().is_empty());
    drop(removed);
}
