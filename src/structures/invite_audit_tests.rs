//! Tests of `Invite` and `GuildAuditLogEntry`.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{AuditLogAction, AutoModerationTriggerType, InviteFlags, InviteTargetType, InviteType};
use crate::id::{ChannelId, GuildId, MessageId, RoleId, Snowflake, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::guild::Guild;
use crate::structures::guild_audit_log_entry::{AuditLogRole, AuditLogTarget, GuildAuditLogEntry, Resolved};
use crate::structures::invite::{Invite, InviteChannel, InviteGuild};
use crate::structures::message::Message;
use crate::test_util::client;
use crate::util::collection::ToJson;

fn cached_guild(c: &Client) -> Arc<Guild> {
    c.guilds()
        .add_raw(
            &json!({
                "id": "100", "name": "Cached",
                "channels": [{ "id": "11", "type": 0, "name": "general" }, { "id": "12", "type": 4, "name": "category" }, { "id": "13", "type": 13, "name": "stage" }],
                "roles": [{ "id": "100", "name": "@everyone", "permissions": "0" }, { "id": "50", "name": "mod", "permissions": "0" }],
                "members": [{ "user": { "id": "1", "username": "one", "discriminator": "0" }, "roles": [] }],
                "emojis": [{ "id": "60", "name": "e" }], "stickers": [{ "id": "90", "name": "s", "format_type": 1 }],
                "stage_instances": [{ "id": "83", "channel_id": "13", "topic": "Talk" }]
            }),
            c,
            false,
        )
        .unwrap()
}

// parity: Invite.constructor:channel-cached-guild, Invite.constructor:guild-cached-updated
#[test]
fn invite_of_a_cached_guild() {
    let c = client();
    let g = cached_guild(&c);
    let i = Invite::new(
        &json!({ "code": "abc", "guild": { "id": "100", "name": "Renamed" }, "channel": { "id": "11", "name": "renamed-channel", "type": 0 } }),
        &c,
    );
    match &i.channel {
        Some(InviteChannel::Cached(ch)) => assert_eq!(ch.name(), Some("renamed-channel")),
        other => panic!("expected the cached channel, got {other:?}"),
    }
    assert_eq!(
        g.channels.get(&ChannelId::new(11)).unwrap().name(),
        Some("renamed-channel"),
        "merged into the guild"
    );
    match &i.guild {
        Some(InviteGuild::Cached(guild)) => assert_eq!(guild.name, "Renamed"),
        other => panic!("expected the cached guild, got {other:?}"),
    }
    assert_eq!(c.guilds().get(&GuildId::new(100)).unwrap().name, "Renamed");

    let partial = Invite::new(
        &json!({ "code": "def", "guild": { "id": "100" }, "channel": { "id": "77", "name": "new", "type": 0 } }),
        &c,
    );
    assert!(matches!(&partial.channel, Some(InviteChannel::Partial(p)) if p.id == ChannelId::new(77)));
    assert!(
        !g.channels.has(&ChannelId::new(77)),
        "the Rust port does not insert an uncached channel"
    );
}

// parity: Invite.constructor:channel-raw, Invite.constructor:guild-built, Invite.constructor:guild-id-only, Invite.constructor:guild-absent
#[test]
fn invite_of_an_uncached_guild() {
    let c = client();
    let built = Invite::new(
        &json!({ "code": "abc", "guild": { "id": "200", "name": "Elsewhere", "features": [] }, "channel": { "id": "21", "name": "lobby", "type": 0 } }),
        &c,
    );
    match &built.channel {
        Some(InviteChannel::Partial(p)) => {
            assert_eq!(
                (p.id, p.name.as_deref(), p.kind.map(|k| k.value())),
                (ChannelId::new(21), Some("lobby"), Some(0))
            )
        }
        other => panic!("expected a partial channel, got {other:?}"),
    }
    match &built.guild {
        Some(InviteGuild::Built(g)) => assert_eq!((g.id, g.name.as_str()), (GuildId::new(200), "Elsewhere")),
        other => panic!("expected a built guild, got {other:?}"),
    }
    assert!(!c.guilds().has(&GuildId::new(200)), "a built guild is not cached");
    let id_only = Invite::new(&json!({ "code": "x", "guild": { "id": "201" } }), &c);
    assert!(matches!(id_only.guild, Some(InviteGuild::Id(id)) if id == GuildId::new(201)));
    assert_eq!(id_only.to_json()["guild"], json!({ "id": "201" }));
    let group = Invite::new(
        &json!({ "code": "g", "channel": { "id": "30", "name": null, "type": 3 } }),
        &c,
    );
    assert!(group.guild.is_none());
    assert!(group.to_json().get("guild").is_none());
}

// parity: Invite.constructor:inviter-cached, Invite.constructor:target-user, Invite.constructor:target-application, Invite.constructor:scheduled-event, Invite.constructor:roles
#[test]
fn invite_related_objects() {
    let c = client();
    let g = cached_guild(&c);
    let i = Invite::new(
        &json!({
            "code": "abc", "guild": { "id": "100" },
            "inviter": { "id": "5", "username": "inviter", "discriminator": "0" },
            "target_user": { "id": "6", "username": "streamer", "discriminator": "0" },
            "target_application": { "id": "7", "name": "Activity" },
            "guild_scheduled_event": { "id": "8", "guild_id": "100", "name": "Party" },
            "roles": [{ "id": "50", "name": "ignored" }, { "id": "51", "name": "granted", "permissions": "0" }]
        }),
        &c,
    );
    assert!(c.users().has(&UserId::new(5)) && c.users().has(&UserId::new(6)));
    assert_eq!(i.inviter.as_ref().map(|u| u.username.as_str()), Some("inviter"));
    assert_eq!(i.target_user.as_ref().map(|u| u.id), Some(UserId::new(6)));
    assert_eq!(i.target_application_id.map(|a| a.get()), Some(7));
    assert_eq!(
        i.guild_scheduled_event.as_ref().and_then(|e| e.name.as_deref()),
        Some("Party")
    );
    let roles = i.roles.clone().unwrap();
    assert!(
        Arc::ptr_eq(&roles[0], &g.roles.get(&RoleId::new(50)).unwrap()),
        "the cached role is reused"
    );
    assert_eq!(
        (roles[1].name.as_str(), roles[1].guild_id),
        ("granted", GuildId::new(100))
    );
    let bare = Invite::new(&json!({ "code": "x" }), &c);
    assert!(
        bare.inviter.is_none()
            && bare.target_user.is_none()
            && bare.guild_scheduled_event.is_none()
            && bare.roles.is_none()
    );
    assert_eq!(bare.target_application_id, None);
}

// parity: Invite.constructor:uses-null, Invite.constructor:max-uses-null, Invite.constructor:max-age-null, Invite.constructor:temporary-null, Invite.constructor:presence-count-null, Invite.constructor:member-count-null, Invite.constructor:target-type-null, Invite.constructor:created-expires-raw, Invite.constructor:flags-partial, Invite.constructor:role-ids-partial, Invite.constructor:type-partial, Invite.constructor:is-contact-partial, Invite.constructor:nickname-changeable-partial, Invite.constructor:target-channel-partial, Invite.constructor:target-message-partial, Invite.constructor:no-id
#[test]
fn invite_scalar_fields() {
    let c = client();
    let i = Invite::new(
        &json!({
            "code": "abc", "uses": 3, "max_uses": 10, "max_age": 3600, "temporary": true, "approximate_presence_count": 4,
            "approximate_member_count": 9, "target_type": 2, "created_at": "2021-01-01T00:00:00Z", "expires_at": "2021-01-02T00:00:00Z",
            "flags": 1, "role_ids": ["50"], "type": 0, "is_contact": false, "is_nickname_changeable": true,
            "target_channel_id": "11", "target_message_id": "12"
        }),
        &c,
    );
    assert_eq!(i.code, "abc");
    assert_eq!(
        (i.uses, i.max_uses, i.max_age, i.temporary),
        (Some(3), Some(10), Some(3600), Some(true))
    );
    assert_eq!(
        (i.presence_count, i.member_count, i.target_type),
        (Some(4), Some(9), Some(InviteTargetType::EmbeddedApplication))
    );
    assert_eq!(
        (i.created_at_raw.as_deref(), i.expires_at_raw.as_deref()),
        (Some("2021-01-01T00:00:00Z"), Some("2021-01-02T00:00:00Z"))
    );
    assert_eq!(
        (i.flags, i.role_ids.clone(), i.kind),
        (
            Some(InviteFlags::from_bits_retain(1)),
            Some(vec![RoleId::new(50)]),
            Some(InviteType::Guild)
        )
    );
    assert_eq!((i.is_contact, i.is_nickname_changeable), (Some(false), Some(true)));
    assert_eq!(
        (i.target_channel_id, i.target_message_id),
        (Some(ChannelId::new(11)), Some(MessageId::new(12)))
    );

    let bare = Invite::new(&json!({ "code": "x" }), &c);
    assert_eq!(
        (bare.uses, bare.max_uses, bare.max_age, bare.temporary),
        (None, None, None, None)
    );
    assert_eq!(
        (bare.presence_count, bare.member_count, bare.target_type),
        (None, None, None)
    );
    assert_eq!((bare.created_at_raw.clone(), bare.expires_at_raw.clone()), (None, None));
    assert_eq!(
        (
            bare.flags,
            bare.role_ids.clone(),
            bare.kind,
            bare.is_contact,
            bare.is_nickname_changeable
        ),
        (None, None, None, None, None)
    );
    assert_eq!((bare.target_channel_id, bare.target_message_id), (None, None));
    let j = bare.to_json();
    for key in [
        "uses",
        "maxUses",
        "maxAge",
        "temporary",
        "presenceCount",
        "memberCount",
        "targetType",
        "targetApplicationID",
        "targetUser",
        "createdAt",
    ] {
        assert_eq!(j.get(key), Some(&Value::Null), "{key} is null when absent");
    }
    for key in ["flags", "roleIDs", "type"] {
        assert!(j.get(key).is_none(), "{key} only when present");
    }
}

// parity: Invite.get:createdAt:parsed, Invite.get:createdAt:null, Invite.get:expiresAt:parsed, Invite.get:expiresAt:null, Invite.toJSON:no-id, Invite.toJSON:props, Invite.toJSON:revoked-never, Invite.toString:format
#[test]
fn invite_dates_json_and_string() {
    let c = client();
    let i = Invite::new(
        &json!({ "code": "abc", "created_at": "2021-01-01T00:00:00Z", "expires_at": "2021-01-02T00:00:00Z", "flags": 1, "roles": [],
                 "guild": { "id": "300" }, "guild_scheduled_event": { "id": "8", "guild_id": "300" }, "role_ids": [], "type": 1 }),
        &c,
    );
    assert_eq!(
        (i.created_at(), i.expires_at()),
        (Some(1609459200000), Some(1609545600000))
    );
    let broken = Invite::new(
        &json!({ "code": "x", "created_at": "not a date", "expires_at": null }),
        &c,
    );
    assert_eq!((broken.created_at(), broken.expires_at()), (None, None));
    let j = i.to_json();
    assert!(j.get("id").is_none() && j.get("revoked").is_none());
    // Eris copies data.channel as is: no channel key, no channel property.
    assert!(j.get("channel").is_none());
    let null_channel = Invite::new(
        &json!({ "code": "n", "channel": null, "guild_scheduled_event": null, "flags": null, "type": null, "role_ids": null }),
        &c,
    );
    assert_eq!(null_channel.to_json().get("channel"), Some(&Value::Null));
    for key in ["flags", "type", "roleIDs"] {
        assert_eq!(null_channel.to_json().get(key), Some(&Value::Null), "{key}");
    }
    // A null scheduled event is no event (Eris throws on it), not an event with id 0.
    assert!(null_channel.guild_scheduled_event.is_none());
    // The partial channel of an uncached guild is written back as received.
    let partial = json!({ "id": "8", "type": 3, "icon": null, "recipients": [{ "username": "a" }], "extra": 1 });
    let group = Invite::new(&json!({ "code": "g", "channel": partial }), &c);
    assert_eq!(group.to_json()["channel"], partial);
    for key in [
        "code",
        "createdAt",
        "flags",
        "guild",
        "guildScheduledEvent",
        "maxAge",
        "maxUses",
        "memberCount",
        "presenceCount",
        "roleIDs",
        "roles",
        "targetApplicationID",
        "targetType",
        "targetUser",
        "temporary",
        "type",
        "uses",
    ] {
        assert!(j.get(key).is_some(), "missing {key}");
    }
    assert_eq!(j["createdAt"], json!(1609459200000u64));
    assert_eq!(i.to_string(), "[Invite abc]");
}

fn entry(c: &Client, data: Value) -> GuildAuditLogEntry {
    let mut data = data;
    data["guild_id"] = json!("100");
    data["id"] = json!("1");
    GuildAuditLogEntry::new(&data, c)
}

// parity: GuildAuditLogEntry.constructor:base, GuildAuditLogEntry.constructor:changes, GuildAuditLogEntry.constructor:changes-null-skipped, GuildAuditLogEntry.constructor:no-changes, GuildAuditLogEntry.constructor:reason-null, GuildAuditLogEntry.constructor:target-id, GuildAuditLogEntry.constructor:user-cached-only
#[test]
fn audit_log_entry_fields() {
    let c = client();
    c.users()
        .add_raw(
            &json!({ "id": "5", "username": "actor", "discriminator": "0" }),
            &c,
            false,
        )
        .unwrap();
    let e = entry(
        &c,
        json!({ "action_type": 1, "user_id": "5", "target_id": "100", "reason": "cleanup",
                "changes": [{ "key": "name", "old_value": "Old", "new_value": "New" }, { "key": "icon_hash", "old_value": null, "new_value": "h" }, { "key": "afk_channel_id" }] }),
    );
    assert_eq!(
        (e.action_type, e.guild_id),
        (AuditLogAction::GuildUpdate, GuildId::new(100))
    );
    let (before, after) = (e.before.clone().unwrap(), e.after.clone().unwrap());
    assert_eq!(
        (before.get("name"), after.get("name")),
        (Some(&json!("Old")), Some(&json!("New")))
    );
    assert!(!before.contains_key("icon_hash") && after.contains_key("icon_hash"));
    assert!(!before.contains_key("afk_channel_id") && !after.contains_key("afk_channel_id"));
    assert_eq!(
        (e.reason.as_deref(), e.target_id),
        (Some("cleanup"), Some(Snowflake::new(100)))
    );
    assert_eq!(e.user.as_ref().map(|u| u.id), Some(UserId::new(5)));

    let bare = entry(
        &c,
        json!({ "action_type": 1, "user_id": "6", "target_id": null, "reason": "" }),
    );
    assert_eq!((bare.before.clone(), bare.after.clone()), (None, None));
    assert_eq!((bare.reason.clone(), bare.target_id), (None, None));
    assert!(bare.user.is_none(), "an uncached user gives no fallback");
    assert_eq!(
        entry(&c, json!({ "action_type": 1, "target_id": "" })).target_id,
        None,
        "a falsy target is skipped"
    );
    assert_eq!(
        entry(&c, json!({ "action_type": 1, "target_id": "0" })).target_id,
        Some(Snowflake::new(0)),
        "\"0\" is truthy"
    );
}

// parity: GuildAuditLogEntry.constructor:count, GuildAuditLogEntry.constructor:channel, GuildAuditLogEntry.constructor:message, GuildAuditLogEntry.constructor:message-non-text-channel, GuildAuditLogEntry.constructor:prune, GuildAuditLogEntry.constructor:overwrite-member, GuildAuditLogEntry.constructor:overwrite-role, GuildAuditLogEntry.constructor:status, GuildAuditLogEntry.constructor:automod
#[test]
fn audit_log_entry_options() {
    let c = client();
    let g = cached_guild(&c);
    let general = g.channels.get(&ChannelId::new(11)).unwrap();
    general.messages().unwrap().add(
        Message::new(
            &json!({ "id": "400", "channel_id": "11", "guild_id": "100", "content": "hi" }),
            &c,
        ),
        false,
    );

    let e = entry(
        &c,
        json!({ "action_type": 72, "options": { "count": "3", "channel_id": "11", "message_id": "400" } }),
    );
    assert_eq!(e.count, Some(3));
    assert!(matches!(&e.channel, Some(Resolved::Cached(ch)) if ch.id() == ChannelId::new(11)));
    assert!(matches!(&e.message, Some(Resolved::Cached(m)) if m.id == MessageId::new(400)));
    let uncached = entry(
        &c,
        json!({ "action_type": 72, "options": { "count": "", "channel_id": "99", "message_id": "401" } }),
    );
    assert_eq!(uncached.count, None, "a falsy count is skipped");
    assert_eq!(
        entry(&c, json!({ "action_type": 72, "options": { "count": "0" } })).count,
        Some(0),
        "\"0\" is truthy"
    );
    assert!(matches!(uncached.channel, Some(Resolved::Id(id)) if id.get() == 99));
    assert!(matches!(uncached.message, Some(Resolved::Id(id)) if id.get() == 401));
    let category = entry(
        &c,
        json!({ "action_type": 74, "options": { "channel_id": "12", "message_id": "402" } }),
    );
    assert!(
        matches!(category.message, Some(Resolved::Id(id)) if id.get() == 402),
        "no message cache: only the id"
    );

    let prune = entry(
        &c,
        json!({ "action_type": 21, "options": { "delete_member_days": "7", "members_removed": "2" } }),
    );
    assert_eq!((prune.delete_member_days, prune.members_removed), (Some(7), Some(2)));
    let no_prune = entry(
        &c,
        json!({ "action_type": 21, "options": { "delete_member_days": "", "members_removed": "2" } }),
    );
    assert_eq!((no_prune.delete_member_days, no_prune.members_removed), (None, None));

    let member = entry(&c, json!({ "action_type": 14, "options": { "type": "1", "id": "1" } }));
    assert!(matches!(&member.member, Some(Resolved::Cached(m)) if m.id == UserId::new(1)));
    let gone = entry(&c, json!({ "action_type": 14, "options": { "type": "1", "id": "2" } }));
    assert!(matches!(gone.member, Some(Resolved::Id(id)) if id.get() == 2));
    let role = entry(
        &c,
        json!({ "action_type": 14, "options": { "type": "0", "id": "50", "role_name": "mod" } }),
    );
    assert!(matches!(&role.role, Some(AuditLogRole::Cached(r)) if r.name == "mod"));
    let old_role = entry(
        &c,
        json!({ "action_type": 14, "options": { "type": "0", "id": "51", "role_name": "old" } }),
    );
    assert!(
        matches!(&old_role.role, Some(AuditLogRole::Partial { id, name }) if id.get() == 51 && name.as_deref() == Some("old"))
    );
    assert_eq!(old_role.to_json()["role"], json!({ "id": "51", "name": "old" }));
    // Eris's `guild`: the cached guild of the entry.
    assert!(unnamed_guild_check(&c, &old_role));
    // Without role_name, Eris's `name` is undefined: left out.
    let unnamed = entry(&c, json!({ "action_type": 14, "options": { "type": "0", "id": "52" } }));
    assert_eq!(unnamed.to_json()["role"], json!({ "id": "52" }));

    let status = entry(
        &c,
        json!({ "action_type": 192, "options": { "status": "Live", "channel_id": "13" } }),
    );
    assert_eq!(status.status.as_deref(), Some("Live"));
    assert_eq!(
        entry(&c, json!({ "action_type": 192, "options": { "status": "" } })).status,
        None
    );
    let automod = entry(
        &c,
        json!({ "action_type": 143, "options": { "auto_moderation_rule_name": "words", "auto_moderation_rule_trigger_type": "1", "channel_id": "11" } }),
    );
    assert_eq!(automod.auto_moderation_rule_name.as_deref(), Some("words"));
    assert_eq!(
        automod.auto_moderation_rule_trigger_type,
        Some(AutoModerationTriggerType::Keyword)
    );
}

// parity: GuildAuditLogEntry.get:target:guild, GuildAuditLogEntry.get:target:channel, GuildAuditLogEntry.get:target:member, GuildAuditLogEntry.get:target:member-move, GuildAuditLogEntry.get:target:role, GuildAuditLogEntry.get:target:invite, GuildAuditLogEntry.get:target:webhook, GuildAuditLogEntry.get:target:emoji, GuildAuditLogEntry.get:target:message, GuildAuditLogEntry.get:target:integration, GuildAuditLogEntry.get:target:stage-instance, GuildAuditLogEntry.get:target:sticker, GuildAuditLogEntry.get:target:unrecognized
#[test]
fn audit_log_entry_targets() {
    let c = client();
    cached_guild(&c);
    c.users()
        .add_raw(
            &json!({ "id": "9", "username": "author", "discriminator": "0" }),
            &c,
            false,
        )
        .unwrap();
    let target = |action: u64, target: &str| {
        entry(&c, json!({ "action_type": action, "target_id": target }))
            .target()
            .unwrap()
    };
    assert!(matches!(target(1, "100"), Some(AuditLogTarget::Guild(Some(g))) if g.id == GuildId::new(100)));
    assert!(matches!(target(10, "11"), Some(AuditLogTarget::Channel(ch)) if matches!(*ch, AnyChannel::Text(_))));
    assert!(matches!(target(193, "13"), Some(AuditLogTarget::Channel(_))));
    assert!(target(12, "999").is_none());
    assert!(matches!(target(20, "1"), Some(AuditLogTarget::Member(m)) if m.id == UserId::new(1)));
    assert!(target(20, "2").is_none());
    assert!(target(26, "1").is_none() && target(27, "1").is_none());
    assert!(matches!(target(30, "50"), Some(AuditLogTarget::Role(r)) if r.name == "mod"));
    assert!(target(31, "51").is_none());
    assert!(target(50, "1").is_none());
    assert!(matches!(target(60, "60"), Some(AuditLogTarget::Emoji(e)) if e.name.as_deref() == Some("e")));
    assert!(target(61, "61").is_none());
    assert!(matches!(target(72, "9"), Some(AuditLogTarget::User(u)) if u.username == "author"));
    assert!(target(80, "1").is_none() && target(82, "1").is_none());
    assert!(matches!(target(83, "83"), Some(AuditLogTarget::StageInstance(s)) if s.topic.as_deref() == Some("Talk")));
    assert!(matches!(target(90, "90"), Some(AuditLogTarget::Sticker(s)) if s.name == "s"));
    let err = entry(&c, json!({ "action_type": 100 })).target().unwrap_err();
    assert_eq!(err.to_string(), "Unrecognized action type: 100");

    let created = entry(
        &c,
        json!({ "action_type": 40, "changes": [{ "key": "code", "new_value": "abc" }, { "key": "max_uses", "new_value": 5 }, { "key": "temporary", "new_value": false }] }),
    );
    match created.target().unwrap() {
        Some(AuditLogTarget::Invite(i)) => {
            assert_eq!(
                (i.code.as_str(), i.max_uses, i.temporary),
                ("abc", Some(5), Some(false))
            );
            assert_eq!(i.guild.as_ref().map(InviteGuild::id), Some(GuildId::new(100)));
        }
        other => panic!("expected an invite, got {other:?}"),
    }
    let deleted = entry(
        &c,
        json!({ "action_type": 42, "changes": [{ "key": "code", "old_value": "gone" }, { "key": "uses", "old_value": 7 }] }),
    );
    assert!(
        matches!(deleted.target().unwrap(), Some(AuditLogTarget::Invite(i)) if i.code == "gone" && i.uses == Some(7))
    );

    let uncached = GuildAuditLogEntry::new(
        &json!({ "id": "1", "guild_id": "555", "action_type": 60, "target_id": "60" }),
        &c,
    );
    assert!(uncached.target().unwrap().is_none(), "no guild: no emoji (Eris throws)");
    let sticker = GuildAuditLogEntry::new(
        &json!({ "id": "1", "guild_id": "555", "action_type": 90, "target_id": "90" }),
        &c,
    );
    assert!(sticker.target().unwrap().is_none());
    let stage = GuildAuditLogEntry::new(
        &json!({ "id": "1", "guild_id": "555", "action_type": 83, "target_id": "83" }),
        &c,
    );
    assert!(stage.target().unwrap().is_none());
}

// parity: GuildAuditLogEntry.toJSON:props
#[test]
fn audit_log_entry_json() {
    let c = client();
    cached_guild(&c);
    c.users()
        .add_raw(
            &json!({ "id": "5", "username": "actor", "discriminator": "0" }),
            &c,
            false,
        )
        .unwrap();
    let e = entry(
        &c,
        json!({ "action_type": 14, "user_id": "5", "target_id": "11", "reason": "why", "changes": [{ "key": "allow", "new_value": "0" }],
                "options": { "type": "1", "id": "1", "count": "2", "channel_id": "11", "delete_member_days": "1", "members_removed": "3",
                             "auto_moderation_rule_name": "r", "auto_moderation_rule_trigger_type": "3" } }),
    );
    let j = e.to_json();
    for key in [
        "id",
        "createdAt",
        "actionType",
        "after",
        "autoModerationRuleName",
        "autoModerationRuleTriggerType",
        "before",
        "channel",
        "count",
        "deleteMemberDays",
        "member",
        "membersRemoved",
        "reason",
        "targetID",
        "user",
    ] {
        assert!(j.get(key).is_some(), "missing {key}");
    }
    assert_eq!(
        (
            j["actionType"].clone(),
            j["member"]["id"].clone(),
            j["user"]["username"].clone()
        ),
        (json!(14), json!("1"), json!("actor"))
    );
    let role = entry(&c, json!({ "action_type": 14, "options": { "type": "0", "id": "50" } })).to_json();
    assert_eq!(
        (
            role["role"]["name"].clone(),
            role["before"].clone(),
            role["reason"].clone()
        ),
        (json!("mod"), Value::Null, Value::Null)
    );
}

fn unnamed_guild_check(c: &Client, entry: &GuildAuditLogEntry) -> bool {
    entry.guild().map(|g| g.id) == c.guilds().get(&entry.guild_id).map(|g| g.id)
}
