//! GUILD_CREATE / UPDATE / DELETE, bans, roles, emojis, stickers, and READY / RESUMED.

use std::sync::Arc;

use serde_json::json;

use super::world::*;
use crate::client::{Client, ClientOptions, IntentsOption};
use crate::constants::Intents;
use crate::events::{Event, PossiblyUncached};
use crate::gateway::ShardStatus;
use crate::gateway::test_support::*;
use crate::id::{ChannelId, GuildId, RoleId, UserId};

fn guild_event(events: &[Arc<Event>]) -> (&'static str, u64) {
    one(events, |e| match e {
        Event::GuildCreate { guild } => Some(("create", guild.id.get())),
        Event::GuildAvailable { guild } => Some(("available", guild.id.get())),
        Event::UnavailableGuildCreate { guild } => Some(("unavailable", guild.id.get())),
        _ => None,
    })
}

// parity: dispatch:GUILD_CREATE, Shard.wsEvent:GUILD_CREATE-joined, Shard.wsEvent:GUILD_CREATE-member-chunking
#[tokio::test]
async fn guild_create_of_a_joined_guild() {
    let mut w = world();
    w.shard.inner.ready.store(true, std::sync::atomic::Ordering::SeqCst);
    let events = w.feed(fixture("GUILD_CREATE"));
    assert_eq!(guild_event(&events), ("create", 102));
    let guild = w.client.guilds().get(&GuildId::new(102)).unwrap();
    assert_eq!(guild.name, "Joined Guild");
    assert_eq!(guild.member_count, Some(2));
    assert_eq!(guild.members.len(), 2);
    assert_eq!(
        guild
            .members
            .get(&UserId::new(13))
            .unwrap()
            .status
            .as_ref()
            .map(|s| s.as_str()),
        Some("online")
    );
    assert_eq!(
        guild.channels.len(),
        2,
        "an unknown channel type is kept as a guild channel"
    );
    assert_eq!(w.client.channel_guild_id(ChannelId::new(251)), Some(GuildId::new(102)));
    assert_eq!(guild.roles.len(), 1);
    assert_eq!(
        w.client.guild_shard_id(GuildId::new(102)),
        Some(0),
        "through createGuild"
    );
    assert_eq!(guild.features.len(), 2);
}

// parity: Shard.wsEvent:GUILD_CREATE-before-ready, Shard.wsEvent:GUILD_CREATE-available, Shard.wsEvent:GUILD_CREATE-unavailable
#[tokio::test]
async fn guild_create_before_and_after_ready() {
    let mut w = world();
    // Before ready: no event, the guild leaves the unavailable ones and the wait restarts.
    let events = w.dispatch("GUILD_CREATE", json!({ "id": "101", "name": "back" }));
    assert!(
        !events
            .iter()
            .any(|e| matches!(**e, Event::GuildCreate { .. } | Event::GuildAvailable { .. }))
    );
    assert!(w.client.guilds().has(&GuildId::new(101)));
    assert!(!w.client.unavailable_guilds().has(&GuildId::new(101)));
    assert!(w.shard.ready(), "no unavailable guild left: ready at once");
    // Once ready, a guild that was unavailable becomes available.
    w.dispatch("GUILD_CREATE", json!({ "id": "104", "unavailable": true }));
    let events = w.dispatch("GUILD_CREATE", json!({ "id": "104", "name": "again" }));
    assert_eq!(guild_event(&events), ("available", 104));
    // An unavailable guild leaves the guilds.
    let events = w.dispatch("GUILD_CREATE", json!({ "id": "100", "unavailable": true }));
    assert_eq!(guild_event(&events), ("unavailable", 100));
    assert!(!w.client.guilds().has(&GuildId::new(100)));
    assert!(w.client.unavailable_guilds().has(&GuildId::new(100)));
}

// parity: dispatch:GUILD_UPDATE, Shard.wsEvent:GUILD_UPDATE-old, Shard.wsEvent:GUILD_UPDATE-event, Shard.wsEvent:GUILD_UPDATE-uncached
#[tokio::test]
async fn guild_update() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_UPDATE"));
    let (guild, old) = one(&events, |e| match e {
        Event::GuildUpdate { guild, old_guild } => Some((Arc::clone(guild), old_guild.clone())),
        _ => None,
    });
    assert_eq!(guild.name, "Renamed Guild");
    assert_eq!(guild.icon.as_deref(), Some("newicon"));
    assert_eq!(guild.afk_timeout, Some(600));
    assert_eq!(guild.vanity_url.as_deref(), Some("test"));
    assert_eq!(guild.premium_subscription_count, Some(7));
    assert_eq!(guild.emojis.len(), 1);
    assert_eq!(guild.stickers.len(), 1);
    assert!(guild.incidents_data.unwrap().dms_disabled_until.is_some());
    assert_eq!(old.name, "Test Guild");
    assert_eq!(old.afk_timeout, Some(300));
    assert_eq!(old.features.len(), 1);
    assert_eq!(old.emojis.len(), 1);
    assert_eq!(old.owner_id, Some(UserId::new(10)));
    assert!(old.welcome_screen.is_none() && old.icon.is_none() && old.vanity_url.is_none());
    let events = w.dispatch("GUILD_UPDATE", json!({ "id": "999", "name": "x" }));
    assert!(debugs(&events).contains(&("Guild 999 undefined in GUILD_UPDATE".to_string(), None)));
    assert!(quiet(&events));
}

// parity: dispatch:GUILD_DELETE, Shard.wsEvent:GUILD_DELETE-maps, Shard.wsEvent:GUILD_DELETE-removed, Shard.wsEvent:GUILD_DELETE-unavailable
#[tokio::test]
async fn guild_delete_in_an_outage() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_DELETE"));
    let unavailable = one(&events, |e| match e {
        Event::GuildUnavailable { guild } => Some(Arc::clone(guild)),
        _ => None,
    });
    assert_eq!(unavailable.id.get(), 100);
    assert!(!w.client.guilds().has(&GuildId::new(100)));
    assert_eq!(w.client.guild_shard_id(GuildId::new(100)), None);
    assert_eq!(w.client.channel_guild_id(ChannelId::new(200)), None);
    assert_eq!(w.client.thread_guild_id(ChannelId::new(300)), None);
    assert!(w.client.unavailable_guilds().has(&GuildId::new(100)));
}

// parity: Shard.wsEvent:GUILD_DELETE-left
#[tokio::test]
async fn guild_delete_when_leaving() {
    let mut w = world();
    let events = w.dispatch("GUILD_DELETE", json!({ "id": "100" }));
    let guild = one(&events, |e| match e {
        Event::GuildDelete { guild } => Some(guild.clone()),
        _ => None,
    });
    assert!(matches!(guild, PossiblyUncached::Cached(g) if g.name == "Test Guild"));
    let events = w.dispatch("GUILD_DELETE", json!({ "id": "101" }));
    let guild = one(&events, |e| match e {
        Event::GuildDelete { guild } => Some(guild.clone()),
        _ => None,
    });
    assert!(matches!(guild, PossiblyUncached::Uncached { id } if id.get() == 101));
}

// parity: dispatch:GUILD_BAN_ADD, dispatch:GUILD_BAN_REMOVE, Shard.wsEvent:GUILD_BAN_ADD-event, Shard.wsEvent:GUILD_BAN_REMOVE-event
#[tokio::test]
async fn guild_bans() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_BAN_ADD"));
    let (guild, user) = one(&events, |e| match e {
        Event::GuildBanAdd { guild, user } => Some((guild.clone(), Arc::clone(user))),
        _ => None,
    });
    assert!(matches!(guild, PossiblyUncached::Cached(g) if g.id.get() == 100));
    assert_eq!(user.username, "dave");
    assert!(w.client.users().has(&UserId::new(13)));
    let events = w.feed(fixture("GUILD_BAN_REMOVE"));
    let user = one(&events, |e| match e {
        Event::GuildBanRemove { user, .. } => Some(Arc::clone(user)),
        _ => None,
    });
    assert_eq!(user.global_name.as_deref(), Some("D"));
    let events = w.dispatch(
        "GUILD_BAN_ADD",
        json!({ "guild_id": "999", "user": { "id": "13", "username": "dave" } }),
    );
    let guild = one(&events, |e| match e {
        Event::GuildBanAdd { guild, .. } => Some(guild.clone()),
        _ => None,
    });
    assert!(matches!(guild, PossiblyUncached::Uncached { id } if id.get() == 999));
}

// parity: dispatch:GUILD_ROLE_CREATE, Shard.wsEvent:GUILD_ROLE_CREATE-event, Shard.wsEvent:GUILD_ROLE_CREATE-missing-guild
#[tokio::test]
async fn guild_role_create() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_ROLE_CREATE"));
    let role = one(&events, |e| match e {
        Event::GuildRoleCreate { role, guild } => Some((Arc::clone(role), guild.id)),
        _ => None,
    });
    assert_eq!(
        (role.0.name.as_str(), role.0.id.get(), role.1.get()),
        ("New Role", 111, 100)
    );
    assert!(w.guild().roles.has(&RoleId::new(111)));
    let events = w.dispatch("GUILD_ROLE_CREATE", json!({ "guild_id": "999", "role": { "id": "1" } }));
    assert!(debugs(&events).contains(&("Missing guild 999 in GUILD_ROLE_CREATE".to_string(), None)));
    assert!(quiet(&events));
}

// parity: dispatch:GUILD_ROLE_UPDATE, Shard.wsEvent:GUILD_ROLE_UPDATE-old, Shard.wsEvent:GUILD_ROLE_UPDATE-event, Shard.wsEvent:GUILD_ROLE_UPDATE-uncached, Shard.wsEvent:GUILD_ROLE_UPDATE-missing-guild
#[tokio::test]
async fn guild_role_update() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_ROLE_UPDATE"));
    let (role, old) = one(&events, |e| match e {
        Event::GuildRoleUpdate { role, old_role, .. } => Some((Arc::clone(role), old_role.clone())),
        _ => None,
    });
    assert_eq!(role.name, "Moderators");
    assert_eq!(role.unicode_emoji.as_deref(), Some("🛡️"));
    assert!(role.hoist);
    let old = old.unwrap();
    assert_eq!(
        (old.name.as_str(), old.color, old.hoist, old.position),
        ("Mods", 255, false, 1)
    );
    assert!(old.icon.is_none() && old.unicode_emoji.is_none() && !old.managed && !old.mentionable);
    assert_eq!(old.permissions.allow.bits(), 8);
    assert!(old.tags.is_none() && old.colors.is_none());
    let events = w.dispatch(
        "GUILD_ROLE_UPDATE",
        json!({ "guild_id": "100", "role": { "id": "112", "name": "fresh" } }),
    );
    let (role, old) = one(&events, |e| match e {
        Event::GuildRoleUpdate { role, old_role, .. } => Some((Arc::clone(role), old_role.clone())),
        _ => None,
    });
    assert_eq!(role.name, "fresh");
    assert!(old.is_none());
    let events = w.dispatch("GUILD_ROLE_UPDATE", json!({ "guild_id": "999", "role": { "id": "1" } }));
    assert!(debugs(&events).contains(&("Guild 999 undefined in GUILD_ROLE_UPDATE".to_string(), None)));
}

// parity: dispatch:GUILD_ROLE_DELETE, Shard.wsEvent:GUILD_ROLE_DELETE-event, Shard.wsEvent:GUILD_ROLE_DELETE-missing-guild, Shard.wsEvent:GUILD_ROLE_DELETE-missing-role
#[tokio::test]
async fn guild_role_delete() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_ROLE_DELETE"));
    let role = one(&events, |e| match e {
        Event::GuildRoleDelete { role, .. } => Some(Arc::clone(role)),
        _ => None,
    });
    assert_eq!(role.name, "Mods");
    assert!(!w.guild().roles.has(&RoleId::new(110)));
    let events = w.dispatch("GUILD_ROLE_DELETE", json!({ "guild_id": "100", "role_id": "110" }));
    assert!(debugs(&events).contains(&("Missing role 110 in GUILD_ROLE_DELETE".to_string(), None)));
    let events = w.dispatch("GUILD_ROLE_DELETE", json!({ "guild_id": "999", "role_id": "1" }));
    assert!(debugs(&events).contains(&("Missing guild 999 in GUILD_ROLE_DELETE".to_string(), None)));
    assert!(quiet(&events));
}

// parity: dispatch:GUILD_EMOJIS_UPDATE, Shard.wsEvent:GUILD_EMOJIS_UPDATE-cached, Shard.wsEvent:GUILD_EMOJIS_UPDATE-uncached, Shard.wsEvent:GUILD_EMOJIS_UPDATE-event
#[tokio::test]
async fn guild_emojis_update() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_EMOJIS_UPDATE"));
    let (guild, emojis, old) = one(&events, |e| match e {
        Event::GuildEmojisUpdate {
            guild,
            emojis,
            old_emojis,
        } => Some((guild.clone(), emojis.clone(), old_emojis.clone())),
        _ => None,
    });
    assert!(matches!(guild, PossiblyUncached::Cached(_)));
    assert_eq!(emojis.len(), 2);
    assert_eq!(emojis[1].name.as_deref(), Some("cat"));
    assert_eq!(old.unwrap().len(), 1);
    assert_eq!(w.guild().emojis.len(), 2);
    let events = w.dispatch(
        "GUILD_EMOJIS_UPDATE",
        json!({ "guild_id": "999", "emojis": [{ "id": "1", "name": "x" }] }),
    );
    let (guild, emojis, old) = one(&events, |e| match e {
        Event::GuildEmojisUpdate {
            guild,
            emojis,
            old_emojis,
        } => Some((guild.id(), emojis.len(), old_emojis.is_none())),
        _ => None,
    });
    assert_eq!((guild.get(), emojis, old), (999, 1, true));
}

// parity: dispatch:GUILD_STICKERS_UPDATE, Shard.wsEvent:GUILD_STICKERS_UPDATE-cached, Shard.wsEvent:GUILD_STICKERS_UPDATE-uncached, Shard.wsEvent:GUILD_STICKERS_UPDATE-event
#[tokio::test]
async fn guild_stickers_update() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_STICKERS_UPDATE"));
    let (stickers, old) = one(&events, |e| match e {
        Event::GuildStickersUpdate {
            stickers, old_stickers, ..
        } => Some((stickers.clone(), old_stickers.clone())),
        _ => None,
    });
    assert_eq!(stickers[0].name, "wave");
    assert_eq!(old.unwrap().len(), 0);
    assert_eq!(w.guild().stickers.len(), 1);
    let events = w.dispatch("GUILD_STICKERS_UPDATE", json!({ "guild_id": "999", "stickers": [] }));
    let old = one(&events, |e| match e {
        Event::GuildStickersUpdate {
            guild, old_stickers, ..
        } => Some((guild.id().get(), old_stickers.is_none())),
        _ => None,
    });
    assert_eq!(old, (999, true));
}

// parity: dispatch:GUILD_INTEGRATIONS_UPDATE, Shard.wsEvent:GUILD_INTEGRATIONS_UPDATE-event
#[tokio::test]
async fn guild_integrations_update() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_INTEGRATIONS_UPDATE"));
    let guild = one(&events, |e| match e {
        Event::GuildIntegrationsUpdate { guild } => Some(guild.clone()),
        _ => None,
    });
    assert!(matches!(guild, PossiblyUncached::Cached(g) if g.id.get() == 100));
    let events = w.dispatch("GUILD_INTEGRATIONS_UPDATE", json!({ "guild_id": "9" }));
    let guild = one(&events, |e| match e {
        Event::GuildIntegrationsUpdate { guild } => Some(guild.id().get()),
        _ => None,
    });
    assert_eq!(guild, 9);
}

// parity: dispatch:READY, Shard.wsEvent:READY-state, Shard.wsEvent:READY-bucket, Shard.wsEvent:READY-resume-url, Shard.wsEvent:READY-user, Shard.wsEvent:READY-bot, Shard.wsEvent:READY-trace, Shard.wsEvent:READY-session, Shard.wsEvent:READY-unavailable-guilds, Shard.wsEvent:READY-application, Shard.wsEvent:READY-pre-ready, Shard.wsEvent:READY-wait-guilds, Shard.wsEvent:READY-shared-unavailable
#[tokio::test(start_paused = true)]
async fn ready() {
    let client = Client::new("raw-token", ClientOptions::default()).unwrap();
    let mut events = client.subscribe();
    let shard = (*client.shards().add(crate::gateway::Shard::new(0, &client), false)).clone();
    let _sent = attach(&shard);
    {
        let mut st = shard.inner.state.lock().unwrap();
        st.connect_attempts = 3;
        st.reconnect_interval = 9000;
    }
    shard.inner.connecting.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(!client.bot());
    shard.on_packet(fixture("READY")).unwrap();
    assert_eq!((shard.connect_attempts(), shard.reconnect_interval()), (0, 1000));
    assert!(!shard.connecting() && !shard.connect_timeout());
    assert_eq!(shard.status(), ShardStatus::Ready);
    assert_eq!(shard.presence().status, crate::types::presence::Status::Online);
    assert!(
        client.shards().buckets().contains_key(&0),
        "the bucket of the shard restarts"
    );
    assert_eq!(
        shard.resume_url().as_deref(),
        Some("wss://gateway-us-east1-b.discord.gg?v=10&encoding=json")
    );
    let user = client.user().unwrap();
    assert_eq!(
        (user.id.get(), user.username.as_str(), user.verified),
        (1, "erisbot", Some(true))
    );
    assert!(client.users().has(&UserId::new(1)));
    assert!(client.bot());
    assert_eq!(client.token(), "Bot raw-token");
    assert_eq!(
        shard.discord_server_trace().unwrap()[0],
        "[\"gateway-prd-us-east1-b-0001\",{\"micros\":1234}]"
    );
    assert_eq!(shard.session_id().as_deref(), Some("f0a1b2c3d4"));
    assert_eq!(client.unavailable_guilds().len(), 2);
    let app = client.application().unwrap();
    assert_eq!((app.id.get(), app.flags), (7, Some(565248)));
    assert!(shard.pre_ready());
    let all = drain(&mut events);
    assert!(all.iter().any(|e| matches!(**e, Event::ShardPreReady { shard_id: 0 })));
    // Two guilds are unavailable: the shard waits for their GUILD_CREATE.
    assert!(!shard.ready() && shard.guild_create_timeout());
    shard
        .ws_event(json!({ "t": "GUILD_CREATE", "d": { "id": "100", "name": "a" } }))
        .unwrap();
    assert!(!shard.ready(), "guild 103 is still unavailable");
    tokio::time::sleep(std::time::Duration::from_millis(2001)).await;
    assert!(shard.ready(), "the timeout ran out");
}

// parity: Shard.wsEvent:READY-available-guilds, Shard.wsEvent:READY-private-channels, Shard.wsEvent:READY-private-channels-other, Shard.wsEvent:READY-user-account
#[tokio::test]
async fn ready_with_guilds_and_private_channels() {
    let (client, shard, mut events) = test_shard_with(ClientOptions {
        intents: IntentsOption::Bits(Intents::GUILDS),
        ..Default::default()
    });
    client
        .unavailable_guilds()
        .add_raw(&json!({ "id": "5", "unavailable": true }), &client, false)
        .unwrap();
    let mut ready = fixture("READY");
    ready["d"]["user"]["bot"] = json!(false);
    ready["d"]["guilds"] = json!([{ "id": "5", "name": "five", "channels": [], "members": [] }]);
    ready["d"]["private_channels"] = json!([
        { "id": "40", "type": 1, "recipients": [{ "id": "12", "username": "carol" }] },
        { "id": "41", "recipients": [{ "id": "13", "username": "dave" }] },
        { "id": "42", "type": 3, "recipients": [] },
    ]);
    shard.on_packet(ready).unwrap();
    assert!(client.guilds().has(&GuildId::new(5)));
    assert!(!client.unavailable_guilds().has(&GuildId::new(5)));
    assert_eq!(client.dm_channel_id(UserId::new(12)), Some(ChannelId::new(40)));
    assert_eq!(client.dm_channel_id(UserId::new(13)), Some(ChannelId::new(41)));
    assert_eq!(client.dm_channels().len(), 2);
    let all = drain(&mut events);
    let warned = warns(&all);
    assert!(
        warned
            .iter()
            .any(|(m, id)| m.starts_with("Unhandled READY private_channel type: {\n  \"id\": \"42\"") && id.is_none())
    );
    assert!(warned.contains(&(
        "User accounts are against Discord Terms of Service and not supported".to_string(),
        None
    )));
    assert!(shard.ready(), "nothing unavailable: ready at once");
    assert!(all.iter().any(|e| matches!(**e, Event::Ready)));
}

// parity: dispatch:RESUMED, Shard.wsEvent:RESUMED-heartbeat, Shard.wsEvent:RESUMED-ready
#[tokio::test]
async fn resumed() {
    let (client, shard, mut events) = test_shard();
    let mut out = attach(&shard);
    let mut own_events = shard.subscribe();
    shard.inner.set_session(Some("s".into()));
    shard.on_packet(fixture("RESUMED")).unwrap();
    assert!(shard.ready() && shard.pre_ready());
    assert_eq!(shard.status(), ShardStatus::Ready);
    assert_eq!(shard.seq(), 42);
    settle().await;
    assert_eq!(
        sent(&mut out).iter().filter(|p| p["op"] == 1).count(),
        1,
        "a heartbeat at once"
    );
    assert!(
        own(&mut own_events)
            .iter()
            .any(|e| matches!(e, crate::events::ShardEvent::Resume))
    );
    let all = drain(&mut events);
    assert!(all.iter().any(|e| matches!(**e, Event::ShardResume { shard_id: 0 })));
    assert!(
        !all.iter().any(|e| matches!(**e, Event::ShardPreReady { .. })),
        "no READY processing"
    );
    assert!(client.ready());
}
