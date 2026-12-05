//! The shard's methods, driven without socket: what they send, how they change the state and
//! what they emit.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::client::{ClientOptions, IntentsOption};
use crate::constants::Intents;
use crate::events::{Event, ShardEvent};
use crate::gateway::test_support::*;
use crate::gateway::{
    DisconnectOptions, GuildChannelInfoOptions, Reconnect, RequestGuildMembersOptions,
    RequestGuildSoundboardSoundsOptions, ShardStatus,
};
use crate::id::{GuildId, UserId};
use crate::types::presence::{ActivityPartial, Status};

fn activity(name: &str) -> ActivityPartial {
    ActivityPartial {
        name: name.to_string(),
        ..Default::default()
    }
}

fn ops(sent: &[Value], op: u64) -> Vec<Value> {
    sent.iter().filter(|p| p["op"] == op).map(|p| p["d"].clone()).collect()
}

// parity: Shard.constructor:fields, Shard.constructor:hard-reset, Shard.hardReset:reset, Shard.hardReset:session, Shard.hardReset:backoff, Shard.hardReset:clear, Shard.hardReset:buckets, Shard.hardReset:presence-copy, Shard.hardReset:token
#[tokio::test]
async fn a_new_shard_is_hard_reset() {
    let (client, shard, _events) = test_shard();
    client.state().presence.status = Status::Idle;
    // The shard keeps its own copy of the client presence, taken at its last hard reset.
    assert_eq!(shard.presence().status, Status::Offline);
    shard.inner.set_session(Some("s".into()));
    {
        let mut st = shard.inner.state.lock().unwrap();
        st.seq = 9;
        st.reconnect_interval = 5000;
        st.connect_attempts = 3;
        st.resume_url = Some("wss://x".into());
    }
    let _sent = attach(&shard);
    shard.hard_reset().unwrap();
    assert_eq!(shard.id(), 0);
    assert_eq!(shard.seq(), 0);
    assert_eq!(shard.session_id(), None);
    assert_eq!(shard.resume_url(), None);
    assert_eq!(shard.reconnect_interval(), 1000);
    assert_eq!(shard.connect_attempts(), 0);
    assert_eq!(shard.ws(), None);
    assert_eq!(shard.heartbeat_interval(), None);
    assert!(!shard.guild_create_timeout());
    assert_eq!(shard.status(), ShardStatus::Disconnected);
    let global = shard.global_bucket();
    assert_eq!(
        (global.token_limit, global.interval, global.reserved_tokens),
        (120, 60000, 5)
    );
    let presence = shard.presence_update_bucket();
    assert_eq!(
        (presence.token_limit, presence.interval, presence.reserved_tokens),
        (5, 20000, 0)
    );
    assert_eq!(shard.presence().status, Status::Idle);
    assert_eq!(shard.inner.state.lock().unwrap().token, "Bot test-token");
}

// parity: Shard.reset:flags, Shard.reset:members-pending, Shard.reset:channel-info-pending, Shard.reset:soundboard-pending, Shard.reset:counters, Shard.reset:heartbeat-state, Shard.reset:connect-timeout
#[tokio::test]
async fn reset_settles_the_pending_requests() {
    let (client, shard, _events) = test_shard_with(ClientOptions {
        intents: IntentsOption::Bits(Intents::all()),
        ..Default::default()
    });
    let _sent = attach(&shard);
    let guild = GuildId::new(5);
    let members = {
        let s = shard.clone();
        tokio::spawn(async move { s.request_guild_members(guild, Default::default()).await })
    };
    let info = {
        let s = shard.clone();
        tokio::spawn(async move { s.request_channel_info(guild, Default::default()).await })
    };
    let sounds = {
        let s = shard.clone();
        tokio::spawn(async move {
            s.request_guild_soundboard_sounds(RequestGuildSoundboardSoundsOptions {
                guild_ids: vec![guild, GuildId::new(6)],
                timeout: None,
            })
            .await
        })
    };
    settle().await;
    // A chunk arrives for the members request before the reset.
    client.guilds().add(
        crate::structures::guild::Guild::new(&json!({ "id": "5" }), &client),
        false,
    );
    let nonce = shard.request_members_promise()[0].clone();
    shard
        .ws_event(json!({ "t": "GUILD_MEMBERS_CHUNK", "d": {
            "guild_id": "5", "nonce": nonce, "chunk_index": 0, "chunk_count": 2,
            "members": [{ "user": { "id": "9", "username": "m" }, "roles": [] }],
        }}))
        .unwrap();
    {
        let mut st = shard.inner.state.lock().unwrap();
        st.get_all_users_count.insert(guild, true);
        st.get_all_users_queue.push(guild);
        st.get_all_users_length = 30;
        st.last_heartbeat_ack = false;
        st.last_heartbeat_sent = Some(1);
        st.last_heartbeat_received = Some(2);
        st.latency = Some(1);
    }
    shard.inner.ready.store(true, std::sync::atomic::Ordering::SeqCst);
    shard.inner.state.lock().unwrap().pre_ready = true;
    shard.reset().unwrap();
    assert_eq!(members.await.unwrap().unwrap().len(), 1, "the members received so far");
    assert!(info.await.unwrap().unwrap().is_empty());
    let sounds = sounds.await.unwrap().unwrap();
    assert_eq!(sounds.len(), 2);
    assert!(sounds.values().all(Option::is_none));
    assert!(!shard.ready() && !shard.pre_ready() && !shard.connecting());
    assert_eq!(shard.status(), ShardStatus::Disconnected);
    assert!(shard.get_all_users_count().is_empty() && shard.get_all_users_queue().is_empty());
    assert_eq!(shard.get_all_users_length(), 1);
    assert!(shard.last_heartbeat_ack());
    assert_eq!(
        (
            shard.latency(),
            shard.last_heartbeat_sent(),
            shard.last_heartbeat_received()
        ),
        (None, None, None)
    );
    assert!(!shard.connect_timeout());
    assert!(shard.request_members_promise().is_empty());
}

// parity: Shard.disconnect:no-socket
#[tokio::test]
async fn disconnect_without_socket_does_nothing() {
    let (_client, shard, mut events) = test_shard();
    let mut own_events = shard.subscribe();
    shard.inner.set_session(Some("s".into()));
    shard
        .disconnect(
            DisconnectOptions {
                reconnect: Reconnect::No,
            },
            Some(crate::error::GatewayError::new("x").into()),
        )
        .unwrap();
    assert!(drain(&mut events).is_empty());
    assert!(drain(&mut own_events).is_empty());
    assert_eq!(shard.session_id().as_deref(), Some("s"));
}

// parity: Shard.disconnect:heartbeat-stop, Shard.disconnect:close-normal, Shard.disconnect:reset, Shard.disconnect:error-emitted, Shard.disconnect:disconnect-event, Shard.disconnect:no-reconnect, Shard.disconnect:options-default, Shard.emit:client, Shard.emit:shard-other
#[tokio::test]
async fn disconnect_without_reconnect_hard_resets() {
    let (_client, shard, mut events) = test_shard();
    let mut own_events = shard.subscribe();
    let _sent = attach(&shard);
    shard.inner.set_session(Some("s".into()));
    shard.inner.state.lock().unwrap().seq = 7;
    shard.inner.run(|c| {
        c.st.heartbeat_interval = Some(c.timer(60_000, crate::gateway::shard::TimerKind::Heartbeat));
        c.st.heartbeat_interval_ms = Some(60_000);
    });
    assert_eq!(DisconnectOptions::default().reconnect, Reconnect::No);
    shard
        .disconnect(
            DisconnectOptions::default(),
            Some(crate::error::GatewayError::new("why").into()),
        )
        .unwrap();
    assert_eq!(shard.heartbeat_interval(), None);
    assert_eq!(shard.ws(), None);
    assert_eq!(shard.status(), ShardStatus::Disconnected);
    assert_eq!((shard.session_id(), shard.seq()), (None, 0), "hard reset");
    let all = drain(&mut events);
    assert_eq!(errors(&all), vec![("why".to_string(), Some(0))]);
    assert!(
        all.iter()
            .any(|e| matches!(&**e, Event::ShardDisconnect { error: Some(e), shard_id: 0 } if e.to_string() == "why"))
    );
    assert!(
        all.iter().any(|e| matches!(**e, Event::Disconnect)),
        "no shard is ready"
    );
    let own = drain(&mut own_events);
    assert!(
        own.iter()
            .any(|e| matches!(e, ShardEvent::Disconnect { error: Some(_) }))
    );
    assert!(
        own.iter()
            .any(|e| matches!(e, ShardEvent::Client(c) if matches!(**c, Event::Error { .. })))
    );
}

// parity: Shard.disconnect:reconnect-true, Shard.disconnect:close-error
#[tokio::test]
async fn disconnect_with_reconnect_true_keeps_the_session() {
    let (_client, shard, mut events) = test_shard();
    let _sent = attach(&shard);
    shard.inner.set_session(Some("s".into()));
    shard.inner.state.lock().unwrap().seq = 7;
    shard
        .disconnect(
            DisconnectOptions {
                reconnect: Reconnect::Yes,
            },
            None,
        )
        .unwrap();
    assert_eq!((shard.session_id().as_deref(), shard.seq()), (Some("s"), 7));
    let all = drain(&mut events);
    assert!(errors(&all).is_empty(), "closing cannot fail synchronously");
    assert!(!debugs(&all).iter().any(|(m, _)| m.contains("reconnect")));
}

// parity: Shard.disconnect:close-resume, Shard.disconnect:resume-limit
#[tokio::test]
async fn disconnect_terminates_a_socket_not_yet_open_and_limits_resumes() {
    let (client, shard, mut events) = test_shard();
    let _ = client;
    let generation = shard.inner.state.lock().unwrap().generation + 1;
    let (handle, _out) =
        crate::gateway::connection::WsHandle::detached(generation, crate::gateway::connection::CONNECTING);
    *shard.inner.ws.lock().unwrap() = Some(handle);
    shard.inner.set_session(Some("s".into()));
    shard.inner.state.lock().unwrap().connect_attempts = 10;
    shard
        .disconnect(
            DisconnectOptions {
                reconnect: Reconnect::Yes,
            },
            None,
        )
        .unwrap();
    let debug = debugs(&drain(&mut events));
    assert!(debug.contains(&("Terminating websocket (state: 0)".to_string(), Some(0))));
    assert!(debug.contains(&(
        "Automatically invalidating session due to excessive resume attempts | Attempt 10".to_string(),
        Some(0)
    )));
    assert_eq!((shard.session_id(), shard.resume_url()), (None, None));
}

// parity: Shard.editAFK:afk, Shard.editAFK:send, Shard.editStatus:status, Shard.editStatus:activities-stored, Shard.editStatus:activities-null, Shard.editStatus:activities-only, Shard.editStatus:activities-single, Shard.editStatus:send, Shard.sendStatusUpdate:payload, Shard.sendStatusUpdate:since
#[tokio::test]
async fn presence_updates() {
    let (_client, shard, _events) = test_shard();
    let mut out = attach(&shard);
    shard.edit_afk(true).unwrap();
    assert!(shard.presence().afk);
    shard
        .edit_status(Some(Status::Dnd), Some(vec![activity("chess")]))
        .unwrap();
    // Only activities (Eris's `editStatus(activities)`), then clearing them (`null`).
    shard.edit_status(None, Some(vec![activity("go")])).unwrap();
    shard.edit_status(Some(Status::Idle), Some(Vec::new())).unwrap();
    settle().await;
    let updates = ops(&sent(&mut out), 3);
    assert_eq!(updates.len(), 4);
    assert_eq!(
        updates[0],
        json!({ "activities": null, "afk": true, "since": null, "status": "offline" })
    );
    assert_eq!(
        updates[1],
        json!({ "activities": [{ "name": "chess" }], "afk": true, "since": null, "status": "dnd" })
    );
    assert_eq!(updates[2]["activities"], json!([{ "name": "go" }]));
    assert_eq!(updates[2]["status"], "dnd", "no status keeps the current one");
    assert_eq!(updates[3]["activities"], json!([]));
    assert!(
        updates[3]["since"].as_i64().is_some_and(|s| s > 0),
        "idle sends the time"
    );
    assert_eq!(shard.presence().activities, Some(Vec::new()));
}

// parity: Shard.emit:shard-error
#[tokio::test]
async fn an_error_reaches_the_shard_only_with_subscribers() {
    let (_client, shard, mut events) = test_shard();
    shard
        .inner
        .run(|c| c.error(Arc::new(crate::error::GatewayError::new("e").into()), true));
    assert_eq!(errors(&drain(&mut events)).len(), 1, "the client always gets it");
    let mut own_events = shard.subscribe();
    shard
        .inner
        .run(|c| c.error(Arc::new(crate::error::GatewayError::new("e").into()), true));
    assert_eq!(drain(&mut own_events).len(), 1);
}

// parity: Shard.heartbeat:not-while-handshaking, Shard.heartbeat:send, Shard.heartbeat:requested, Shard.onPacket:heartbeat-request
#[tokio::test]
async fn heartbeats() {
    let (_client, shard, _events) = test_shard();
    let mut out = attach(&shard);
    shard.inner.state.lock().unwrap().seq = 12;
    for status in [ShardStatus::Identifying, ShardStatus::Resuming] {
        shard.inner.set_status(status);
        shard.heartbeat(true).unwrap();
    }
    settle().await;
    assert!(sent(&mut out).is_empty());
    shard.inner.set_status(ShardStatus::Ready);
    shard.heartbeat(true).unwrap();
    assert!(!shard.last_heartbeat_ack());
    assert!(shard.last_heartbeat_sent().is_some());
    // Discord asks for one (op 1): sent even though the last one was not acknowledged.
    shard.on_packet(json!({ "op": 1, "d": null })).unwrap();
    settle().await;
    assert_eq!(ops(&sent(&mut out), 1), vec![json!(12), json!(12)]);
}

// parity: Shard.identify:shard, Shard.identify:presence, Shard.identify:compress-missing
#[tokio::test]
async fn identify_with_several_shards_and_no_status() {
    let (_client, shard, _events) = test_shard_with(ClientOptions {
        max_shards: crate::client::MaxShards::Count(3),
        ..Default::default()
    });
    let mut out = attach(&shard);
    shard.identify().unwrap();
    shard.inner.state.lock().unwrap().presence.status = Status::Unknown(String::new());
    shard.identify().unwrap();
    settle().await;
    let identifies = ops(&sent(&mut out), 2);
    assert_eq!(identifies[0]["shard"], json!([0, 3]));
    assert_eq!(identifies[0]["presence"]["status"], "offline");
    assert!(identifies[1].get("presence").is_none(), "no status, no presence");
}

// parity: Shard.onPacket:raw-ws, Shard.onPacket:sequence, Shard.onPacket:sequence-gap, Shard.onPacket:unknown-op, Shard.onPacket:dispatch
#[tokio::test]
async fn packets_update_the_sequence() {
    let (_client, shard, mut events) = test_shard_with(ClientOptions {
        disable_events: ["TYPING_START".to_string()].into_iter().collect(),
        ..Default::default()
    });
    let _out = attach(&shard);
    shard
        .on_packet(json!({ "op": 0, "s": 1, "t": "WEBHOOKS_UPDATE", "d": { "channel_id": "2", "guild_id": "3" } }))
        .unwrap();
    shard
        .on_packet(json!({ "op": 0, "s": 5, "t": "TYPING_START", "d": { "channel_id": "2", "user_id": "4" } }))
        .unwrap();
    shard.on_packet(json!({ "op": 99, "d": 1 })).unwrap();
    assert_eq!(shard.seq(), 5);
    let all = drain(&mut events);
    assert!(
        all.iter()
            .any(|e| matches!(&**e, Event::RawWs { packet, shard_id: 0 } if packet.s == Some(1)))
    );
    assert!(warns(&all).contains(&("Non-consecutive sequence (1 -> 5)".to_string(), Some(0))));
    assert!(all.iter().any(|e| matches!(**e, Event::WebhooksUpdate { .. })));
    assert!(
        !all.iter().any(|e| matches!(**e, Event::TypingStart { .. })),
        "disabled"
    );
    assert!(
        all.iter()
            .any(|e| matches!(&**e, Event::Unknown { packet, shard_id: Some(0) } if packet.op == 99))
    );
    // A gap while resuming is expected.
    shard.inner.set_status(ShardStatus::Resuming);
    shard.on_packet(json!({ "op": 0, "s": 9, "t": "X", "d": {} })).unwrap();
    assert!(warns(&drain(&mut events)).is_empty());
}

// parity: Shard.onPacket:invalid-session
#[tokio::test]
async fn an_invalid_session_identifies_again() {
    let (_client, shard, mut events) = test_shard();
    let mut out = attach(&shard);
    shard.inner.set_session(Some("s".into()));
    shard.inner.state.lock().unwrap().seq = 4;
    shard.on_packet(json!({ "op": 9, "d": false })).unwrap();
    assert_eq!((shard.session_id(), shard.seq(), shard.resume_url()), (None, 0, None));
    assert!(warns(&drain(&mut events)).contains(&("Invalid session, reidentifying!".to_string(), Some(0))));
    settle().await;
    assert_eq!(ops(&sent(&mut out), 2).len(), 1);
}

// parity: Shard._onWSOpen:ack
#[tokio::test]
async fn opening_acknowledges() {
    let (_client, shard, _events) = test_shard();
    shard.inner.state.lock().unwrap().last_heartbeat_ack = false;
    shard.inner.run(|c| c.on_ws_open());
    assert!(shard.last_heartbeat_ack());
}

// parity: Shard.checkReady:already-ready, Shard.checkReady:flush-queue, Shard.getGuildMembers:no-intents-batch, Shard.getGuildMembers:pending, Shard.getGuildMembers:duplicate
#[tokio::test]
async fn without_intents_member_requests_are_batched() {
    let (_client, shard, _events) = test_shard_with(ClientOptions {
        intents: IntentsOption::Bits(Intents::empty()),
        ..Default::default()
    });
    let mut out = attach(&shard);
    // 19-digit ids weigh 22 each: 183 fit in a batch of 4048.
    let ids: Vec<GuildId> = (0..200u64)
        .map(|i| GuildId::new(1_000_000_000_000_000_000 + i))
        .collect();
    for id in &ids {
        shard.get_guild_members(*id, Default::default()).unwrap();
    }
    assert!(
        shard
            .get_guild_members(ids[0], Default::default())
            .is_err_and(|e| e.to_string() == "Cannot request all members while an existing request is processing")
    );
    assert_eq!(shard.get_all_users_count().len(), 200);
    settle().await;
    let first = ops(&sent(&mut out), 8);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["guild_id"].as_array().unwrap().len(), 183);
    assert_eq!(shard.get_all_users_queue().len(), 17);
    // checkReady sends the rest and waits for the chunks.
    shard.check_ready().unwrap();
    settle().await;
    let rest = ops(&sent(&mut out), 8);
    assert_eq!(rest[0]["guild_id"].as_array().unwrap().len(), 17);
    assert_eq!(rest[0]["query"], "");
    assert!(shard.get_all_users_queue().is_empty());
    assert_eq!(shard.get_all_users_length(), 1);
    assert!(!shard.ready());
    shard.inner.ready.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut own_events = shard.subscribe();
    shard.check_ready().unwrap();
    assert!(own(&mut own_events).is_empty(), "already ready");
}

// parity: Shard.getGuildMembers:intents, Shard.createGuild:get-all-users, Shard.createGuild:shard-map, Shard.createGuild:replace, Shard.createGuild:returns
#[tokio::test]
async fn get_all_users_requests_the_members_of_each_guild() {
    let (client, shard, _events) = test_shard_with(ClientOptions {
        get_all_users: true,
        intents: IntentsOption::Bits(Intents::GUILDS | Intents::GUILD_MEMBERS | Intents::GUILD_PRESENCES),
        ..Default::default()
    });
    let mut out = attach(&shard);
    let guild = shard
        .create_guild(&json!({ "id": "5", "name": "a", "member_count": 3, "members": [] }))
        .unwrap();
    assert_eq!(guild.name, "a");
    assert_eq!(client.guild_shard_id(GuildId::new(5)), Some(0));
    let replaced = shard
        .create_guild(&json!({ "id": "5", "name": "b", "member_count": 3 }))
        .err();
    assert_eq!(
        replaced.map(|e| e.to_string()).as_deref(),
        Some("Cannot request all members while an existing request is processing")
    );
    assert_eq!(
        client.guilds().get(&GuildId::new(5)).unwrap().name,
        "b",
        "replaced before the request"
    );
    settle().await;
    let requests = ops(&sent(&mut out), 8);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["guild_id"], json!(["5"]));
    assert_eq!(requests[0]["presences"], true);
    // Without the guildMembers intent the request is refused.
    let (_client, shard, _events) = test_shard_with(ClientOptions {
        intents: IntentsOption::Bits(Intents::GUILDS),
        ..Default::default()
    });
    assert_eq!(
        shard
            .get_guild_members(GuildId::new(1), Default::default())
            .unwrap_err()
            .to_string(),
        "Cannot request all members without guildMembers intent"
    );
}

// parity: Shard.requestGuildMembers:payload, Shard.requestGuildMembers:query-default, Shard.requestGuildMembers:nonce, Shard.requestGuildMembers:result, Shard.requestGuildMembers:timeout, Guild.fetchMembers:delegates, Guild.fetchAllMembers:delegates
#[tokio::test(start_paused = true)]
async fn member_requests_resolve_with_the_chunks() {
    let (client, shard, _events) = test_shard_with(ClientOptions {
        intents: IntentsOption::Bits(Intents::all()),
        ..Default::default()
    });
    let mut out = attach(&shard);
    let guild = client.guilds().add(
        crate::structures::guild::Guild::new(&json!({ "id": "5" }), &client),
        false,
    );
    let request = {
        let g = Arc::clone(&guild);
        tokio::spawn(async move {
            g.fetch_members(RequestGuildMembersOptions {
                limit: Some(2),
                user_ids: Some(vec![UserId::new(8), UserId::new(9)]),
                presences: Some(true),
                ..Default::default()
            })
            .await
        })
    };
    settle().await;
    let payload = ops(&sent(&mut out), 8).remove(0);
    let nonce = payload["nonce"].as_str().unwrap().to_string();
    assert_eq!(
        payload,
        json!({ "guild_id": "5", "limit": 2, "user_ids": ["8", "9"], "nonce": nonce, "presences": true })
    );
    let (time, suffix) = nonce.split_once("0.").unwrap();
    assert!(time.chars().all(|c| c.is_ascii_digit()) && suffix.len() == 11);
    for (i, id) in ["8", "9"].iter().enumerate() {
        shard
            .ws_event(json!({ "t": "GUILD_MEMBERS_CHUNK", "d": {
                "guild_id": "5", "nonce": nonce, "chunk_index": i, "chunk_count": 2,
                "members": [{ "user": { "id": id, "username": "m" }, "roles": [] }],
            }}))
            .unwrap();
    }
    let members = request.await.unwrap().unwrap();
    assert_eq!(members.iter().map(|m| m.id.get()).collect::<Vec<_>>(), vec![8, 9]);
    // Every member (query ""), resolved by the timeout with what arrived.
    let all = {
        let g = Arc::clone(&guild);
        tokio::spawn(async move { g.fetch_all_members(Some(1000)).await })
    };
    settle().await;
    let payload = ops(&sent(&mut out), 8).remove(0);
    assert_eq!(payload["query"], "");
    assert_eq!(payload["limit"], 0);
    assert!(payload.get("user_ids").is_none() && payload.get("presences").is_none());
    tokio::time::sleep(Duration::from_millis(1001)).await;
    assert_eq!(all.await.unwrap().unwrap(), 0);
}

// parity: Shard.requestGuildMembers:intent-members, Shard.requestGuildMembers:intent-presences, Shard.requestGuildMembers:user-ids-limit
#[tokio::test]
async fn member_requests_check_the_intents() {
    let (_client, shard, _events) = test_shard_with(ClientOptions {
        intents: IntentsOption::Bits(Intents::GUILDS),
        ..Default::default()
    });
    let guild = GuildId::new(1);
    let err = |options| async {
        shard
            .request_guild_members(guild, options)
            .await
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        err(Default::default()).await,
        "Cannot request all members without guildMembers intent"
    );
    assert_eq!(
        err(RequestGuildMembersOptions {
            query: Some("a".into()),
            presences: Some(true),
            ..Default::default()
        })
        .await,
        "Cannot request members presences without guildPresences intent"
    );
    assert_eq!(
        err(RequestGuildMembersOptions {
            user_ids: Some((0..101).map(UserId::new).collect()),
            ..Default::default()
        })
        .await,
        "Cannot request more than 100 users by their ID"
    );
}

// parity: Shard.requestChannelInfo:send, Shard.requestChannelInfo:options-default, Shard.requestChannelInfo:result, Shard.requestChannelInfo:concurrent, Shard.requestChannelInfo:timeout, Guild.fetchChannelInfo:delegates
#[tokio::test(start_paused = true)]
async fn channel_info_requests() {
    let (client, shard, _events) = test_shard();
    let mut out = attach(&shard);
    let guild = client.guilds().add(
        crate::structures::guild::Guild::new(&json!({ "id": "5" }), &client),
        false,
    );
    let spawn = |fields: Option<Vec<String>>| {
        let g = Arc::clone(&guild);
        tokio::spawn(async move {
            g.fetch_channel_info(GuildChannelInfoOptions {
                fields,
                timeout: Some(500),
            })
            .await
        })
    };
    let a = spawn(None);
    let b = spawn(Some(vec!["status".into()]));
    settle().await;
    let requests = ops(&sent(&mut out), 43);
    assert_eq!(
        requests[0],
        json!({ "guild_id": "5", "fields": ["status", "voice_start_time"] })
    );
    assert_eq!(requests[1], json!({ "guild_id": "5", "fields": ["status"] }));
    assert_eq!(shard.request_channel_info_promise().get(&GuildId::new(5)), Some(&2));
    shard
        .ws_event(json!({ "t": "CHANNEL_INFO", "d": { "guild_id": "5", "channels": [{ "id": "7", "status": "hi" }] } }))
        .unwrap();
    for request in [a, b] {
        let info = request.await.unwrap().unwrap();
        assert_eq!(info.len(), 1);
        assert_eq!(info[0].status, Some(Some("hi".to_string())));
    }
    let late = spawn(None);
    settle().await;
    tokio::time::sleep(Duration::from_millis(501)).await;
    assert!(late.await.unwrap().unwrap().is_empty());
    assert!(shard.request_channel_info_promise().is_empty());
}

// parity: Shard.requestGuildSoundboardSounds:send, Shard.requestGuildSoundboardSounds:result, Shard.requestGuildSoundboardSounds:timeout, Guild.fetchSoundboardSounds:delegates, Guild.fetchSoundboardSounds:result
#[tokio::test(start_paused = true)]
async fn soundboard_requests() {
    let (client, shard, _events) = test_shard();
    let mut out = attach(&shard);
    let guild = client.guilds().add(
        crate::structures::guild::Guild::new(&json!({ "id": "5" }), &client),
        false,
    );
    let one = {
        let g = Arc::clone(&guild);
        tokio::spawn(async move { g.fetch_soundboard_sounds(None).await })
    };
    settle().await;
    assert_eq!(ops(&sent(&mut out), 31), vec![json!({ "guild_ids": ["5"] })]);
    shard
        .ws_event(json!({ "t": "SOUNDBOARD_SOUNDS", "d": { "guild_id": "5", "soundboard_sounds": [{ "sound_id": "3", "name": "boom" }] } }))
        .unwrap();
    let sounds = one.await.unwrap().unwrap().unwrap();
    assert_eq!(sounds[0].name.as_deref(), Some("boom"));
    // Two guilds, one answers: the timeout gives the partial map.
    let two = {
        let s = shard.clone();
        tokio::spawn(async move {
            s.request_guild_soundboard_sounds(RequestGuildSoundboardSoundsOptions {
                guild_ids: vec![GuildId::new(5), GuildId::new(6)],
                timeout: Some(300),
            })
            .await
        })
    };
    settle().await;
    shard
        .ws_event(json!({ "t": "SOUNDBOARD_SOUNDS", "d": { "guild_id": "6", "soundboard_sounds": [] } }))
        .unwrap();
    tokio::time::sleep(Duration::from_millis(301)).await;
    let map = two.await.unwrap().unwrap();
    assert_eq!(map.get(&GuildId::new(6)).cloned().flatten().map(|v| v.len()), Some(0));
    assert!(map.get(&GuildId::new(5)).unwrap().is_none());
}

// parity: Shard.restartGuildCreateTimeout:clear, Shard.restartGuildCreateTimeout:no-unavailable, Shard.restartGuildCreateTimeout:wait, Shard.restartGuildCreateTimeout:ready
#[tokio::test(start_paused = true)]
async fn the_guild_create_timeout() {
    let (client, shard, mut events) = test_shard_with(ClientOptions {
        guild_create_timeout: 1000,
        ..Default::default()
    });
    client
        .unavailable_guilds()
        .add_raw(&json!({ "id": "3", "unavailable": true }), &client, false)
        .unwrap();
    shard.restart_guild_create_timeout().unwrap();
    assert!(shard.guild_create_timeout());
    tokio::time::sleep(Duration::from_millis(600)).await;
    shard.restart_guild_create_timeout().unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(!shard.ready(), "restarted, the first timer no longer counts");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(shard.ready());
    assert!(
        drain(&mut events)
            .iter()
            .any(|e| matches!(**e, Event::ShardReady { shard_id: 0 }))
    );
    shard.restart_guild_create_timeout().unwrap();
    assert!(!shard.guild_create_timeout(), "nothing once ready");
    // No unavailable guild: ready at once.
    let (client, shard, _events) = test_shard();
    let _ = client;
    shard.restart_guild_create_timeout().unwrap();
    assert!(shard.ready());
}

// parity: Shard.sendWS:closed, Shard.sendWS:debug, Shard.sendWS:token-hidden, Shard.sendWS:global-bucket, Shard.sendWS:presence-bucket, Shard.sendWS:socket-closed-meanwhile
#[tokio::test]
async fn commands_go_through_the_buckets() {
    let (_client, shard, mut events) = test_shard();
    shard
        .send_ws(crate::constants::GatewayOpcode::Heartbeat, json!(1), true)
        .unwrap();
    assert!(drain(&mut events).is_empty(), "nothing without an open socket");
    let mut out = attach(&shard);
    shard.identify().unwrap();
    settle().await;
    let identify = &sent(&mut out)[0];
    assert_eq!(identify["d"]["token"], "Bot test-token");
    let debug = debugs(&drain(&mut events));
    assert!(
        debug[0].0.starts_with(r#"{"op":2,"d":{"v":10,"#),
        "the token is removed from the debug: {debug:?}"
    );
    assert_eq!(debug[0].1, Some(0));
    // 115 commands use the unreserved tokens (identify used one); a priority one still passes,
    // the next normal one waits.
    for _ in 0..114 {
        shard
            .send_ws(crate::constants::GatewayOpcode::Heartbeat, json!(0), false)
            .unwrap();
    }
    shard
        .send_ws(crate::constants::GatewayOpcode::Heartbeat, json!(1), true)
        .unwrap();
    shard
        .send_ws(crate::constants::GatewayOpcode::Heartbeat, json!(2), false)
        .unwrap();
    settle().await;
    let sent_now = sent(&mut out);
    assert_eq!(sent_now.len(), 115);
    assert_eq!(sent_now.last().unwrap()["d"], 1, "the priority command passed");
    // Presence updates also wait for their own bucket of 5.
    let (_client, shard, _events) = test_shard();
    let mut out = attach(&shard);
    for _ in 0..6 {
        shard.send_status_update().unwrap();
    }
    settle().await;
    assert_eq!(sent(&mut out).len(), 5);
    // A queued command whose socket closed is dropped.
    *shard.inner.ws.lock().unwrap() = None;
    shard.presence_update_bucket().check();
    settle().await;
    assert!(sent(&mut out).is_empty());
}

// parity: Shard.toJSON:props, Shard.toJSON:token-hidden, Shard.toString:format, Shard.[util.inspect.custom]:debug
#[tokio::test]
async fn shard_forms() {
    let (_client, shard, _events) = test_shard();
    assert_eq!(shard.to_string(), "[Shard 0]");
    let json = shard.to_json();
    let keys: Vec<&String> = json.as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        vec![
            "connectAttempts",
            "connecting",
            "getAllUsersCount",
            "getAllUsersLength",
            "getAllUsersQueue",
            "lastHeartbeatAck",
            "lastHeartbeatReceived",
            "lastHeartbeatSent",
            "latency",
            "preReady",
            "ready",
            "reconnectInterval",
            "seq",
            "sessionID",
            "status"
        ]
    );
    assert_eq!(json["status"], "disconnected");
    assert!(!json.to_string().contains("test-token"));
    assert!(!format!("{shard:?}").contains("test-token"));
    assert!(format!("{shard:?}").starts_with("Shard { id: 0"));
    // Shard 0 has no id key (Base.toJSON skips a falsy id); the trace comes with HELLO.
    assert!(json.get("id").is_none() && json.get("discordServerTrace").is_none());
    let other = crate::gateway::shard::Shard::new(3, &_client);
    assert_eq!(
        other.to_json().as_object().unwrap().keys().next().map(String::as_str),
        Some("id")
    );
    assert_eq!(other.to_json()["id"], 3);
    // With its createdAt, as Base.toJSON writes it for a truthy id.
    assert_eq!(other.to_json()["createdAt"], 1_420_070_400_000u64);
    assert!(json.get("createdAt").is_none());
}

// parity: getOldUserData:fields, hasUserChanged:basic, hasUserChanged:decoration, hasUserChanged:nameplate, hasUserChanged:primary-guild, hasUserChanged:unchanged
#[test]
fn user_changes() {
    use crate::gateway::dispatch::members::has_user_changed;
    let client = crate::test_util::client();
    let base = json!({
        "id": "1", "username": "a", "global_name": "A", "discriminator": "0", "avatar": "h",
        "avatar_decoration_data": { "asset": "d1" },
        "collectibles": { "nameplate": { "sku_id": "11", "asset": "n" } },
        "primary_guild": { "identity_guild_id": "5", "identity_enabled": true, "tag": "T", "badge": "b" },
    });
    let user = crate::structures::user::User::new(&base, &client);
    let old = crate::events::OldUser::of(&user);
    assert_eq!(
        (
            old.username.as_str(),
            old.global_name.as_deref(),
            old.discriminator.as_str(),
            old.avatar.as_deref()
        ),
        ("a", Some("A"), "0", Some("h"))
    );
    assert_eq!(old.avatar_decoration_data.unwrap().asset, "d1");
    assert!(old.collectibles.is_some() && old.primary_guild.is_some());
    assert!(!has_user_changed(&user, &base));
    let changed = |key: &str, value: Value| {
        let mut d = base.clone();
        d[key] = value;
        has_user_changed(&user, &d)
    };
    assert!(changed("username", json!("b")));
    assert!(changed("global_name", json!(null)));
    assert!(changed("discriminator", json!("1")));
    assert!(changed("avatar", json!(null)));
    assert!(changed("avatar_decoration_data", json!(null)));
    assert!(!changed(
        "avatar_decoration_data",
        json!({ "asset": "d1", "sku_id": "4" })
    ));
    assert!(changed("collectibles", json!({})));
    assert!(changed("primary_guild", json!(null)));
    assert!(changed(
        "primary_guild",
        json!({ "identity_guild_id": "5", "identity_enabled": true, "tag": "U", "badge": "b" })
    ));
    let mut partial = base.clone();
    for key in ["avatar_decoration_data", "collectibles", "primary_guild"] {
        partial.as_object_mut().unwrap().remove(key);
    }
    assert!(
        !has_user_changed(&user, &partial),
        "absent optional parts are not compared"
    );
}
