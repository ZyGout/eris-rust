//! Tests of the guild methods against a mock server.

use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;
use crate::constants::{GuildOnboardingMode, GuildOnboardingPromptType};
use crate::id::{EmojiId, RoleId};
use crate::test_util::MockServer;
use crate::types::guild_settings::{GuildOnboardingPromptOptionOptions, GuildOnboardingPromptOptions};

async fn rest_mode() -> (MockServer, Client) {
    let server = MockServer::start().await;
    let options = crate::client::ClientOptions {
        rest_mode: true,
        rest: crate::rest::RestOptions {
            domain: server.domain(),
            ..Default::default()
        },
        ..Default::default()
    };
    let c = Client::new("Bot t", options).unwrap();
    (server, c)
}

// parity: Client.editGuild:body, Client.editGuild:reason, Client.editGuild:response, Client.editGuild:endpoint, endpoint:GUILD
#[tokio::test]
async fn edit_guild() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "id": "1", "name": "new" }));
    let options = GuildOptions {
        afk_channel_id: Some(None),
        afk_timeout: Some(300),
        banner: Some(Some("data:b".into())),
        default_notifications: Some(Some(DefaultMessageNotificationLevel::OnlyMentions)),
        description: Some(None),
        discovery_splash: Some(None),
        explicit_content_filter: Some(Some(ExplicitContentFilterLevel::AllMembers)),
        features: Some(vec![GuildFeature::from("COMMUNITY")]),
        home_header: Some(None),
        icon: Some(Some("data:i".into())),
        name: Some("new".into()),
        preferred_locale: Some(Some(Locale::from("fr"))),
        premium_progress_bar_enabled: Some(Some(true)),
        public_updates_channel_id: Some(Some(ChannelId::new(5))),
        rules_channel_id: Some(Some(ChannelId::new(6))),
        safety_alerts_channel_id: Some(Some(ChannelId::new(7))),
        splash: Some(None),
        system_channel_flags: Some(SystemChannelFlags::SUPPRESS_JOIN_NOTIFICATIONS),
        system_channel_id: Some(Some(ChannelId::new(8))),
        verification_level: Some(Some(VerificationLevel::High)),
    };
    let guild = c.edit_guild(GuildId::new(1), options, Some("rename")).await.unwrap();
    assert_eq!(guild.name, "new");
    assert!(c.guilds().get(&GuildId::new(1)).is_none(), "not cached");
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("PATCH", "/api/v10/guilds/1", Some("rename"))
    );
    assert_eq!(
        r.json(),
        json!({
            "name": "new", "icon": "data:i", "verification_level": 3, "default_message_notifications": 1, "explicit_content_filter": 2,
            "system_channel_id": "8", "system_channel_flags": 1, "rules_channel_id": "6", "public_updates_channel_id": "5",
            "preferred_locale": "fr", "afk_channel_id": null, "afk_timeout": 300, "splash": null, "banner": "data:b", "description": null,
            "discovery_splash": null, "features": ["COMMUNITY"], "home_header": null, "premium_progress_bar_enabled": true,
            "safety_alerts_channel_id": "7"
        })
    );
}

// parity: Client.getRESTGuild:rest-mode, Client.getRESTGuild:query, Client.getRESTGuild:response, Client.getRESTGuild:endpoint, Client.getRESTGuilds:rest-mode, Client.getRESTGuilds:query, Client.getRESTGuilds:eris-extra-keys, Client.getRESTGuilds:options-default, Client.getRESTGuilds:response, Client.getRESTGuilds:endpoint, endpoint:USER_GUILDS
#[tokio::test]
async fn rest_guilds() {
    let (server, c) = mock().await;
    assert_eq!(
        c.get_rest_guild(GuildId::new(1), false).await.unwrap_err().to_string(),
        "Eris REST mode is not enabled"
    );
    assert!(c.get_rest_guilds(Default::default()).await.is_err());
    assert!(server.requests().is_empty(), "no request outside REST mode");
    let (server, c) = rest_mode().await;
    server.respond_json(json!({ "id": "1", "name": "g", "approximate_member_count": 5 }));
    server.respond_json(json!([{ "id": "1", "name": "a" }, { "id": "2", "name": "b" }]));
    server.respond_json(json!([]));
    assert_eq!(
        c.get_rest_guild(GuildId::new(1), true).await.unwrap().id,
        GuildId::new(1)
    );
    let options = GetRestGuildsOptions {
        after: Some(GuildId::new(1)),
        before: Some(GuildId::new(9)),
        limit: Some(2),
        shard: Some(0),
        with_counts: Some(true),
    };
    let guilds = c.get_rest_guilds(options).await.unwrap();
    assert_eq!(guilds.len(), 2);
    assert!(c.guilds().get(&GuildId::new(2)).is_none(), "not cached");
    c.get_rest_guilds(Default::default()).await.unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/guilds/1?with_counts=true");
    assert_eq!(
        r[1].path,
        "/api/v10/users/@me/guilds?after=1&before=9&limit=2&shard=0&with_counts=true"
    );
    assert_eq!(r[2].path, "/api/v10/users/@me/guilds?");
}

// parity: Client.getGuildPreview:response, Client.getGuildPreview:endpoint, endpoint:GUILD_PREVIEW
#[tokio::test]
async fn guild_preview() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "id": "1", "name": "g", "approximate_member_count": 10, "features": [] }));
    let preview = c.get_guild_preview(GuildId::new(1)).await.unwrap();
    assert_eq!(
        (preview.id, preview.approximate_member_count),
        (GuildId::new(1), Some(10))
    );
    assert_eq!(server.single().path, "/api/v10/guilds/1/preview");
}

fn audit_payload() -> Value {
    json!({
        "users": [{ "id": "2", "username": "u", "discriminator": "0" }],
        "threads": [{ "id": "20", "type": 11, "guild_id": "1", "name": "t" }],
        "audit_log_entries": [{ "id": "30", "action_type": 1, "user_id": "2", "guild_id": "1" }],
        "integrations": [{ "id": "40", "name": "i", "type": "discord", "user": { "id": "2", "username": "u", "discriminator": "0" } }],
        "webhooks": [{ "id": "50", "type": 1, "name": "hook", "channel_id": "10", "guild_id": "1" }],
        "application_commands": [{ "id": "60", "application_id": "7", "name": "c", "description": "d", "version": "1", "guild_id": "1" }],
        "auto_moderation_rules": [{ "id": "70", "guild_id": "1", "creator_id": "2", "trigger_type": 1 }],
        "guild_scheduled_events": [{ "id": "80", "guild_id": "1", "name": "e", "scheduled_start_time": "2021-01-01T00:00:00Z" }]
    })
}

// parity: Client.getGuildAuditLog:limit-default, Client.getGuildAuditLog:query, Client.getGuildAuditLog:eris-extra-keys, Client.getGuildAuditLog:users, Client.getGuildAuditLog:threads, Client.getGuildAuditLog:response, Client.getGuildAuditLog:integrations-uncached-guild, Client.getGuildAuditLog:endpoint, endpoint:GUILD_AUDIT_LOGS
#[tokio::test]
async fn audit_log_uncached_guild() {
    let (server, c) = mock().await;
    server.respond_json(audit_payload());
    let options = GetGuildAuditLogOptions {
        action_type: Some(AuditLogAction::from_value(22)),
        after: Some(AuditLogEntryId::new(3)),
        before: Some(AuditLogEntryId::new(9)),
        limit: None,
        target_id: Some(Snowflake::new(4)),
        user_id: Some(UserId::new(2)),
    };
    let log = c.get_guild_audit_log(GuildId::new(1), options).await.unwrap();
    assert_eq!(
        server.single().path,
        "/api/v10/guilds/1/audit-logs?limit=50&before=9&after=3&action_type=22&user_id=2&target_id=4"
    );
    assert_eq!((log.entries.len(), log.entries[0].id), (1, AuditLogEntryId::new(30)));
    assert!(c.users().get(&UserId::new(2)).is_some(), "users cached");
    assert_eq!(log.users[0].id, UserId::new(2));
    assert_eq!(
        log.threads[0].thread().id,
        ChannelId::new(20),
        "built without a cached guild"
    );
    assert_eq!(
        (log.integrations[0].guild_id, log.webhooks[0].id.get()),
        (GuildId::new(1), 50)
    );
    assert_eq!(
        (
            log.application_commands[0].guild_id,
            log.auto_moderation_rules.len(),
            log.guild_scheduled_events.len()
        ),
        (Some(GuildId::new(1)), 1, 1)
    );
}

// parity: Client.getGuildAuditLog:optional-lists
#[tokio::test]
async fn audit_log_cached_guild() {
    let (server, c) = mock().await;
    let guild = c.guilds().add(
        Guild::new(
            &json!({ "id": "1", "name": "g", "threads": [{ "id": "20", "type": 11, "name": "old" }] }),
            &c,
        ),
        false,
    );
    server.respond_json(json!({ "users": [], "threads": [{ "id": "20", "type": 11, "name": "renamed" }, { "id": "21", "type": 12, "name": "new" }], "audit_log_entries": [], "integrations": [], "webhooks": [] }));
    let log = c
        .get_guild_audit_log(
            GuildId::new(1),
            GetGuildAuditLogOptions {
                limit: Some(5),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(server.single().path, "/api/v10/guilds/1/audit-logs?limit=5");
    assert!(
        log.application_commands.is_empty()
            && log.auto_moderation_rules.is_empty()
            && log.guild_scheduled_events.is_empty()
    );
    assert_eq!(
        guild.threads.get(&ChannelId::new(20)).unwrap().thread().name,
        "renamed",
        "merged into the guild"
    );
    assert!(guild.threads.get(&ChannelId::new(21)).is_some());
    assert_eq!(c.thread_guild_id(ChannelId::new(21)), Some(GuildId::new(1)));
    assert_eq!(log.threads.len(), 2);
}

// parity: Client.getGuildIntegrations:response, Client.getGuildIntegrations:uncached-guild, Client.getGuildIntegrations:endpoint, endpoint:GUILD_INTEGRATIONS, Client.deleteGuildIntegration:no-body, Client.deleteGuildIntegration:endpoint, endpoint:GUILD_INTEGRATION, Client.syncGuildIntegration:no-body, Client.syncGuildIntegration:endpoint, endpoint:GUILD_INTEGRATION_SYNC
#[tokio::test]
async fn integrations() {
    let (server, c) = mock().await;
    server.respond_json(json!([{ "id": "40", "name": "i", "type": "twitch", "user": { "id": "2", "username": "u", "discriminator": "0" } }]));
    let list = c.get_guild_integrations(GuildId::new(1)).await.unwrap();
    assert_eq!(
        (list[0].id, list[0].guild_id),
        (IntegrationId::new(40), GuildId::new(1))
    );
    c.delete_guild_integration(GuildId::new(1), IntegrationId::new(40))
        .await
        .unwrap();
    c.sync_guild_integration(GuildId::new(1), IntegrationId::new(40))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/guilds/1/integrations");
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str(), r[1].body.is_empty()),
        ("DELETE", "/api/v10/guilds/1/integrations/40", true)
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].body.is_empty()),
        ("POST", "/api/v10/guilds/1/integrations/40/sync", true)
    );
}

// parity: Client.getGuildVanity:response, Client.getGuildVanity:endpoint, Client.editGuildVanity:body, Client.editGuildVanity:response, Client.editGuildVanity:endpoint, endpoint:GUILD_VANITY_URL
#[tokio::test]
async fn vanity() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "code": "abc", "uses": 4 }));
    server.respond_json(json!({ "code": "new", "uses": 0 }));
    server.respond_json(json!({ "code": null, "uses": 0 }));
    assert_eq!(
        c.get_guild_vanity(GuildId::new(1)).await.unwrap(),
        GuildVanity {
            code: Some("abc".into()),
            uses: 4
        }
    );
    assert_eq!(
        c.edit_guild_vanity(GuildId::new(1), Some("new"))
            .await
            .unwrap()
            .code
            .as_deref(),
        Some("new")
    );
    assert_eq!(c.edit_guild_vanity(GuildId::new(1), None).await.unwrap().code, None);
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("GET", "/api/v10/guilds/1/vanity-url")
    );
    assert_eq!((r[1].method.as_str(), r[1].json()), ("PATCH", json!({ "code": "new" })));
    assert_eq!(r[2].json(), json!({ "code": null }));
}

// parity: Client.getGuildWidget:response, Client.getGuildWidget:endpoint, endpoint:GUILD_WIDGET, Client.getGuildWidgetImageURL:url, Client.getGuildWidgetImageURL:style, endpoint:GUILD_WIDGET_IMAGE
#[tokio::test]
async fn widget() {
    let (server, c) = mock().await;
    server.respond_json(json!({
        "id": "1", "name": "g", "instant_invite": null, "presence_count": 3,
        "channels": [{ "id": "10", "name": "voice", "position": 0 }],
        "members": [{ "id": "0", "username": "u", "discriminator": "0000", "avatar": null, "status": "online", "avatar_url": "https://x" }]
    }));
    let widget = c.get_guild_widget(GuildId::new(1)).await.unwrap();
    assert_eq!(
        (
            widget.presence_count,
            widget.channels[0].id,
            widget.members[0].id.as_str()
        ),
        (3, ChannelId::new(10), "0")
    );
    assert_eq!(server.single().path, "/api/v10/guilds/1/widget.json");
    assert_eq!(
        c.get_guild_widget_image_url(GuildId::new(1), None),
        "https://discord.com/api/v10/guilds/1/widget.png"
    );
    assert_eq!(
        c.get_guild_widget_image_url(GuildId::new(1), Some(GuildWidgetStyle::from("banner2"))),
        "https://discord.com/api/v10/guilds/1/widget.png?style=banner2"
    );
}

// parity: Client.getGuildWidgetSettings:response, Client.getGuildWidgetSettings:endpoint, Client.editGuildWidget:body, Client.editGuildWidget:eris-extra-keys, Client.editGuildWidget:response, Client.editGuildWidget:endpoint, endpoint:GUILD_WIDGET_SETTINGS
#[tokio::test]
async fn widget_settings() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "channel_id": "10", "enabled": true }));
    server.respond_json(json!({ "channel_id": null, "enabled": false }));
    let settings = c.get_guild_widget_settings(GuildId::new(1)).await.unwrap();
    assert_eq!(
        settings,
        Widget {
            channel_id: Some(ChannelId::new(10)),
            enabled: true
        }
    );
    let options = WidgetOptions {
        channel_id: Some(None),
        enabled: Some(false),
        reason: Some("off".into()),
    };
    assert!(!c.edit_guild_widget(GuildId::new(1), options).await.unwrap().enabled);
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/guilds/1/widget");
    assert_eq!(
        (r[1].method.as_str(), r[1].json(), r[1].header("x-audit-log-reason")),
        ("PATCH", json!({ "channel_id": null, "enabled": false }), Some("off"))
    );
}

// parity: Client.getGuildWelcomeScreen:response, Client.getGuildWelcomeScreen:endpoint, Client.editGuildWelcomeScreen:body, Client.editGuildWelcomeScreen:welcome-channels, Client.editGuildWelcomeScreen:welcome-channels-absent, Client.editGuildWelcomeScreen:response, Client.editGuildWelcomeScreen:endpoint, endpoint:GUILD_WELCOME_SCREEN
#[tokio::test]
async fn welcome_screen() {
    let screen = json!({ "description": "hi", "welcome_channels": [{ "channel_id": "10", "description": "rules", "emoji_id": null, "emoji_name": "📜" }] });
    let (server, c) = mock().await;
    server.respond_json(screen.clone());
    server.respond_json(screen.clone());
    server.respond_json(screen);
    let got = c.get_guild_welcome_screen(GuildId::new(1)).await.unwrap();
    assert_eq!(got.welcome_channels.unwrap()[0].channel_id, Some(ChannelId::new(10)));
    let options = WelcomeScreenOptions {
        description: Some("hi".into()),
        enabled: Some(true),
        welcome_channels: Some(vec![WelcomeChannel {
            channel_id: Some(ChannelId::new(10)),
            description: Some("rules".into()),
            emoji_id: Some(EmojiId::new(3)),
            emoji_name: None,
        }]),
    };
    c.edit_guild_welcome_screen(GuildId::new(1), options).await.unwrap();
    c.edit_guild_welcome_screen(
        GuildId::new(1),
        WelcomeScreenOptions {
            enabled: Some(false),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/guilds/1/welcome-screen");
    assert_eq!(
        (r[1].method.as_str(), r[1].json()),
        (
            "PATCH",
            json!({ "description": "hi", "enabled": true, "welcome_channels": [{ "channel_id": "10", "description": "rules", "emoji_id": "3", "emoji_name": null }] })
        )
    );
    assert_eq!(
        r[2].json(),
        json!({ "enabled": false }),
        "no welcome_channels when absent"
    );
}

// parity: Client.getGuildOnboarding:response, Client.getGuildOnboarding:endpoint, Client.editGuildOnboarding:body, Client.editGuildOnboarding:reason, Client.editGuildOnboarding:eris-extra-keys, Client.editGuildOnboarding:response, Client.editGuildOnboarding:endpoint, endpoint:GUILD_ONBOARDING
#[tokio::test]
async fn onboarding() {
    let answer = json!({
        "guild_id": "1", "enabled": true, "mode": 0, "default_channel_ids": ["10"],
        "prompts": [{ "id": "5", "type": 0, "title": "q", "single_select": true, "required": false, "in_onboarding": true,
                      "options": [{ "id": "6", "title": "a", "description": null, "channel_ids": [], "role_ids": ["3"], "emoji": { "id": null, "name": "🙂" } }] }]
    });
    let (server, c) = mock().await;
    server.respond_json(answer.clone());
    server.respond_json(answer);
    let got = c.get_guild_onboarding(GuildId::new(1)).await.unwrap();
    assert_eq!(
        (got.prompts[0].options[0].role_ids.clone(), got.mode),
        (vec![RoleId::new(3)], GuildOnboardingMode::from_value(0))
    );
    let options = GuildOnboardingOptions {
        default_channel_ids: Some(vec![ChannelId::new(10)]),
        enabled: Some(true),
        mode: Some(GuildOnboardingMode::from_value(1)),
        prompts: Some(vec![GuildOnboardingPromptOptions {
            id: Snowflake::new(5),
            in_onboarding: true,
            required: false,
            single_select: true,
            title: "q".into(),
            kind: GuildOnboardingPromptType::from_value(0),
            options: vec![GuildOnboardingPromptOptionOptions {
                channel_ids: vec![],
                description: None,
                emoji_animated: None,
                emoji_id: None,
                emoji_name: Some("🙂".into()),
                id: Snowflake::new(6),
                role_ids: vec![RoleId::new(3)],
                title: "a".into(),
            }],
        }]),
    };
    c.edit_guild_onboarding(GuildId::new(1), options, Some("setup"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/guilds/1/onboarding");
    assert_eq!(
        (r[1].method.as_str(), r[1].header("x-audit-log-reason")),
        ("PUT", Some("setup"))
    );
    assert_eq!(
        r[1].json(),
        json!({ "default_channel_ids": ["10"], "enabled": true, "mode": 1,
                "prompts": [{ "id": "5", "in_onboarding": true, "options": [{ "channel_ids": [], "description": null, "emoji_name": "🙂", "id": "6", "role_ids": ["3"], "title": "a" }],
                              "required": false, "single_select": true, "title": "q", "type": 0 }] })
    );
    assert!(r[1].json().get("defaultChannelIDs").is_none());
}
