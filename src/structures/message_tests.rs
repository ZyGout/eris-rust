//! Tests of `Message` and `parse_interaction_metadata`.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{
    BaseThemeType, ChannelType, InteractionType, MessageActivityType, MessageFlags, MessageReferenceType, MessageType,
};
use crate::id::{ApplicationId, ChannelId, GuildId, MessageId, RoleId, Snowflake, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::guild::Guild;
use crate::structures::message::{Message, Nonce, ReferencedMessage, parse_interaction_metadata};
use crate::test_util::client;
use crate::util::collection::ToJson;

fn setup() -> (Client, Arc<Guild>) {
    let c = client();
    let g = c
        .guilds()
        .add_raw(
            &json!({
                "id": "100",
                "channels": [{ "id": "11", "type": 0, "name": "general" }, { "id": "12", "type": 0, "name": "random" }],
                "threads": [{ "id": "20", "type": 11, "name": "thread", "parent_id": "11" }],
                "roles": [{ "id": "100", "name": "@everyone", "permissions": "0" }, { "id": "50", "name": "mods", "permissions": "0" }],
                "members": [{ "user": { "id": "1", "username": "author", "discriminator": "0" }, "nick": "Auth", "roles": [] },
                            { "user": { "id": "2", "username": "friend", "discriminator": "0" }, "roles": [] }]
            }),
            &c,
            false,
        )
        .unwrap();
    (c, g)
}

fn author(id: &str) -> Value {
    json!({ "id": id, "username": format!("user{id}"), "discriminator": "0" })
}

fn guild_message(c: &Client, extra: Value) -> Message {
    let mut data =
        json!({ "id": "500", "channel_id": "11", "author": author("1"), "timestamp": "2021-01-01T00:00:00Z" });
    for (k, v) in extra.as_object().unwrap() {
        data[k] = v.clone();
    }
    Message::new(&data, c)
}

// parity: Message.constructor:defaults, Message.constructor:flags-default, Message.constructor:type-default, Message.constructor:timestamp, Message.constructor:webhook-id, Message.constructor:guild-id, Message.constructor:channel, Message.constructor:nonce-partial, Message.constructor:interaction-metadata, Message.constructor:update-on-create
#[test]
fn constructor_fields() {
    let (c, _) = setup();
    let m = Message::new(
        &json!({ "id": "500", "channel_id": "11", "timestamp": "2021-01-01T00:00:00Z" }),
        &c,
    );
    assert_eq!(
        (m.content.as_str(), m.reactions.len(), m.flags, m.kind),
        ("", 0, MessageFlags::empty(), MessageType::Default)
    );
    assert_eq!(
        (
            m.timestamp,
            m.webhook_id,
            m.nonce.clone(),
            m.interaction_metadata.is_none()
        ),
        (1609459200000, None, None, true)
    );
    assert_eq!(m.guild_id, Some(GuildId::new(100)), "filled from the cached channel");
    assert!(matches!(m.channel(), Some(AnyChannel::Text(_))));

    let dm = Message::new(
        &json!({ "id": "501", "channel_id": "99", "type": 19, "flags": 4, "webhook_id": "7", "nonce": "abc", "content": "hi" }),
        &c,
    );
    assert_eq!(
        (dm.guild_id, dm.channel_id, dm.channel().is_none()),
        (None, ChannelId::new(99), true)
    );
    assert_eq!(
        (dm.kind, dm.flags, dm.webhook_id.map(|w| w.get())),
        (MessageType::Reply, MessageFlags::SUPPRESS_EMBEDS, Some(7))
    );
    assert_eq!(
        (dm.nonce.clone(), dm.content.as_str()),
        (Some(Nonce::String("abc".into())), "hi"),
        "update(data) ran"
    );
    let numbered = Message::new(
        &json!({ "id": "502", "channel_id": "99", "nonce": 42, "guild_id": "300" }),
        &c,
    );
    assert_eq!(
        (numbered.nonce.clone(), numbered.guild_id),
        (Some(Nonce::Number(42)), Some(GuildId::new(300)))
    );
}

// parity: Message.constructor:author-absent, Message.constructor:author-cached
#[test]
fn constructor_author() {
    let c = client();
    assert!(
        Message::new(&json!({ "id": "1", "channel_id": "2" }), &c)
            .author
            .is_none()
    );
    let m = Message::new(&json!({ "id": "1", "channel_id": "2", "author": author("5") }), &c);
    assert!(Arc::ptr_eq(
        m.author.as_ref().unwrap(),
        &c.users().get(&UserId::new(5)).unwrap()
    ));
    let hook = Message::new(
        &json!({ "id": "1", "channel_id": "2", "author": { "id": "6", "username": "hook", "discriminator": "0000" } }),
        &c,
    );
    assert_eq!(hook.author.as_ref().map(|a| a.username.as_str()), Some("hook"));
    assert!(!c.users().has(&UserId::new(6)), "webhook authors are not cached");
}

// parity: Message.constructor:member-guild, Message.constructor:member-cached, Message.constructor:member-dm, Message.constructor:member-without-author
#[test]
fn constructor_member() {
    let (c, g) = setup();
    let m = guild_message(
        &c,
        json!({ "author": author("3"), "member": { "nick": "Three", "roles": ["50"] } }),
    );
    let member = m.member.clone().unwrap();
    assert_eq!(
        (member.id, member.nick.as_deref(), member.user.as_ref().map(|u| u.id)),
        (UserId::new(3), Some("Three"), Some(UserId::new(3)))
    );
    assert!(g.members.has(&UserId::new(3)), "merged into the guild members");
    let cached = guild_message(&c, json!({}));
    assert_eq!(cached.member.as_ref().and_then(|m| m.nick.as_deref()), Some("Auth"));
    assert!(guild_message(&c, json!({ "author": author("9") })).member.is_none());
    let dm = Message::new(
        &json!({ "id": "1", "channel_id": "99", "author": author("1"), "member": { "nick": "x" } }),
        &c,
    );
    assert!(dm.member.is_none());
    let mut no_author = json!({ "id": "1", "channel_id": "11", "member": { "nick": "x" } });
    no_author.as_object_mut().unwrap().remove("author");
    assert!(Message::new(&no_author, &c).member.is_none());
}

// parity: Message.constructor:reference, Message.constructor:referenced-cached-channel, Message.constructor:referenced-uncached, Message.constructor:referenced-null
#[test]
fn constructor_references() {
    let (c, g) = setup();
    let m = guild_message(
        &c,
        json!({ "message_reference": { "type": 0, "message_id": "400", "channel_id": "11", "guild_id": "100" },
                "referenced_message": { "id": "400", "channel_id": "11", "author": author("2"), "content": "original" } }),
    );
    let r = m.message_reference.unwrap();
    assert_eq!(
        (r.kind, r.message_id, r.channel_id, r.guild_id),
        (
            Some(MessageReferenceType::Default),
            Some(MessageId::new(400)),
            Some(ChannelId::new(11)),
            Some(GuildId::new(100))
        )
    );
    match &m.referenced_message {
        ReferencedMessage::Message(original) => assert_eq!(original.content, "original"),
        other => panic!("expected the message, got {other:?}"),
    }
    let channel = g.channels.get(&ChannelId::new(11)).unwrap();
    assert!(
        channel.messages().unwrap().has(&MessageId::new(400)),
        "merged into the channel cache"
    );

    let elsewhere = guild_message(
        &c,
        json!({ "referenced_message": { "id": "401", "channel_id": "99", "content": "far" } }),
    );
    assert!(matches!(&elsewhere.referenced_message, ReferencedMessage::Message(o) if o.content == "far"));
    let deleted = guild_message(&c, json!({ "referenced_message": null }));
    assert!(matches!(deleted.referenced_message, ReferencedMessage::Deleted));
    assert_eq!(deleted.to_json()["referencedMessage"], Value::Null);
    let plain = guild_message(&c, json!({}));
    assert!(matches!(plain.referenced_message, ReferencedMessage::NotReceived) && plain.message_reference.is_none());
    assert!(plain.to_json().get("referencedMessage").is_none());
    assert_eq!(plain.to_json()["messageReference"], Value::Null);
}

// parity: Message.constructor:snapshots, Message.constructor:snapshots-no-reference
#[test]
fn constructor_snapshots() {
    let (c, _) = setup();
    let m = guild_message(
        &c,
        json!({ "message_reference": { "type": 1, "message_id": "400", "channel_id": "12", "guild_id": "100" },
                "message_snapshots": [{ "message": { "content": "forwarded", "type": 0, "timestamp": "2021-01-01T00:00:00Z" } }] }),
    );
    let snapshots = m.message_snapshots.clone().unwrap();
    assert_eq!(snapshots[0].guild_id, Some(GuildId::new(100)));
    let fwd = &snapshots[0].message;
    assert_eq!(
        (fwd.id, fwd.channel_id, fwd.content.as_str()),
        (MessageId::new(400), ChannelId::new(12), "forwarded")
    );
    assert!(
        guild_message(&c, json!({ "message_snapshots": [{ "message": { "content": "x" } }] }))
            .message_snapshots
            .is_none()
    );
}

// parity: Message.update:content-group, Message.update:content-absent, Message.update:content-without-mentions, Message.update:mentions-users, Message.update:role-mentions
#[test]
fn update_content_and_mentions() {
    let (c, g) = setup();
    let mut m = guild_message(
        &c,
        json!({ "content": "hello <@4>", "mention_everyone": true, "mention_roles": ["50"],
                "mentions": [{ "id": "4", "username": "four", "discriminator": "0", "member": { "nick": "Fourth", "roles": [] } }] }),
    );
    assert_eq!(
        (m.content.as_str(), m.mention_everyone, m.role_mentions.clone()),
        ("hello <@4>", true, vec![RoleId::new(50)])
    );
    assert_eq!(
        m.mentions.iter().map(|u| u.id).collect::<Vec<_>>(),
        vec![UserId::new(4)]
    );
    assert!(c.users().has(&UserId::new(4)));
    assert_eq!(g.members.get(&UserId::new(4)).unwrap().nick.as_deref(), Some("Fourth"));
    m.update(&json!({ "pinned": true }), &c);
    assert_eq!(
        (
            m.content.as_str(),
            m.mention_everyone,
            m.mentions.len(),
            m.role_mentions.len()
        ),
        ("hello <@4>", true, 1, 1)
    );
    m.update(&json!({ "content": null }), &c);
    assert_eq!(
        (
            m.content.as_str(),
            m.mention_everyone,
            m.mentions.len(),
            m.role_mentions.len()
        ),
        ("", false, 0, 0)
    );
    m.update(&json!({ "content": "" }), &c);
    assert_eq!(m.content, "");
}

// parity: Message.update:mention-channels, Message.update:actor, Message.update:lobby-member, Message.update:purchase-notification, Message.update:role-subscription, Message.update:shared-client-theme, Message.update:call, Message.update:sticker-items
#[test]
fn update_structured_fields() {
    let c = client();
    let mut m = Message::new(&json!({ "id": "1", "channel_id": "99" }), &c);
    m.update(
        &json!({
            "mention_channels": [{ "guild_id": "100", "id": "11", "name": "general", "type": 0 }],
            "actor": author("8"),
            "lobby_member": { "additional_name": "Extra" },
            "purchase_notification": { "type": 0, "guild_product_purchase": { "listing_id": "9", "product_name": "Pack" } },
            "role_subscription_data": { "is_renewal": true, "role_subscription_listing_id": "3", "tier_name": "Gold", "total_months_subscribed": 4 },
            "shared_client_theme": { "base_mix": 50, "base_theme": 1, "colors": ["ff0000"], "gradient_angle": 90 },
            "call": { "ended_timestamp": "2021-01-01T00:00:00Z", "participants": ["1", "2"] },
            "sticker_items": [{ "id": "70", "name": "wave", "format_type": 1, "user": author("9") }]
        }),
        &c,
    );
    let mc = &m.mention_channels.clone().unwrap()[0];
    assert_eq!(
        (mc.guild_id, mc.id, mc.name.as_str(), mc.kind),
        (
            Some(GuildId::new(100)),
            ChannelId::new(11),
            "general",
            Some(ChannelType::GuildText)
        )
    );
    assert!(Arc::ptr_eq(
        m.actor.as_ref().unwrap(),
        &c.users().get(&UserId::new(8)).unwrap()
    ));
    assert_eq!(
        m.lobby_member.clone().unwrap().additional_name.as_deref(),
        Some("Extra")
    );
    let pn = m.purchase_notification.clone().unwrap();
    let purchase = pn.guild_product_purchase.unwrap();
    assert_eq!(
        (
            pn.kind,
            purchase.listing_id.map(|l| l.get()),
            purchase.product_name.as_deref()
        ),
        (Some(0), Some(9), Some("Pack"))
    );
    let rs = m.role_subscription_data.clone().unwrap();
    assert_eq!(
        (
            rs.is_renewal,
            rs.role_subscription_listing_id.map(|r| r.get()),
            rs.tier_name.as_str(),
            rs.total_months_subscribed
        ),
        (true, Some(3), "Gold", 4)
    );
    let theme = m.shared_client_theme.clone().unwrap();
    assert_eq!(
        (
            theme.base_mix,
            theme.base_theme,
            theme.colors.len(),
            theme.gradient_angle
        ),
        (50, Some(BaseThemeType::from_value(1)), 1, 90)
    );
    let call = m.call.clone().unwrap();
    assert_eq!(
        (call.ended_timestamp, call.participants.len()),
        (Some(1609459200000), 2)
    );
    assert_eq!(m.sticker_items.as_ref().map(|s| s[0].name.as_str()), Some("wave"));
    assert!(c.users().has(&UserId::new(9)), "the sticker user joins the cache");

    m.update(&json!({ "purchase_notification": { "type": 0 }, "shared_client_theme": null, "call": { "ended_timestamp": null, "participants": [] } }), &c);
    assert!(
        m.purchase_notification
            .clone()
            .unwrap()
            .guild_product_purchase
            .is_none()
    );
    assert!(m.shared_client_theme.is_none());
    assert_eq!(m.call.clone().unwrap().ended_timestamp, None);
    m.update(
        &json!({ "call": { "ended_timestamp": "garbage", "participants": [] } }),
        &c,
    );
    assert_eq!(
        m.call.clone().unwrap().ended_timestamp,
        None,
        "an invalid date gives null"
    );
}

// parity: Message.update:poll, Message.update:poll-null, Message.update:pinned, Message.update:edited-timestamp, Message.update:tts-partial, Message.update:attachments-partial, Message.update:embeds-partial, Message.update:flags-partial, Message.update:activity-partial, Message.update:application-partial, Message.update:application-id-partial, Message.update:components-partial, Message.update:position-partial
#[test]
fn update_partial_fields() {
    let c = client();
    let mut m = Message::new(&json!({ "id": "1", "channel_id": "99" }), &c);
    m.update(
        &json!({
            "poll": { "question": { "text": "Q?" }, "answers": [{ "answer_id": 1, "poll_media": { "text": "A" } }], "expiry": "2021-01-02T00:00:00Z",
                      "allow_multiselect": false, "layout_type": 1 },
            "pinned": 1, "edited_timestamp": "2021-01-01T00:00:00Z", "tts": false,
            "attachments": [{ "id": "1", "filename": "a.png", "size": 1, "url": "u", "proxy_url": "p" }],
            "embeds": [{ "title": "T" }], "flags": 64, "activity": { "type": 1, "party_id": "p" },
            "application": { "id": "7", "name": "App", "description": "", "icon": null }, "application_id": "7",
            "components": [{ "type": 1, "components": [] }], "position": 3
        }),
        &c,
    );
    assert_eq!(m.poll.as_ref().map(|p| p.expiry), Some(Some(1609545600000)));
    assert_eq!(
        (m.pinned, m.edited_timestamp, m.tts),
        (Some(true), Some(1609459200000), Some(false))
    );
    assert_eq!(
        (m.attachments.len(), m.embeds.len(), m.flags),
        (1, 1, MessageFlags::EPHEMERAL)
    );
    assert_eq!(m.activity.as_ref().map(|a| a.kind), Some(MessageActivityType::Join));
    assert!(m.application.is_some());
    assert_eq!(
        (m.application_id, m.components.as_ref().map(Vec::len), m.position),
        (Some(ApplicationId::new(7)), Some(1), Some(3))
    );

    let before = format!("{m:?}");
    m.update(&json!({}), &c);
    assert_eq!(format!("{m:?}"), before, "an empty payload changes nothing");

    m.update(
        &json!({ "poll": null, "pinned": 0, "edited_timestamp": null, "attachments": [], "embeds": [], "flags": 0, "activity": null,
                 "application_id": null, "components": [], "position": null }),
        &c,
    );
    assert!(m.poll.is_none(), "the Rust port stores no poll");
    assert_eq!(
        (m.pinned, m.edited_timestamp),
        (Some(false), Some(1609459200000)),
        "a null edit date keeps the previous one"
    );
    assert_eq!(
        (m.attachments.len(), m.embeds.len(), m.flags, m.activity.is_none()),
        (0, 0, MessageFlags::empty(), true)
    );
    assert_eq!(
        (m.application_id, m.components.as_ref().map(Vec::len), m.position),
        (None, Some(0), None)
    );
    m.update(&json!({ "poll": { "question": { "text": "Q" }, "answers": [], "expiry": null, "allow_multiselect": true, "layout_type": 1 } }), &c);
    assert_eq!(m.poll.as_ref().map(|p| p.expiry), Some(None));
}

// parity: Message.update:reactions-key, Message.update:reactions-merge
#[test]
fn update_reactions() {
    let c = client();
    let mut m = Message::new(
        &json!({ "id": "1", "channel_id": "99", "reactions": [
            { "emoji": { "id": null, "name": "👍" }, "count": 2, "me": true, "me_burst": false, "burst_colors": [], "count_details": { "burst": 0, "normal": 2 } },
            { "emoji": { "id": "77", "name": "party" }, "count": 1, "me": false, "me_burst": true, "burst_colors": ["#fff"], "count_details": { "burst": 1, "normal": 0 } },
            // A deleted custom emoji has a null name: Eris's template literal writes "null".
            { "emoji": { "id": "78", "name": null }, "count": 1, "me": false, "me_burst": false, "burst_colors": [], "count_details": { "burst": 0, "normal": 1 } }
        ] }),
        &c,
    );
    assert_eq!(
        m.reactions.keys().cloned().collect::<Vec<_>>(),
        vec!["👍".to_string(), "party:77".to_string(), "null:78".to_string()]
    );
    assert_eq!((m.reactions["👍"].count, m.reactions["👍"].me), (2, true));
    assert_eq!(
        (
            m.reactions["party:77"].me_burst,
            m.reactions["party:77"].count_details.burst
        ),
        (true, 1)
    );
    let j = m.to_json();
    assert_eq!(
        j["reactions"]["party:77"],
        json!({ "burst_colors": ["#fff"], "count": 1, "count_details": { "burst": 1, "normal": 0 }, "me": false, "me_burst": true })
    );
    m.update(&json!({ "reactions": [{ "emoji": { "name": "🔥" }, "count": 1, "me": false, "me_burst": false, "burst_colors": [], "count_details": { "burst": 0, "normal": 1 } }] }), &c);
    assert_eq!(m.reactions.len(), 4, "merged, nothing removed");
}

// parity: Message.update:resolved-users, Message.update:resolved-members, Message.update:resolved-members-no-guild, Message.update:resolved-roles, Message.update:resolved-channels
#[test]
fn update_resolved() {
    let (c, g) = setup();
    let resolved = json!({
        "users": { "1": author("1"), "6": author("6") },
        "members": { "6": { "nick": "Six", "roles": [] } },
        "roles": { "60": { "id": "60", "name": "picked", "permissions": "0" } },
        "channels": { "12": { "id": "12", "type": 0, "name": "random" }, "88": { "id": "88", "type": 0, "name": "unknown" } }
    });
    let m = guild_message(&c, json!({ "resolved": resolved.clone() }));
    let r = m.resolved.clone().unwrap();
    assert_eq!(r.users.as_ref().unwrap().len(), 2);
    assert!(c.users().has(&UserId::new(6)));
    let members = r.members.unwrap();
    assert_eq!(members.get(&UserId::new(6)).unwrap().nick.as_deref(), Some("Six"));
    assert!(g.members.has(&UserId::new(6)), "merged into the guild");
    let role = r.roles.unwrap().get(&RoleId::new(60)).unwrap();
    assert_eq!((role.name.as_str(), role.guild_id), ("picked", GuildId::new(100)));
    let channels = r.channels.unwrap();
    assert!(matches!(&channels[0], AnyChannel::Text(_)), "the cached channel");
    // The copy has a message cache of its own: sharing the channel's cache would let a cached
    // message keep its channel's cache alive (an Arc cycle).
    let cached = c.get_channel(ChannelId::new(12)).unwrap();
    let probe = guild_message(&c, json!({ "id": "777", "channel_id": "12" }));
    cached.messages().unwrap().add(probe, false);
    assert!(channels[0].messages().unwrap().is_empty());
    assert_eq!(
        channels[0].messages().unwrap().limit(),
        cached.messages().unwrap().limit()
    );
    assert!(
        matches!(&channels[1], AnyChannel::Unknown(ch) if ch.id == ChannelId::new(88)),
        "a generic channel"
    );

    let elsewhere = Message::new(
        &json!({ "id": "1", "channel_id": "99", "guild_id": "300", "resolved": resolved }),
        &c,
    );
    let r = elsewhere.resolved.clone().unwrap();
    assert!(r.members.is_none(), "unknown guild: members are dropped");
    assert_eq!(
        r.roles.unwrap().get(&RoleId::new(60)).unwrap().guild_id,
        GuildId::new(300)
    );
}

// parity: Message.update:thread-cached, Message.update:thread-uncached
#[test]
fn update_thread() {
    let (c, g) = setup();
    let m = guild_message(
        &c,
        json!({ "thread": { "id": "20", "type": 11, "name": "renamed thread", "parent_id": "11" } }),
    );
    assert_eq!(
        m.thread.as_ref().and_then(|t| t.name().map(str::to_string)),
        Some("renamed thread".to_string())
    );
    assert_eq!(
        g.threads.get(&ChannelId::new(20)).unwrap().thread().name,
        "renamed thread"
    );
    let fresh = guild_message(
        &c,
        json!({ "thread": { "id": "21", "type": 11, "name": "new", "parent_id": "11", "guild_id": "100" } }),
    );
    assert!(matches!(fresh.thread.as_deref(), Some(AnyChannel::PublicThread(_))));
    assert!(!g.threads.has(&ChannelId::new(21)), "not inserted in the cache");
}

// parity: Message.get:channelMentions:empty, Message.get:channelMentions:parse, Message.get:channelMentions:memoized
#[test]
fn channel_mentions() {
    let c = client();
    let mut m = Message::new(&json!({ "id": "1", "channel_id": "99" }), &c);
    assert!(m.channel_mentions().is_empty());
    m.update(&json!({ "content": "no mention here", "mentions": [] }), &c);
    assert!(m.channel_mentions().is_empty());
    m.update(
        &json!({ "content": "<#11> and <#12> then <#11> <#x>", "mentions": [] }),
        &c,
    );
    assert_eq!(
        m.channel_mentions(),
        vec![ChannelId::new(11), ChannelId::new(12), ChannelId::new(11)]
    );
    m.update(&json!({ "content": "<#13>", "mentions": [] }), &c);
    assert_eq!(
        m.channel_mentions(),
        vec![ChannelId::new(13)],
        "recomputed from the current content"
    );
}

// parity: Message.get:cleanContent:no-content, Message.get:cleanContent:emojis, Message.get:cleanContent:author-mention, Message.get:cleanContent:user-mentions, Message.get:cleanContent:role-mentions, Message.get:cleanContent:channel-mentions, Message.get:cleanContent:no-author
#[test]
fn clean_content() {
    let (c, _) = setup();
    assert_eq!(guild_message(&c, json!({})).clean_content().unwrap(), "");
    let m = guild_message(
        &c,
        json!({ "content": "<:smile:1> <a:wave:2> <@1> <@!1> <@2> <@!3> <@&50> <@&51> <#12> <#12> <#99>", "mention_roles": ["50", "51"],
                "mentions": [author("2"), { "id": "3", "username": "three", "discriminator": "0" }] }),
    );
    assert_eq!(
        m.clean_content().unwrap(),
        ":smile: :wave: @Auth @Auth @friend @three @mods @deleted-role #random #random <#99>",
        "a cached mentioned user keeps its cached name"
    );
    let mut no_author = json!({ "id": "1", "channel_id": "99", "content": "<@1> <:e:5>", "mentions": [] });
    no_author.as_object_mut().unwrap().remove("author");
    assert_eq!(Message::new(&no_author, &c).clean_content().unwrap(), "<@1> :e:");
}

// parity: Message.get:jumpLink:guild, Message.get:jumpLink:dm
#[test]
fn jump_links() {
    let (c, _) = setup();
    assert_eq!(
        guild_message(&c, json!({})).jump_link(),
        "https://discord.com/channels/100/11/500"
    );
    let dm = Message::new(&json!({ "id": "7", "channel_id": "99" }), &c);
    assert_eq!(dm.jump_link(), "https://discord.com/channels/@me/99/7");
}

// parity: Message.toJSON:props
#[test]
fn json_form() {
    let (c, _) = setup();
    let m = guild_message(
        &c,
        json!({ "content": "hi", "mentions": [], "mention_roles": [], "nonce": "n", "pinned": false, "tts": false, "position": 1,
                "attachments": [], "embeds": [],
                "edited_timestamp": "2021-01-01T00:00:00Z", "webhook_id": "9", "sticker_items": [], "call": { "participants": [] },
                "activity": { "type": 1 }, "application": { "id": "7", "name": "A" }, "role_subscription_data": { "tier_name": "t" },
                "shared_client_theme": { "colors": [] }, "poll": { "question": { "text": "q" }, "answers": [], "expiry": null, "allow_multiselect": false, "layout_type": 1 },
                "referenced_message": null, "thread": { "id": "20", "type": 11 } }),
    );
    let j = m.to_json();
    for key in [
        "id",
        "createdAt",
        "activity",
        "application",
        "attachments",
        "author",
        "call",
        "content",
        "editedTimestamp",
        "embeds",
        "flags",
        "guildID",
        "interactionMetadata",
        "member",
        "mentionEveryone",
        "mentions",
        "messageReference",
        "nonce",
        "pinned",
        "poll",
        "position",
        "reactions",
        "referencedMessage",
        "roleMentions",
        "roleSubscriptionData",
        "sharedClientTheme",
        "stickerItems",
        "thread",
        "timestamp",
        "tts",
        "type",
        "webhookID",
    ] {
        assert!(j.get(key).is_some(), "missing {key}");
    }
    assert!(j.get("stickers").is_none(), "deprecated");
    // Eris's key order: referencedMessage after reactions, thread after stickerItems.
    let keys: Vec<&str> = j.as_object().unwrap().keys().map(String::as_str).collect();
    let at = |k: &str| keys.iter().position(|x| *x == k).unwrap();
    assert!(at("reactions") < at("referencedMessage") && at("referencedMessage") < at("roleMentions"));
    assert!(at("stickerItems") < at("thread") && at("thread") < at("timestamp"));
    assert_eq!(
        (j["guildID"].clone(), j["type"].clone(), j["member"]["nick"].clone()),
        (json!("100"), json!(0), json!("Auth"))
    );
    // What Eris never assigned stays out, and what it received as null is written as null.
    let bare = Message::new(
        &json!({ "id": "5", "channel_id": "300", "shared_client_theme": null, "nonce": null, "tts": null,
                 "message_reference": { "type": 0, "message_id": "4", "channel_id": "300" } }),
        &c,
    );
    let j = bare.to_json();
    for key in [
        "author",
        "attachments",
        "embeds",
        "mentions",
        "mentionEveryone",
        "roleMentions",
        "activity",
        "position",
    ] {
        assert!(j.get(key).is_none(), "{key} was never assigned");
    }
    for key in ["sharedClientTheme", "nonce", "tts"] {
        assert_eq!(j.get(key), Some(&Value::Null), "{key}");
    }
    assert_eq!(
        j["messageReference"],
        json!({ "type": 0, "messageID": "4", "channelID": "300" })
    );
}

// parity: parseInteractionMetadata:base, parseInteractionMetadata:owners, parseInteractionMetadata:original-response-partial, parseInteractionMetadata:command-target-user, parseInteractionMetadata:command-target-message, parseInteractionMetadata:component, parseInteractionMetadata:modal-triggering, parseInteractionMetadata:other-types
#[test]
fn interaction_metadata() {
    let c = client();
    let command = parse_interaction_metadata(
        &c,
        &json!({ "id": "1", "type": 2, "user": author("5"), "authorizing_integration_owners": { "0": "100", "1": "5" },
                 "original_response_message_id": "9", "target_user": author("6"), "target_message_id": "10", "interacted_message_id": "11" }),
    );
    assert_eq!(
        (command.id.get(), command.kind, command.user.as_ref().map(|u| u.id)),
        (1, Some(InteractionType::ApplicationCommand), Some(UserId::new(5)))
    );
    assert!(c.users().has(&UserId::new(5)) && c.users().has(&UserId::new(6)));
    let owners = &command.authorizing_integration_owners;
    assert_eq!(
        (owners.guild_install, owners.user_install),
        (Some(Snowflake::new(100)), Some(Snowflake::new(5)))
    );
    assert_eq!(
        (command.original_response_message_id, command.target_message_id),
        (Some(MessageId::new(9)), Some(MessageId::new(10)))
    );
    assert_eq!(
        (
            command.target_user.as_ref().map(|u| u.id),
            command.interacted_message_id
        ),
        (Some(UserId::new(6)), None)
    );
    // The users are written in their JSON form, as JSON.stringify writes Eris's User objects.
    let j = serde_json::to_value(&command).unwrap();
    assert_eq!(j["user"]["id"], "5");
    assert_eq!(j["targetUser"]["id"], "6");
    assert_eq!(
        j["targetUser"]["username"],
        c.users().get(&UserId::new(6)).unwrap().username
    );
    let bare_command = parse_interaction_metadata(&c, &json!({ "id": "1", "type": 2 }));
    assert_eq!(
        (
            bare_command.target_user.is_none(),
            bare_command.target_message_id,
            bare_command.original_response_message_id
        ),
        (true, None, None)
    );
    assert_eq!(
        (
            bare_command.authorizing_integration_owners.guild_install,
            bare_command.authorizing_integration_owners.user_install
        ),
        (None, None)
    );

    let component = parse_interaction_metadata(
        &c,
        &json!({ "id": "2", "type": 3, "interacted_message_id": "12", "target_message_id": "13" }),
    );
    assert_eq!(
        (component.interacted_message_id, component.target_message_id),
        (Some(MessageId::new(12)), None)
    );
    let modal = parse_interaction_metadata(
        &c,
        &json!({ "id": "3", "type": 5, "triggering_interaction_metadata": { "id": "2", "type": 3, "interacted_message_id": "12" } }),
    );
    let trigger = modal.triggering_interaction_metadata.unwrap();
    assert_eq!(
        (trigger.id.get(), trigger.interacted_message_id),
        (2, Some(MessageId::new(12)))
    );
    let ping = parse_interaction_metadata(
        &c,
        &json!({ "id": "4", "type": 4, "target_message_id": "13", "interacted_message_id": "12" }),
    );
    assert_eq!(
        (
            ping.target_message_id,
            ping.interacted_message_id,
            ping.triggering_interaction_metadata.is_none()
        ),
        (None, None, true)
    );

    let m = Message::new(
        &json!({ "id": "1", "channel_id": "99", "interaction_metadata": { "id": "1", "type": 2 } }),
        &c,
    );
    assert_eq!(m.interaction_metadata.map(|i| i.id.get()), Some(1));
}
