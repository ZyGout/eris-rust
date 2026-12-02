//! THREAD_* events.

use std::sync::Arc;

use serde_json::json;

use super::world::*;
use crate::events::{Event, PossiblyUncached};
use crate::gateway::test_support::*;
use crate::id::{ChannelId, GuildId, UserId};
use crate::structures::channel::{AnyChannel, AnyThreadChannel};
use crate::util::collection::Cached;

// parity: dispatch:THREAD_CREATE, Shard.wsEvent:THREAD_CREATE-cache, Shard.wsEvent:THREAD_CREATE-forum-parent, Shard.wsEvent:THREAD_CREATE-event, Shard.wsEvent:THREAD_CREATE-missing-guild
#[tokio::test]
async fn thread_create() {
    let mut w = world();
    let events = w.feed(fixture("THREAD_CREATE"));
    let thread = one(&events, |e| match e {
        Event::ThreadCreate { channel } => Some(Arc::clone(channel)),
        _ => None,
    });
    let AnyThreadChannel::Public(public) = &*thread else {
        panic!("public")
    };
    assert_eq!(
        (public.name.as_str(), public.applied_tags.as_ref().map(Vec::len)),
        ("New post", Some(1))
    );
    assert!(public.thread_metadata.unwrap().create_timestamp.is_some());
    assert_eq!(public.member.as_ref().unwrap().flags.map(|f| f.bits()), Some(1));
    assert!(w.guild().threads.has(&ChannelId::new(302)));
    assert_eq!(w.client.thread_guild_id(ChannelId::new(302)), Some(GuildId::new(100)));
    match w.channel(203) {
        AnyChannel::Forum(f) => assert_eq!(f.last_message_id, Some(ChannelId::new(302))),
        other => panic!("{other:?}"),
    }
    let events = w.dispatch(
        "THREAD_CREATE",
        json!({ "id": "9", "type": 11, "guild_id": "999", "parent_id": "1" }),
    );
    assert!(debugs(&events).contains(&(
        "Received THREAD_CREATE for channel in missing guild 999".to_string(),
        None
    )));
    assert!(quiet(&events));
}

// parity: dispatch:THREAD_UPDATE, Shard.wsEvent:THREAD_UPDATE-old, Shard.wsEvent:THREAD_UPDATE-event
#[tokio::test]
async fn thread_update() {
    let mut w = world();
    let events = w.feed(fixture("THREAD_UPDATE"));
    let (thread, old) = one(&events, |e| match e {
        Event::ThreadUpdate { channel, old_channel } => Some((Arc::clone(channel), old_channel.clone())),
        _ => None,
    });
    assert_eq!(thread.thread().name, "Renamed thread");
    assert!(thread.thread().thread_metadata.unwrap().archived);
    let old = old.unwrap();
    assert_eq!(
        (old.name.as_str(), old.rate_limit_per_user, old.flags),
        ("thread", None, None)
    );
    assert!(!old.thread_metadata.unwrap().archived);
    assert!(old.applied_tags.is_none() && old.auto_archive_duration.is_none());
    assert_eq!(w.channel(300).as_thread().unwrap().name, "Renamed thread");
}

// parity: Shard.wsEvent:THREAD_UPDATE-uncached, Shard.wsEvent:THREAD_UPDATE-uncached-missing-guild, Shard.wsEvent:THREAD_UPDATE-not-thread
#[tokio::test]
async fn thread_update_cases() {
    let mut w = world();
    let events = w.dispatch(
        "THREAD_UPDATE",
        json!({ "id": "310", "type": 12, "guild_id": "100", "parent_id": "200", "name": "secret" }),
    );
    let (thread, old) = one(&events, |e| match e {
        Event::ThreadUpdate { channel, old_channel } => Some((Arc::clone(channel), old_channel.is_none())),
        _ => None,
    });
    assert!(matches!(*thread, AnyThreadChannel::Private(_)) && old);
    assert_eq!(w.client.thread_guild_id(ChannelId::new(310)), Some(GuildId::new(100)));
    let events = w.dispatch("THREAD_UPDATE", json!({ "id": "311", "type": 11, "guild_id": "999" }));
    assert!(debugs(&events).contains(&("Missing guild 999 in THREAD_UPDATE".to_string(), None)));
    assert!(quiet(&events));
    let events = w.dispatch("THREAD_UPDATE", json!({ "id": "200", "type": 0, "guild_id": "100" }));
    assert!(warns(&events).contains(&("Unexpected THREAD_UPDATE for channel 200 with type 0".to_string(), None)));
    assert!(quiet(&events));
}

// parity: dispatch:THREAD_DELETE, Shard.wsEvent:THREAD_DELETE-map, Shard.wsEvent:THREAD_DELETE-event, Shard.wsEvent:THREAD_DELETE-missing-guild, Shard.wsEvent:THREAD_DELETE-uncached
#[tokio::test]
async fn thread_delete() {
    let mut w = world();
    let events = w.feed(fixture("THREAD_DELETE"));
    let thread = one(&events, |e| match e {
        Event::ThreadDelete { channel } => Some(Arc::clone(channel)),
        _ => None,
    });
    assert_eq!(thread.thread().name, "thread");
    assert!(!w.guild().threads.has(&ChannelId::new(300)));
    assert_eq!(w.client.thread_guild_id(ChannelId::new(300)), None);
    assert!(quiet(
        &w.dispatch("THREAD_DELETE", json!({ "id": "300", "guild_id": "100" }))
    ));
    w.client
        .inner
        .thread_guild_map
        .insert(ChannelId::new(9), GuildId::new(999));
    let events = w.dispatch("THREAD_DELETE", json!({ "id": "9", "guild_id": "999" }));
    assert!(debugs(&events).contains(&("Missing guild 999 in THREAD_DELETE".to_string(), None)));
    assert_eq!(
        w.client.thread_guild_id(ChannelId::new(9)),
        None,
        "unmapped without guild"
    );
}

// parity: dispatch:THREAD_LIST_SYNC, Shard.wsEvent:THREAD_LIST_SYNC-deleted-all, Shard.wsEvent:THREAD_LIST_SYNC-active, Shard.wsEvent:THREAD_LIST_SYNC-members, Shard.wsEvent:THREAD_LIST_SYNC-event, Shard.wsEvent:THREAD_LIST_SYNC-deleted-placeholder
#[tokio::test]
async fn thread_list_sync() {
    let mut w = world();
    w.channel(301)
        .as_thread()
        .unwrap()
        .members
        .add_raw(&json!({ "id": "301", "user_id": "1", "flags": 0 }), &w.client, false)
        .unwrap();
    let events = w.feed(fixture("THREAD_LIST_SYNC"));
    let (deleted, active, members) = one(&events, |e| match e {
        Event::ThreadListSync {
            deleted_threads,
            active_threads,
            joined_threads_member,
            ..
        } => Some((
            deleted_threads.clone(),
            active_threads.clone(),
            joined_threads_member.clone(),
        )),
        _ => None,
    });
    assert_eq!(deleted.len(), 1);
    assert!(matches!(&deleted[0], PossiblyUncached::Cached(t) if t.key().get() == 300));
    assert_eq!(w.client.thread_guild_id(ChannelId::new(300)), None);
    assert_eq!(active[0].thread().name, "Synced");
    assert_eq!(w.client.thread_guild_id(ChannelId::new(301)), Some(GuildId::new(100)));
    assert_eq!(members[0].flags.map(|f| f.bits()), Some(2));
    assert_eq!(
        w.channel(301).as_thread().unwrap().members.len(),
        1,
        "updated by user id, not added again"
    );
    let _ = UserId::new(1);
}

// parity: Shard.wsEvent:THREAD_LIST_SYNC-deleted-channels, Shard.wsEvent:THREAD_LIST_SYNC-missing-guild
#[tokio::test]
async fn thread_list_sync_of_some_channels() {
    let mut w = world();
    // Only the threads of channel 200 are synced: 300 is gone, 301 (in the forum) stays.
    let events = w.dispatch(
        "THREAD_LIST_SYNC",
        json!({ "guild_id": "100", "channel_ids": ["200"], "threads": [], "members": [] }),
    );
    let deleted = one(&events, |e| match e {
        Event::ThreadListSync { deleted_threads, .. } => {
            Some(deleted_threads.iter().map(|t| t.id().get()).collect::<Vec<_>>())
        }
        _ => None,
    });
    assert_eq!(deleted, vec![300]);
    assert!(w.guild().threads.has(&ChannelId::new(301)));
    let events = w.dispatch(
        "THREAD_LIST_SYNC",
        json!({ "guild_id": "999", "threads": [], "members": [] }),
    );
    assert!(debugs(&events).contains(&("Missing guild 999 in THREAD_LIST_SYNC".to_string(), None)));
}

// parity: dispatch:THREAD_MEMBER_UPDATE, Shard.wsEvent:THREAD_MEMBER_UPDATE-ids, Shard.wsEvent:THREAD_MEMBER_UPDATE-old, Shard.wsEvent:THREAD_MEMBER_UPDATE-event, Shard.wsEvent:THREAD_MEMBER_UPDATE-uncached
#[tokio::test]
async fn thread_member_update() {
    let mut w = world();
    let events = w.feed(fixture("THREAD_MEMBER_UPDATE"));
    let (thread, member, old) = one(&events, |e| match e {
        Event::ThreadMemberUpdate {
            channel,
            member,
            old_member,
        } => Some((channel.key(), Arc::clone(member), *old_member)),
        _ => None,
    });
    assert_eq!(
        (thread.get(), member.id.get(), member.thread_id.map(|t| t.get())),
        (300, 1, Some(300))
    );
    assert_eq!(member.flags.map(|f| f.bits()), Some(8));
    assert!(old.is_none());
    let mut again = fixture("THREAD_MEMBER_UPDATE");
    again["d"]["flags"] = json!(2);
    let events = w.feed(again);
    let old = one(&events, |e| match e {
        Event::ThreadMemberUpdate { old_member, .. } => Some(*old_member),
        _ => None,
    });
    assert_eq!(old.unwrap().flags.map(|f| f.bits()), Some(8));
    let events = w.dispatch("THREAD_MEMBER_UPDATE", json!({ "id": "999", "user_id": "1" }));
    assert!(debugs(&events).contains(&("Missing channel 999 in THREAD_MEMBER_UPDATE".to_string(), None)));
}

// parity: dispatch:THREAD_MEMBERS_UPDATE, Shard.wsEvent:THREAD_MEMBERS_UPDATE-thread, Shard.wsEvent:THREAD_MEMBERS_UPDATE-added, Shard.wsEvent:THREAD_MEMBERS_UPDATE-added-presence, Shard.wsEvent:THREAD_MEMBERS_UPDATE-added-member, Shard.wsEvent:THREAD_MEMBERS_UPDATE-removed, Shard.wsEvent:THREAD_MEMBERS_UPDATE-event
#[tokio::test]
async fn thread_members_update() {
    let mut w = world();
    let members = w.channel(300).as_thread().unwrap().members.clone();
    members
        .add_raw(&json!({ "id": "300", "user_id": "11" }), &w.client, false)
        .unwrap();
    let events = w.feed(fixture("THREAD_MEMBERS_UPDATE"));
    let (thread, added, removed) = one(&events, |e| match e {
        Event::ThreadMembersUpdate {
            channel,
            added_members,
            removed_members,
        } => Some((Arc::clone(channel), added_members.clone(), removed_members.clone())),
        _ => None,
    });
    assert_eq!(thread.thread().member_count, Some(3));
    assert_eq!(added.len(), 1);
    assert_eq!(
        (added[0].id.get(), added[0].thread_id.map(|t| t.get())),
        (10, Some(300))
    );
    assert!(members.has(&UserId::new(10)));
    let alice = w.guild().members.get(&UserId::new(10)).unwrap();
    assert_eq!(alice.nick.as_deref(), Some("Al"));
    assert_eq!(alice.status.as_ref().map(|s| s.as_str()), Some("online"));
    assert_eq!(
        removed
            .iter()
            .map(|m| (m.id().get(), m.cached().is_some()))
            .collect::<Vec<_>>(),
        vec![(11, true), (13, false)]
    );
    assert!(!members.has(&UserId::new(11)));
}

// parity: Shard.wsEvent:THREAD_MEMBERS_UPDATE-uncached, Shard.wsEvent:THREAD_MEMBERS_UPDATE-added-no-member
#[tokio::test]
async fn thread_members_update_cases() {
    let mut w = world();
    let events = w.dispatch("THREAD_MEMBERS_UPDATE", json!({ "id": "300", "guild_id": "100", "member_count": 1, "added_members": [{ "id": "300", "user_id": "13" }] }));
    let (added, removed) = one(&events, |e| match e {
        Event::ThreadMembersUpdate {
            added_members,
            removed_members,
            ..
        } => Some((added_members.len(), removed_members.len())),
        _ => None,
    });
    assert_eq!((added, removed), (1, 0));
    let events = w.dispatch("THREAD_MEMBERS_UPDATE", json!({ "id": "999", "guild_id": "100" }));
    assert!(debugs(&events).contains(&("Missing channel 999 in THREAD_MEMBERS_UPDATE".to_string(), None)));
}
