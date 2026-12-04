//! Tests of `Member`: construction with and without a guild, partial updates (including voice
//! state payloads), getters delegated to the user, image URLs and the JSON form.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{ActivityType, MemberFlags, Permissions};
use crate::id::{ChannelId, GuildId, RoleId, UserId};
use crate::structures::guild::Guild;
use crate::structures::member::{Member, MemberCtx};
use crate::test_util::client;
use crate::util::collection::ToJson;

const CDN: &str = "https://cdn.discordapp.com";

fn setup() -> (Client, Arc<Guild>) {
    let c = client();
    let g = c
        .guilds()
        .add_raw(
            &json!({ "id": "100", "owner_id": "999", "channels": [{ "id": "10", "type": 2, "name": "voice" }],
                     "roles": [{ "id": "100", "permissions": "1024" }, { "id": "50", "permissions": "2048" }] }),
            &c,
            false,
        )
        .unwrap();
    (c, g)
}

fn ctx<'a>(c: &'a Client, g: &'a Guild) -> MemberCtx<'a> {
    MemberCtx {
        client: c,
        guild: Some((g.id, &g.voice_states)),
    }
}

fn no_guild(c: &Client) -> MemberCtx<'_> {
    MemberCtx { client: c, guild: None }
}

fn user(id: &str) -> Value {
    json!({ "id": id, "username": format!("user{id}"), "discriminator": "0" })
}

// parity: Member.constructor:defaults, Member.constructor:id-from-user, Member.constructor:user-added, Member.constructor:user-from-cache, Member.constructor:user-missing-throws
#[test]
fn constructor_with_a_guild() {
    let (c, g) = setup();
    let m = Member::new(&json!({ "user": user("1") }), ctx(&c, &g)).unwrap();
    assert_eq!((m.id, m.guild_id), (UserId::new(1), Some(GuildId::new(100))));
    assert_eq!((m.nick.clone(), m.roles.len()), (None, 0));
    assert!(c.users().has(&UserId::new(1)), "the user was added to the cache");

    let cached = c.users().get(&UserId::new(1)).unwrap();
    let again = Member::new(&json!({ "id": "1" }), ctx(&c, &g)).unwrap();
    assert!(
        Arc::ptr_eq(again.user.as_ref().unwrap(), &cached),
        "the cached user is reused"
    );

    let err = Member::new(&json!({ "id": "2" }), ctx(&c, &g)).unwrap_err();
    assert_eq!(err.to_string(), "User associated with Member not found: 2");
}

// parity: Member.constructor:no-guild-user, Member.constructor:no-guild-no-user
#[test]
fn constructor_without_a_guild() {
    let c = client();
    c.users().add_raw(&user("1"), &c, false).unwrap();
    let m = Member::new(&json!({ "user": { "id": "1", "username": "renamed" } }), no_guild(&c)).unwrap();
    assert_eq!(
        (m.guild_id, m.user.as_ref().map(|u| u.username.as_str())),
        (None, Some("renamed"))
    );
    assert_eq!(
        c.users().get(&UserId::new(1)).unwrap().username,
        "renamed",
        "merged into the cache"
    );
    let lone = Member::new(&json!({ "id": "3" }), no_guild(&c)).unwrap();
    assert!(lone.user.is_none());
}

// parity: Member.update:status-partial, Member.update:joined-at, Member.update:client-status-defaults, Member.update:activities-partial, Member.update:premium-since, Member.update:nick-partial, Member.update:roles-partial, Member.update:pending-partial, Member.update:avatar-partial, Member.update:decoration-partial, Member.update:banner-partial, Member.update:collectibles-partial, Member.update:timeout, Member.update:flags-partial
#[test]
fn update_applies_only_present_fields() {
    let (c, g) = setup();
    let mut m = Member::new(&json!({ "user": user("1") }), ctx(&c, &g)).unwrap();
    m.update(
        &json!({
            "status": "dnd", "joined_at": "2021-01-01T00:00:00Z", "client_status": { "mobile": "dnd" },
            "activities": [{ "name": "a", "type": 0 }, { "name": "b", "type": 2 }], "premium_since": "2021-01-02T00:00:00Z",
            "nick": "Nick", "roles": ["50"], "pending": true, "avatar": "av",
            "avatar_decoration_data": { "asset": "deco", "sku_id": "1" }, "banner": "bn",
            "collectibles": { "nameplate": { "asset": "plates/x/", "label": "", "palette": "red", "sku_id": "2" } },
            "communication_disabled_until": "2021-01-03T00:00:00Z", "flags": 2
        }),
        ctx(&c, &g),
    );
    assert_eq!(
        m.status.as_ref().map(|s| s.as_str().to_string()),
        Some("dnd".to_string())
    );
    assert_eq!(
        (m.joined_at, m.premium_since, m.communication_disabled_until),
        (Some(1609459200000), Some(1609545600000), Some(1609632000000))
    );
    let cs = m.client_status.clone().unwrap();
    assert_eq!(
        (cs.web.as_str(), cs.desktop.as_str(), cs.mobile.as_str()),
        ("offline", "offline", "dnd")
    );
    assert_eq!(m.activities.as_ref().map(Vec::len), Some(2));
    assert_eq!(
        (m.nick.as_deref(), m.roles.clone(), m.pending),
        (Some("Nick"), vec![RoleId::new(50)], Some(true))
    );
    assert_eq!(
        (m.avatar.as_deref(), m.guild_banner.as_deref()),
        (Some("av"), Some("bn"))
    );
    assert_eq!(
        m.guild_avatar_decoration_data.as_ref().map(|d| d.asset.as_str()),
        Some("deco")
    );
    assert!(m.guild_collectibles.as_ref().unwrap().nameplate.is_some());
    assert_eq!(m.flags, Some(MemberFlags::from_bits_retain(2)));

    let before = format!("{m:?}");
    m.update(&json!({}), ctx(&c, &g));
    assert_eq!(format!("{m:?}"), before, "an empty payload changes nothing");

    m.update(
        &json!({ "joined_at": null, "premium_since": null, "communication_disabled_until": null, "nick": null, "avatar": null,
                 "banner": null, "roles": [], "activities": [] }),
        ctx(&c, &g),
    );
    assert_eq!(
        (m.joined_at, m.premium_since, m.communication_disabled_until),
        (None, None, None)
    );
    assert_eq!(
        (m.nick.clone(), m.avatar.clone(), m.guild_banner.clone(), m.roles.len()),
        (None, None, None, 0)
    );
    m.update(&json!({ "joined_at": "2021-01-01T00:00:00Z" }), ctx(&c, &g));
    m.update(&json!({ "joined_at": "" }), ctx(&c, &g));
    assert_eq!(m.joined_at, None, "an empty date gives null");
}

#[test]
fn activities_that_do_not_fit_the_type_are_kept() {
    let (c, g) = setup();
    let mut m = Member::new(&json!({ "user": user("2"), "roles": [] }), ctx(&c, &g)).unwrap();
    // The second activity has a creation time as a string and a one-number party size: Eris keeps
    // it as sent, so the list is not dropped and its other keys stay readable.
    m.update(
        &json!({ "activities": [
            { "name": "a", "type": 0, "created_at": 1 },
            { "name": "b", "type": 3, "created_at": "x", "party": { "size": [1] }, "state": "s" },
            "not an activity"
        ] }),
        ctx(&c, &g),
    );
    let activities = m.activities.as_ref().unwrap();
    assert_eq!(activities.len(), 2);
    assert_eq!((activities[0].name.as_str(), activities[0].created_at), ("a", 1));
    let odd = &activities[1];
    assert_eq!(
        (odd.name.as_str(), odd.kind, odd.created_at),
        ("b", ActivityType::Watching, 0)
    );
    assert_eq!(odd.extra["party"], json!({ "size": [1] }));
    assert_eq!(odd.extra["state"], "s");
}

#[test]
fn json_forms_write_received_keys_only() {
    let (c, g) = setup();
    // Eris's User assigns each property only when the payload has the key, null included.
    let partial = crate::structures::user::User::new(&json!({ "id": "7", "avatar": null }), &c);
    let j = partial.to_json();
    assert_eq!(j["avatar"], Value::Null);
    for key in ["username", "discriminator", "globalName", "banner", "publicFlags"] {
        assert!(j.get(key).is_none(), "{key}");
    }
    let me = crate::structures::extended_user::ExtendedUser::new(
        &json!({ "id": "8", "username": "bot", "discriminator": "0", "email": null }),
        &c,
    );
    assert_eq!(me.to_json()["email"], Value::Null);
    assert!(me.to_json().get("locale").is_none());
    // A member from a presence: nick and roles always, the rest once received.
    let m = Member::new(&json!({ "user": user("9"), "status": "online" }), ctx(&c, &g)).unwrap();
    let j = m.to_json();
    assert_eq!((j["nick"].clone(), j["roles"].clone()), (Value::Null, json!([])));
    for key in [
        "avatar",
        "joinedAt",
        "premiumSince",
        "communicationDisabledUntil",
        "pending",
    ] {
        assert!(j.get(key).is_none(), "{key}");
    }
    let m = Member::new(
        &json!({ "user": user("10"), "roles": [], "joined_at": null, "avatar": null, "communication_disabled_until": null }),
        ctx(&c, &g),
    )
    .unwrap();
    let j = m.to_json();
    for key in ["avatar", "joinedAt", "communicationDisabledUntil"] {
        assert_eq!(j[key], Value::Null, "{key}");
    }
}

// parity: Member.update:user-updated, Member.update:user-null-update
#[test]
fn update_with_a_nested_user() {
    let (c, g) = setup();
    let mut m = Member::new(&json!({ "user": user("1") }), ctx(&c, &g)).unwrap();
    m.update(&json!({ "user": { "id": "1", "username": "new name" } }), ctx(&c, &g));
    assert_eq!(c.users().get(&UserId::new(1)).unwrap().username, "new name");
    assert_eq!(m.username().as_deref(), Some("new name"));

    let mut lone = Member::new(&json!({ "id": "7" }), no_guild(&c)).unwrap();
    assert!(lone.user.is_none());
    lone.update(&json!({ "user": user("7") }), no_guild(&c));
    assert_eq!(
        lone.user.as_ref().map(|u| u.id),
        Some(UserId::new(7)),
        "the Rust port creates the user"
    );
}

// parity: Member.update:voice-new-added, Member.update:voice-existing-updates, Member.update:voice-leave-deletes, Member.update:voice-null-channel-muted, Member.update:voice-member-unwrap, Member.update:voice-no-guild
#[test]
fn update_with_voice_state_payloads() {
    let (c, g) = setup();
    let mut m = Member::new(&json!({ "user": user("1") }), ctx(&c, &g)).unwrap();
    m.update(
        &json!({ "channel_id": "10", "session_id": "s", "member": { "nick": "In voice" } }),
        ctx(&c, &g),
    );
    let state = g.voice_states.get(&UserId::new(1)).unwrap();
    assert_eq!(
        (state.channel_id, state.session_id.as_deref()),
        (Some(ChannelId::new(10)), Some("s"))
    );
    assert_eq!(
        m.nick.as_deref(),
        Some("In voice"),
        "the nested member is the member payload"
    );

    m.update(&json!({ "channel_id": "10", "self_mute": true }), ctx(&c, &g));
    assert!(g.voice_states.get(&UserId::new(1)).unwrap().self_mute);

    m.update(
        &json!({ "channel_id": null, "mute": false, "deaf": false }),
        ctx(&c, &g),
    );
    assert!(!g.voice_states.has(&UserId::new(1)), "leaving deletes the state");

    m.update(&json!({ "channel_id": null, "mute": true }), ctx(&c, &g));
    let muted = g.voice_states.get(&UserId::new(1)).unwrap();
    assert!(muted.mute && muted.channel_id.is_none());

    let mut lone = Member::new(&json!({ "user": user("2") }), no_guild(&c)).unwrap();
    lone.update(
        &json!({ "channel_id": "10", "nick": "outer", "member": { "nick": "inner" } }),
        no_guild(&c),
    );
    assert_eq!(
        lone.nick.as_deref(),
        Some("outer"),
        "without a guild the voice branch is skipped"
    );
    assert!(!g.voice_states.has(&UserId::new(2)));
}

// parity: Member.get:accentColor:passthrough, Member.get:bot:passthrough, Member.get:createdAt:passthrough, Member.get:defaultAvatar:passthrough, Member.get:defaultAvatarURL:passthrough, Member.get:discriminator:passthrough, Member.get:globalName:passthrough, Member.get:username:passthrough, Member.get:staticAvatarURL:passthrough, Member.get:mention:format
#[test]
fn getters_delegate_to_the_user() {
    let (c, g) = setup();
    let m = Member::new(
        &json!({ "avatar": "guild-avatar", "user": { "id": "1", "username": "u", "discriminator": "0", "global_name": "Global",
                 "bot": true, "accent_color": 255, "avatar": "own" } }),
        ctx(&c, &g),
    )
    .unwrap();
    let u = c.users().get(&UserId::new(1)).unwrap();
    assert_eq!(
        (m.accent_color(), m.bot(), m.created_at()),
        (Some(255), true, u.id.created_at())
    );
    assert_eq!(
        (m.default_avatar(), m.default_avatar_url()),
        (Some(u.default_avatar()), Some(u.default_avatar_url()))
    );
    assert_eq!(
        (
            m.discriminator().as_deref(),
            m.global_name().as_deref(),
            m.username().as_deref()
        ),
        (Some("0"), Some("Global"), Some("u"))
    );
    assert_eq!(
        m.static_avatar_url().unwrap().unwrap(),
        format!("{CDN}/avatars/1/own.jpg?size=128"),
        "the guild avatar is ignored"
    );
    assert_eq!(m.mention(), "<@!1>");
}

// parity: Member.get:avatarURL:guild-avatar, Member.get:avatarURL:fallback, Member.dynamicAvatarURL:formatted, Member.dynamicAvatarURL:fallback, Member.get:banner:guild-first, Member.get:bannerURL:guild-banner, Member.get:bannerURL:fallback, Member.dynamicBannerURL:formatted, Member.dynamicBannerURL:fallback
#[test]
fn avatar_and_banner_urls() {
    let (c, g) = setup();
    let mut m = Member::new(
        &json!({ "avatar": "ga", "banner": "gb", "user": { "id": "1", "username": "u", "discriminator": "0", "avatar": "ua", "banner": "ub" } }),
        ctx(&c, &g),
    )
    .unwrap();
    assert_eq!(
        m.avatar_url().unwrap(),
        format!("{CDN}/guilds/100/users/1/avatars/ga.jpg?size=128")
    );
    assert_eq!(
        m.dynamic_avatar_url(Some("png"), Some(64)).unwrap(),
        format!("{CDN}/guilds/100/users/1/avatars/ga.png?size=64")
    );
    assert_eq!(m.banner().as_deref(), Some("gb"));
    assert_eq!(
        m.banner_url().unwrap().unwrap(),
        format!("{CDN}/guilds/100/users/1/banners/gb.jpg?size=128")
    );
    assert_eq!(
        m.dynamic_banner_url(Some("webp"), None).unwrap().unwrap(),
        format!("{CDN}/guilds/100/users/1/banners/gb.webp?size=128")
    );
    m.update(&json!({ "avatar": null, "banner": null }), ctx(&c, &g));
    assert_eq!(m.avatar_url().unwrap(), format!("{CDN}/avatars/1/ua.jpg?size=128"));
    assert_eq!(
        m.dynamic_avatar_url(Some("png"), Some(64)).unwrap(),
        format!("{CDN}/avatars/1/ua.png?size=64")
    );
    assert_eq!(m.banner().as_deref(), Some("ub"));
    assert_eq!(
        m.banner_url().unwrap().unwrap(),
        format!("{CDN}/banners/1/ub.jpg?size=128")
    );
    assert_eq!(
        m.dynamic_banner_url(Some("png"), Some(32)).unwrap().unwrap(),
        format!("{CDN}/banners/1/ub.png?size=32")
    );
}

// parity: Member.get:avatarDecorationData:guild-first, Member.get:avatarDecorationURL:guild, Member.get:avatarDecorationURL:fallback, Member.get:collectibles:guild-first, Member.get:animatedNameplateURL:url, Member.get:animatedNameplateURL:null-without-nameplate, Member.get:staticNameplateURL:url, Member.get:staticNameplateURL:null-without-nameplate
#[test]
fn decorations_and_nameplates() {
    let (c, g) = setup();
    let plate = |asset: &str| json!({ "nameplate": { "asset": asset, "label": "", "palette": "red", "sku_id": "2" } });
    let mut m = Member::new(
        &json!({ "avatar_decoration_data": { "asset": "guild-deco", "sku_id": "1" }, "collectibles": plate("guild/"),
                 "user": { "id": "1", "username": "u", "discriminator": "0",
                           "avatar_decoration_data": { "asset": "user-deco", "sku_id": "1" }, "collectibles": plate("user/") } }),
        ctx(&c, &g),
    )
    .unwrap();
    assert_eq!(
        m.avatar_decoration_data().map(|d| d.asset),
        Some("guild-deco".to_string())
    );
    assert_eq!(
        m.avatar_decoration_url().unwrap().unwrap(),
        format!("{CDN}/avatar-decoration-presets/guild-deco.png?size=128")
    );
    assert_eq!(
        m.animated_nameplate_url().unwrap(),
        format!("{CDN}/assets/collectibles/guild/asset.webm")
    );
    assert_eq!(
        m.static_nameplate_url().unwrap(),
        format!("{CDN}/assets/collectibles/guild/static.png")
    );
    m.update(
        &json!({ "avatar_decoration_data": null, "collectibles": null }),
        ctx(&c, &g),
    );
    assert_eq!(
        m.avatar_decoration_data().map(|d| d.asset),
        Some("user-deco".to_string())
    );
    assert_eq!(
        m.avatar_decoration_url().unwrap().unwrap(),
        format!("{CDN}/avatar-decoration-presets/user-deco.png?size=128")
    );
    assert_eq!(
        m.collectibles().and_then(|c| c.nameplate).map(|p| p.asset),
        Some("user/".to_string())
    );
    assert_eq!(
        m.static_nameplate_url().unwrap(),
        format!("{CDN}/assets/collectibles/user/static.png")
    );
    c.users().update(&json!({ "id": "1", "collectibles": {} }), &c).unwrap();
    assert!(m.animated_nameplate_url().is_none() && m.static_nameplate_url().is_none());
}

// parity: Member.get:game:first-activity, Member.get:game:null, Member.get:permissions:delegates, Member.get:voiceState:cached, Member.get:voiceState:empty, Member.get:voiceState:empty-id-bug
#[test]
fn game_permissions_and_voice_state() {
    let (c, g) = setup();
    let mut m = Member::new(&json!({ "user": user("1"), "roles": ["50"] }), ctx(&c, &g)).unwrap();
    assert!(m.game().is_none());
    m.update(&json!({ "activities": [] }), ctx(&c, &g));
    assert!(m.game().is_none());
    m.update(
        &json!({ "activities": [{ "name": "first", "type": 0 }, { "name": "second", "type": 0 }] }),
        ctx(&c, &g),
    );
    assert_eq!(m.game().map(|a| a.name.as_str()), Some("first"));
    assert_eq!(
        m.permissions().unwrap().allow,
        Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES
    );
    assert_eq!(m.permissions().unwrap(), g.permissions_of_member(&m));

    let empty = m.voice_state();
    assert_eq!(
        (empty.id, empty.channel_id, empty.session_id.clone()),
        (UserId::new(1), None, None)
    );
    assert!(
        !empty.mute
            && !empty.deaf
            && !empty.self_mute
            && !empty.self_deaf
            && !empty.self_stream
            && !empty.self_video
            && !empty.suppress
    );
    m.update(&json!({ "channel_id": "10", "deaf": true }), ctx(&c, &g));
    let state = m.voice_state();
    assert_eq!((state.channel_id, state.deaf), (Some(ChannelId::new(10)), true));
}

// parity: Member.toJSON:props
#[test]
fn json_form() {
    let (c, g) = setup();
    let m = Member::new(
        &json!({ "user": user("1"), "nick": null, "roles": ["50"], "joined_at": "2021-01-01T00:00:00Z", "premium_since": null,
                 "pending": false, "avatar": "a", "banner": "b", "communication_disabled_until": "2021-01-03T00:00:00Z",
                 "status": "online", "activities": [] }),
        ctx(&c, &g),
    )
    .unwrap();
    let j = m.to_json();
    for key in [
        "id",
        "createdAt",
        "activities",
        "avatar",
        "banner",
        "communicationDisabledUntil",
        "joinedAt",
        "nick",
        "pending",
        "premiumSince",
        "roles",
        "status",
        "user",
        "voiceState",
    ] {
        assert!(j.get(key).is_some(), "missing {key}");
    }
    assert_eq!(
        (j["nick"].clone(), j["premiumSince"].clone(), j["roles"].clone()),
        (Value::Null, Value::Null, json!(["50"]))
    );
    assert_eq!(j["user"]["username"], "user1");
    assert_eq!(j["voiceState"]["mute"], false);
}
