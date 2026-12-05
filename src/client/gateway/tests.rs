//! Tests of the gateway methods of the client: connecting, disconnecting, the presence, and the
//! client's state and forms.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::client::{Client, ClientOptions, IntentName, IntentsOption, MaxShards, ReconnectDelay, ShardConcurrency};
use crate::constants::Intents;
use crate::events::Event;
use crate::gateway::test_support::*;
use crate::gateway::{DisconnectOptions, Reconnect, Shard};
use crate::id::{ChannelId, GuildId, UserId};
use crate::rest::RestOptions;
use crate::test_util::{MockResponse, MockServer};
use crate::types::presence::{ActivityPartial, ClientPresence, Status};

fn options_for(server: &MockServer, options: ClientOptions) -> ClientOptions {
    ClientOptions {
        rest: RestOptions {
            domain: server.domain(),
            ..Default::default()
        },
        ..options
    }
}

// parity: Client.connect:bot-gateway, Client.connect:gateway-url, Client.connect:url-query-stripped, Client.connect:auto-concurrency, Client.connect:spawn
#[tokio::test]
async fn connect_fetches_the_bot_gateway_and_spawns_the_shards() {
    let server = MockServer::start().await;
    let gateway = MockGateway::start().await;
    let base = gateway.url().replace("/?v=10&encoding=json", "");
    server.respond_json(json!({
        "url": format!("{base}?stale=1"), "shards": 1,
        "session_start_limit": { "total": 1000, "remaining": 999, "reset_after": 0, "max_concurrency": 4 },
    }));
    let client = Client::new(
        "Bot t",
        options_for(
            &server,
            ClientOptions {
                max_shards: MaxShards::Count(2),
                ..Default::default()
            },
        ),
    )
    .unwrap();
    client.connect().await.unwrap();
    assert_eq!(server.single().route(), "/api/v10/gateway/bot");
    assert_eq!(client.gateway_url(), Some(format!("{base}/?v=10&encoding=json")));
    assert_eq!(client.shards().options().concurrency, 4);
    assert_eq!(client.shards().keys(), vec![0, 1]);
    let _a = gateway.accept().await;
    let _b = gateway.accept().await;
}

// parity: Client.connect:auto-shards, Client.connect:compress
#[tokio::test]
async fn connect_with_automatic_sharding() {
    let server = MockServer::start().await;
    server.respond_json(json!({ "url": "wss://gateway.discord.gg", "shards": 3, "session_start_limit": { "total": 1, "remaining": 1, "reset_after": 0, "max_concurrency": 1 } }));
    let client = Client::new(
        "t",
        options_for(
            &server,
            ClientOptions {
                max_shards: MaxShards::Auto,
                first_shard_id: 5,
                #[cfg(feature = "compression")]
                compress: true,
                ..Default::default()
            },
        ),
    )
    .unwrap();
    assert_eq!(client.max_shards(), 0);
    // Spawning connects nothing yet (no runtime work needed for the check of the state).
    let _ = client.connect().await;
    assert_eq!(client.max_shards(), 3);
    assert_eq!(client.state().last_shard_id, Some(2));
    assert!(client.shards().is_empty(), "first shard 5 is after the last one");
    let url = client.gateway_url().unwrap();
    assert!(url.starts_with("wss://gateway.discord.gg/?v=10&encoding=json"));
    assert_eq!(url.ends_with("&compress=zlib-stream"), cfg!(feature = "compression"));
    assert_eq!(client.token(), "Bot t", "the bot gateway prefixes the token");
    // Eris replaces maxShards with the count: a later connect keeps it, and the range of shards,
    // whatever Discord now recommends (here, with automatic concurrency, the bot gateway again).
    server.respond_json(json!({ "url": "wss://gateway.discord.gg", "shards": 7, "session_start_limit": { "total": 1, "remaining": 1, "reset_after": 0, "max_concurrency": 1 } }));
    let _ = client.connect().await;
    assert_eq!((client.max_shards(), client.state().last_shard_id), (3, Some(2)));
}

// parity: Client.connect:invalid-response, Client.connect:auto-shards-missing, Client.connect:no-retry-autoreconnect
#[tokio::test]
async fn an_invalid_gateway_answer_fails() {
    let server = MockServer::start().await;
    server.respond_json(json!({ "shards": 1 }));
    server.respond_json(json!({ "url": "wss://g", "shards": 0 }));
    let client = Client::new(
        "Bot t",
        options_for(
            &server,
            ClientOptions {
                max_shards: MaxShards::Auto,
                autoreconnect: false,
                ..Default::default()
            },
        ),
    )
    .unwrap();
    assert_eq!(
        client.connect().await.unwrap_err().to_string(),
        "Invalid response from gateway REST call"
    );
    // No shard count with "auto": the same error comes first.
    assert_eq!(
        client.connect().await.unwrap_err().to_string(),
        "Invalid response from gateway REST call"
    );
}

// parity: Client.connect:retry, Client.connect:no-retry-401, sleep:delay
#[tokio::test]
async fn connect_retries_except_for_a_refused_token() {
    let server = MockServer::start().await;
    server.respond(MockResponse::json(500, &json!({ "message": "oops", "code": 0 })));
    server.respond_json(json!({ "url": "wss://gateway.discord.gg" }));
    let client = Client::new(
        "Bot t",
        options_for(
            &server,
            ClientOptions {
                shard_concurrency: ShardConcurrency::Count(1),
                reconnect_delay: ReconnectDelay(Arc::new(|last, attempts| last + 10.0 + f64::from(attempts))),
                ..Default::default()
            },
        ),
    )
    .unwrap();
    let mut events = client.subscribe();
    let started = std::time::Instant::now();
    client.connect().await.unwrap();
    assert!(started.elapsed() >= Duration::from_millis(10), "slept the delay");
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[1].route(),
        "/api/v10/gateway",
        "GET /gateway without bot concurrency"
    );
    assert_eq!(requests[1].header("authorization"), None);
    assert_eq!((client.last_reconnect_delay(), client.reconnect_attempts()), (10.0, 1));
    let debug = debugs(&drain(&mut events));
    assert!(
        debug
            .iter()
            .any(|(m, id)| m.starts_with("Failed to get the gateway, retrying in 10ms: ") && id.is_none()),
        "{debug:?}"
    );
    // 401: no retry.
    server.respond(MockResponse::json(
        401,
        &json!({ "message": "401: Unauthorized", "code": 0 }),
    ));
    let err = client.connect().await.unwrap_err();
    assert!(err.to_string().contains("Unauthorized"), "{err}");
    assert_eq!(server.requests().len(), 3);
}

// parity: Client.connect:invalid-token
#[test]
fn the_token_is_always_a_string() {
    // Eris rejects a token that is not a string; the token of `Client::new` is a `String`.
    let client = Client::new(String::from("Bot t"), ClientOptions::default()).unwrap();
    assert_eq!(client.token(), "Bot t");
}

// parity: Client.constructor:defaults, Client.constructor:reconnect-delay-default, Client.constructor:allowed-mentions-formatted, Client.constructor:presence-default, Client.constructor:state, Client.constructor:reconnect-state, Client.constructor:compress-unavailable, Client.constructor:rest-options
#[test]
fn constructor_defaults() {
    let o = ClientOptions::default();
    assert!(o.autoreconnect && !o.get_all_users && !o.opus_only && !o.rest_mode && !o.seed_voice_connections);
    assert!(!o.compress());
    assert_eq!(
        (o.connection_timeout, o.guild_create_timeout, o.request_timeout),
        (30000, 2000, 15000)
    );
    assert_eq!((o.default_image_format.as_str(), o.default_image_size), ("jpg", 128));
    assert!(o.disable_events.is_empty());
    assert_eq!((o.first_shard_id, o.last_shard_id, o.large_threshold), (0, None, 250));
    assert_eq!(
        (o.max_reconnect_attempts, o.max_resume_attempts, o.message_limit),
        (None, 10, 100)
    );
    assert_eq!(o.max_shards, MaxShards::Count(1));
    assert_eq!(o.shard_concurrency, ShardConcurrency::Auto);
    assert_eq!(o.intents, IntentsOption::Bits(Intents::ALL_NON_PRIVILEGED));
    assert!(o.ws.headers.is_empty() && o.ws.agent.is_none());
    assert_eq!(o.reconnect_delay.delay(0.0, 0), 20000.0);
    assert_eq!(o.reconnect_delay.delay(0.0, 1), 2f64.powf(0.7) * 20000.0);
    assert_eq!(
        o.reconnect_delay.delay(5.0, 2).round(),
        43153.0,
        "Math.pow(3, 0.7) * 20000"
    );
    assert_eq!(
        o.allowed_mentions,
        crate::client::rest::AllowedMentions::client_default()
    );
    let client = Client::new(
        "Bot t",
        ClientOptions {
            rest: RestOptions {
                request_timeout: 5,
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(client.request_handler().options().request_timeout, 5);
    assert_eq!(
        client.presence(),
        ClientPresence {
            activities: None,
            afk: false,
            since: None,
            status: Status::Offline
        }
    );
    assert!(!client.ready());
    assert_eq!((client.start_time(), client.last_connect(), client.uptime()), (0, 0, 0));
    assert!(client.guilds().is_empty() && client.users().is_empty() && client.dm_channels().is_empty());
    assert!(client.unavailable_guilds().is_empty() && client.shards().is_empty());
    assert_eq!((client.last_reconnect_delay(), client.reconnect_attempts()), (0.0, 0));
    assert!(client.gateway_url().is_none() && client.application().is_none());
}

// parity: Client.constructor:last-shard-default, Client.constructor:shard-concurrency, Client.constructor:bot-flag, Client.constructor:image-format-check, Client.constructor:image-size-check, Client.constructor:get-all-users-intent, Client.constructor:token-hidden
#[test]
fn constructor_checks_and_state() {
    let c = Client::new(
        "t",
        ClientOptions {
            max_shards: MaxShards::Count(3),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(c.state().last_shard_id, Some(2));
    assert!(!c.bot());
    // maxShards 0: Eris's last shard is -1, so no shard is spawned.
    let none = Client::new(
        "t",
        ClientOptions {
            max_shards: MaxShards::Count(0),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(none.state().last_shard_id, None);
    // The default allowed mentions are checked by the constructor, as Eris formats them there.
    let roles = (1..=101).map(crate::id::RoleId::new).collect();
    let refused = Client::new(
        "t",
        ClientOptions {
            allowed_mentions: crate::client::rest::messages::AllowedMentions {
                roles: Some(crate::client::rest::messages::MentionTargets::Only(roles)),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    assert_eq!(
        refused.unwrap_err().to_string(),
        "Allowed role mentions cannot exceed 100."
    );
    let c = Client::new(
        "Bot t",
        ClientOptions {
            max_shards: MaxShards::Auto,
            shard_concurrency: ShardConcurrency::Count(8),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(c.state().last_shard_id, None);
    assert_eq!(c.shards().options().concurrency, 8);
    assert!(c.bot());
    let err = |options| Client::new("t", options).unwrap_err().to_string();
    assert_eq!(
        err(ClientOptions {
            default_image_format: "BMP".into(),
            ..Default::default()
        }),
        "Invalid default image format: BMP"
    );
    assert!(
        Client::new(
            "t",
            ClientOptions {
                default_image_format: "PNG".into(),
                ..Default::default()
            }
        )
        .is_ok()
    );
    assert_eq!(
        err(ClientOptions {
            default_image_size: 100,
            ..Default::default()
        }),
        "Invalid default image size: 100"
    );
    assert_eq!(
        err(ClientOptions {
            default_image_size: 8192,
            ..Default::default()
        }),
        "Invalid default image size: 8192"
    );
    assert_eq!(
        err(ClientOptions {
            get_all_users: true,
            ..Default::default()
        }),
        "Cannot request all members without guildMembers intent"
    );
    assert!(
        Client::new(
            "t",
            ClientOptions {
                get_all_users: true,
                intents: Intents::GUILD_MEMBERS.into(),
                ..Default::default()
            }
        )
        .is_ok()
    );
    let c = Client::new("Bot secret-token", ClientOptions::default()).unwrap();
    assert!(!format!("{c:?}").contains("secret-token"));
    assert!(!c.to_json().to_string().contains("secret-token"));
}

// parity: Client.constructor:intents-array, Client.constructor:intents-unknown
#[test]
fn intent_lists() {
    let mut warnings = Vec::new();
    let list = IntentsOption::List(vec![
        IntentName::Name("guilds".into()),
        IntentName::Name("guildMembers".into()),
        IntentName::Bits(1 << 9),
        IntentName::Name("nope".into()),
        // Only Eris's camelCase names resolve.
        IntentName::Name("guild_presences".into()),
        IntentName::Name("GUILD_PRESENCES".into()),
    ]);
    assert_eq!(
        list.resolve(|w| warnings.push(w)),
        Intents::GUILDS | Intents::GUILD_MEMBERS | Intents::GUILD_MESSAGES
    );
    assert_eq!(
        warnings,
        vec![
            "Unknown intent: nope",
            "Unknown intent: guild_presences",
            "Unknown intent: GUILD_PRESENCES"
        ]
    );
    let every = IntentsOption::List(
        [
            "allNonPrivileged",
            "allPrivileged",
            "all",
            "guildEmojisAndStickers",
            "directMessagePolls",
        ]
        .into_iter()
        .map(|n| IntentName::Name(n.into()))
        .collect(),
    );
    assert_eq!(every.resolve(|w| panic!("{w}")), Intents::ALL);
    let c = Client::new(
        "t",
        ClientOptions {
            intents: list,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(c.intents().bits(), 1 | 2 | 512);
}

fn running_shards(client: &Client, n: u32) -> Vec<Shard> {
    (0..n)
        .map(|id| {
            let shard = (*client.shards().add(Shard::new(id, client), false)).clone();
            let _ = attach(&shard);
            shard
        })
        .collect()
}

// parity: Client.disconnect:not-ready, Client.disconnect:shards, Client.disconnect:queue-cleared
#[tokio::test]
async fn disconnect_every_shard() {
    let client = Client::new("Bot t", ClientOptions::default()).unwrap();
    let shards = running_shards(&client, 2);
    for s in &shards {
        s.inner.set_session(Some("s".into()));
    }
    client.state().ready = true;
    client.shards().set_concurrency(1);
    client.state().gateway_url = None;
    client.disconnect(DisconnectOptions {
        reconnect: Reconnect::Yes,
    });
    assert!(!client.ready());
    assert!(shards.iter().all(|s| s.ws().is_none() && s.session_id().is_some()));
    assert!(client.shards().connect_queue().is_empty());
}

// parity: Client.editAFK:presence, Client.editAFK:shards, Client.editStatus:status, Client.editStatus:activities-stored, Client.editStatus:activities-null, Client.editStatus:activities-only, Client.editStatus:activities-single, Client.editStatus:shards
#[tokio::test]
async fn presence_on_every_shard() {
    let client = Client::new("Bot t", ClientOptions::default()).unwrap();
    let shards = running_shards(&client, 2);
    let mut outs: Vec<_> = shards.iter().map(attach).collect();
    client.edit_afk(true);
    assert!(client.presence().afk && shards.iter().all(|s| s.presence().afk));
    let game = ActivityPartial {
        name: "game".into(),
        ..Default::default()
    };
    client.edit_status(Some(Status::Dnd), Some(vec![game.clone()]));
    assert_eq!(client.presence().status, Status::Dnd);
    assert_eq!(client.presence().activities, Some(vec![game.clone()]));
    client.edit_status(None, Some(Vec::new()));
    assert_eq!(client.presence().status, Status::Dnd, "kept");
    assert_eq!(client.presence().activities, Some(Vec::new()));
    settle().await;
    for out in &mut outs {
        assert_eq!(sent(out).iter().filter(|p| p["op"] == 3).count(), 3);
    }
    assert!(shards.iter().all(|s| s.presence().status == Status::Dnd));
}

// parity: Client.get:uptime:not-started, Client.get:uptime:running
#[test]
fn uptime() {
    let client = Client::new("t", ClientOptions::default()).unwrap();
    assert_eq!(client.uptime(), 0);
    client.state().start_time = crate::util::latency::now_ms() - 1000;
    assert!((1000..2000).contains(&client.uptime()));
}

// parity: Client.getChannel:invalid-id, Client.getChannel:guild-channel, Client.getChannel:thread, Client.getChannel:dm, Client.getChannel:missing
#[test]
fn get_channel() {
    let client = Client::new("t", ClientOptions::default()).unwrap();
    let guild = crate::structures::guild::Guild::new(
        &json!({ "id": "1", "channels": [{ "id": "2", "type": 0, "name": "c" }], "threads": [{ "id": "3", "type": 11, "parent_id": "2" }] }),
        &client,
    );
    client.guilds().add(guild, false);
    client.dm_channels().add(
        crate::structures::dm_channel::DmChannel::new(&json!({ "id": "4", "type": 1 }), &client),
        false,
    );
    assert!(
        client.get_channel(ChannelId::new(0)).is_none(),
        "Eris refuses a falsy id"
    );
    assert!(matches!(
        client.get_channel(ChannelId::new(2)),
        Some(crate::structures::channel::AnyChannel::Text(_))
    ));
    assert!(client.get_channel(ChannelId::new(3)).unwrap().is_thread());
    assert!(matches!(
        client.get_channel(ChannelId::new(4)),
        Some(crate::structures::channel::AnyChannel::Dm(_))
    ));
    assert!(client.get_channel(ChannelId::new(5)).is_none());
    let _ = (GuildId::new(1), UserId::new(1));
}

// parity: Client.toJSON:props, Client.toJSON:never-set, Client.toJSON:token-hidden, Client.toString:format, Client.toString:before-ready
#[test]
fn client_forms() {
    let client = Client::new("Bot t", ClientOptions::default()).unwrap();
    assert_eq!(client.to_string(), "[Client]");
    set_bot_user(&client);
    assert_eq!(client.to_string(), "[Client 1]");
    let json = client.to_json();
    let keys: Vec<&String> = json.as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        vec![
            "bot",
            "channelGuildMap",
            "guilds",
            "guildShardMap",
            "lastConnect",
            "lastReconnectDelay",
            "options",
            "presence",
            "dmChannelMap",
            "dmChannels",
            "ready",
            "reconnectAttempts",
            "requestHandler",
            "shards",
            "startTime",
            "unavailableGuilds",
            "users",
            "voiceConnections"
        ]
    );
    for never in ["groupChannels", "notes", "userGuildSettings", "userSettings"] {
        assert!(json.get(never).is_none());
    }
    // Still undefined before READY and connect, so left out as Base.toJSON does; written once set.
    assert!(json.get("application").is_none() && json.get("gatewayURL").is_none());
    client.state().gateway_url = Some("wss://gateway".into());
    assert_eq!(client.to_json()["gatewayURL"], "wss://gateway");
    let keys: Vec<String> = client.to_json().as_object().unwrap().keys().cloned().collect();
    assert_eq!(&keys[..4], ["bot", "channelGuildMap", "gatewayURL", "guilds"]);
    assert_eq!(json["options"]["lastShardID"], 0);
    let none = Client::new(
        "Bot t",
        ClientOptions {
            max_shards: MaxShards::Count(0),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(none.to_json()["options"]["lastShardID"], -1, "maxShards - 1");
    assert_eq!(json["presence"]["status"], "offline");
    // Every option of Eris's this.options, maxShards still "auto" before connect.
    let options = &json["options"];
    assert_eq!(options["maxShards"], 1);
    let auto = Client::new(
        "Bot t",
        ClientOptions {
            max_shards: MaxShards::Auto,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(auto.to_json()["options"]["maxShards"], "auto");
    assert!(
        auto.to_json()["options"].get("lastShardID").is_none(),
        "undefined until connect"
    );
    let with_headers = Client::new(
        "Bot t",
        ClientOptions {
            ws: crate::gateway::connection::WsOptions {
                headers: vec![("Proxy-Authorization".into(), "Basic c2VjcmV0".into())],
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    let ws = with_headers.to_json()["options"]["ws"].clone();
    assert_eq!(
        ws,
        json!({ "headers": ["Proxy-Authorization"] }),
        "header values stay out"
    );
    let debug = format!("{with_headers:?}");
    assert!(
        debug.contains("Proxy-Authorization") && !debug.contains("c2VjcmV0"),
        "{debug}"
    );
    assert_eq!(options["shardConcurrency"], "auto");
    assert_eq!(options["maxReconnectAttempts"], Value::Null, "Infinity");
    assert_eq!(options["allowedMentions"]["parse"], json!(["roles", "users"]));
    assert_eq!(
        (options["opusOnly"].clone(), options["seedVoiceConnections"].clone()),
        (json!(false), json!(false))
    );
    assert_eq!(
        (options["disableEvents"].clone(), options["ws"].clone()),
        (json!({}), json!({}))
    );
    // shards is the shard manager's own form.
    assert_eq!(json["shards"]["connectQueue"], json!([]));
    assert_eq!(json["shards"]["options"]["concurrency"], 1);
}

#[tokio::test]
async fn events_reach_every_subscriber() {
    let client = Client::new("t", ClientOptions::default()).unwrap();
    let mut a = client.subscribe();
    let mut b = client.subscribe();
    client.emit(Event::Ready);
    assert!(matches!(*a.recv().await.unwrap(), Event::Ready));
    assert!(matches!(*b.recv().await.unwrap(), Event::Ready));
}

#[tokio::test]
async fn sleep_clamps_like_node_timers() {
    // A reconnect delay above 2^31 - 1 ms (or not a number) waits 1 ms, as setTimeout does,
    // instead of overflowing a Duration.
    let start = std::time::Instant::now();
    for ms in [f64::MAX, 1e30, f64::NAN, f64::INFINITY, -5.0, 0.0] {
        crate::client::gateway::sleep(ms).await;
    }
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
}
