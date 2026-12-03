//! The voice side of the client: joining and leaving through the shard, and what the dispatch
//! events do to the voice connections (with the simulated voice server).

use std::time::Duration;

use serde_json::{Value, json};

use super::world::*;
use crate::client::{ClientOptions, IntentsOption};
use crate::constants::Intents;
use crate::gateway::test_support::{sent, settle};
use crate::id::{ChannelId, GuildId};
use crate::structures::channel::AnyChannel;
use crate::voice::test_support::{BOT, CHANNEL, GUILD, VoiceServer};
use crate::voice::{EncryptionMode, JoinVoiceChannelOptions, VoiceConnection, VoiceConnectionOptions};

/// The voice state updates (op 4) the shard sent since the last call (its sends go through a
/// task).
async fn voice_states(w: &mut World) -> Vec<Value> {
    settle().await;
    sent(&mut w.sent)
        .into_iter()
        .filter(|p| p["op"] == 4)
        .map(|p| p["d"].clone())
        .collect()
}

fn leave_state(guild: Value) -> Value {
    json!({ "guild_id": guild, "channel_id": null, "self_mute": false, "self_deaf": false })
}

fn voice_world(options: ClientOptions) -> World {
    let w = world_with(ClientOptions {
        intents: IntentsOption::Bits(Intents::all()),
        ..options
    });
    w.client.voice_connections().set_insecure();
    w
}

fn voice_channel(w: &World, id: u64) -> crate::structures::voice_channel::VoiceChannel {
    match w.channel(id) {
        AnyChannel::Voice(c) => c,
        other => panic!("not a voice channel: {other:?}"),
    }
}

// parity: Client.joinVoiceChannel:invalid-id, Client.joinVoiceChannel:not-cached, Client.joinVoiceChannel:permission
#[tokio::test]
async fn join_refusals() {
    let mut w = voice_world(ClientOptions::default());
    let client = w.client.clone();
    let join = |id: u64| {
        let client = client.clone();
        async move {
            client
                .join_voice_channel(ChannelId::new(id), JoinVoiceChannelOptions::default())
                .await
                .unwrap_err()
                .to_string()
        }
    };
    assert_eq!(join(0).await, "Invalid channel ID: 0");
    assert_eq!(join(999).await, "Channel not found");
    // The bot member loses its administrator role and the channel denies it voiceConnect.
    w.dispatch(
        "GUILD_MEMBER_UPDATE",
        json!({ "guild_id": "100", "roles": [], "joined_at": "2024-01-01T00:00:00.000Z",
                "user": { "id": "1", "username": "erisbot", "discriminator": "0" } }),
    );
    w.dispatch(
        "CHANNEL_UPDATE",
        json!({ "id": "201", "type": 2, "guild_id": "100", "name": "Voice", "position": 1, "bitrate": 64000,
                "permission_overwrites": [{ "id": "1", "type": 1, "allow": "0", "deny": "1048576" }] }),
    );
    assert_eq!(
        join(CHANNEL).await,
        "Insufficient permission to connect to voice channel"
    );
    assert!(voice_states(&mut w).await.is_empty(), "nothing sent");
}

// parity: Client.constructor:voice-manager, Client.joinVoiceChannel:gateway, Client.joinVoiceChannel:mute-deaf-default, Client.joinVoiceChannel:opus-only-default, Client.joinVoiceChannel:join, Client.joinVoiceChannel:options-default, Shard.wsEvent:VOICE_SERVER_UPDATE-forward, VoiceChannel.join:delegates, Shard.wsEvent:VOICE_STATE_UPDATE-own-move, Shard.wsEvent:VOICE_STATE_UPDATE-own-leave
#[tokio::test]
async fn join_through_the_shard() {
    let server = VoiceServer::start().await;
    let mut w = voice_world(ClientOptions {
        opus_only: true,
        ..Default::default()
    });
    assert!(w.client.voice_connections().is_empty());
    w.shard.inner.set_session(Some("shard-session".into()));
    let client = w.client.clone();
    let join = tokio::spawn(async move {
        client
            .join_voice_channel(ChannelId::new(CHANNEL), JoinVoiceChannelOptions::default())
            .await
    });
    settle().await;
    assert_eq!(
        voice_states(&mut w).await,
        vec![json!({ "guild_id": "100", "channel_id": "201", "self_mute": false, "self_deaf": false })]
    );
    assert_eq!(
        w.client.voice_connections().pending_guilds(),
        vec![(GuildId::new(GUILD), ChannelId::new(CHANNEL))]
    );
    // The voice server update goes to the connections, completed by the shard; no client event.
    let events = w.dispatch(
        "VOICE_SERVER_UPDATE",
        json!({ "guild_id": "100", "token": "voice-token", "endpoint": server.endpoint() }),
    );
    assert!(quiet(&events));
    let mut socket = server.accept().await;
    let (identify, _) = server.handshake(&mut socket, EncryptionMode::Aes256GcmRtpsize, 0).await;
    assert_eq!(identify["d"]["session_id"], "shard-session");
    assert_eq!(identify["d"]["user_id"], BOT.to_string());
    assert_eq!(identify["d"]["token"], "voice-token");
    let vc = tokio::time::timeout(Duration::from_secs(5), join)
        .await
        .unwrap()
        .unwrap()
        .expect("joined");
    assert_eq!(vc.shard().map(|s| s.id()), Some(0));
    assert!(vc.opus_only(), "the client option");
    // Joining again through the channel: the options are sent, the ready connection returned.
    let again = voice_channel(&w, CHANNEL)
        .join(JoinVoiceChannelOptions {
            self_mute: true,
            self_deaf: true,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(again.id(), vc.id());
    assert_eq!(
        voice_states(&mut w).await,
        vec![json!({ "guild_id": "100", "channel_id": "201", "self_mute": true, "self_deaf": true })]
    );
    // The bot moved: the connection follows without sending anything.
    w.dispatch(
        "VOICE_STATE_UPDATE",
        json!({ "guild_id": "100", "user_id": "1", "channel_id": "202", "session_id": "s", "deaf": false, "mute": false,
                "self_deaf": false, "self_mute": false, "self_video": false, "suppress": false }),
    );
    assert_eq!(vc.channel_id(), Some(ChannelId::new(202)));
    assert!(voice_states(&mut w).await.is_empty());
    // The bot left: the connection is left.
    w.dispatch(
        "VOICE_STATE_UPDATE",
        json!({ "guild_id": "100", "user_id": "1", "channel_id": null, "session_id": "s", "deaf": false, "mute": false,
                "self_deaf": false, "self_mute": false, "self_video": false, "suppress": false }),
    );
    assert!(w.client.voice_connections().is_empty());
    assert_eq!(socket.close_frame().await, Some((1000, "Eris: normal".into())));
    assert_eq!(voice_states(&mut w).await, vec![leave_state(json!("100"))]);
}

// parity: dispatch:VOICE_SERVER_UPDATE, Shard.wsEvent:VOICE_SERVER_UPDATE-forward
#[tokio::test]
async fn voice_server_update_without_join() {
    let mut w = voice_world(ClientOptions::default());
    let events = w.feed(fixture("VOICE_SERVER_UPDATE"));
    assert!(quiet(&events), "no client event");
    assert!(w.client.voice_connections().is_empty(), "no join waits for it");
}

// parity: Client.joinVoiceChannel:gateway, Client.joinVoiceChannel:non-guild
#[tokio::test(start_paused = true)]
async fn join_outside_a_guild() {
    let mut w = voice_world(ClientOptions::default());
    let client = w.client.clone();
    let join = tokio::spawn(async move {
        client
            .join_voice_channel(ChannelId::new(400), JoinVoiceChannelOptions::default())
            .await
    });
    settle().await;
    assert_eq!(
        voice_states(&mut w).await,
        vec![json!({ "guild_id": null, "channel_id": "400", "self_mute": false, "self_deaf": false })]
    );
    tokio::time::advance(Duration::from_secs(10)).await;
    assert_eq!(join.await.unwrap().unwrap_err().to_string(), "Voice connection timeout");
}

// parity: Shard.wsEvent:GUILD_DELETE-voice
#[tokio::test]
async fn guild_delete_leaves_the_voice_connection() {
    // With a channel: through leaveVoiceChannel, on the guild's shard.
    let mut w = voice_world(ClientOptions::default());
    let vc = w.client.voice_connections().add(VoiceConnection::new(
        GuildId::new(GUILD),
        VoiceConnectionOptions {
            shard: Some(w.shard.clone()),
            ..Default::default()
        },
    ));
    vc.switch_channel(Some(ChannelId::new(CHANNEL)), true);
    w.dispatch("GUILD_DELETE", json!({ "id": "100" }));
    assert!(w.client.voice_connections().is_empty());
    let states = voice_states(&mut w).await;
    assert_eq!(states[0], leave_state(json!("100")), "closeVoiceConnection");
    assert!(states.iter().all(|s| *s == leave_state(json!("100"))));
    // Without a channel: left directly.
    let mut w = voice_world(ClientOptions::default());
    w.client.voice_connections().add(VoiceConnection::new(
        GuildId::new(GUILD),
        VoiceConnectionOptions::default(),
    ));
    w.dispatch("GUILD_DELETE", json!({ "id": "100" }));
    assert!(w.client.voice_connections().is_empty());
    assert!(voice_states(&mut w).await.is_empty());
}

// parity: Client.closeVoiceConnection:gateway, Client.closeVoiceConnection:guild-id-null, Client.closeVoiceConnection:leave, Client.leaveVoiceChannel:unknown-channel, Client.leaveVoiceChannel:close, Guild.leaveVoiceChannel:delegates, VoiceChannel.leave:delegates
#[tokio::test]
async fn close_and_leave() {
    let mut w = voice_world(ClientOptions::default());
    let guild = GuildId::new(GUILD);
    w.client
        .voice_connections()
        .add(VoiceConnection::new(guild, VoiceConnectionOptions::default()));
    w.client.close_voice_connection(guild).unwrap();
    assert_eq!(voice_states(&mut w).await, vec![leave_state(json!("100"))]);
    assert!(w.client.voice_connections().is_empty(), "left");
    w.client.close_voice_connection(GuildId::new(0)).unwrap();
    assert_eq!(voice_states(&mut w).await, vec![leave_state(Value::Null)]);
    // leaveVoiceChannel needs the channel's guild.
    w.client.leave_voice_channel(ChannelId::new(0)).unwrap();
    w.client.leave_voice_channel(ChannelId::new(999)).unwrap();
    assert!(voice_states(&mut w).await.is_empty());
    w.client.leave_voice_channel(ChannelId::new(CHANNEL)).unwrap();
    assert_eq!(voice_states(&mut w).await, vec![leave_state(json!("100"))]);
    // The structures delegate.
    w.guild().leave_voice_channel().unwrap();
    voice_channel(&w, CHANNEL).leave().unwrap();
    assert_eq!(
        voice_states(&mut w).await,
        vec![leave_state(json!("100")), leave_state(json!("100"))]
    );
}

// parity: Guild.constructor:seed-voice
#[tokio::test]
async fn seed_voice_connections() {
    let guild = |id: u64, channel: u64| {
        json!({
            "id": id.to_string(), "name": "Seeded",
            "roles": [{ "id": id.to_string(), "name": "@everyone", "permissions": "104320577", "position": 0 }],
            "channels": [{ "id": channel.to_string(), "type": 2, "name": "Voice", "position": 0, "bitrate": 64000 }],
            "members": [{ "user": { "id": "1", "username": "erisbot", "discriminator": "0" }, "roles": [], "joined_at": "2024-01-01T00:00:00.000Z" }],
            "voice_states": [{ "user_id": "1", "channel_id": channel.to_string(), "session_id": "s", "deaf": false, "mute": false,
                               "self_deaf": false, "self_mute": false, "self_video": false, "suppress": false }],
        })
    };
    // Without the option, nothing.
    let mut w = voice_world(ClientOptions::default());
    w.dispatch("GUILD_CREATE", guild(102, 250));
    settle().await;
    assert!(voice_states(&mut w).await.is_empty());
    // With it, the bot's channel is joined again once the guild is cached.
    let mut w = voice_world(ClientOptions {
        seed_voice_connections: true,
        ..Default::default()
    });
    w.dispatch("GUILD_CREATE", guild(102, 250));
    settle().await;
    assert_eq!(
        voice_states(&mut w).await,
        vec![json!({ "guild_id": "102", "channel_id": "250", "self_mute": false, "self_deaf": false })]
    );
    assert_eq!(
        w.client.voice_connections().pending_guilds(),
        vec![(GuildId::new(102), ChannelId::new(250))]
    );
    // A guild that already has a voice connection is not joined again.
    w.client.voice_connections().add(VoiceConnection::new(
        GuildId::new(103),
        VoiceConnectionOptions::default(),
    ));
    w.dispatch("GUILD_CREATE", guild(103, 251));
    settle().await;
    assert!(voice_states(&mut w).await.is_empty());
}
