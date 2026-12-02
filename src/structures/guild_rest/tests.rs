//! The Guild REST methods send the request of the Client method they delegate to.

use serde_json::json;

use super::*;
use crate::client::Client;
use crate::client::rest::test_support::{mock, rest_mode};
use crate::constants::{GuildScheduledEventEntityType, GuildScheduledEventPrivacyLevel};
use crate::id::GuildId;
use crate::rest::FileContent;
use crate::test_util::MockServer;

fn guild(c: &Client) -> Arc<Guild> {
    c.guilds().add(Guild::new(&json!({ "id": "1", "name": "g" }), c), false)
}

fn seen(server: &MockServer) -> Vec<String> {
    server
        .requests()
        .iter()
        .map(|r| format!("{} {}", r.method, r.route()))
        .collect()
}

// parity: Guild.addDiscoverySubcategory:delegates, Guild.deleteDiscoverySubcategory:delegates, Guild.deleteDiscoverySubcategory:eris-bug-add, Guild.addMember:delegates, Guild.addMember:options-default, Guild.addMemberRole:delegates, Guild.removeMemberRole:delegates, Guild.banMember:delegates, Guild.bulkBanMembers:delegates, Guild.unbanMember:delegates, Guild.kickMember:delegates, Guild.editMember:delegates, Guild.editVoiceState:delegates, Guild.getVoiceState:delegates, Guild.getBan:delegates, Guild.getBans:delegates, Guild.getMemberPermissions:delegates, Guild.getPruneCount:delegates, Guild.pruneMembers:delegates, Guild.searchMembers:delegates, Guild.searchMessages:delegates
#[tokio::test]
async fn member_and_discovery_delegations() {
    let (server, c) = mock().await;
    let g = guild(&c);
    let u = UserId::new(2);
    let _ = g.add_discovery_subcategory(5, None).await;
    let _ = g.delete_discovery_subcategory(5, None).await;
    let _ = g.add_member(u, "tok", AddGuildMemberOptions::default()).await;
    let _ = g.add_member_role(u, RoleId::new(3), None).await;
    let _ = g.remove_member_role(u, RoleId::new(3), None).await;
    let _ = g.ban_member(u, BanMemberOptions::default()).await;
    let _ = g
        .bulk_ban_members(BulkBanMembersOptions {
            user_ids: vec![u],
            ..Default::default()
        })
        .await;
    let _ = g.unban_member(u, None).await;
    let _ = g.kick_member(u, None).await;
    let _ = g.edit_member(u, MemberOptions::default(), None).await;
    let _ = g.edit_voice_state(VoiceStateOptions::default(), None).await;
    let _ = g.get_voice_state(Some(u)).await;
    let _ = g.get_ban(u).await;
    let _ = g.get_bans(GetGuildBansOptions::default()).await;
    let _ = g.get_member_permissions(u).await;
    let _ = g.get_prune_count(GetPruneOptions::default()).await;
    let _ = g.prune_members(PruneMemberOptions::default()).await;
    let _ = g.search_members("a", None).await;
    let _ = g.search_messages(SearchGuildMessagesOptions::default()).await;
    assert_eq!(
        seen(&server),
        [
            "POST /api/v10/guilds/1/discovery-categories/5",
            "DELETE /api/v10/guilds/1/discovery-categories/5",
            "PUT /api/v10/guilds/1/members/2",
            "PUT /api/v10/guilds/1/members/2/roles/3",
            "DELETE /api/v10/guilds/1/members/2/roles/3",
            "PUT /api/v10/guilds/1/bans/2",
            "POST /api/v10/guilds/1/bulk-ban",
            "DELETE /api/v10/guilds/1/bans/2",
            "DELETE /api/v10/guilds/1/members/2",
            "PATCH /api/v10/guilds/1/members/2",
            "PATCH /api/v10/guilds/1/voice-states/@me",
            "GET /api/v10/guilds/1/voice-states/2",
            "GET /api/v10/guilds/1/bans/2",
            "GET /api/v10/guilds/1/bans",
            "GET /api/v10/guilds/1/permissions/member/2",
            "GET /api/v10/guilds/1/prune",
            "POST /api/v10/guilds/1/prune",
            "GET /api/v10/guilds/1/members/search",
            "GET /api/v10/guilds/1/messages/search",
        ]
    );
}

// parity: Guild.createAutoModerationRule:delegates, Guild.editAutoModerationRule:delegates, Guild.deleteAutoModerationRule:delegates, Guild.getAutoModerationRule:delegates, Guild.getAutoModerationRules:delegates, Guild.createChannel:delegates, Guild.editChannelPositions:delegates, Guild.getActiveThreads:delegates, Guild.createEmoji:delegates, Guild.editEmoji:delegates, Guild.deleteEmoji:delegates, Guild.createSticker:delegates, Guild.editSticker:delegates, Guild.deleteSticker:delegates, Guild.createRole:delegates, Guild.editRole:delegates, Guild.deleteRole:delegates, Guild.getRoleMemberCounts:delegates, Guild.getRolePermissions:delegates
#[tokio::test]
async fn moderation_channel_emoji_and_role_delegations() {
    let (server, c) = mock().await;
    let g = guild(&c);
    let rule = AutoModerationRuleId::new(4);
    let create_rule = AutoModerationCreateOptions {
        actions: vec![],
        enabled: None,
        event_type: crate::constants::AutoModerationEventType::from_value(1),
        exempt_channels: None,
        exempt_roles: None,
        name: "r".into(),
        reason: None,
        trigger_metadata: None,
        trigger_type: crate::constants::AutoModerationTriggerType::from_value(1),
    };
    let _ = g.create_auto_moderation_rule(create_rule).await;
    let _ = g
        .edit_auto_moderation_rule(rule, AutoModerationEditOptions::default())
        .await;
    let _ = g.delete_auto_moderation_rule(rule, None).await;
    let _ = g.get_auto_moderation_rule(rule).await;
    let _ = g.get_auto_moderation_rules().await;
    let _ = g.create_channel("c", None, CreateChannelOptions::default()).await;
    let _ = g.edit_channel_positions(vec![]).await;
    let _ = g.get_active_threads().await;
    let _ = g.create_emoji(EmojiOptions::default(), None).await;
    let _ = g
        .edit_emoji(EmojiId::new(6), EditGuildEmojiOptions::default(), None)
        .await;
    let _ = g.delete_emoji(EmojiId::new(6), None).await;
    let file = FileContent {
        file: bytes::Bytes::from_static(b"x"),
        name: "s.png".into(),
        field_name: None,
    };
    let _ = g
        .create_sticker(
            CreateStickerOptions {
                file,
                ..Default::default()
            },
            None,
        )
        .await;
    let _ = g
        .edit_sticker(StickerId::new(8), EditStickerOptions::default(), None)
        .await;
    let _ = g.delete_sticker(StickerId::new(8), None).await;
    let _ = g.create_role(RoleOptions::default(), None).await;
    let _ = g.edit_role(RoleId::new(3), RoleOptions::default(), None).await;
    let _ = g.delete_role(RoleId::new(3), None).await;
    let _ = g.get_role_member_counts().await;
    let _ = g.get_role_permissions(RoleId::new(3)).await;
    assert_eq!(
        seen(&server),
        [
            "POST /api/v10/guilds/1/auto-moderation/rules",
            "PATCH /api/v10/guilds/1/auto-moderation/rules/4",
            "DELETE /api/v10/guilds/1/auto-moderation/rules/4",
            "GET /api/v10/guilds/1/auto-moderation/rules/4",
            "GET /api/v10/guilds/1/auto-moderation/rules",
            "POST /api/v10/guilds/1/channels",
            "PATCH /api/v10/guilds/1/channels",
            "GET /api/v10/guilds/1/threads/active",
            "POST /api/v10/guilds/1/emojis",
            "PATCH /api/v10/guilds/1/emojis/6",
            "DELETE /api/v10/guilds/1/emojis/6",
            "POST /api/v10/guilds/1/stickers",
            "PATCH /api/v10/guilds/1/stickers/8",
            "DELETE /api/v10/guilds/1/stickers/8",
            "POST /api/v10/guilds/1/roles",
            "PATCH /api/v10/guilds/1/roles/3",
            "DELETE /api/v10/guilds/1/roles/3",
            "GET /api/v10/guilds/1/roles/member-counts",
            "GET /api/v10/guilds/1/permissions/role/3",
        ]
    );
}

// parity: Guild.createScheduledEvent:delegates, Guild.editScheduledEvent:delegates, Guild.deleteScheduledEvent:delegates, Guild.getScheduledEvents:delegates, Guild.getScheduledEventUsers:delegates, Guild.createSoundboardSound:delegates, Guild.deleteSoundboardSound:delegates, Guild.getSoundboardSound:delegates, Guild.getSoundboardSounds:delegates, Guild.createTemplate:delegates, Guild.editTemplate:delegates, Guild.deleteTemplate:delegates, Guild.getTemplates:delegates, Guild.syncTemplate:delegates, Guild.createTestEntitlement:delegates, Guild.getEntitlements:delegates, Guild.getEntitlements:options-default
#[tokio::test]
async fn event_sound_template_and_entitlement_delegations() {
    let (server, c) = mock().await;
    let g = guild(&c);
    let event = ScheduledEventId::new(5);
    let options = GuildScheduledEventOptions::new(
        "e",
        GuildScheduledEventEntityType::from_value(3),
        GuildScheduledEventPrivacyLevel::from_value(2),
        0,
    );
    let _ = g.create_scheduled_event(options, None).await;
    let _ = g
        .edit_scheduled_event(event, GuildScheduledEventEditOptions::default(), None)
        .await;
    let _ = g.delete_scheduled_event(event).await;
    let _ = g.get_scheduled_events(GetGuildScheduledEventOptions::default()).await;
    let _ = g
        .get_scheduled_event_users(event, GetGuildScheduledEventUsersOptions::default())
        .await;
    let _ = g
        .create_soundboard_sound(GuildSoundboardSoundCreate::default(), None)
        .await;
    let _ = g.delete_soundboard_sound(SoundId::new(9), None).await;
    let _ = g.get_soundboard_sound(SoundId::new(9)).await;
    let _ = g.get_soundboard_sounds().await;
    let _ = g.create_template("t", None).await;
    let _ = g.edit_template("abc", GuildTemplateOptions::default()).await;
    let _ = g.delete_template("abc").await;
    let _ = g.get_templates().await;
    let _ = g.sync_template("abc").await;
    let _ = g.create_test_entitlement(SkuId::new(3)).await;
    let _ = g
        .get_entitlements(GetEntitlementsOptions {
            guild_id: Some(GuildId::new(99)),
            ..Default::default()
        })
        .await;
    let _ = g.get_entitlements(GetEntitlementsOptions::default()).await;
    assert_eq!(
        seen(&server),
        [
            "POST /api/v10/guilds/1/scheduled-events",
            "PATCH /api/v10/guilds/1/scheduled-events/5",
            "DELETE /api/v10/guilds/1/scheduled-events/5",
            "GET /api/v10/guilds/1/scheduled-events",
            "GET /api/v10/guilds/1/scheduled-events/5/users",
            "POST /api/v10/guilds/1/soundboard-sounds",
            "DELETE /api/v10/guilds/1/soundboard-sounds/9",
            "GET /api/v10/guilds/1/soundboard-sounds/9",
            "GET /api/v10/guilds/1/soundboard-sounds",
            "POST /api/v10/guilds/1/templates",
            "PATCH /api/v10/guilds/1/templates/abc",
            "DELETE /api/v10/guilds/1/templates/abc",
            "GET /api/v10/guilds/1/templates",
            "PUT /api/v10/guilds/1/templates/abc",
            "POST /api/v10/applications/7/entitlements",
            "GET /api/v10/applications/7/entitlements",
            "GET /api/v10/applications/7/entitlements",
        ]
    );
    let r = server.requests();
    assert_eq!(
        r[14].json(),
        json!({ "owner_id": "1", "owner_type": 1, "sku_id": "3" }),
        "owned by the guild"
    );
    assert_eq!(
        (r[15].query(), r[16].query()),
        (
            vec![("guild_id".to_string(), "1".to_string())],
            vec![("guild_id".to_string(), "1".to_string())]
        ),
        "the guild id wins"
    );
}

// parity: Guild.edit:delegates, Guild.getAuditLog:delegates, Guild.editDiscovery:delegates, Guild.getDiscovery:delegates, Guild.editIncidentActions:delegates, Guild.editOnboarding:delegates, Guild.getOnboarding:delegates, Guild.editVanity:delegates, Guild.getVanity:delegates, Guild.editWelcomeScreen:delegates, Guild.getWelcomeScreen:delegates, Guild.editWidget:delegates, Guild.getWidget:delegates, Guild.getWidgetImageURL:delegates, Guild.getWidgetSettings:delegates, Guild.getIntegrations:delegates, Guild.deleteIntegration:delegates, Guild.getInvites:delegates, Guild.getVoiceRegions:delegates, Guild.getWebhooks:delegates, Guild.leave:delegates
#[tokio::test]
async fn settings_delegations() {
    let (server, c) = mock().await;
    let g = guild(&c);
    let _ = g.edit(GuildOptions::default(), None).await;
    let _ = g.get_audit_log(GetGuildAuditLogOptions::default()).await;
    let _ = g.edit_discovery(DiscoveryOptions::default()).await;
    let _ = g.get_discovery().await;
    let _ = g.edit_incident_actions(EditGuildIncidentDataOptions::default()).await;
    let _ = g.edit_onboarding(GuildOnboardingOptions::default(), None).await;
    let _ = g.get_onboarding().await;
    let _ = g.edit_vanity(None).await;
    let _ = g.get_vanity().await;
    let _ = g.edit_welcome_screen(WelcomeScreenOptions::default()).await;
    let _ = g.get_welcome_screen().await;
    let _ = g.edit_widget(WidgetOptions::default()).await;
    let _ = g.get_widget().await;
    let _ = g.get_widget_settings().await;
    let _ = g.get_integrations().await;
    let _ = g.delete_integration(IntegrationId::new(4)).await;
    let _ = g.get_invites().await;
    let _ = g.get_voice_regions().await;
    let _ = g.get_webhooks().await;
    let _ = g.leave().await;
    assert_eq!(
        g.get_widget_image_url(None).unwrap(),
        "https://discord.com/api/v10/guilds/1/widget.png"
    );
    assert_eq!(
        seen(&server),
        [
            "PATCH /api/v10/guilds/1",
            "GET /api/v10/guilds/1/audit-logs",
            "PATCH /api/v10/guilds/1/discovery-metadata",
            "GET /api/v10/guilds/1/discovery-metadata",
            "PUT /api/v10/guilds/1/incident-actions",
            "PUT /api/v10/guilds/1/onboarding",
            "GET /api/v10/guilds/1/onboarding",
            "PATCH /api/v10/guilds/1/vanity-url",
            "GET /api/v10/guilds/1/vanity-url",
            "PATCH /api/v10/guilds/1/welcome-screen",
            "GET /api/v10/guilds/1/welcome-screen",
            "PATCH /api/v10/guilds/1/widget",
            "GET /api/v10/guilds/1/widget.json",
            "GET /api/v10/guilds/1/widget",
            "GET /api/v10/guilds/1/integrations",
            "DELETE /api/v10/guilds/1/integrations/4",
            "GET /api/v10/guilds/1/invites",
            "GET /api/v10/guilds/1/regions",
            "GET /api/v10/guilds/1/webhooks",
            "DELETE /api/v10/users/@me/guilds/1",
        ]
    );
}

// parity: Guild.getRESTChannels:delegates, Guild.getRESTEmoji:delegates, Guild.getRESTEmojis:delegates, Guild.getRESTMember:delegates, Guild.getRESTMembers:delegates, Guild.getRESTRole:delegates, Guild.getRESTRoles:delegates, Guild.getRESTScheduledEvent:delegates, Guild.getRESTSticker:delegates, Guild.getRESTStickers:delegates
#[tokio::test]
async fn rest_mode_delegations() {
    let (server, c) = rest_mode().await;
    let g = guild(&c);
    let _ = g.get_rest_channels().await;
    let _ = g.get_rest_emoji(EmojiId::new(6)).await;
    let _ = g.get_rest_emojis().await;
    let _ = g.get_rest_member(UserId::new(2)).await;
    let _ = g.get_rest_members(GetRestGuildMembersOptions::default()).await;
    let _ = g.get_rest_role(RoleId::new(3)).await;
    let _ = g.get_rest_roles().await;
    let _ = g
        .get_rest_scheduled_event(ScheduledEventId::new(5), GetGuildScheduledEventOptions::default())
        .await;
    let _ = g.get_rest_sticker(StickerId::new(8)).await;
    let _ = g.get_rest_stickers().await;
    assert_eq!(
        seen(&server),
        [
            "GET /api/v10/guilds/1/channels",
            "GET /api/v10/guilds/1/emojis/6",
            "GET /api/v10/guilds/1/emojis",
            "GET /api/v10/guilds/1/members/2",
            "GET /api/v10/guilds/1/members",
            "GET /api/v10/guilds/1/roles/3",
            "GET /api/v10/guilds/1/roles",
            "GET /api/v10/guilds/1/scheduled-events/5",
            "GET /api/v10/guilds/1/stickers/8",
            "GET /api/v10/guilds/1/stickers",
        ]
    );
}

#[tokio::test]
async fn a_dropped_client_is_an_error() {
    let (_server, c) = mock().await;
    let g = (*guild(&c)).clone();
    drop(c);
    assert!(matches!(g.leave().await, Err(crate::error::Error::ClientDropped)));
}
