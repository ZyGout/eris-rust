//! CHANNEL_*, voice channel data, CHANNEL_INFO and WEBHOOKS_UPDATE.

use std::sync::Arc;

use serde_json::{Value, json};

use super::world::*;
use crate::events::{Event, PossiblyUncached};
use crate::gateway::test_support::*;
use crate::id::{ChannelId, GuildId, UserId};
use crate::structures::channel::AnyChannel;
use crate::util::collection::ToJson;

// parity: dispatch:CHANNEL_CREATE, Shard.wsEvent:CHANNEL_CREATE-guild
#[tokio::test]
async fn channel_create() {
    let mut w = world();
    let events = w.feed(fixture("CHANNEL_CREATE"));
    let channel = one(&events, |e| match e {
        Event::ChannelCreate { channel } => Some(Arc::clone(channel)),
        _ => None,
    });
    let AnyChannel::Text(text) = &*channel else {
        panic!("a text channel")
    };
    assert_eq!(text.name, "new-text");
    assert_eq!(text.topic.as_deref(), Some("hello"));
    assert_eq!(text.rate_limit_per_user, Some(5));
    assert_eq!(text.parent_id, Some(ChannelId::new(204)));
    assert!(w.guild().channels.has(&ChannelId::new(206)));
    assert_eq!(w.client.channel_guild_id(ChannelId::new(206)), Some(GuildId::new(100)));
}

// parity: Shard.wsEvent:CHANNEL_CREATE-missing-guild, Shard.wsEvent:CHANNEL_CREATE-no-guild
#[tokio::test]
async fn channel_create_outside_the_cache() {
    let mut w = world();
    let events = w.dispatch(
        "CHANNEL_CREATE",
        json!({ "id": "7", "type": 0, "guild_id": "999", "name": "x" }),
    );
    assert!(debugs(&events).contains(&(
        "Received CHANNEL_CREATE for channel in missing guild 999".to_string(),
        None
    )));
    assert!(quiet(&events));
    let packet = json!({ "op": 0, "t": "CHANNEL_CREATE", "d": { "id": "8", "type": 1 } });
    let events = w.feed(packet.clone());
    assert!(warns(&events).contains(&(
        format!(
            "Unhandled CHANNEL_CREATE type: {}",
            serde_json::to_string_pretty(&packet).unwrap()
        ),
        None
    )));
    assert!(quiet(&events));
}

// parity: dispatch:CHANNEL_UPDATE, Shard.wsEvent:CHANNEL_UPDATE-old, Shard.wsEvent:CHANNEL_UPDATE-same-type, Shard.wsEvent:CHANNEL_UPDATE-event
#[tokio::test]
async fn channel_update() {
    let mut w = world();
    let events = w.feed(fixture("CHANNEL_UPDATE"));
    let (channel, old) = one(&events, |e| match e {
        Event::ChannelUpdate { channel, old_channel } => Some((Arc::clone(channel), old_channel.clone())),
        _ => None,
    });
    let AnyChannel::Text(text) = &*channel else {
        panic!("text")
    };
    assert_eq!(
        (text.name.as_str(), text.topic.as_deref(), text.nsfw, text.position),
        ("general-renamed", Some("new topic"), Some(true), Some(3))
    );
    assert_eq!(text.messages.len(), 2, "updated in place, the messages stay");
    let old = old.unwrap();
    assert_eq!(
        (old.name.as_str(), old.topic.as_deref(), old.nsfw, old.position),
        ("general", Some("chat"), Some(false), Some(0))
    );
    assert_eq!(old.kind.value(), 0);
    assert_eq!(old.rate_limit_per_user, Some(0));
    assert!(
        old.bitrate.is_none()
            && old.user_limit.is_none()
            && old.rtc_region.is_none()
            && old.video_quality_mode.is_none()
    );
    assert!(old.available_tags.is_none() && old.default_forum_layout.is_none() && old.default_reaction_emoji.is_none());
    assert!(old.default_sort_order.is_none() && old.default_thread_rate_limit_per_user.is_none());
    assert!(old.default_auto_archive_duration.is_none() && old.parent_id.is_none());
    // The fields of the other kinds.
    let events = w.dispatch(
        "CHANNEL_UPDATE",
        json!({ "id": "201", "type": 2, "guild_id": "100", "name": "Voice 2", "bitrate": 96000 }),
    );
    let old = one(&events, |e| match e {
        Event::ChannelUpdate { old_channel, .. } => old_channel.clone(),
        _ => None,
    });
    assert_eq!((old.bitrate, old.user_limit), (Some(64000), Some(0)));
    let events = w.dispatch(
        "CHANNEL_UPDATE",
        json!({ "id": "203", "type": 15, "guild_id": "100", "name": "Forum 2" }),
    );
    let old = one(&events, |e| match e {
        Event::ChannelUpdate { old_channel, .. } => old_channel.clone(),
        _ => None,
    });
    assert_eq!(old.available_tags.map(|t| t.len()), Some(0));
    assert!(old.default_forum_layout.is_some());
    assert!(
        quiet(&w.dispatch("CHANNEL_UPDATE", json!({ "id": "999", "type": 0 }))),
        "uncached"
    );
}

// parity: Shard.wsEvent:CHANNEL_UPDATE-uncached, Shard.wsEvent:CHANNEL_UPDATE-type-change, Shard.wsEvent:CHANNEL_UPDATE-type-change-missing-guild, Shard.wsEvent:CHANNEL_UPDATE-type-change-other, Shard.wsEvent:CHANNEL_UPDATE-not-guild
#[tokio::test]
async fn channel_update_of_another_type() {
    let mut w = world();
    let events = w.dispatch(
        "CHANNEL_UPDATE",
        json!({ "id": "200", "type": 5, "guild_id": "100", "name": "now-news" }),
    );
    assert!(debugs(&events).contains(&("Channel 200 changed from type 0 to 5".to_string(), None)));
    let channel = one(&events, |e| match e {
        Event::ChannelUpdate { channel, .. } => Some(Arc::clone(channel)),
        _ => None,
    });
    assert!(matches!(*channel, AnyChannel::News(_)));
    assert!(matches!(w.channel(200), AnyChannel::News(_)), "replaced in the guild");
    // Unknown guild: nothing.
    w.client
        .inner
        .channel_guild_map
        .insert(ChannelId::new(201), GuildId::new(100));
    let events = w.dispatch(
        "CHANNEL_UPDATE",
        json!({ "id": "201", "type": 13, "guild_id": "999", "name": "x" }),
    );
    assert!(debugs(&events).contains(&(
        "Received CHANNEL_UPDATE for channel in missing guild 999".to_string(),
        None
    )));
    assert!(!events.iter().any(|e| matches!(**e, Event::ChannelUpdate { .. })));
    // A DM channel: not a guild channel (Eris throws a ReferenceError), updated in place.
    let events = w.dispatch(
        "CHANNEL_UPDATE",
        json!({ "id": "400", "type": 1, "last_pin_timestamp": "2024-01-01T00:00:00Z" }),
    );
    assert!(warns(&events).contains(&(
        "Unexpected CHANNEL_UPDATE for channel 400 with type 1".to_string(),
        None
    )));
    let old = one(&events, |e| match e {
        Event::ChannelUpdate { old_channel, .. } => Some(old_channel.is_none()),
        _ => None,
    });
    assert!(old);
    assert_eq!(w.channel(400).last_pin_timestamp(), Some(1_704_067_200_000));
    // A DM that changes type: neither in a guild nor a DM anymore.
    let packet = json!({ "op": 0, "t": "CHANNEL_UPDATE", "d": { "id": "400", "type": 3 } });
    let events = w.feed(packet.clone());
    assert!(debugs(&events).contains(&("Channel 400 changed from type 1 to 3".to_string(), None)));
    assert!(
        !warns(&events).iter().any(|(m, _)| m.starts_with("Unhandled")),
        "the DM is replaced"
    );
    assert!(
        !w.client.dm_channels().has(&ChannelId::new(400)),
        "a group is not a DM channel"
    );
}

// parity: dispatch:CHANNEL_DELETE, Shard.wsEvent:CHANNEL_DELETE-guild-map, Shard.wsEvent:CHANNEL_DELETE-voice-members, Shard.wsEvent:CHANNEL_DELETE-event
#[tokio::test]
async fn channel_delete() {
    let mut w = world();
    let events = w.feed(fixture("CHANNEL_DELETE"));
    let names: Vec<String> = events
        .iter()
        .filter_map(|e| match &**e {
            Event::VoiceChannelLeave { member, old_channel } => {
                Some(format!("leave {} {}", member.id, old_channel.id()))
            }
            Event::ChannelDelete { channel } => Some(format!("delete {}", channel.id())),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["leave 11 201", "delete 201"]);
    assert!(!w.guild().channels.has(&ChannelId::new(201)));
    assert_eq!(w.client.channel_guild_id(ChannelId::new(201)), None);
}

// parity: Shard.wsEvent:CHANNEL_DELETE-dm, Shard.wsEvent:CHANNEL_DELETE-missing-guild, Shard.wsEvent:CHANNEL_DELETE-uncached-channel, Shard.wsEvent:CHANNEL_DELETE-other
#[tokio::test]
async fn channel_delete_cases() {
    let mut w = world();
    let events = w.dispatch("CHANNEL_DELETE", json!({ "id": "400", "type": 1 }));
    let channel = one(&events, |e| match e {
        Event::ChannelDelete { channel } => Some(Arc::clone(channel)),
        _ => None,
    });
    assert!(matches!(*channel, AnyChannel::Dm(_)));
    assert!(!w.client.dm_channels().has(&ChannelId::new(400)));
    assert_eq!(w.client.dm_channel_id(UserId::new(12)), None);
    assert!(
        quiet(&w.dispatch("CHANNEL_DELETE", json!({ "id": "400" }))),
        "uncached DM"
    );
    w.client
        .inner
        .channel_guild_map
        .insert(ChannelId::new(7), GuildId::new(999));
    let events = w.dispatch("CHANNEL_DELETE", json!({ "id": "7", "type": 0, "guild_id": "999" }));
    assert!(debugs(&events).contains(&("Missing guild 999 in CHANNEL_DELETE".to_string(), None)));
    assert_eq!(
        w.client.channel_guild_id(ChannelId::new(7)),
        None,
        "unmapped even without guild"
    );
    assert!(quiet(&w.dispatch(
        "CHANNEL_DELETE",
        json!({ "id": "8", "type": 0, "guild_id": "100" })
    )));
    let packet = json!({ "op": 0, "t": "CHANNEL_DELETE", "d": { "id": "9", "type": 3 } });
    let events = w.feed(packet.clone());
    assert!(warns(&events).contains(&(
        format!(
            "Unhandled CHANNEL_DELETE type: {}",
            serde_json::to_string_pretty(&packet).unwrap()
        ),
        None
    )));
    // Only shard 0 handles DMs.
    let other = crate::gateway::Shard::new(1, &w.client);
    w.client.dm_channels().add(
        crate::structures::dm_channel::DmChannel::new(&json!({ "id": "401", "type": 1, "recipients": [] }), &w.client),
        false,
    );
    other
        .ws_event(json!({ "t": "CHANNEL_DELETE", "d": { "id": "401", "type": 1 } }))
        .unwrap();
    assert!(w.client.dm_channels().has(&ChannelId::new(401)));
}

// parity: dispatch:CHANNEL_PINS_UPDATE, Shard.wsEvent:CHANNEL_PINS_UPDATE-timestamp, Shard.wsEvent:CHANNEL_PINS_UPDATE-event, Shard.wsEvent:CHANNEL_PINS_UPDATE-no-pins, Shard.wsEvent:CHANNEL_PINS_UPDATE-uncached
#[tokio::test]
async fn channel_pins_update() {
    let mut w = world();
    let events = w.feed(fixture("CHANNEL_PINS_UPDATE"));
    let (channel, timestamp, old) = one(&events, |e| match e {
        Event::ChannelPinUpdate {
            channel,
            timestamp,
            old_timestamp,
        } => Some((channel.id(), *timestamp, *old_timestamp)),
        _ => None,
    });
    assert_eq!((channel.get(), timestamp, old), (200, Some(1_717_243_200_000), None));
    assert_eq!(w.channel(200).last_pin_timestamp(), Some(1_717_243_200_000));
    let events = w.dispatch(
        "CHANNEL_PINS_UPDATE",
        json!({ "channel_id": "200", "last_pin_timestamp": null }),
    );
    let (timestamp, old) = one(&events, |e| match e {
        Event::ChannelPinUpdate {
            timestamp,
            old_timestamp,
            ..
        } => Some((*timestamp, *old_timestamp)),
        _ => None,
    });
    assert_eq!((timestamp, old), (None, Some(1_717_243_200_000)));
    let events = w.dispatch("CHANNEL_PINS_UPDATE", json!({ "channel_id": "999" }));
    assert!(debugs(&events).contains(&("CHANNEL_PINS_UPDATE target channel 999 not found".to_string(), None)));
    // Voice and stage channels have a text chat: Eris sets lastPinTimestamp on them too, and
    // gives it back as the old timestamp of the next update.
    for id in ["201", "202"] {
        assert!(
            w.channel(id.parse::<u64>().unwrap())
                .to_json()
                .get("lastPinTimestamp")
                .is_none()
        );
        w.dispatch(
            "CHANNEL_PINS_UPDATE",
            json!({ "channel_id": id, "last_pin_timestamp": "2024-06-01T12:00:00.000Z" }),
        );
        let events = w.dispatch(
            "CHANNEL_PINS_UPDATE",
            json!({ "channel_id": id, "last_pin_timestamp": null }),
        );
        let old = one(&events, |e| match e {
            Event::ChannelPinUpdate { old_timestamp, .. } => Some(*old_timestamp),
            _ => None,
        });
        assert_eq!(old, Some(1_717_243_200_000));
        assert_eq!(
            w.channel(id.parse::<u64>().unwrap()).to_json()["lastPinTimestamp"],
            Value::Null
        );
    }
}

// parity: dispatch:VOICE_CHANNEL_STATUS_UPDATE, Shard.wsEvent:VOICE_CHANNEL_STATUS_UPDATE-event, Shard.wsEvent:VOICE_CHANNEL_STATUS_UPDATE-uncached
#[tokio::test]
async fn voice_channel_status_update() {
    let mut w = world();
    let events = w.feed(fixture("VOICE_CHANNEL_STATUS_UPDATE"));
    let (channel, old) = one(&events, |e| match e {
        Event::VoiceChannelStatusUpdate { channel, old_channel } => Some((Arc::clone(channel), old_channel.clone())),
        _ => None,
    });
    assert_eq!(channel.voice_status().as_deref(), Some("Playing games"));
    assert_eq!(old.status, None);
    assert_eq!(w.channel(201).voice_status().as_deref(), Some("Playing games"));
    assert!(quiet(&w.dispatch(
        "VOICE_CHANNEL_STATUS_UPDATE",
        json!({ "id": "999", "status": "x" })
    )));
}

// parity: dispatch:VOICE_CHANNEL_START_TIME_UPDATE, Shard.wsEvent:VOICE_CHANNEL_START_TIME_UPDATE-event, Shard.wsEvent:VOICE_CHANNEL_START_TIME_UPDATE-uncached
#[tokio::test]
async fn voice_channel_start_time_update() {
    let mut w = world();
    let events = w.feed(fixture("VOICE_CHANNEL_START_TIME_UPDATE"));
    let (channel, old) = one(&events, |e| match e {
        Event::VoiceChannelStartTimeUpdate { channel, old_channel } => Some((Arc::clone(channel), *old_channel)),
        _ => None,
    });
    assert_eq!(channel.voice_start_time(), Some(1_717_243_200_000));
    assert_eq!(old.voice_start_time, None);
    let events = w.dispatch("VOICE_CHANNEL_START_TIME_UPDATE", json!({ "id": "201" }));
    let (channel, old) = one(&events, |e| match e {
        Event::VoiceChannelStartTimeUpdate { channel, old_channel } => {
            Some((channel.voice_start_time(), old_channel.voice_start_time))
        }
        _ => None,
    });
    assert_eq!((channel, old), (None, Some(1_717_243_200_000)), "absent becomes null");
    assert!(quiet(
        &w.dispatch("VOICE_CHANNEL_START_TIME_UPDATE", json!({ "id": "999" }))
    ));
}

// parity: dispatch:VOICE_CHANNEL_EFFECT_SEND, Shard.wsEvent:VOICE_CHANNEL_EFFECT_SEND-event
#[tokio::test]
async fn voice_channel_effect_send() {
    let mut w = world();
    let events = w.feed(fixture("VOICE_CHANNEL_EFFECT_SEND"));
    let effect = one(&events, |e| match e {
        Event::VoiceChannelEffectSend { effect } => Some(effect.clone()),
        _ => None,
    });
    assert!(matches!(effect.channel, PossiblyUncached::Cached(c) if c.id().get() == 201));
    assert!(matches!(effect.guild, PossiblyUncached::Cached(g) if g.id.get() == 100));
    assert!(matches!(effect.user, PossiblyUncached::Cached(u) if u.id.get() == 11));
    assert_eq!(effect.emoji.unwrap().name.as_deref(), Some("🎉"));
    assert_eq!(
        (effect.animation_type.map(|a| a.value()), effect.animation_id),
        (Some(1), Some(5))
    );
    assert_eq!(
        (effect.sound_id.map(|s| s.get()), effect.sound_volume),
        (Some(700), Some(0.6))
    );
    let events = w.dispatch(
        "VOICE_CHANNEL_EFFECT_SEND",
        json!({ "channel_id": "9", "guild_id": "8", "user_id": "7" }),
    );
    let effect = one(&events, |e| match e {
        Event::VoiceChannelEffectSend { effect } => Some(effect.clone()),
        _ => None,
    });
    assert_eq!(
        (
            effect.channel.id().get(),
            effect.guild.id().get(),
            effect.user.id().get()
        ),
        (9, 8, 7)
    );
    assert!(effect.emoji.is_none() && effect.sound_id.is_none());
}

// parity: dispatch:CHANNEL_INFO, Shard.wsEvent:CHANNEL_INFO-entries, Shard.wsEvent:CHANNEL_INFO-cache, Shard.wsEvent:CHANNEL_INFO-event, Shard.wsEvent:CHANNEL_INFO-requests
#[tokio::test]
async fn channel_info() {
    let mut w = world();
    let (tx, rx) = tokio::sync::oneshot::channel();
    w.shard.inner.state.lock().unwrap().request_channel_info.insert(
        GuildId::new(100),
        vec![crate::gateway::shard::PendingChannelInfo {
            tx: Some(tx),
            timer: None,
        }],
    );
    let events = w.feed(fixture("CHANNEL_INFO"));
    let (guild, channels) = one(&events, |e| match e {
        Event::ChannelInfo { guild, channels } => Some((guild.id().get(), channels.clone())),
        _ => None,
    });
    assert_eq!(guild, 100);
    assert_eq!(channels.len(), 3);
    assert_eq!(
        (channels[0].status.clone(), channels[0].voice_start_time),
        (Some(Some("Chilling".into())), Some(Some(1_717_243_200_000)))
    );
    assert_eq!(
        (channels[1].status.clone(), channels[1].voice_start_time),
        (Some(None), Some(None))
    );
    assert_eq!(
        (channels[2].status.clone(), channels[2].voice_start_time),
        (Some(Some("gone".into())), None)
    );
    assert_eq!(w.channel(201).voice_status().as_deref(), Some("Chilling"));
    assert_eq!(w.channel(201).voice_start_time(), Some(1_717_243_200_000));
    // Received as null, so assigned: the JSON form writes null, as Eris's.
    let nulls = w.channel(channels[1].id.get()).to_json();
    assert_eq!(
        (nulls.get("status"), nulls.get("voiceStartTime")),
        (Some(&Value::Null), Some(&Value::Null))
    );
    assert_eq!(rx.await.unwrap(), channels);
    assert!(w.shard.request_channel_info_promise().is_empty());
}

// parity: dispatch:WEBHOOKS_UPDATE, Shard.wsEvent:WEBHOOKS_UPDATE-event
#[tokio::test]
async fn webhooks_update() {
    let mut w = world();
    let events = w.feed(fixture("WEBHOOKS_UPDATE"));
    let data = one(&events, |e| match e {
        Event::WebhooksUpdate { data } => Some(*data),
        _ => None,
    });
    assert_eq!(
        (data.channel_id.map(|c| c.get()), data.guild_id.map(|g| g.get())),
        (Some(200), Some(100))
    );
}
