//! Tests of `Guild`: construction from a full payload, partial updates, image URLs, guild-wide
//! permissions and the JSON form.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::client::{Client, ClientOptions, MaxShards};
use crate::constants::{
    DefaultMessageNotificationLevel, ExplicitContentFilterLevel, GuildFeature, GuildNsfwLevel, MfaLevel, Permissions,
    PremiumTier, SystemChannelFlags, VerificationLevel,
};
use crate::events::Event;
use crate::id::{ChannelId, GuildId, RoleId, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::guild::Guild;
use crate::test_util::client;
use crate::util::collection::ToJson;

const GUILD: &str = "100";

fn full_payload() -> Value {
    json!({
        "id": GUILD, "name": "Guild", "unavailable": false, "joined_at": "2021-01-01T00:00:00Z", "member_count": 3,
        "application_id": "7", "widget_enabled": true, "widget_channel_id": "10",
        "approximate_member_count": 30, "approximate_presence_count": 12,
        "auto_removed": false, "emoji_count": 4, "primary_category_id": 2, "primary_category": { "id": 2, "name": "Gaming" },
        "categories": [2], "keywords": ["fun"],
        "roles": [
            { "id": GUILD, "name": "@everyone", "permissions": "3072" },
            { "id": "50", "name": "mod", "permissions": "6" },
            { "id": "51", "name": "admin", "permissions": "8" }
        ],
        "channels": [{ "id": "10", "type": 2, "name": "voice" }, { "id": "11", "type": 0, "name": "text" }],
        "threads": [{ "id": "20", "type": 11, "name": "thread", "parent_id": "11" }],
        "members": [
            { "user": { "id": "1", "username": "owner", "discriminator": "0" }, "roles": [] },
            { "user": { "id": "2", "username": "two", "discriminator": "0" }, "roles": ["50", "999"] },
            { "user": { "id": "3", "username": "three", "discriminator": "0" }, "roles": ["51"] }
        ],
        "stage_instances": [{ "id": "60", "channel_id": "10", "topic": "Talk" }],
        "soundboard_sounds": [{ "sound_id": "70", "name": "quack" }],
        "presences": [{ "user": { "id": "2" }, "status": "idle", "activities": [{ "name": "game", "type": 0 }], "client_status": { "desktop": "idle" } }],
        "voice_states": [
            { "user_id": "2", "channel_id": "10", "session_id": "s", "mute": false, "deaf": false },
            { "user_id": "3", "channel_id": "10", "session_id": "t", "mute": true, "deaf": false },
            { "user_id": "404", "channel_id": "10", "session_id": "u" }
        ],
        "guild_scheduled_events": [{ "id": "80", "guild_id": GUILD, "name": "Party" }],
        "owner_id": "1"
    })
}

fn cached(c: &Client, data: &Value) -> Arc<Guild> {
    c.guilds().add_raw(data, c, false).unwrap()
}

// parity: Guild.constructor:collections, Guild.constructor:roles, Guild.constructor:channels, Guild.constructor:threads, Guild.constructor:members, Guild.constructor:stage-instances, Guild.constructor:soundboard-sounds, Guild.constructor:scheduled-events, Guild.constructor:update-on-create
#[test]
fn constructor_fills_the_collections() {
    let c = client();
    let empty = Guild::new(&json!({ "id": "5" }), &c);
    assert!(empty.voice_states.is_empty() && empty.channels.is_empty() && empty.threads.is_empty());
    assert!(empty.members.is_empty() && empty.events.is_empty() && empty.stage_instances.is_empty());
    assert!(empty.soundboard_sounds.is_empty() && empty.roles.is_empty() && empty.auto_moderation_rules.is_empty());

    let g = cached(&c, &full_payload());
    let id = GuildId::new(100);
    assert_eq!(g.roles.len(), 3);
    assert_eq!(g.roles.get(&RoleId::new(50)).unwrap().guild_id, id);
    let voice = g.channels.get(&ChannelId::new(10)).unwrap();
    assert!(matches!(&*voice, AnyChannel::Voice(_)));
    assert_eq!(voice.as_guild_channel().unwrap().guild_id, id);
    assert_eq!(c.channel_guild_id(ChannelId::new(11)), Some(id));
    let thread = g.threads.get(&ChannelId::new(20)).unwrap();
    assert_eq!(thread.thread().guild_id, id);
    assert_eq!(c.thread_guild_id(ChannelId::new(20)), Some(id));
    assert_eq!(g.members.len(), 3);
    assert!(c.users().has(&UserId::new(1)) && c.users().has(&UserId::new(3)));
    assert_eq!(g.members.get(&UserId::new(2)).unwrap().guild_id, Some(id));
    let stage = g.stage_instances.values()[0].clone();
    assert_eq!((stage.guild_id, stage.topic.as_deref()), (id, Some("Talk")));
    assert_eq!(g.soundboard_sounds.values()[0].id.get(), 70);
    assert_eq!(g.events.values()[0].name.as_deref(), Some("Party"));
    // update(data) ran last.
    assert_eq!((g.name.as_str(), g.owner_id), ("Guild", Some(UserId::new(1))));
}

// parity: Guild.constructor:presences, Guild.constructor:voice-states, Guild.constructor:voice-states-skip, Guild.constructor:voice-state-error
#[test]
fn constructor_applies_presences_and_voice_states() {
    let c = client();
    let mut events = c.subscribe();
    let g = cached(&c, &full_payload());
    let two = g.members.get(&UserId::new(2)).unwrap();
    assert_eq!(
        two.status.as_ref().map(|s| s.as_str().to_string()),
        Some("idle".to_string())
    );
    assert_eq!(two.game().map(|a| a.name.as_str()), Some("game"));
    assert_eq!(
        two.client_status.as_ref().map(|s| s.desktop.as_str().to_string()),
        Some("idle".to_string())
    );
    assert_eq!(g.voice_states.len(), 2);
    assert!(g.voice_states.get(&UserId::new(3)).unwrap().mute);
    assert!(
        !g.voice_states.has(&UserId::new(404)),
        "the member of 404 is not cached"
    );
    let voice = g.channels.get(&ChannelId::new(10)).unwrap();
    let voice_members = voice.voice_members().unwrap();
    assert!(voice_members.has(&UserId::new(2)) && voice_members.has(&UserId::new(3)));
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(&*event, Event::Error { .. }),
            "no voice state fails: {event:?}"
        );
    }
}

// parity: Guild.constructor:presence-without-member
#[test]
fn presence_without_member_is_skipped_with_a_debug_event() {
    let c = client();
    let mut events = c.subscribe();
    c.users()
        .add_raw(
            &json!({ "id": "8", "username": "eight", "discriminator": "0" }),
            &c,
            false,
        )
        .unwrap();
    let g = Guild::new(
        &json!({ "id": GUILD, "presences": [{ "status": "online", "user": { "id": "8" } }, { "status": "idle", "user": { "id": "9" } }] }),
        &c,
    );
    assert!(g.members.is_empty());
    let messages: Vec<(String, Option<u32>)> = std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|e| match &*e {
            Event::Debug { message, shard_id } => Some((message.clone(), *shard_id)),
            _ => None,
        })
        .collect();
    assert_eq!(
        messages,
        vec![
            (
                r#"Presence without member. 8. In global user cache: {username: eight, id: 8, discriminator: 0}. {"status":"online","user":{"id":"8"}}"#.to_string(),
                Some(0)
            ),
            (
                r#"Presence without member. 9. In global user cache: undefined. {"status":"idle","user":{"id":"9"}}"#.to_string(),
                Some(0)
            ),
        ]
    );
}

// parity: Guild.constructor:shard-map, Guild.constructor:shard-formula, Guild.constructor:shard-zero
#[test]
fn shard_of_a_guild() {
    let id = (5u64 << 22) + 1;
    let four = Client::new(
        "Bot t",
        ClientOptions {
            max_shards: MaxShards::Count(4),
            ..ClientOptions::default()
        },
    )
    .unwrap();
    assert_eq!(Guild::new(&json!({ "id": id.to_string() }), &four).shard_id, 1);
    four.inner.guild_shard_map.insert(GuildId::new(id), 3);
    assert_eq!(Guild::new(&json!({ "id": id.to_string() }), &four).shard_id, 3);
    let auto = Client::new(
        "Bot t",
        ClientOptions {
            max_shards: MaxShards::Auto,
            ..ClientOptions::default()
        },
    )
    .unwrap();
    assert_eq!(Guild::new(&json!({ "id": id.to_string() }), &auto).shard_id, 0);
    let zero = (4u64 << 22) + 1;
    assert_eq!(Guild::new(&json!({ "id": zero.to_string() }), &four).shard_id, 0);
}

// parity: Guild.constructor:unavailable-bool, Guild.constructor:joined-at, Guild.constructor:member-count, Guild.constructor:application-id, Guild.constructor:widget-partial, Guild.constructor:approximate-counts-partial, Guild.constructor:discovery-fields
#[test]
fn constructor_scalar_fields() {
    let c = client();
    let g = Guild::new(&full_payload(), &c);
    assert!(!g.unavailable);
    assert_eq!(
        (g.joined_at, g.member_count, g.application_id.map(|a| a.get())),
        (Some(1609459200000), Some(3), Some(7))
    );
    assert_eq!(
        (g.widget_enabled, g.widget_channel_id),
        (Some(true), Some(ChannelId::new(10)))
    );
    assert_eq!(
        (g.approximate_member_count, g.approximate_presence_count),
        (Some(30), Some(12))
    );
    assert_eq!(
        (g.auto_removed, g.emoji_count, g.primary_category_id),
        (Some(false), Some(4), Some(2))
    );
    assert_eq!(g.primary_category, Some(json!({ "id": 2, "name": "Gaming" })));
    assert_eq!(
        (g.categories.clone(), g.keywords.clone()),
        (Some(json!([2])), Some(vec!["fun".to_string()]))
    );

    let bare = Guild::new(&json!({ "id": "5", "unavailable": 1, "primary_category": null }), &c);
    assert!(bare.unavailable);
    assert_eq!(
        (bare.joined_at, bare.member_count, bare.application_id),
        (None, None, None)
    );
    assert_eq!((bare.widget_enabled, bare.widget_channel_id), (None, None));
    assert_eq!(
        (bare.approximate_member_count, bare.approximate_presence_count),
        (None, None)
    );
    assert_eq!(
        (
            bare.auto_removed,
            bare.emoji_count,
            bare.primary_category_id,
            bare.primary_category.clone()
        ),
        (None, None, None, None)
    );
    assert_eq!((bare.categories.clone(), bare.keywords.clone()), (None, None));
}

// parity: Guild.update:name-partial, Guild.update:verification-partial, Guild.update:splash-partial, Guild.update:discovery-splash-partial, Guild.update:banner-partial, Guild.update:owner-partial, Guild.update:icon-partial, Guild.update:icon-hash, Guild.update:features-partial, Guild.update:emojis-raw, Guild.update:stickers-raw, Guild.update:afk-channel-partial, Guild.update:afk-timeout-partial, Guild.update:notifications-partial, Guild.update:mfa-partial, Guild.update:large-partial, Guild.update:max-presences-partial, Guild.update:content-filter-partial, Guild.update:system-channel-partial, Guild.update:system-flags-partial, Guild.update:progress-bar-partial, Guild.update:premium-tier-partial, Guild.update:premium-count-partial, Guild.update:vanity-partial, Guild.update:home-header-partial, Guild.update:locale-partial, Guild.update:description-partial, Guild.update:max-members-partial, Guild.update:public-updates-partial, Guild.update:rules-channel-partial, Guild.update:max-video-partial, Guild.update:max-stage-video-partial, Guild.update:nsfw-level-partial, Guild.update:safety-alerts-partial
#[test]
fn update_applies_only_present_fields() {
    let c = client();
    let mut g = Guild::new(&json!({ "id": GUILD }), &c);
    g.update(&json!({
        "name": "N", "verification_level": 2, "splash": "sp", "discovery_splash": "ds", "banner": "bn", "owner_id": "1",
        "icon": "ic", "icon_hash": "ih", "features": ["COMMUNITY", "SOMETHING_NEW"],
        "emojis": [{ "id": "5", "name": "e", "roles": [], "require_colons": true }], "stickers": [{ "id": "6", "name": "s", "format_type": 1 }],
        "afk_channel_id": "10", "afk_timeout": 300, "default_message_notifications": 1, "mfa_level": 1, "large": true,
        "max_presences": 25000, "explicit_content_filter": 2, "system_channel_id": "11", "system_channel_flags": 5,
        "premium_progress_bar_enabled": true, "premium_tier": 3, "premium_subscription_count": 14, "vanity_url_code": "v",
        "home_header": "hh", "preferred_locale": "fr", "description": "d", "max_members": 500000, "public_updates_channel_id": "12",
        "rules_channel_id": "13", "max_video_channel_users": 25, "max_stage_video_channel_users": 50, "nsfw_level": 3,
        "safety_alerts_channel_id": "14"
    }));
    assert_eq!(
        (g.name.as_str(), g.verification_level, g.owner_id),
        ("N", Some(VerificationLevel::Medium), Some(UserId::new(1)))
    );
    assert_eq!(
        (g.splash.as_deref(), g.discovery_splash.as_deref(), g.banner.as_deref()),
        (Some("sp"), Some("ds"), Some("bn"))
    );
    assert_eq!(g.icon.as_deref(), Some("ih"), "icon_hash wins over icon");
    assert_eq!(
        g.features,
        vec![GuildFeature::Community, GuildFeature::from("SOMETHING_NEW")]
    );
    assert_eq!((g.emojis.len(), g.stickers.len()), (1, 1));
    assert_eq!((g.afk_channel_id, g.afk_timeout), (Some(ChannelId::new(10)), Some(300)));
    assert_eq!(
        g.default_notifications,
        Some(DefaultMessageNotificationLevel::OnlyMentions)
    );
    assert_eq!(
        (g.mfa_level, g.large, g.max_presences),
        (Some(MfaLevel::Elevated), Some(true), Some(25000))
    );
    assert_eq!(g.explicit_content_filter, Some(ExplicitContentFilterLevel::AllMembers));
    assert_eq!(g.system_channel_id, Some(ChannelId::new(11)));
    assert_eq!(g.system_channel_flags, Some(SystemChannelFlags::from_bits_retain(5)));
    assert_eq!(
        (
            g.premium_progress_bar_enabled,
            g.premium_tier,
            g.premium_subscription_count
        ),
        (Some(true), Some(PremiumTier::Tier3), Some(14))
    );
    assert_eq!(
        (
            g.vanity_url.as_deref(),
            g.home_header.as_deref(),
            g.preferred_locale.as_deref()
        ),
        (Some("v"), Some("hh"), Some("fr"))
    );
    assert_eq!((g.description.as_deref(), g.max_members), (Some("d"), Some(500000)));
    assert_eq!(
        (g.public_updates_channel_id, g.rules_channel_id),
        (Some(ChannelId::new(12)), Some(ChannelId::new(13)))
    );
    assert_eq!(
        (g.max_video_channel_users, g.max_stage_video_channel_users),
        (Some(25), Some(50))
    );
    assert_eq!(
        (g.nsfw_level, g.safety_alerts_channel_id),
        (Some(GuildNsfwLevel::AgeRestricted), Some(ChannelId::new(14)))
    );

    let before = format!("{g:?}");
    g.update(&json!({}));
    assert_eq!(format!("{g:?}"), before, "an empty payload changes nothing");

    g.update(&json!({ "icon": "only-icon", "splash": null, "banner": null, "description": null, "afk_channel_id": null, "features": [] }));
    assert_eq!(
        (
            g.icon.as_deref(),
            g.splash.clone(),
            g.banner.clone(),
            g.description.clone()
        ),
        (Some("only-icon"), None, None, None)
    );
    assert_eq!((g.afk_channel_id, g.features.len()), (None, 0));
}

// parity: Guild.update:welcome-screen, Guild.update:welcome-screen-null, Guild.update:incidents, Guild.update:incidents-null
#[test]
fn update_welcome_screen_and_incidents() {
    let c = client();
    let mut g = Guild::new(&json!({ "id": GUILD }), &c);
    g.update(&json!({
        "welcome_screen": { "description": "hi", "welcome_channels": [
            { "channel_id": "10", "description": "rules", "emoji_id": null, "emoji_name": "📜" },
            { "channel": "11", "description": "old form", "emoji_id": "5", "emoji_name": null }
        ] },
        "incidents_data": { "dms_disabled_until": "2021-01-01T00:00:00Z", "dm_spam_detected_at": null, "invites_disabled_until": null, "raid_detected_at": "2021-01-02T00:00:00Z" }
    }));
    let screen = g.welcome_screen.clone().unwrap();
    assert_eq!(screen.description.as_deref(), Some("hi"));
    let channels = screen.welcome_channels.unwrap();
    assert_eq!(
        (channels[0].channel_id, channels[0].emoji_name.as_deref()),
        (Some(ChannelId::new(10)), Some("📜"))
    );
    assert_eq!(
        (channels[1].channel_id, channels[1].emoji_id.map(|e| e.get())),
        (Some(ChannelId::new(11)), Some(5))
    );
    let incidents = g.incidents_data.unwrap();
    assert_eq!(
        (incidents.dms_disabled_until, incidents.dm_spam_detected_at),
        (Some(1609459200000), None)
    );
    assert_eq!(
        (incidents.invites_disabled_until, incidents.raid_detected_at),
        (None, Some(1609545600000))
    );
    assert_eq!(
        g.to_json()["welcomeScreen"],
        json!({ "description": "hi", "welcomeChannels": [
            { "channelID": "10", "description": "rules", "emojiID": null, "emojiName": "📜" },
            { "channelID": "11", "description": "old form", "emojiID": "5", "emojiName": null }
        ] })
    );
    assert_eq!(
        g.to_json()["incidentsData"],
        json!({ "dmsDisabledUntil": 1609459200000u64, "dmSpamDetectedAt": null, "invitesDisabledUntil": null, "raidDetectedAt": 1609545600000u64 })
    );
    g.update(&json!({ "welcome_screen": null, "incidents_data": null }));
    assert_eq!((g.welcome_screen.clone(), g.incidents_data), (None, None));
    assert_eq!(g.to_json()["incidentsData"], Value::Null);
}

// parity: Guild.get:bannerURL:url, Guild.get:bannerURL:null-without-banner, Guild.get:iconURL:url, Guild.get:iconURL:null-without-icon, Guild.get:splashURL:url, Guild.get:splashURL:null-without-splash, Guild.get:discoverySplashURL:url, Guild.get:discoverySplashURL:null-without-splash, Guild.dynamicBannerURL:formatted, Guild.dynamicBannerURL:null-without-banner, Guild.dynamicIconURL:formatted, Guild.dynamicIconURL:null-without-icon, Guild.dynamicSplashURL:formatted, Guild.dynamicSplashURL:null-without-splash, Guild.dynamicDiscoverySplashURL:formatted, Guild.dynamicDiscoverySplashURL:null-without-splash
#[test]
fn image_urls() {
    let c = client();
    let g = Guild::new(
        &json!({ "id": GUILD, "banner": "b", "icon": "a_i", "splash": "s", "discovery_splash": "d" }),
        &c,
    );
    let cdn = "https://cdn.discordapp.com";
    assert_eq!(
        g.banner_url().unwrap().unwrap(),
        format!("{cdn}/banners/100/b.jpg?size=128")
    );
    assert_eq!(
        g.icon_url().unwrap().unwrap(),
        format!("{cdn}/icons/100/a_i.gif?size=128")
    );
    assert_eq!(
        g.splash_url().unwrap().unwrap(),
        format!("{cdn}/splashes/100/s.jpg?size=128")
    );
    assert_eq!(
        g.discovery_splash_url().unwrap().unwrap(),
        format!("{cdn}/discovery-splashes/100/d.jpg?size=128")
    );
    assert_eq!(
        g.dynamic_banner_url(Some("png"), Some(512)).unwrap().unwrap(),
        format!("{cdn}/banners/100/b.png?size=512")
    );
    assert_eq!(
        g.dynamic_icon_url(Some("webp"), Some(64)).unwrap().unwrap(),
        format!("{cdn}/icons/100/a_i.webp?size=64")
    );
    assert_eq!(
        g.dynamic_splash_url(Some("png"), None).unwrap().unwrap(),
        format!("{cdn}/splashes/100/s.png?size=128")
    );
    assert_eq!(
        g.dynamic_discovery_splash_url(None, Some(32)).unwrap().unwrap(),
        format!("{cdn}/discovery-splashes/100/d.jpg?size=32")
    );
    let bare = Guild::new(&json!({ "id": GUILD }), &c);
    assert!(bare.banner_url().unwrap().is_none() && bare.icon_url().unwrap().is_none());
    assert!(bare.splash_url().unwrap().is_none() && bare.discovery_splash_url().unwrap().is_none());
    assert!(
        bare.dynamic_banner_url(Some("png"), None).unwrap().is_none()
            && bare.dynamic_icon_url(None, None).unwrap().is_none()
    );
    assert!(
        bare.dynamic_splash_url(None, None).unwrap().is_none()
            && bare.dynamic_discovery_splash_url(None, None).unwrap().is_none()
    );
}

// parity: Guild.permissionsOf:member-by-id, Guild.permissionsOf:owner-all, Guild.permissionsOf:everyone-base, Guild.permissionsOf:everyone-admin, Guild.permissionsOf:role-admin, Guild.permissionsOf:roles-or, Guild.permissionsOf:unknown-role-skipped, Guild.permissionsOf:returns-permission, Guild.permissionsOf:uncached-member
#[test]
fn permissions_of_members() {
    let c = client();
    let g = cached(&c, &full_payload());
    let base = Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES;
    assert_eq!(
        g.permissions_of(UserId::new(1)).unwrap().allow,
        Permissions::ALL,
        "owner"
    );
    let two = g.permissions_of(UserId::new(2)).unwrap();
    assert_eq!(
        two.allow,
        base | Permissions::KICK_MEMBERS | Permissions::BAN_MEMBERS,
        "@everyone | mod, unknown 999 skipped"
    );
    assert_eq!(two.deny, Permissions::empty());
    assert_eq!(
        g.permissions_of(UserId::new(3)).unwrap().allow,
        Permissions::ALL,
        "admin role"
    );
    let member = g.members.get(&UserId::new(2)).unwrap();
    assert_eq!(g.permissions_of_member(&member), two);
    assert!(g.permissions_of(UserId::new(404)).is_err());

    let admin_everyone = Guild::new(
        &json!({ "id": GUILD, "roles": [{ "id": GUILD, "permissions": "8" }], "members": [{ "user": { "id": "2" }, "roles": [] }] }),
        &c,
    );
    assert_eq!(
        admin_everyone.permissions_of(UserId::new(2)).unwrap().allow,
        Permissions::ALL
    );
}

// parity: Guild.toJSON:props, Guild.toJSON:collections-arrays
#[test]
fn json_form() {
    let c = client();
    let mut data = full_payload();
    data["welcome_screen"] = json!({ "description": "hi" });
    data["incidents_data"] = json!({});
    let g = Guild::new(&data, &c);
    let j = g.to_json();
    for key in [
        "id",
        "createdAt",
        "applicationID",
        "approximateMemberCount",
        "approximatePresenceCount",
        "autoModerationRules",
        "autoRemoved",
        "categories",
        "channels",
        "emojiCount",
        "incidentsData",
        "joinedAt",
        "keywords",
        "memberCount",
        "members",
        "name",
        "ownerID",
        "primaryCategory",
        "primaryCategoryID",
        "roles",
        "unavailable",
        "voiceStates",
        "welcomeScreen",
        "widgetChannelID",
        "widgetEnabled",
    ] {
        assert!(j.get(key).is_some(), "missing {key}");
    }
    // Eris assigns these only when the payload has the key: this one has none of them.
    let never_received = [
        "afkChannelID",
        "banner",
        "description",
        "discoverySplash",
        "emojis",
        "features",
        "icon",
        "publicUpdatesChannelID",
        "rulesChannelID",
        "splash",
        "stickers",
        "systemChannelFlags",
        "systemChannelID",
        "vanityURL",
    ];
    for key in never_received {
        assert!(j.get(key).is_none(), "{key} was never received");
    }
    // A key received as null is written as null.
    let mut g2 = Guild::new(&json!({ "id": "1", "application_id": null, "name": "n" }), &c);
    g2.update(&json!({ "banner": null, "afk_channel_id": null, "features": [], "max_presences": null }));
    let j2 = g2.to_json();
    for key in ["applicationID", "banner", "afkChannelID", "maxPresences"] {
        assert_eq!(j2[key], Value::Null, "{key}");
    }
    assert_eq!(j2["features"], json!([]));
    assert!(j2.get("widgetChannelID").is_none() && j2.get("icon").is_none());
    // primaryCategory only comes from a truthy primary_category, not with its id.
    let g3 = Guild::new(
        &json!({ "id": "1", "primary_category_id": 2, "primary_category": null }),
        &c,
    );
    assert_eq!(g3.to_json()["primaryCategoryID"], 2);
    assert!(g3.to_json().get("primaryCategory").is_none());
    // GUILD_UPDATE does not assign the constructor-only properties.
    g2.update(&json!({ "widget_channel_id": null }));
    assert!(g2.to_json().get("widgetChannelID").is_none());
    for key in ["stageInstances", "threads", "events", "nsfw", "homeHeader"] {
        assert!(j.get(key).is_none(), "{key} is not in Eris's list");
    }
    assert_eq!(j["channels"]["11"]["name"], "text");
    assert_eq!(j["members"]["2"]["status"], "idle");
    assert_eq!(j["roles"]["50"]["name"], "mod");
    assert_eq!(j["voiceStates"]["3"]["mute"], true);
    assert!(j["autoModerationRules"].as_object().unwrap().is_empty());
}
