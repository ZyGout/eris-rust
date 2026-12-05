//! Exact URL tests of the endpoints that are not REST requests: the base URLs, the CDN paths and
//! the client paths, and how arguments become path segments.

use super::endpoints::*;

// parity: endpoint:BASE_URL, endpoint:CDN_URL, endpoint:CLIENT_URL, endpoint:CHANNELS
#[test]
fn base_urls() {
    assert_eq!(BASE_URL, "/api/v10");
    assert_eq!(CDN_URL, "https://cdn.discordapp.com");
    assert_eq!(CLIENT_URL, "https://discord.com");
    assert_eq!(CHANNELS, "/channels");
}

// parity: endpoint:CHANNEL_PERMISSIONS, endpoint:MESSAGE_LINK
#[test]
fn rest_and_client_paths() {
    assert_eq!(channel_permissions(10), "/channels/10/permissions");
    assert_eq!(message_link(1, 10, 20), "/channels/1/10/20");
    assert_eq!(
        format!("{CLIENT_URL}{}", message_link("@me", 10, 20)),
        "https://discord.com/channels/@me/10/20"
    );
}

#[test]
fn arguments_are_single_segments() {
    assert_eq!(
        channel_permissions("a/b?c#d\\e"),
        "/channels/a%2Fb%3Fc%23d%5Ce/permissions"
    );
    // %2E is itself a dot for URL parsers: a dot segment argument is encoded twice.
    assert_eq!(channel_permissions(".."), "/channels/%252E%252E/permissions");
    assert_eq!(channel_permissions("."), "/channels/%252E/permissions");
    assert_eq!(
        channel_permissions("%2E%2E"),
        "/channels/%252E%252E/permissions",
        "an encoded dot segment"
    );
    assert_eq!(channel_permissions(".%2e"), "/channels/.%252e/permissions");
    assert_eq!(
        channel_permissions("%252E"),
        "/channels/%25252E/permissions",
        "decoded twice"
    );
    assert_eq!(
        channel_permissions("..%2F.."),
        "/channels/..%2F../permissions",
        "an encoded slash is data"
    );
    assert_eq!(
        channel_permissions("%F0%9F%91%8D"),
        "/channels/%F0%9F%91%8D/permissions",
        "an encoded reaction"
    );
    assert_eq!(
        channel_permissions("a.b"),
        "/channels/a.b/permissions",
        "dots inside a segment stay"
    );
}

// parity: endpoint:ACHIEVEMENT_ICON, endpoint:APPLICATION_ASSET, endpoint:APPLICATION_COVER, endpoint:APPLICATION_ICON, endpoint:TEAM_ICON
#[test]
fn application_cdn_paths() {
    assert_eq!(achievement_icon(1, 2, "h"), "/app-assets/1/achievements/2/icons/h");
    assert_eq!(application_asset(1, "a"), "/app-assets/1/a");
    assert_eq!(application_cover(1, "c"), "/app-icons/1/c");
    assert_eq!(application_icon(1, "i"), "/app-icons/1/i");
    assert_eq!(team_icon(3, "t"), "/team-icons/3/t");
}

// parity: endpoint:BANNER, endpoint:GUILD_ICON, endpoint:GUILD_SPLASH, endpoint:GUILD_DISCOVERY_SPLASH, endpoint:GUILD_TAG_BADGE, endpoint:GUILD_SCHEDULED_EVENT_COVER, endpoint:ROLE_ICON, endpoint:CHANNEL_ICON
#[test]
fn guild_cdn_paths() {
    assert_eq!(banner(1, "a_b"), "/banners/1/a_b");
    assert_eq!(guild_icon(1, "i"), "/icons/1/i");
    assert_eq!(guild_splash(1, "s"), "/splashes/1/s");
    assert_eq!(guild_discovery_splash(1, "d"), "/discovery-splashes/1/d");
    assert_eq!(guild_tag_badge(1, "b"), "/guild-tag-badges/1/b");
    assert_eq!(guild_scheduled_event_cover(5, "c"), "/guild-events/5/c");
    assert_eq!(role_icon(6, "r"), "/role-icons/6/r");
    assert_eq!(channel_icon(7, "g"), "/channel-icons/7/g");
}

// parity: endpoint:USER_AVATAR, endpoint:DEFAULT_USER_AVATAR, endpoint:USER_AVATAR_DECORATION, endpoint:USER_NAMEPLATE, endpoint:GUILD_AVATAR, endpoint:GUILD_MEMBER_BANNER, endpoint:CUSTOM_EMOJI, endpoint:SOUNDBOARD_SOUNDS
#[test]
fn user_and_asset_cdn_paths() {
    assert_eq!(user_avatar(2, "a"), "/avatars/2/a");
    assert_eq!(default_user_avatar(3), "/embed/avatars/3");
    assert_eq!(user_avatar_decoration("deco"), "/avatar-decoration-presets/deco");
    assert_eq!(
        user_nameplate("nameplates/x/", "static.png"),
        "/assets/collectibles/nameplates/x/static.png",
        "the asset path is kept as given"
    );
    assert_eq!(guild_avatar(1, 2, "g"), "/guilds/1/users/2/avatars/g");
    assert_eq!(guild_member_banner(1, 2, "b"), "/guilds/1/users/2/banners/b");
    assert_eq!(custom_emoji(9), "/emojis/9");
    assert_eq!(
        soundboard_sounds(8),
        "soundboard-sounds/8",
        "Eris's path has no leading slash"
    );
}

// parity: endpoint:WEBHOOK_SLACK, endpoint:INTERACTION_RESPOND, endpoint:ORIGINAL_INTERACTION_RESPONSE
#[test]
fn paths_eris_never_requests() {
    assert_eq!(webhook_slack(5), "/webhooks/5/slack");
    assert_eq!(interaction_respond(7, "tok"), "/interactions/7/tok/callback");
    assert_eq!(original_interaction_response(3, "tok"), "/webhooks/3/tok");
    assert_eq!(
        interaction_respond(7, "a/b"),
        "/interactions/7/a%2Fb/callback",
        "a token stays one segment"
    );
}
