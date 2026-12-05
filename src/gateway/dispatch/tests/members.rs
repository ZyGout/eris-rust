//! PRESENCE_UPDATE, GUILD_MEMBER_*, GUILD_MEMBERS_CHUNK, USER_UPDATE and VOICE_STATE_UPDATE.

use std::sync::Arc;

use serde_json::json;

use super::world::*;
use crate::client::{ClientOptions, IntentsOption};
use crate::constants::Intents;
use crate::events::{Event, RemovedMember, VoiceStateMember};
use crate::gateway::test_support::*;
use crate::id::{ChannelId, UserId};

fn user_updates(events: &[Arc<Event>]) -> Vec<(u64, Option<String>)> {
    events
        .iter()
        .filter_map(|e| match &**e {
            Event::UserUpdate { user, old_user } => {
                Some((user.id.get(), old_user.as_ref().map(|o| o.username.clone())))
            }
            _ => None,
        })
        .collect()
}

// parity: dispatch:PRESENCE_UPDATE, Shard.wsEvent:PRESENCE_UPDATE-user-changed, Shard.wsEvent:PRESENCE_UPDATE-member-cached
#[tokio::test]
async fn presence_update() {
    let mut w = world();
    let events = w.feed(fixture("PRESENCE_UPDATE"));
    assert_eq!(user_updates(&events), vec![(11, Some("bob".to_string()))]);
    assert_eq!(w.client.users().get(&UserId::new(11)).unwrap().username, "bobby");
    let (member, old) = one(&events, |e| match e {
        Event::PresenceUpdate { other, old_presence } => Some((Arc::clone(other), old_presence.clone())),
        _ => None,
    });
    assert_eq!(member.status.as_ref().map(|s| s.as_str()), Some("dnd"));
    let activities = member.activities.as_ref().unwrap();
    assert_eq!(activities[0].state.as_deref(), Some("busy"));
    assert_eq!(activities[1].kind.value(), 42, "an unknown activity type is kept");
    assert_eq!(member.client_status.as_ref().unwrap().desktop.as_str(), "dnd");
    let old = old.unwrap();
    assert_eq!(old.status.as_ref().map(|s| s.as_str()), Some("online"));
    assert_eq!(old.client_status.unwrap().desktop.as_str(), "online");
    // Nothing changed: still emitted, without userUpdate.
    let events = w.feed(fixture("PRESENCE_UPDATE"));
    assert!(user_updates(&events).is_empty());
    assert!(events.iter().any(|e| matches!(**e, Event::PresenceUpdate { .. })));
}

// parity: Shard.wsEvent:PRESENCE_UPDATE-user-new, Shard.wsEvent:PRESENCE_UPDATE-user-same, Shard.wsEvent:PRESENCE_UPDATE-rogue, Shard.wsEvent:PRESENCE_UPDATE-member-new, Shard.wsEvent:PRESENCE_UPDATE-member-partial
#[tokio::test]
async fn presence_update_cases() {
    let mut w = world();
    let events = w.dispatch("PRESENCE_UPDATE", json!({ "user": { "id": "13", "username": "dave", "discriminator": "0" }, "guild_id": "100", "status": "online" }));
    assert_eq!(user_updates(&events), vec![(13, None)]);
    let old = one(&events, |e| match e {
        Event::PresenceUpdate { other, old_presence } => Some((other.id.get(), old_presence.is_none())),
        _ => None,
    });
    assert_eq!(old, (13, true));
    assert!(w.guild().members.has(&UserId::new(13)));
    // A partial user (id only) of an uncached member: nothing.
    let events = w.dispatch(
        "PRESENCE_UPDATE",
        json!({ "user": { "id": "14" }, "guild_id": "100", "status": "online" }),
    );
    assert!(quiet(&events));
    assert!(!w.guild().members.has(&UserId::new(14)));
    // An uncached guild.
    let packet = json!({ "op": 0, "t": "PRESENCE_UPDATE", "d": { "user": { "id": "14" }, "guild_id": "999" } });
    let events = w.feed(packet.clone());
    assert!(debugs(&events).contains(&(format!("Rogue presence update: {packet}"), Some(0))));
}

// parity: dispatch:GUILD_MEMBER_ADD, Shard.wsEvent:GUILD_MEMBER_ADD-count, Shard.wsEvent:GUILD_MEMBER_ADD-event, Shard.wsEvent:GUILD_MEMBER_ADD-missing-guild
#[tokio::test]
async fn guild_member_add() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_MEMBER_ADD"));
    let (guild, member) = one(&events, |e| match e {
        Event::GuildMemberAdd { guild, member } => Some((Arc::clone(guild), Arc::clone(member))),
        _ => None,
    });
    assert_eq!(guild.member_count, Some(4));
    assert_eq!(member.id.get(), 13);
    assert_eq!(member.joined_at, Some(1_714_557_600_000));
    assert!(w.guild().members.has(&UserId::new(13)));
    let events = w.dispatch("GUILD_MEMBER_ADD", json!({ "guild_id": "999", "user": { "id": "1" } }));
    assert!(debugs(&events).contains(&("Missing guild 999 in GUILD_MEMBER_ADD".to_string(), None)));
    assert!(quiet(&events));
}

// parity: dispatch:GUILD_MEMBER_UPDATE, Shard.wsEvent:GUILD_MEMBER_UPDATE-old, Shard.wsEvent:GUILD_MEMBER_UPDATE-event, Shard.wsEvent:GUILD_MEMBER_UPDATE-user-presences
#[tokio::test]
async fn guild_member_update() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_MEMBER_UPDATE"));
    assert!(
        user_updates(&events).is_empty(),
        "the guildPresences intent leaves it to PRESENCE_UPDATE"
    );
    let (member, old) = one(&events, |e| match e {
        Event::GuildMemberUpdate { member, old_member, .. } => Some((Arc::clone(member), old_member.clone())),
        _ => None,
    });
    assert_eq!(member.nick.as_deref(), Some("bobby"));
    assert_eq!(member.communication_disabled_until, Some(1_893_456_000_000));
    let old = old.unwrap();
    assert_eq!(old.nick, None);
    assert_eq!(old.roles.len(), 1);
    assert_eq!(
        (old.avatar.clone(), old.communication_disabled_until, old.premium_since),
        (None, None, None)
    );
    assert!(old.flags.is_none() && old.pending.is_none());
    assert!(old.banner.is_none() && old.avatar_decoration_data.is_none() && old.collectibles.is_none());
}

// parity: Shard.wsEvent:GUILD_MEMBER_UPDATE-user, Shard.wsEvent:GUILD_MEMBER_UPDATE-uncached, Shard.wsEvent:GUILD_MEMBER_UPDATE-missing-guild
#[tokio::test]
async fn guild_member_update_without_presences() {
    let mut w = world_with(ClientOptions {
        intents: IntentsOption::Bits(Intents::GUILDS | Intents::GUILD_MEMBERS),
        ..Default::default()
    });
    let events = w.feed(fixture("GUILD_MEMBER_UPDATE"));
    assert_eq!(
        user_updates(&events),
        vec![(11, Some("bob".to_string()))],
        "global_name changed"
    );
    let events = w.dispatch(
        "GUILD_MEMBER_UPDATE",
        json!({ "guild_id": "100", "user": { "id": "13", "username": "dave" }, "roles": [] }),
    );
    assert_eq!(user_updates(&events), vec![(13, None)]);
    let old = one(&events, |e| match e {
        Event::GuildMemberUpdate { old_member, .. } => Some(old_member.is_none()),
        _ => None,
    });
    assert!(old);
    assert!(w.guild().members.has(&UserId::new(13)));
    let events = w.dispatch(
        "GUILD_MEMBER_UPDATE",
        json!({ "guild_id": "999", "user": { "id": "13", "username": "dave" } }),
    );
    assert!(debugs(&events).contains(&("Missing guild 999 in GUILD_MEMBER_UPDATE".to_string(), None)));
    assert!(!events.iter().any(|e| matches!(**e, Event::GuildMemberUpdate { .. })));
}

// parity: dispatch:GUILD_MEMBER_REMOVE, Shard.wsEvent:GUILD_MEMBER_REMOVE-count, Shard.wsEvent:GUILD_MEMBER_REMOVE-event, Shard.wsEvent:GUILD_MEMBER_REMOVE-self, Shard.wsEvent:GUILD_MEMBER_REMOVE-no-guild
#[tokio::test]
async fn guild_member_remove() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_MEMBER_REMOVE"));
    let (guild, member) = one(&events, |e| match e {
        Event::GuildMemberRemove { guild, member } => Some((Arc::clone(guild), member.clone())),
        _ => None,
    });
    assert_eq!(guild.member_count, Some(2));
    assert!(matches!(member, RemovedMember::Cached(m) if m.id.get() == 11));
    assert!(!w.guild().members.has(&UserId::new(11)));
    let events = w.dispatch(
        "GUILD_MEMBER_REMOVE",
        json!({ "guild_id": "100", "user": { "id": "13", "username": "dave" } }),
    );
    let member = one(&events, |e| match e {
        Event::GuildMemberRemove { member, .. } => Some(member.clone()),
        _ => None,
    });
    assert!(matches!(member, RemovedMember::Partial(p) if p.id.get() == 13 && p.user.username == "dave"));
    assert!(
        !w.client.users().has(&UserId::new(13)),
        "the partial user is not cached"
    );
    assert!(quiet(&w.dispatch(
        "GUILD_MEMBER_REMOVE",
        json!({ "guild_id": "100", "user": { "id": "1" } })
    )));
    assert!(w.guild().members.has(&UserId::new(1)));
    assert!(quiet(&w.dispatch(
        "GUILD_MEMBER_REMOVE",
        json!({ "guild_id": "999", "user": { "id": "10" } })
    )));
}

// parity: dispatch:GUILD_MEMBERS_CHUNK, Shard.wsEvent:GUILD_MEMBERS_CHUNK-members, Shard.wsEvent:GUILD_MEMBERS_CHUNK-presences, Shard.wsEvent:GUILD_MEMBERS_CHUNK-event, Shard.wsEvent:GUILD_MEMBERS_CHUNK-liveness, Shard.wsEvent:GUILD_MEMBERS_CHUNK-request, Shard.wsEvent:GUILD_MEMBERS_CHUNK-last, Shard.wsEvent:GUILD_MEMBERS_CHUNK-get-all-users, Shard.wsEvent:GUILD_MEMBERS_CHUNK-missing-guild
#[tokio::test]
async fn guild_members_chunk() {
    let mut w = world();
    w.shard.inner.state.lock().unwrap().last_heartbeat_ack = false;
    let (tx, rx) = tokio::sync::oneshot::channel();
    w.shard.inner.state.lock().unwrap().request_members.insert(
        "chunk-nonce".to_string(),
        crate::gateway::shard::PendingMembers {
            members: Vec::new(),
            tx: Some(tx),
            timer: None,
        },
    );
    w.shard
        .inner
        .state
        .lock()
        .unwrap()
        .get_all_users_count
        .insert(crate::id::GuildId::new(100), true);
    let events = w.feed(fixture("GUILD_MEMBERS_CHUNK"));
    let (guild, members) = one(&events, |e| match e {
        Event::GuildMemberChunk { guild, members } => Some((guild.id.get(), members.clone())),
        _ => None,
    });
    assert_eq!(guild, 100);
    assert_eq!(members.iter().map(|m| m.id.get()).collect::<Vec<_>>(), vec![13, 10]);
    assert_eq!(members[1].nick, None, "a cached member is not replaced by add");
    let dave = w.guild().members.get(&UserId::new(13)).unwrap();
    assert_eq!(dave.status.as_ref().map(|s| s.as_str()), Some("idle"));
    assert_eq!(dave.activities.as_ref().unwrap()[0].name, "Chess");
    assert!(
        !w.guild().members.has(&UserId::new(99)),
        "a presence of an uncached member is ignored"
    );
    assert!(w.shard.last_heartbeat_ack());
    assert_eq!(rx.await.unwrap().len(), 2);
    assert!(w.shard.get_all_users_count().is_empty());
    assert!(w.shard.ready(), "readiness checked again");
    let events = w.dispatch("GUILD_MEMBERS_CHUNK", json!({ "guild_id": "101", "members": [] }));
    assert!(debugs(&events).contains(&(
        "Received GUILD_MEMBERS_CHUNK, but guild 101 is unavailable".to_string(),
        Some(0)
    )));
    let events = w.dispatch("GUILD_MEMBERS_CHUNK", json!({ "guild_id": "999", "members": [] }));
    assert!(debugs(&events).contains(&(
        "Received GUILD_MEMBERS_CHUNK, but guild 999 is missing".to_string(),
        Some(0)
    )));
}

// parity: dispatch:USER_UPDATE, Shard.wsEvent:USER_UPDATE-old, Shard.wsEvent:USER_UPDATE-event, Shard.wsEvent:USER_UPDATE-self
#[tokio::test]
async fn user_update() {
    let mut w = world();
    let events = w.feed(fixture("USER_UPDATE"));
    assert_eq!(user_updates(&events), vec![(1, Some("erisbot".to_string()))]);
    assert_eq!(w.client.user().unwrap().username, "erisbot2");
    assert_eq!(w.client.user().unwrap().mfa_enabled, Some(true));
    let events = w.dispatch("USER_UPDATE", json!({ "id": "13", "username": "dave" }));
    assert_eq!(user_updates(&events), vec![(13, None)]);
    // Nothing changed: still emitted.
    let events = w.dispatch("USER_UPDATE", json!({ "id": "13", "username": "dave" }));
    assert_eq!(user_updates(&events), vec![(13, Some("dave".to_string()))]);
}

fn voice(events: &[Arc<Event>]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &**e {
            Event::VoiceChannelJoin { member, new_channel } => Some(format!("join {} {}", member.id, new_channel.id())),
            Event::VoiceChannelLeave { member, old_channel } => {
                Some(format!("leave {} {}", member.id, old_channel.id()))
            }
            Event::VoiceChannelSwitch {
                member,
                new_channel,
                old_channel,
            } => Some(format!(
                "switch {} {} {}",
                member.id,
                new_channel.id(),
                old_channel.id()
            )),
            Event::VoiceStateUpdate {
                member: VoiceStateMember::Member(m),
                old_state,
            } => Some(format!("state {} mute={}", m.id, old_state.unwrap().self_mute)),
            Event::VoiceStateUpdate {
                member: VoiceStateMember::Uncached(u),
                old_state: None,
            } => Some(format!("uncached {} {}", u.id, u.voice_state.self_deaf)),
            _ => None,
        })
        .collect()
}

fn state(user: &str, channel: serde_json::Value, self_mute: bool) -> serde_json::Value {
    json!({ "guild_id": "100", "user_id": user, "channel_id": channel, "session_id": "s", "deaf": false, "mute": false,
            "self_deaf": false, "self_mute": self_mute, "self_video": false, "suppress": false })
}

// parity: dispatch:VOICE_STATE_UPDATE, Shard.wsEvent:VOICE_STATE_UPDATE-switch, Shard.wsEvent:VOICE_STATE_UPDATE-member-update, Shard.wsEvent:VOICE_STATE_UPDATE-state-changed, Shard.wsEvent:VOICE_STATE_UPDATE-self-stream
#[tokio::test]
async fn voice_state_update() {
    let mut w = world();
    let events = w.feed(fixture("VOICE_STATE_UPDATE"));
    assert_eq!(voice(&events), vec!["switch 11 202 201", "state 11 mute=false"]);
    let member = w.guild().members.get(&UserId::new(11)).unwrap();
    let voice_state = member.voice_state();
    assert_eq!(voice_state.channel_id, Some(ChannelId::new(202)));
    assert!(voice_state.self_mute && voice_state.suppress && !voice_state.self_stream);
    assert!(w.channel(202).voice_members().unwrap().has(&UserId::new(11)));
    assert!(!w.channel(201).voice_members().unwrap().has(&UserId::new(11)));
}

#[tokio::test]
async fn voice_members_follow_member_updates() {
    // Eris's voice channel holds the very Member of guild.members: its updates show there.
    let mut w = world();
    let in_voice = |w: &World| w.channel(201).voice_members().unwrap().get(&UserId::new(11)).unwrap();
    assert!(in_voice(&w).nick.is_none());
    w.dispatch(
        "GUILD_MEMBER_UPDATE",
        json!({ "guild_id": "100", "user": { "id": "11", "username": "u11", "discriminator": "0" }, "roles": [], "nick": "talker" }),
    );
    assert_eq!(in_voice(&w).nick.as_deref(), Some("talker"));
    w.dispatch(
        "PRESENCE_UPDATE",
        json!({ "guild_id": "100", "user": { "id": "11" }, "status": "dnd", "activities": [], "client_status": {} }),
    );
    assert_eq!(in_voice(&w).status, Some(crate::types::presence::Status::Dnd));
    // The member of a message.
    w.dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "950", "channel_id": "200", "guild_id": "100", "content": "hi", "type": 0,
            "author": { "id": "11", "username": "u11", "discriminator": "0" },
            "member": { "roles": [], "nick": "chatty", "joined_at": "2024-01-01T00:00:00.000Z" },
            "timestamp": "2024-06-01T12:00:00.000Z", "mentions": [], "mention_roles": [], "attachments": [], "embeds": [],
        }),
    );
    assert_eq!(in_voice(&w).nick.as_deref(), Some("chatty"));
    // The member of a thread member, added once, then again while cached: the thread member's
    // own copy follows too.
    let added = |nick: &str| {
        json!({
            "id": "300", "guild_id": "100", "member_count": 1,
            "added_members": [{
                "user_id": "11", "join_timestamp": "2024-06-01T12:00:00.000Z", "flags": 0,
                "member": { "user": { "id": "11", "username": "u11", "discriminator": "0" }, "roles": [], "nick": nick, "joined_at": "2024-01-01T00:00:00.000Z" },
            }],
        })
    };
    w.dispatch("THREAD_MEMBERS_UPDATE", added("threaded"));
    assert_eq!(in_voice(&w).nick.as_deref(), Some("threaded"));
    w.dispatch("THREAD_MEMBERS_UPDATE", added("renamed"));
    assert_eq!(in_voice(&w).nick.as_deref(), Some("renamed"));
    let thread_member = w
        .channel(300)
        .as_thread()
        .unwrap()
        .members
        .get(&UserId::new(11))
        .unwrap();
    assert_eq!(
        thread_member.guild_member.as_ref().unwrap().nick.as_deref(),
        Some("renamed")
    );
}

// parity: Shard.wsEvent:VOICE_STATE_UPDATE-join, Shard.wsEvent:VOICE_STATE_UPDATE-leave, Shard.wsEvent:VOICE_STATE_UPDATE-same-channel, Shard.wsEvent:VOICE_STATE_UPDATE-state-same, Shard.wsEvent:VOICE_STATE_UPDATE-old-not-voice, Shard.wsEvent:VOICE_STATE_UPDATE-new-not-voice
#[tokio::test]
async fn voice_channel_moves() {
    let mut w = world();
    assert_eq!(
        voice(&w.dispatch("VOICE_STATE_UPDATE", state("11", json!(null), false))),
        vec!["leave 11 201"]
    );
    assert_eq!(
        voice(&w.dispatch("VOICE_STATE_UPDATE", state("11", json!("201"), false))),
        vec!["join 11 201"]
    );
    assert!(
        voice(&w.dispatch("VOICE_STATE_UPDATE", state("11", json!("201"), false))).is_empty(),
        "same channel, same flags"
    );
    assert_eq!(
        voice(&w.dispatch("VOICE_STATE_UPDATE", state("11", json!("201"), true))),
        vec!["state 11 mute=false"]
    );
    // "Joining" a text channel is leaving the voice channel.
    assert_eq!(
        voice(&w.dispatch("VOICE_STATE_UPDATE", state("11", json!("200"), true))),
        vec!["leave 11 201"]
    );
    // From a text channel: not a voice channel, with a warning.
    let events = w.dispatch("VOICE_STATE_UPDATE", state("11", json!("201"), true));
    assert_eq!(voice(&events), vec!["join 11 201"]);
    assert!(warns(&events).contains(&("Old channel not a recognized voice channel: 200".to_string(), Some(0))));
}

// parity: Shard.wsEvent:VOICE_STATE_UPDATE-uncached-no-member, Shard.wsEvent:VOICE_STATE_UPDATE-uncached-member, Shard.wsEvent:VOICE_STATE_UPDATE-no-guild
#[tokio::test]
async fn voice_state_of_uncached_members() {
    let mut w = world();
    assert!(
        quiet(&w.dispatch(
            "VOICE_STATE_UPDATE",
            json!({ "user_id": "13", "channel_id": null, "self_deaf": true })
        )),
        "a DM call"
    );
    assert!(quiet(&w.dispatch(
        "VOICE_STATE_UPDATE",
        json!({ "guild_id": "999", "user_id": "13", "channel_id": "1" })
    )));
    let mut s = state("13", json!("201"), false);
    s["self_deaf"] = json!(true);
    assert_eq!(
        voice(&w.dispatch("VOICE_STATE_UPDATE", s.clone())),
        vec!["uncached 13 true"]
    );
    assert!(!w.guild().members.has(&UserId::new(13)));
    // A member object caches the member; a stale voice channel entry is removed first.
    w.channel(202).voice_members().unwrap().add(
        crate::structures::member::Member::new(
            &json!({ "id": "13", "user": { "id": "13", "username": "dave" } }),
            crate::structures::member::MemberCtx {
                client: &w.client,
                guild: None,
            },
        )
        .unwrap(),
        false,
    );
    s["member"] = json!({ "user": { "id": "13", "username": "dave" }, "roles": [] });
    let events = w.dispatch("VOICE_STATE_UPDATE", s);
    assert!(debugs(&events).contains(&("VOICE_STATE_UPDATE member null but in channel: 13".to_string(), Some(0))));
    assert_eq!(voice(&events), vec!["join 13 201", "state 13 mute=false"]);
    assert!(!w.channel(202).voice_members().unwrap().has(&UserId::new(13)));
}

#[tokio::test]
async fn a_partial_user_leaves_a_member_whose_user_left_the_cache_intact() {
    // Eris updates the member's own User: a presence's `{ id }` changes nothing, and the user
    // cache (here without that user, as after an eviction) is left alone.
    let mut w = world();
    let id = UserId::new(11);
    let before = w.guild().members.get(&id).unwrap().user.clone().unwrap();
    assert!(!before.username.is_empty());
    w.client.users().remove(&id);
    w.dispatch(
        "PRESENCE_UPDATE",
        json!({ "guild_id": "100", "user": { "id": "11" }, "status": "idle", "activities": [], "client_status": {} }),
    );
    let member = w.guild().members.get(&id).unwrap();
    assert_eq!(member.user.as_ref().unwrap().username, before.username);
    assert!(!w.client.users().has(&id), "not put back into the cache");
}
