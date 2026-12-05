//! Tests of the channel structures (Channel and its subclasses).

use std::sync::Arc;

use serde_json::{Value, json};

use crate::client::{Client, ClientOptions};
use crate::constants::{
    ChannelFlags, ChannelType, ForumLayoutType, Permissions, SortOrderType, ThreadSearchTagSetting, VideoQualityMode,
};
use crate::events::Event;
use crate::id::{ChannelId, GuildId, MessageId, UserId};
use crate::structures::channel::{AnyChannel, AnyThreadChannel, Channel};
use crate::structures::dm_channel::DmChannel;
use crate::structures::forum_channel::ForumChannel;
use crate::structures::group_channel::GroupChannel;
use crate::structures::guild::Guild;
use crate::structures::guild_channel::GuildChannel;
use crate::structures::guild_textable_channel::GuildTextableChannel;
use crate::structures::media_channel::MediaChannel;
use crate::structures::news_channel::NewsChannel;
use crate::structures::text_channel::TextChannel;
use crate::structures::thread_channel::ThreadChannel;
use crate::structures::voice_channel::VoiceChannel;
use crate::test_util::client;
use crate::types::channel::AutoArchiveDuration;
use crate::util::collection::ToJson;

const GUILD: &str = "100";

fn guild_data() -> Value {
    json!({
        "id": GUILD, "name": "Guild", "owner_id": "1",
        "roles": [
            { "id": GUILD, "name": "@everyone", "permissions": "1024", "position": 0 },
            { "id": "200", "name": "mod", "permissions": "8192", "position": 1 },
            { "id": "201", "name": "admin", "permissions": "8", "position": 2 },
            { "id": "202", "name": "talk", "permissions": "2048", "position": 3 }
        ],
        "channels": [
            { "id": "10", "type": 0, "name": "general", "position": 0, "permission_overwrites": [
                { "id": GUILD, "type": 0, "allow": "0", "deny": "1024" },
                { "id": "200", "type": 0, "allow": "1024", "deny": "0" },
                { "id": "202", "type": 0, "allow": "2048", "deny": "8192" },
                { "id": "3", "type": 1, "allow": "0", "deny": "2048" }
            ] },
            { "id": "11", "type": 4, "name": "category", "position": 1 },
            { "id": "12", "type": 2, "name": "voice", "parent_id": "11", "bitrate": 64000 },
            { "id": "13", "type": 15, "name": "forum", "parent_id": "11" }
        ],
        "threads": [
            { "id": "20", "type": 11, "name": "thread", "parent_id": "10", "owner_id": "2" },
            { "id": "21", "type": 11, "name": "post", "parent_id": "13", "owner_id": "2" },
            { "id": "22", "type": 12, "name": "orphan", "parent_id": "99", "owner_id": "2" }
        ],
        "members": [
            { "user": { "id": "1", "username": "owner", "discriminator": "0" }, "roles": [] },
            { "user": { "id": "2", "username": "plain", "discriminator": "0" }, "roles": [] },
            { "user": { "id": "3", "username": "both", "discriminator": "0" }, "roles": ["200", "202"] },
            { "user": { "id": "4", "username": "admin", "discriminator": "0" }, "roles": ["201"] }
        ]
    })
}

fn setup() -> (Client, Arc<Guild>) {
    let c = client();
    let g = c.guilds().add_raw(&guild_data(), &c, false).unwrap();
    (c, g)
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::Warn { message, .. } = &*e {
            out.push(message.clone());
        }
    }
    out
}

// parity: Channel.static:from:known-types, Channel.static:from:directory-hub
#[test]
fn from_builds_the_class_of_each_type() {
    let c = client();
    let kind = |t: u64| {
        AnyChannel::from_payload(
            &json!({ "id": "1", "type": t, "guild_id": GUILD, "recipients": [] }),
            &c,
        )
    };
    assert!(matches!(kind(0), AnyChannel::Text(_)));
    assert!(matches!(kind(1), AnyChannel::Dm(_)));
    assert!(matches!(kind(2), AnyChannel::Voice(_)));
    assert!(matches!(kind(3), AnyChannel::Group(_)));
    assert!(matches!(kind(4), AnyChannel::Category(_)));
    assert!(matches!(kind(5), AnyChannel::News(_)));
    assert!(matches!(kind(10), AnyChannel::NewsThread(_)));
    assert!(matches!(kind(11), AnyChannel::PublicThread(_)));
    assert!(matches!(kind(12), AnyChannel::PrivateThread(_)));
    assert!(matches!(kind(13), AnyChannel::Stage(_)));
    assert!(matches!(kind(15), AnyChannel::Forum(_)));
    assert!(matches!(kind(16), AnyChannel::Media(_)));
    assert!(matches!(kind(14), AnyChannel::Guild(_)));
    assert!(matches!(kind(20), AnyChannel::Guild(_)));
}

// parity: Channel.static:from:unknown-guild-text, Channel.static:from:unknown-guild, Channel.static:from:unknown-other
#[test]
fn from_falls_back_and_warns_on_unknown_types() {
    let c = client();
    let mut rx = c.subscribe();
    let text = AnyChannel::from_payload(
        &json!({ "id": "1", "type": 99, "guild_id": GUILD, "last_message_id": null }),
        &c,
    );
    assert!(matches!(text, AnyChannel::Text(_)));
    let guild = AnyChannel::from_payload(&json!({ "id": "2", "type": 98, "guild_id": GUILD }), &c);
    assert!(matches!(guild, AnyChannel::Guild(_)));
    let other = AnyChannel::from_payload(&json!({ "id": "3", "type": 97 }), &c);
    assert!(matches!(&other, AnyChannel::Unknown(ch) if ch.kind == ChannelType::Unknown(97)));
    let warnings = drain(&mut rx);
    assert_eq!(warnings.len(), 3);
    assert!(warnings[0].starts_with("Unknown guild text channel type: 99\n{"));
    assert!(warnings[1].starts_with("Unknown guild channel type: 98\n{"));
    assert!(warnings[2].starts_with("Unknown channel type: 97\n{"));
    // Without a numeric type, the warning writes the type as JavaScript does and the JSON form
    // has no type (Eris keeps undefined, which toJSON skips).
    let untyped = AnyChannel::from_payload(&json!({ "id": "4" }), &c);
    let nulled = AnyChannel::from_payload(&json!({ "id": "5", "type": null }), &c);
    let warnings = drain(&mut rx);
    assert!(
        warnings[0].starts_with("Unknown channel type: undefined\n{"),
        "{warnings:?}"
    );
    assert!(warnings[1].starts_with("Unknown channel type: null\n{"), "{warnings:?}");
    assert_eq!(untyped.to_json(), json!({ "id": "4", "createdAt": 1420070400000u64 }));
    assert!(nulled.to_json().get("type").is_none());
}

#[test]
fn threads_from_channel_payloads_warn_on_unknown_types() {
    let c = client();
    let mut rx = c.subscribe();
    let thread = AnyThreadChannel::from_channel_payload(
        &json!({ "id": "1", "type": 99, "guild_id": GUILD, "last_message_id": null }),
        &c,
    );
    assert!(matches!(thread, AnyThreadChannel::Public(_)));
    let known = AnyThreadChannel::from_channel_payload(&json!({ "id": "2", "type": 12, "guild_id": GUILD }), &c);
    assert!(matches!(known, AnyThreadChannel::Private(_)));
    // A known type that is not a thread type: Channel.from builds its class without warning.
    let text = AnyThreadChannel::from_channel_payload(
        &json!({ "id": "4", "type": 0, "guild_id": GUILD, "last_message_id": null }),
        &c,
    );
    assert!(matches!(text, AnyThreadChannel::Public(_)));
    let warnings = drain(&mut rx);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].starts_with("Unknown guild text channel type: 99\n{"));
    // The collection builder (THREAD_LIST_SYNC, REST merges) builds Eris's ThreadChannel silently.
    let _ = AnyThreadChannel::from_payload(&json!({ "id": "3", "type": 99, "guild_id": GUILD }), &c);
    assert!(drain(&mut rx).is_empty());
}

// parity: Channel.constructor:id-type, Channel.get:mention:format, Channel.toJSON:props
#[test]
fn channel_base() {
    let c = client();
    let ch = Channel::new(&json!({ "id": "41771983423143937", "type": 99 }), &c);
    assert_eq!(ch.id, ChannelId::new(41771983423143937));
    assert_eq!(ch.kind, ChannelType::Unknown(99));
    assert_eq!(ch.mention(), "<#41771983423143937>");
    let j = ch.to_json();
    assert_eq!(j["type"], 99);
    assert_eq!(j["id"], "41771983423143937");
}

#[test]
fn every_kind_prints_its_class_name() {
    let c = client();
    let names = [
        (0, "TextChannel"),
        (1, "DMChannel"),
        (2, "VoiceChannel"),
        (3, "GroupChannel"),
        (4, "CategoryChannel"),
        (5, "NewsChannel"),
        (10, "NewsThreadChannel"),
        (11, "PublicThreadChannel"),
        (12, "PrivateThreadChannel"),
        (13, "StageChannel"),
        (14, "GuildChannel"),
        (15, "ForumChannel"),
        (16, "MediaChannel"),
    ];
    for (kind, name) in names {
        let ch = AnyChannel::from_payload(&json!({ "id": "7", "type": kind, "guild_id": GUILD }), &c);
        assert_eq!(ch.to_string(), format!("[{name} 7]"));
    }
    let thread = AnyThreadChannel::from_payload(&json!({ "id": "8", "type": 12, "guild_id": GUILD }), &c);
    assert_eq!(thread.to_string(), "[PrivateThreadChannel 8]");
    let unknown = AnyChannel::from_payload(&json!({ "id": "9", "type": 99 }), &c);
    assert_eq!(unknown.to_string(), "[Channel 9]");
}

#[test]
fn subclasses_implement_the_interfaces_of_their_parents() {
    use crate::structures::channel_rest::{Invitable, Permissionable, Pinnable};
    use crate::structures::news_thread_channel::NewsThreadChannel;
    use crate::structures::private_thread_channel::PrivateThreadChannel;
    use crate::structures::public_thread_channel::PublicThreadChannel;
    use crate::structures::stage_channel::StageChannel;
    // Compiles only when the type implements the traits.
    fn invitable<T: Invitable + Permissionable>() -> &'static str {
        std::any::type_name::<T>()
    }
    fn pinnable<T: Pinnable>() -> &'static str {
        std::any::type_name::<T>()
    }
    // index.d.ts: NewsChannel extends TextChannel, StageChannel extends VoiceChannel,
    // ForumChannel extends MediaChannel, the threads extend ThreadChannel.
    let checked = [
        invitable::<NewsChannel>(),
        pinnable::<NewsChannel>(),
        invitable::<StageChannel>(),
        invitable::<ForumChannel>(),
        pinnable::<NewsThreadChannel>(),
        pinnable::<PublicThreadChannel>(),
        pinnable::<PrivateThreadChannel>(),
    ];
    assert!(checked.iter().all(|name| name.contains("Channel")));
}

#[test]
fn json_forms_write_received_keys_only() {
    let c = client();
    let json_of = |data: Value| AnyChannel::from_payload(&data, &c).to_json();
    // A partial text channel: Eris assigns topic, parentID and permissionOverwrites only when
    // the payload has them.
    let text = json_of(json!({ "id": "1", "type": 0, "guild_id": GUILD, "name": "t" }));
    for key in ["topic", "parentID", "permissionOverwrites", "position", "nsfw"] {
        assert!(text.get(key).is_none(), "{key}");
    }
    assert_eq!(text["lastMessageID"], Value::Null, "always assigned (|| null)");
    let text = json_of(json!({ "id": "1", "type": 0, "guild_id": GUILD, "topic": null, "parent_id": null }));
    assert_eq!(
        (text["topic"].clone(), text["parentID"].clone()),
        (Value::Null, Value::Null)
    );
    // A voice channel keeps a received null rtc_region, status and voice_start_time.
    let voice = json_of(
        json!({ "id": "2", "type": 2, "guild_id": GUILD, "rtc_region": null, "status": null, "voice_start_time": null }),
    );
    for key in ["rtcRegion", "status", "voiceStartTime"] {
        assert_eq!(voice[key], Value::Null, "{key}");
    }
    assert!(voice.get("bitrate").is_none() && voice.get("permissionOverwrites").is_none());
    // A forum channel keeps the null defaults of its payload.
    let forum = json_of(
        json!({ "id": "3", "type": 15, "guild_id": GUILD, "topic": null, "default_reaction_emoji": null,
                                "default_sort_order": null, "default_forum_layout": null }),
    );
    for key in [
        "topic",
        "defaultReactionEmoji",
        "defaultSortOrder",
        "defaultForumLayout",
    ] {
        assert_eq!(forum[key], Value::Null, "{key}");
    }
    // A thread the bot has not joined, without owner: no member and no ownerID.
    let thread = json_of(json!({ "id": "4", "type": 11, "guild_id": GUILD, "parent_id": "10" }));
    assert!(thread.get("member").is_none() && thread.get("ownerID").is_none());
    // DM and group channels copy their keys as received.
    let dm = json_of(json!({ "id": "5", "type": 1 }));
    assert!(dm.get("lastMessageID").is_none());
    let group = json_of(json!({ "id": "6", "type": 3, "icon": null }));
    assert_eq!(group["icon"], Value::Null);
    assert!(group.get("applicationID").is_none() && group.get("managed").is_none());
}

// parity: GuildChannel.constructor:guild-from-cache, GuildChannel.constructor:guild-uncached, GuildChannel.update:partial, GuildChannel.update:parent-null, GuildChannel.toJSON:props
#[test]
fn guild_channel_fields() {
    let (c, g) = setup();
    let cached = g.channels.get(&ChannelId::new(12)).unwrap();
    let gc = cached.as_guild_channel().unwrap();
    assert_eq!(gc.guild().unwrap().id, g.id);
    let mut lone = GuildChannel::new(
        &json!({ "id": "5", "type": 14, "guild_id": "777", "name": "dir", "parent_id": "6", "flags": 2 }),
        &c,
    );
    assert!(lone.guild().is_none());
    assert_eq!(lone.guild_id, GuildId::new(777));
    assert_eq!(
        (lone.name.as_str(), lone.parent_id, lone.flags),
        ("dir", Some(ChannelId::new(6)), Some(ChannelFlags::PINNED))
    );
    lone.update(&json!({ "name": "renamed" }));
    assert_eq!(
        (lone.name.as_str(), lone.parent_id),
        ("renamed", Some(ChannelId::new(6)))
    );
    lone.update(&json!({ "type": 20, "parent_id": null, "flags": 0 }));
    assert_eq!(lone.kind, ChannelType::GuildServerHub);
    assert_eq!(lone.parent_id, None);
    assert_eq!(lone.flags, Some(ChannelFlags::empty()));
    let j = lone.to_json();
    for k in ["flags", "name", "parentID", "type"] {
        assert!(j.get(k).is_some(), "{k}");
    }
}

// parity: GuildChannel.permissionsOf:member-by-id, GuildChannel.permissionsOf:administrator-all, GuildChannel.permissionsOf:everyone-overwrite, GuildChannel.permissionsOf:role-overwrites-aggregated, GuildChannel.permissionsOf:member-overwrite-last, GuildChannel.permissionsOf:returns-permission
#[test]
fn channel_permissions_follow_the_overwrite_order() {
    let (_c, g) = setup();
    let general = g.channels.get(&ChannelId::new(10)).unwrap();
    // @everyone allows 1024 at guild level, the channel denies it to @everyone.
    let plain = general.permissions_of(UserId::new(2)).unwrap();
    assert_eq!(plain.allow, Permissions::empty());
    assert_eq!(plain.deny, Permissions::empty());
    // Member 3: @everyone 1024 + role 200 (8192) + role 202 (2048); channel: @everyone denies
    // 1024, roles allow 1024|2048 and deny 8192, the member overwrite denies 2048.
    let both = general.permissions_of(UserId::new(3)).unwrap();
    assert_eq!(both.allow, Permissions::from_bits_retain(1024));
    let member = g.members.get(&UserId::new(3)).unwrap();
    assert_eq!(general.permissions_of_member(&member).unwrap(), both);
    // A thread as the guild holds it uses its parent's overwrites.
    let thread = g.threads.get(&ChannelId::new(20)).unwrap();
    assert_eq!(thread.permissions_of(UserId::new(3)).unwrap(), both);
    assert_eq!(general.permissions_of(UserId::new(4)).unwrap().allow, Permissions::ALL);
    assert!(general.permissions_of(UserId::new(999)).is_err());
    // A directory channel keeps no overwrites: an error (Eris throws), not the guild's permissions.
    let directory = AnyChannel::from_payload(
        &json!({ "id": "30", "type": 14, "guild_id": GUILD, "name": "dir" }),
        &_c,
    );
    g.channels.add(directory.clone(), false);
    let err = directory.permissions_of(UserId::new(3)).unwrap_err();
    assert!(err.to_string().contains("no permission overwrites"), "{err}");
}

#[test]
fn channel_permissions_keep_bits_without_a_name() {
    // Bit 60 is no Permissions constant: Eris's BigInt keeps it through the overwrites.
    let unnamed = 1u64 << 60;
    let mut data = guild_data();
    data["roles"][0]["permissions"] = json!((unnamed | 1024).to_string());
    let c = client();
    let g = c.guilds().add_raw(&data, &c, false).unwrap();
    let general = g.channels.get(&ChannelId::new(10)).unwrap();
    // The @everyone overwrite denies 1024 only.
    assert_eq!(general.permissions_of(UserId::new(2)).unwrap().allow.bits(), unnamed);
    assert_eq!(
        general.permissions_of(UserId::new(3)).unwrap().allow.bits(),
        unnamed | 1024
    );
}

// parity: GuildChannel.permissionsOf:thread-uses-parent, GuildChannel.permissionsOf:missing-parent
#[test]
fn thread_permissions_use_the_parent() {
    let (c, g) = setup();
    let thread = AnyChannel::from((*g.threads.get(&ChannelId::new(20)).unwrap()).clone());
    let parent = g.channels.get(&ChannelId::new(10)).unwrap();
    assert_eq!(
        thread.permissions_of(UserId::new(3)).unwrap(),
        parent.permissions_of(UserId::new(3)).unwrap()
    );
    let orphan = c.get_channel(ChannelId::new(22)).unwrap();
    // No cached parent: guild-level permissions only (1024 | 8192 | 2048).
    assert_eq!(
        orphan.permissions_of(UserId::new(3)).unwrap().allow.bits(),
        1024 | 8192 | 2048
    );
}

// parity: GuildTextableChannel.constructor:message-cache-limit, GuildTextableChannel.constructor:last-message-default, GuildTextableChannel.update:rate-limit-partial, GuildTextableChannel.toJSON:props
#[test]
fn textable_channel_fields() {
    let c = Client::new(
        "t",
        ClientOptions {
            message_limit: 7,
            ..Default::default()
        },
    )
    .unwrap();
    let mut t = GuildTextableChannel::new(
        &json!({ "id": "1", "type": 0, "guild_id": GUILD, "last_message_id": "55", "rate_limit_per_user": 3 }),
        &c,
        None,
    );
    assert_eq!(t.messages.limit(), Some(7));
    assert_eq!(
        GuildTextableChannel::new(&json!({ "id": "1", "type": 0 }), &c, Some(2))
            .messages
            .limit(),
        Some(2)
    );
    assert_eq!(t.last_message_id, Some(MessageId::new(55)));
    assert_eq!(
        GuildTextableChannel::new(&json!({ "id": "1", "type": 0 }), &c, None).last_message_id,
        None
    );
    assert_eq!(t.rate_limit_per_user, Some(3));
    // Its own JSON form: the message fields come with the guild channel ones.
    let j = t.to_json();
    assert_eq!(
        (j["lastMessageID"].clone(), j["rateLimitPerUser"].clone()),
        (json!("55"), json!(3))
    );
    assert!(j.get("lastPinTimestamp").is_none() && j.get("type").is_some(), "{j}");
    t.update(&json!({ "name": "x" }));
    assert_eq!(t.rate_limit_per_user, Some(3));
    t.update(&json!({ "rate_limit_per_user": 0 }));
    assert_eq!(t.rate_limit_per_user, Some(0));
    let mut out = crate::util::json::JsonOut::new();
    t.json_fields(&mut out, Some(None));
    let j = out.build();
    for k in ["lastMessageID", "lastPinTimestamp", "rateLimitPerUser"] {
        assert!(j.get(k).is_some(), "{k}");
    }
}

fn text_data() -> Value {
    json!({
        "id": "10", "type": 0, "guild_id": GUILD, "name": "general", "position": 2, "nsfw": true, "topic": "hello",
        "default_auto_archive_duration": 1440, "last_pin_timestamp": "2021-01-01T00:00:00+00:00",
        "permission_overwrites": [{ "id": GUILD, "type": 0, "allow": "0", "deny": "1024" }]
    })
}

// parity: TextChannel.constructor:update-on-create, TextChannel.update:position-partial, TextChannel.update:overwrites-replaced, TextChannel.update:nsfw-partial, TextChannel.update:topic-partial, TextChannel.update:default-archive-partial, TextChannel.update:last-pin-always, TextChannel.toJSON:props
#[test]
fn text_channel_fields() {
    let c = client();
    let mut t = TextChannel::new(&text_data(), &c);
    assert_eq!(
        (t.position, t.nsfw, t.topic.as_deref()),
        (Some(2), Some(true), Some("hello"))
    );
    assert_eq!(t.default_auto_archive_duration, Some(AutoArchiveDuration::OneDay));
    assert_eq!(t.last_pin_timestamp, Some(1609459200000));
    assert_eq!(t.permission_overwrites.as_ref().unwrap().len(), 1);
    let before = t.permission_overwrites.clone().unwrap();
    t.update(&json!({ "name": "general" }));
    assert_eq!(
        (t.position, t.nsfw, t.topic.as_deref(), t.default_auto_archive_duration),
        (Some(2), Some(true), Some("hello"), Some(AutoArchiveDuration::OneDay))
    );
    // A payload without last_pin_timestamp clears it, as in Eris.
    assert_eq!(t.last_pin_timestamp, None);
    t.update(&json!({ "position": 5, "nsfw": false, "topic": null, "default_auto_archive_duration": 60, "permission_overwrites": [] }));
    assert_eq!(
        (t.position, t.nsfw, t.topic.clone(), t.default_auto_archive_duration),
        (Some(5), Some(false), None, Some(AutoArchiveDuration::OneHour))
    );
    assert!(t.permission_overwrites.as_ref().unwrap().is_empty());
    assert_eq!(before.len(), 1, "the old collection is replaced, not cleared");
    let j = t.to_json();
    for k in [
        "defaultAutoArchiveDuration",
        "nsfw",
        "permissionOverwrites",
        "position",
        "topic",
        "lastPinTimestamp",
        "name",
    ] {
        assert!(j.get(k).is_some(), "{k}");
    }
}

// parity: NewsChannel.update:same-as-text
#[test]
fn news_channel_is_a_text_channel() {
    let c = client();
    let mut n = NewsChannel::new(&json!({ "id": "1", "type": 5, "guild_id": GUILD, "topic": "news" }), &c);
    n.update(&json!({ "topic": "updated", "nsfw": true }));
    assert_eq!((n.topic.as_deref(), n.nsfw), (Some("updated"), Some(true)));
    assert_eq!(n.to_json()["topic"], "updated");
}

// parity: VoiceChannel.constructor:voice-members, VoiceChannel.update:position-partial, VoiceChannel.update:overwrites-replaced, VoiceChannel.update:nsfw-partial, VoiceChannel.update:bitrate-partial, VoiceChannel.update:user-limit-partial, VoiceChannel.update:rtc-region-partial, VoiceChannel.update:video-quality-partial, VoiceChannel.update:status-partial, VoiceChannel.update:voice-start-time, VoiceChannel.toJSON:props
#[test]
fn voice_channel_fields() {
    let c = client();
    let mut v = VoiceChannel::new(
        &json!({ "id": "1", "type": 2, "guild_id": GUILD, "position": 1, "nsfw": false, "bitrate": 64000, "user_limit": 10,
                 "rtc_region": "rotterdam", "video_quality_mode": 2, "status": "chilling", "voice_start_time": 1700000000,
                 "permission_overwrites": [{ "id": "5", "type": 1, "allow": "1", "deny": "0" }] }),
        &c,
    );
    assert!(v.voice_members.is_empty());
    assert_eq!(
        (v.position, v.nsfw, v.bitrate, v.user_limit),
        (Some(1), Some(false), Some(64000), Some(10))
    );
    assert_eq!(
        (v.rtc_region.as_deref(), v.video_quality_mode, v.status.as_deref()),
        (Some("rotterdam"), Some(VideoQualityMode::Full), Some("chilling"))
    );
    assert_eq!(v.voice_start_time, Some(1_700_000_000_000));
    v.update(&json!({ "name": "x" }));
    assert_eq!(
        (v.bitrate, v.user_limit, v.status.as_deref()),
        (Some(64000), Some(10), Some("chilling"))
    );
    v.update(&json!({ "position": 3, "nsfw": true, "bitrate": 96000, "user_limit": 0, "rtc_region": null, "video_quality_mode": 1,
                      "status": null, "voice_start_time": 0, "permission_overwrites": [] }));
    assert_eq!(
        (v.position, v.nsfw, v.bitrate, v.user_limit),
        (Some(3), Some(true), Some(96000), Some(0))
    );
    assert_eq!(
        (
            v.rtc_region.clone(),
            v.video_quality_mode,
            v.status.clone(),
            v.voice_start_time
        ),
        (None, Some(VideoQualityMode::Auto), None, None)
    );
    assert!(v.permission_overwrites.as_ref().unwrap().is_empty());
    v.update(&json!({ "voice_start_time": null }));
    assert_eq!(v.voice_start_time, None);
    let j = v.to_json();
    for k in [
        "bitrate",
        "nsfw",
        "permissionOverwrites",
        "position",
        "userLimit",
        "videoQualityMode",
        "voiceMembers",
    ] {
        assert!(j.get(k).is_some(), "{k}");
    }
    assert!(j.get("lastPinTimestamp").is_none());
}

// parity: StageChannel.update:same-as-voice, StageChannel.toJSON:same-as-voice
#[test]
fn stage_channel_is_a_voice_channel() {
    let c = client();
    let mut s = crate::structures::stage_channel::StageChannel::new(
        &json!({ "id": "1", "type": 13, "guild_id": GUILD, "bitrate": 64000 }),
        &c,
    );
    s.update(&json!({ "bitrate": 8000, "topic": "ignored" }));
    assert_eq!(s.bitrate, Some(8000));
    let voice = VoiceChannel::new(
        &json!({ "id": "1", "type": 13, "guild_id": GUILD, "bitrate": 8000 }),
        &c,
    );
    let (sj, vj) = (s.to_json(), voice.to_json());
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&sj), keys(&vj));
}

// parity: CategoryChannel.constructor:update-on-create, CategoryChannel.update:position-partial, CategoryChannel.update:overwrites-replaced, CategoryChannel.get:channels:computed, CategoryChannel.get:channels:uncached-guild-empty, CategoryChannel.toJSON:props
#[test]
fn category_channel_fields_and_children() {
    let (c, g) = setup();
    let AnyChannel::Category(cat) = &*g.channels.get(&ChannelId::new(11)).unwrap() else {
        panic!("category")
    };
    let mut ids: Vec<u64> = cat.channels().iter().map(|ch| ch.id().get()).collect();
    ids.sort_unstable();
    assert_eq!(ids, vec![12, 13]);
    assert_eq!(cat.position, Some(1));
    let mut lone = crate::structures::category_channel::CategoryChannel::new(
        &json!({ "id": "50", "type": 4, "guild_id": "999", "position": 4, "permission_overwrites": [{ "id": "1", "type": 0, "allow": "0", "deny": "0" }] }),
        &c,
    );
    assert!(lone.channels().is_empty());
    lone.update(&json!({ "name": "n" }));
    assert_eq!(lone.position, Some(4));
    assert_eq!(lone.permission_overwrites.as_ref().unwrap().len(), 1);
    lone.update(&json!({ "position": 0, "permission_overwrites": [] }));
    assert_eq!(lone.position, Some(0));
    assert!(lone.permission_overwrites.as_ref().unwrap().is_empty());
    let j = lone.to_json();
    assert!(j.get("permissionOverwrites").is_some() && j.get("position").is_some());
}

// parity: MediaChannel.constructor:last-message-default, MediaChannel.update:topic-partial, MediaChannel.update:available-tags-partial, MediaChannel.update:default-archive-partial, MediaChannel.update:default-reaction-partial, MediaChannel.update:default-sort-partial, MediaChannel.update:default-tag-setting-partial, MediaChannel.update:default-thread-slowmode-partial, MediaChannel.update:nsfw-partial, MediaChannel.update:overwrites-replaced, MediaChannel.update:position-partial, MediaChannel.update:slowmode-partial, MediaChannel.toJSON:props
#[test]
fn media_channel_fields() {
    let c = client();
    let data = json!({
        "id": "1", "type": 16, "guild_id": GUILD, "last_message_id": "30", "topic": "rules", "nsfw": false, "position": 2,
        "rate_limit_per_user": 5, "default_auto_archive_duration": 4320, "default_sort_order": 1, "default_tag_setting": "match_all",
        "default_thread_rate_limit_per_user": 10, "default_reaction_emoji": { "emoji_id": null, "emoji_name": "👍" },
        "available_tags": [{ "id": "7", "name": "help", "moderated": false, "emoji_id": null, "emoji_name": "❓" }],
        "permission_overwrites": [{ "id": "1", "type": 0, "allow": "0", "deny": "0" }]
    });
    let mut m = MediaChannel::new(&data, &c);
    assert_eq!(m.last_message_id, Some(ChannelId::new(30)));
    assert_eq!(
        MediaChannel::new(&json!({ "id": "1", "type": 16 }), &c).last_message_id,
        None
    );
    assert_eq!(
        (m.topic.as_deref(), m.nsfw, m.position, m.rate_limit_per_user),
        (Some("rules"), Some(false), Some(2), Some(5))
    );
    assert_eq!(
        (m.default_auto_archive_duration, m.default_sort_order),
        (Some(AutoArchiveDuration::ThreeDays), Some(SortOrderType::CreationDate))
    );
    assert_eq!(m.default_tag_setting, Some(ThreadSearchTagSetting::MatchAll));
    assert_eq!(m.default_thread_rate_limit_per_user, Some(10));
    assert_eq!(
        m.default_reaction_emoji.as_ref().unwrap().emoji_name.as_deref(),
        Some("👍")
    );
    assert_eq!(m.available_tags.as_ref().unwrap()[0].name, "help");
    m.update(&json!({ "name": "x" }));
    assert_eq!((m.topic.as_deref(), m.position), (Some("rules"), Some(2)));
    m.update(&json!({
        "topic": null, "nsfw": true, "position": 0, "rate_limit_per_user": 0, "default_auto_archive_duration": 60,
        "default_sort_order": 0, "default_tag_setting": "match_some", "default_thread_rate_limit_per_user": 0,
        "default_reaction_emoji": null, "available_tags": [], "permission_overwrites": []
    }));
    assert_eq!(
        (m.topic.clone(), m.nsfw, m.position, m.rate_limit_per_user),
        (None, Some(true), Some(0), Some(0))
    );
    assert_eq!(
        (m.default_auto_archive_duration, m.default_sort_order),
        (Some(AutoArchiveDuration::OneHour), Some(SortOrderType::LatestActivity))
    );
    assert_eq!(m.default_tag_setting, Some(ThreadSearchTagSetting::MatchSome));
    assert_eq!(
        (m.default_thread_rate_limit_per_user, m.default_reaction_emoji.clone()),
        (Some(0), None)
    );
    assert!(m.available_tags.as_ref().unwrap().is_empty());
    assert!(m.permission_overwrites.as_ref().unwrap().is_empty());
    let j = m.to_json();
    for k in [
        "availableTags",
        "defaultAutoArchiveDuration",
        "defaultSortOrder",
        "defaultTagSetting",
        "defaultThreadRateLimitPerUser",
        "lastMessageID",
        "nsfw",
        "permissionOverwrites",
        "position",
        "rateLimitPerUser",
    ] {
        assert!(j.get(k).is_some(), "{k}");
    }
}

// parity: MediaChannel.get:threads:computed, ForumChannel.constructor:default-layout-create-only, ForumChannel.toJSON:props
#[test]
fn forum_channel_threads_and_layout() {
    let (c, g) = setup();
    let AnyChannel::Forum(forum) = &*g.channels.get(&ChannelId::new(13)).unwrap() else {
        panic!("forum")
    };
    let threads: Vec<u64> = forum.threads().iter().map(|t| t.thread().id.get()).collect();
    assert_eq!(threads, vec![21]);
    let mut f = ForumChannel::new(
        &json!({ "id": "1", "type": 15, "guild_id": GUILD, "default_forum_layout": 1 }),
        &c,
    );
    assert_eq!(f.default_forum_layout, Some(ForumLayoutType::ListView));
    f.update(&json!({ "default_forum_layout": 2 }));
    assert_eq!(f.default_forum_layout, Some(ForumLayoutType::GalleryView));
    f.update(&json!({ "name": "n" }));
    assert_eq!(f.default_forum_layout, Some(ForumLayoutType::GalleryView));
    assert_eq!(f.to_json()["defaultForumLayout"], 2);
}

fn thread_data() -> Value {
    json!({
        "id": "20", "type": 11, "guild_id": GUILD, "parent_id": "10", "owner_id": "2", "name": "thread", "message_count": 3,
        "member_count": 2, "total_message_sent": 4, "last_pin_timestamp": "2021-01-01T00:00:00+00:00", "applied_tags": ["7"],
        "thread_metadata": { "archived": false, "archive_timestamp": "2021-01-01T00:00:00+00:00", "auto_archive_duration": 1440,
                             "locked": false, "create_timestamp": "2021-01-01T00:00:00+00:00", "invitable": true },
        "member": { "id": "20", "user_id": "2", "join_timestamp": "2021-01-01T00:00:00+00:00", "flags": 1 }
    })
}

// parity: ThreadChannel.constructor:members-cache, ThreadChannel.constructor:owner, ThreadChannel.update:message-count-partial, ThreadChannel.update:member-count-partial, ThreadChannel.update:metadata-replaced, ThreadChannel.update:metadata-create-timestamp, ThreadChannel.update:total-sent-partial, ThreadChannel.update:member-partial, ThreadChannel.update:last-pin-always, ThreadChannel.toJSON:props
#[test]
fn thread_channel_fields() {
    let c = client();
    let mut t = ThreadChannel::new(&thread_data(), &c);
    assert!(t.members.is_empty());
    assert_eq!(t.owner_id, Some(UserId::new(2)));
    assert_eq!(
        (t.message_count, t.member_count, t.total_message_sent),
        (Some(3), Some(2), Some(4))
    );
    let meta = t.thread_metadata.unwrap();
    assert_eq!(
        (
            meta.archived,
            meta.archive_timestamp,
            meta.auto_archive_duration,
            meta.locked
        ),
        (false, Some(1609459200000), AutoArchiveDuration::OneDay, false)
    );
    assert_eq!(meta.create_timestamp, Some(Some(1609459200000)));
    assert_eq!(t.member.as_ref().map(|m| m.id), Some(UserId::new(2)));
    assert_eq!(t.last_pin_timestamp, Some(1609459200000));
    t.update(&json!({ "name": "renamed" }));
    assert_eq!(
        (t.message_count, t.member_count, t.total_message_sent),
        (Some(3), Some(2), Some(4))
    );
    assert_eq!(t.last_pin_timestamp, None);
    t.update(&json!({ "message_count": 9, "member_count": 1, "total_message_sent": 10,
                      "thread_metadata": { "archived": true, "archive_timestamp": "2022-01-01T00:00:00+00:00", "auto_archive_duration": 60, "locked": true, "create_timestamp": null } }));
    assert_eq!(
        (t.message_count, t.member_count, t.total_message_sent),
        (Some(9), Some(1), Some(10))
    );
    let meta = t.thread_metadata.unwrap();
    assert!(meta.archived && meta.locked);
    assert_eq!(meta.create_timestamp, Some(None));
    let j = t.to_json();
    for k in [
        "member",
        "memberCount",
        "members",
        "messageCount",
        "ownerID",
        "threadMetadata",
        "totalMessageSent",
    ] {
        assert!(j.get(k).is_some(), "{k}");
    }
}

// parity: PublicThreadChannel.update:applied-tags-partial, PublicThreadChannel.toJSON:eris-bug-no-return, PrivateThreadChannel.update:invitable
#[test]
fn public_and_private_threads() {
    let c = client();
    let AnyThreadChannel::Public(mut p) = AnyThreadChannel::from_payload(&thread_data(), &c) else {
        panic!("public")
    };
    assert_eq!(p.applied_tags.as_ref().map(Vec::len), Some(1));
    p.update(&json!({ "name": "n" }));
    assert_eq!(p.applied_tags.as_ref().map(Vec::len), Some(1));
    p.update(&json!({ "applied_tags": [] }));
    assert_eq!(p.applied_tags.as_ref().map(Vec::len), Some(0));
    let j = p.to_json();
    assert!(j.get("appliedTags").is_some() && j.get("ownerID").is_some());
    let mut private = thread_data();
    private["type"] = json!(12);
    let AnyThreadChannel::Private(mut pr) = AnyThreadChannel::from_payload(&private, &c) else {
        panic!("private")
    };
    assert_eq!(pr.thread_metadata.unwrap().invitable, Some(true));
    pr.update(&json!({ "thread_metadata": { "archived": false, "archive_timestamp": "2021-01-01T00:00:00Z", "auto_archive_duration": 60, "locked": false, "invitable": false } }));
    assert_eq!(pr.thread_metadata.unwrap().invitable, Some(false));
}

// parity: DMChannel.constructor:last-message, DMChannel.constructor:recipients-cached, DMChannel.constructor:message-cache, DMChannel.update:last-pin-always, DMChannel.toJSON:props
#[test]
fn dm_channel_fields() {
    let c = Client::new(
        "t",
        ClientOptions {
            message_limit: 3,
            ..Default::default()
        },
    )
    .unwrap();
    let mut dm = DmChannel::new(
        &json!({ "id": "1", "type": 1, "last_message_id": "9", "last_pin_timestamp": "2021-01-01T00:00:00Z",
                 "recipients": [{ "id": "5", "username": "friend", "discriminator": "0" }] }),
        &c,
    );
    assert_eq!(dm.last_message_id, Some(MessageId::new(9)));
    assert_eq!(dm.recipients.len(), 1);
    assert!(c.users().has(&UserId::new(5)));
    assert_eq!(dm.messages.limit(), Some(3));
    assert_eq!(dm.last_pin_timestamp, Some(1609459200000));
    dm.update(&json!({}));
    assert_eq!(dm.last_pin_timestamp, None);
    let j = dm.to_json();
    for k in ["lastMessageID", "lastPinTimestamp", "messages", "recipients"] {
        assert!(j.get(k).is_some(), "{k}");
    }
}

// parity: GroupChannel.constructor:fields, GroupChannel.constructor:flags-default, GroupChannel.constructor:last-pin, GroupChannel.constructor:recipients-cached, GroupChannel.constructor:no-update-method, GroupChannel.get:iconURL:null-without-icon, GroupChannel.get:iconURL:cdn-url, GroupChannel.dynamicIconURL:null-without-icon, GroupChannel.dynamicIconURL:formatted, GroupChannel.toJSON:props
#[test]
fn group_channel_fields() {
    let c = client();
    let data = json!({
        "id": "1", "type": 3, "application_id": "8", "last_message_id": "9", "managed": true, "name": "group", "owner_id": "5",
        "icon": "abc", "last_pin_timestamp": "2021-01-01T00:00:00Z", "recipients": [{ "id": "5", "username": "a", "discriminator": "0" }]
    });
    let g = GroupChannel::new(&data, &c);
    assert_eq!(
        (
            g.application_id.map(|a| a.get()),
            g.last_message_id.map(|m| m.get()),
            g.managed
        ),
        (Some(8), Some(9), Some(true))
    );
    assert_eq!(
        (g.name.as_deref(), g.owner_id.map(|o| o.get()), g.icon.as_deref()),
        (Some("group"), Some(5), Some("abc"))
    );
    assert_eq!(g.flags, ChannelFlags::empty());
    assert_eq!(g.last_pin_timestamp, Some(1609459200000));
    assert!(c.users().has(&UserId::new(5)) && g.recipients.len() == 1);
    assert_eq!(
        g.icon_url().unwrap().unwrap(),
        "https://cdn.discordapp.com/channel-icons/1/abc.jpg?size=128"
    );
    assert_eq!(
        g.dynamic_icon_url(Some("png"), Some(64)).unwrap().unwrap(),
        "https://cdn.discordapp.com/channel-icons/1/abc.png?size=64"
    );
    let mut any = AnyChannel::Group(g.clone());
    any.update(&json!({ "name": "renamed" }), &c);
    assert_eq!(any.name(), Some("group"), "group channels have no update");
    let bare = GroupChannel::new(&json!({ "id": "2", "type": 3, "recipients": [] }), &c);
    assert_eq!(bare.icon_url().unwrap(), None);
    assert_eq!(bare.dynamic_icon_url(Some("png"), None).unwrap(), None);
    assert_eq!(bare.last_pin_timestamp, None);
    let j = g.to_json();
    for k in [
        "applicationID",
        "flags",
        "icon",
        "lastMessageID",
        "lastPinTimestamp",
        "managed",
        "name",
        "ownerID",
        "recipients",
    ] {
        assert!(j.get(k).is_some(), "{k}");
    }
}

#[test]
fn keys_read_by_constructors_only_stay_out_after_an_update() {
    // Eris assigns lastMessageID (DM) and ownerID (thread) in their constructors only: an
    // update carrying them does not define them.
    let c = client();
    let mut dm = DmChannel::new(&json!({ "id": "1", "type": 1 }), &c);
    dm.update(&json!({ "last_message_id": "5" }));
    assert!(dm.to_json().get("lastMessageID").is_none());
    let received = DmChannel::new(&json!({ "id": "1", "type": 1, "last_message_id": null }), &c);
    assert_eq!(received.to_json()["lastMessageID"], Value::Null);
    let mut thread = ThreadChannel::new(&json!({ "id": "3", "type": 11, "guild_id": "2", "parent_id": "4" }), &c);
    thread.update(&json!({ "owner_id": "9" }));
    assert!(thread.to_json().get("ownerID").is_none());
    let owned = ThreadChannel::new(&json!({ "id": "3", "type": 11, "guild_id": "2", "owner_id": "9" }), &c);
    assert_eq!(owned.to_json()["ownerID"], "9");
}

#[test]
fn a_null_position_is_stored() {
    // `data.position !== undefined`: Eris stores the null.
    let c = client();
    let mut text = TextChannel::new(&json!({ "id": "1", "type": 0, "guild_id": "2", "position": 3 }), &c);
    text.update(&json!({ "position": null }));
    assert_eq!((text.position, text.to_json()["position"].clone()), (None, Value::Null));
    let mut voice = VoiceChannel::new(&json!({ "id": "1", "type": 2, "guild_id": "2", "position": 3 }), &c);
    voice.update(&json!({ "position": null }));
    assert_eq!(voice.position, None);
}
