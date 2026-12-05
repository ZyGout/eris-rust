//! Tests of the channel methods against a mock server.

use std::collections::BTreeMap;

use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;

// parity: Client.createChannel:request, Client.createChannel:body, Client.createChannel:reason, Client.createChannel:options-in-reason-slot, Client.createChannel:response, Client.createChannel:endpoint
#[tokio::test]
async fn create_channel() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "id": "10", "type": 2, "guild_id": "1", "name": "voice" }));
    let options = CreateChannelOptions {
        available_tags: Some(vec![]),
        bitrate: Some(64000),
        default_auto_archive_duration: Some(AutoArchiveDuration::OneDay),
        default_forum_layout: Some(ForumLayoutType::from_value(1)),
        default_reaction_emoji: Some(DefaultReactionEmoji {
            emoji_id: None,
            emoji_name: Some("👍".into()),
        }),
        default_sort_order: Some(SortOrderType::from_value(0)),
        default_tag_setting: Some(None),
        default_thread_rate_limit_per_user: Some(5),
        nsfw: Some(false),
        parent_id: Some(ChannelId::new(3)),
        permission_overwrites: Some(vec![]),
        position: Some(2),
        rate_limit_per_user: Some(10),
        reason: Some("setup".into()),
        rtc_region: Some(None),
        topic: Some("t".into()),
        user_limit: Some(4),
        video_quality_mode: Some(VideoQualityMode::from_value(2)),
    };
    let channel = c
        .create_channel(GuildId::new(1), "voice", Some(ChannelType::GuildVoice), options)
        .await
        .unwrap();
    assert!(matches!(channel, AnyChannel::Voice(_)));
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("POST", "/api/v10/guilds/1/channels", Some("setup"))
    );
    assert_eq!(
        r.json(),
        json!({
            "name": "voice", "type": 2, "available_tags": [], "bitrate": 64000, "default_auto_archive_duration": 1440,
            "default_forum_layout": 1, "default_reaction_emoji": { "emoji_id": null, "emoji_name": "👍" }, "default_sort_order": 0,
            "default_tag_setting": null, "default_thread_rate_limit_per_user": 5, "nsfw": false, "parent_id": "3",
            "permission_overwrites": [], "position": 2, "rate_limit_per_user": 10, "rtc_region": null, "topic": "t",
            "user_limit": 4, "video_quality_mode": 2
        })
    );
}

// parity: Client.editChannel:body, Client.editChannel:reason, Client.editChannel:response, Client.editChannel:endpoint, Client.deleteChannel:reason, Client.deleteChannel:response, Client.deleteChannel:endpoint, endpoint:CHANNEL
#[tokio::test]
async fn edit_and_delete_channel() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "id": "10", "type": 11, "guild_id": "1", "name": "thread", "parent_id": "3" }));
    let options = EditChannelOptions {
        applied_tags: Some(vec![Snowflake::new(4)]),
        archived: Some(true),
        auto_archive_duration: Some(AutoArchiveDuration::OneHour),
        // A new tag (id 0) is sent without id: Discord only needs a name.
        available_tags: Some(vec![crate::types::channel::ForumTag {
            name: "new".into(),
            ..Default::default()
        }]),
        bitrate: Some(None),
        default_auto_archive_duration: Some(None),
        default_forum_layout: Some(None),
        default_reaction_emoji: Some(None),
        default_sort_order: Some(None),
        default_tag_setting: Some(None),
        default_thread_rate_limit_per_user: Some(Some(1)),
        flags: Some(ChannelFlags::from_bits_retain(2)),
        icon: Some(None),
        invitable: Some(false),
        kind: Some(ChannelType::GuildNews),
        locked: Some(true),
        name: Some("n".into()),
        nsfw: Some(Some(true)),
        parent_id: Some(None),
        permission_overwrites: Some(vec![]),
        position: Some(1),
        rate_limit_per_user: Some(None),
        rtc_region: Some(Some("rotterdam".into())),
        topic: Some(None),
        user_limit: Some(Some(2)),
        video_quality_mode: Some(None),
    };
    let edited = c.edit_channel(ChannelId::new(10), options, Some("tidy")).await.unwrap();
    assert!(edited.is_thread());
    server.respond_json(json!({ "id": "10", "type": 0, "guild_id": "1", "name": "gone" }));
    let deleted = c.delete_channel(ChannelId::new(10), Some("cleanup")).await.unwrap();
    assert!(matches!(deleted, AnyChannel::Text(_)));
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("PATCH", "/api/v10/channels/10", Some("tidy"))
    );
    assert_eq!(
        r[0].json(),
        json!({
            "applied_tags": ["4"], "archived": true, "auto_archive_duration": 60, "available_tags": [{ "name": "new", "moderated": false, "emoji_id": null, "emoji_name": null }], "bitrate": null,
            "default_auto_archive_duration": null, "default_forum_layout": null, "default_reaction_emoji": null, "default_sort_order": null,
            "default_tag_setting": null, "default_thread_rate_limit_per_user": 1, "flags": 2, "icon": null, "invitable": false, "type": 5, "locked": true,
            "name": "n", "nsfw": true, "parent_id": null, "position": 1, "rate_limit_per_user": null, "rtc_region": "rotterdam",
            "topic": null, "user_limit": 2, "video_quality_mode": null, "permission_overwrites": []
        })
    );
    assert_eq!(
        (
            r[1].method.as_str(),
            r[1].path.as_str(),
            r[1].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/channels/10?", Some("cleanup"))
    );
}

// parity: Client.editChannelPermission:body, Client.editChannelPermission:type-string, Client.editChannelPermission:reason, Client.editChannelPermission:endpoint, Client.deleteChannelPermission:reason, Client.deleteChannelPermission:endpoint, endpoint:CHANNEL_PERMISSION
#[tokio::test]
async fn permission_overwrites() {
    let (server, c) = mock().await;
    c.edit_channel_permission(
        ChannelId::new(10),
        Snowflake::new(2),
        Permissions::SEND_MESSAGES,
        Permissions::empty(),
        PermissionOverwriteType::User,
        Some("mute"),
    )
    .await
    .unwrap();
    c.delete_channel_permission(ChannelId::new(10), Snowflake::new(2), None)
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("PUT", "/api/v10/channels/10/permissions/2", Some("mute"))
    );
    assert_eq!(r[0].json(), json!({ "allow": "2048", "deny": "0", "type": 1 }));
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("DELETE", "/api/v10/channels/10/permissions/2?")
    );
}

// parity: Client.editChannelPosition:channel-not-found, Client.editChannelPosition:guild-not-cached, Client.editChannelPosition:same-position, Client.editChannelPosition:siblings, Client.editChannelPosition:move-down, Client.editChannelPosition:positions, Client.editChannelPosition:options-default, Client.editChannelPosition:endpoint, Client.editChannelPositions:body, Client.editChannelPositions:endpoint, endpoint:GUILD_CHANNELS
#[tokio::test]
async fn channel_positions() {
    let (server, c) = mock().await;
    assert!(
        c.edit_channel_position(ChannelId::new(99), 1, EditChannelPositionOptions::default())
            .await
            .is_err(),
        "guild not cached"
    );
    c.guilds()
        .add_raw(
            &json!({ "id": "1", "channels": [
                { "id": "10", "type": 0, "position": 0 }, { "id": "11", "type": 0, "position": 1 }, { "id": "12", "type": 0, "position": 2 },
                { "id": "13", "type": 2, "position": 1 }, { "id": "14", "type": 0, "position": 3 }
            ] }),
            &c,
            false,
        )
        .unwrap();
    c.edit_channel_position(ChannelId::new(11), 1, EditChannelPositionOptions::default())
        .await
        .unwrap();
    assert!(server.requests().is_empty(), "already there");
    c.edit_channel_position(ChannelId::new(10), 2, EditChannelPositionOptions::default())
        .await
        .unwrap();
    c.edit_channel_position(
        ChannelId::new(14),
        1,
        EditChannelPositionOptions {
            lock_permissions: Some(true),
            parent_id: Some(ChannelId::new(5)),
        },
    )
    .await
    .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("PATCH", "/api/v10/guilds/1/channels")
    );
    assert_eq!(
        r[0].json(),
        json!([{ "id": "11", "position": 0 }, { "id": "12", "position": 1 }, { "id": "10", "position": 2 }])
    );
    assert_eq!(
        r[1].json(),
        json!([
            { "id": "14", "position": 1, "lock_permissions": true, "parent_id": "5" },
            { "id": "11", "position": 2, "lock_permissions": true, "parent_id": "5" },
            { "id": "12", "position": 3, "lock_permissions": true, "parent_id": "5" }
        ])
    );
    c.inner.channel_guild_map.insert(ChannelId::new(77), GuildId::new(1));
    let missing = c
        .edit_channel_position(ChannelId::new(77), 1, EditChannelPositionOptions::default())
        .await
        .unwrap_err();
    assert_eq!(missing.to_string(), "Channel 77 not found");
    let positions = vec![
        ChannelPosition {
            id: ChannelId::new(10),
            position: Some(3),
            lock_permissions: None,
            parent_id: None,
        },
        ChannelPosition {
            id: ChannelId::new(11),
            position: None,
            lock_permissions: Some(false),
            parent_id: Some(ChannelId::new(5)),
        },
    ];
    c.edit_channel_positions(GuildId::new(1), positions).await.unwrap();
    assert_eq!(
        server.requests()[2].json(),
        json!([{ "id": "10", "position": 3 }, { "id": "11", "lock_permissions": false, "parent_id": "5" }])
    );
}

// parity: Client.getRESTChannel:rest-mode, Client.getRESTChannel:response, Client.getRESTChannel:endpoint, Client.getRESTGuildChannels:rest-mode, Client.getRESTGuildChannels:response, Client.getRESTGuildChannels:endpoint
#[tokio::test]
async fn rest_mode_channels() {
    let (server, c) = mock().await;
    assert_eq!(
        c.get_rest_channel(ChannelId::new(10)).await.unwrap_err().to_string(),
        "Eris REST mode is not enabled"
    );
    assert!(c.get_rest_guild_channels(GuildId::new(1)).await.is_err());
    let rest = crate::Client::new(
        "Bot t",
        crate::ClientOptions {
            rest_mode: true,
            rest: crate::rest::RestOptions {
                domain: server.domain(),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    server.respond_json(json!({ "id": "10", "type": 0, "guild_id": "1" }));
    assert!(matches!(
        rest.get_rest_channel(ChannelId::new(10)).await.unwrap(),
        AnyChannel::Text(_)
    ));
    server
        .respond_json(json!([{ "id": "10", "type": 4, "guild_id": "1" }, { "id": "11", "type": 2, "guild_id": "1" }]));
    let list = rest.get_rest_guild_channels(GuildId::new(1)).await.unwrap();
    assert!(matches!(
        (&list[0], &list[1]),
        (AnyChannel::Category(_), AnyChannel::Voice(_))
    ));
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[1].path.as_str()),
        ("/api/v10/channels/10", "/api/v10/guilds/1/channels")
    );
}

// parity: Client.followChannel:body, Client.followChannel:reason, Client.followChannel:response, Client.followChannel:endpoint, endpoint:CHANNEL_FOLLOW, Client.sendChannelTyping:no-body, Client.sendChannelTyping:endpoint, endpoint:CHANNEL_TYPING, Client.setVoiceChannelStatus:body, Client.setVoiceChannelStatus:reason, Client.setVoiceChannelStatus:endpoint, endpoint:CHANNEL_VOICE_STATUS
#[tokio::test]
async fn follow_typing_and_status() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "channel_id": "10", "webhook_id": "20" }));
    let follow = c
        .follow_channel(ChannelId::new(10), ChannelId::new(11), Some("news"))
        .await
        .unwrap();
    assert_eq!(
        (follow.channel_id, follow.webhook_id),
        (ChannelId::new(10), WebhookId::new(20))
    );
    c.send_channel_typing(ChannelId::new(10)).await.unwrap();
    c.set_voice_channel_status(ChannelId::new(12), "Live", Some("show"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].json(),
            r[0].header("x-audit-log-reason")
        ),
        (
            "POST",
            "/api/v10/channels/10/followers",
            json!({ "webhook_channel_id": "11" }),
            Some("news")
        )
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str(), r[1].body.is_empty()),
        ("POST", "/api/v10/channels/10/typing", true)
    );
    // Node sends `Content-Length: 0` when a POST ends without a body.
    assert_eq!(r[1].header("content-length"), Some("0"));
    assert_eq!(
        (
            r[2].method.as_str(),
            r[2].path.as_str(),
            r[2].json(),
            r[2].header("x-audit-log-reason")
        ),
        (
            "PUT",
            "/api/v10/channels/12/voice-status",
            json!({ "status": "Live" }),
            Some("show")
        )
    );
}

// parity: Client.getChannelMemberPermissions:query, Client.getChannelMemberPermissions:response, Client.getChannelMemberPermissions:endpoint, endpoint:CHANNEL_PERMISSIONS_MEMBER, Client.getChannelRolePermissions:query, Client.getChannelRolePermissions:response, Client.getChannelRolePermissions:endpoint, endpoint:CHANNEL_PERMISSIONS_ROLE
#[tokio::test]
async fn computed_permissions() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "permissions": "1024" }));
    server.respond_json(json!({ "permissions": "2048" }));
    let member = c
        .get_channel_member_permissions(ChannelId::new(10), UserId::new(2), Some(true))
        .await
        .unwrap();
    let role = c
        .get_channel_role_permissions(ChannelId::new(10), RoleId::new(3), None)
        .await
        .unwrap();
    assert_eq!(
        (member.allow, role.allow),
        (Permissions::VIEW_CHANNEL, Permissions::SEND_MESSAGES)
    );
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/channels/10/permissions/member/2?implicit=true");
    assert_eq!(r[1].path, "/api/v10/channels/10/permissions/role/3?");
}

// parity: Client.addGroupRecipient:request, Client.addGroupRecipient:body, Client.addGroupRecipient:eris-extra-keys, Client.addGroupRecipient:endpoint, endpoint:CHANNEL_RECIPIENT, Client.removeGroupRecipient:no-body, Client.removeGroupRecipient:endpoint, Client.createGroupChannel:request, Client.createGroupChannel:body, Client.createGroupChannel:response, Client.createGroupChannel:endpoint, endpoint:USER_CHANNELS
#[tokio::test]
async fn group_channels() {
    let (server, c) = mock().await;
    c.add_group_recipient(
        ChannelId::new(10),
        UserId::new(2),
        AddGroupRecipientOptions {
            access_token: "tok".into(),
            nick: Some("n".into()),
        },
    )
    .await
    .unwrap();
    c.remove_group_recipient(ChannelId::new(10), UserId::new(2))
        .await
        .unwrap();
    server.respond_json(json!({ "id": "30", "type": 3, "name": "group", "recipients": [] }));
    let nicks = BTreeMap::from([("2".to_string(), "n".to_string())]);
    let group = c
        .create_group_channel(CreateGroupChannelOptions {
            access_tokens: vec!["a".into()],
            nicks: Some(nicks),
        })
        .await
        .unwrap();
    assert_eq!(group.base.id, ChannelId::new(30));
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].json()),
        (
            "PUT",
            "/api/v10/channels/10/recipients/2",
            json!({ "access_token": "tok", "nick": "n" })
        )
    );
    assert!(r[0].json().get("accessToken").is_none());
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str(), r[1].body.is_empty()),
        ("DELETE", "/api/v10/channels/10/recipients/2", true)
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].json()),
        (
            "POST",
            "/api/v10/users/@me/channels",
            json!({ "access_tokens": ["a"], "nicks": { "2": "n" } })
        )
    );
}

// parity: Client.getDMChannel:cached, Client.getDMChannel:open, Client.getDMChannel:endpoint
#[tokio::test]
async fn dm_channels() {
    let (server, c) = mock().await;
    server.respond_json(
        json!({ "id": "40", "type": 1, "recipients": [{ "id": "2", "username": "u", "discriminator": "0" }] }),
    );
    let opened = c.get_dm_channel(UserId::new(2)).await.unwrap();
    assert_eq!(opened.base.id, ChannelId::new(40));
    assert!(c.dm_channels().is_empty(), "not cached by the call");
    assert_eq!(
        (server.single().path.as_str(), server.single().json()),
        ("/api/v10/users/@me/channels", json!({ "recipient_id": "2" }))
    );
    c.dm_channels().add(opened.clone(), false);
    c.inner.dm_channel_map.insert(UserId::new(2), ChannelId::new(40));
    let cached = c.get_dm_channel(UserId::new(2)).await.unwrap();
    assert_eq!(cached.base.id, ChannelId::new(40));
    assert_eq!(server.requests().len(), 1, "no request for a cached DM");
    // Eris's recipients are the users of client.users: an update of the user shows there.
    c.users()
        .update(&json!({ "id": "2", "username": "renamed", "discriminator": "0" }), &c)
        .unwrap();
    let dm = c.dm_channels().get(&ChannelId::new(40)).unwrap();
    assert_eq!(dm.recipients.get(&UserId::new(2)).unwrap().username, "renamed");
}
