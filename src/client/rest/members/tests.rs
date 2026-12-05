//! Tests of the member methods against a mock server.

use serde_json::{Value, json};

use super::*;
use crate::client::rest::test_support::mock;
use crate::test_util::MockResponse;

fn member(id: &str) -> Value {
    json!({ "user": { "id": id, "username": format!("u{id}"), "discriminator": "0" }, "roles": ["50"], "nick": "N", "joined_at": "2021-01-01T00:00:00Z" })
}

// parity: Client.addGuildMember:request, Client.addGuildMember:body, Client.addGuildMember:options-default, Client.addGuildMember:endpoint, endpoint:GUILD_MEMBER
#[tokio::test]
async fn add_guild_member() {
    let (server, c) = mock().await;
    c.add_guild_member(GuildId::new(1), UserId::new(2), "tok", AddGuildMemberOptions::default())
        .await
        .unwrap();
    let options = AddGuildMemberOptions {
        deaf: Some(true),
        flags: Some(2),
        mute: Some(false),
        nick: Some("n".into()),
        roles: Some(vec![RoleId::new(3)]),
    };
    c.add_guild_member(GuildId::new(1), UserId::new(2), "tok", options)
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("PUT", "/api/v10/guilds/1/members/2")
    );
    assert_eq!(r[0].json(), json!({ "access_token": "tok" }));
    assert_eq!(
        r[1].json(),
        json!({ "access_token": "tok", "nick": "n", "roles": ["3"], "mute": false, "deaf": true, "flags": 2 })
    );
}

// parity: Client.addGuildMemberRole:request, Client.addGuildMemberRole:reason, Client.addGuildMemberRole:endpoint, Client.removeGuildMemberRole:reason, Client.removeGuildMemberRole:endpoint, endpoint:GUILD_MEMBER_ROLE
#[tokio::test]
async fn member_roles() {
    let (server, c) = mock().await;
    c.add_guild_member_role(GuildId::new(1), UserId::new(2), RoleId::new(3), Some("promotion"))
        .await
        .unwrap();
    c.remove_guild_member_role(GuildId::new(1), UserId::new(2), RoleId::new(3), None)
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("PUT", "/api/v10/guilds/1/members/2/roles/3", Some("promotion"))
    );
    assert_eq!(r[0].json(), json!({}), "Eris always sends {{ reason }}");
    assert_eq!(
        (
            r[1].method.as_str(),
            r[1].path.as_str(),
            r[1].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/guilds/1/members/2/roles/3?", None)
    );
    assert!(
        r[1].path.ends_with('?'),
        "the reason-only body of a DELETE leaves a bare ? as in Eris"
    );
}

// parity: Client.banGuildMember:request, Client.banGuildMember:body, Client.banGuildMember:endpoint, Client.unbanGuildMember:reason, Client.unbanGuildMember:endpoint, Client.kickGuildMember:reason, Client.kickGuildMember:endpoint, endpoint:GUILD_BAN
#[tokio::test]
async fn bans_and_kicks() {
    let (server, c) = mock().await;
    c.ban_guild_member(GuildId::new(1), UserId::new(2), BanMemberOptions::default())
        .await
        .unwrap();
    c.ban_guild_member(
        GuildId::new(1),
        UserId::new(2),
        BanMemberOptions {
            delete_message_seconds: Some(3600),
            reason: Some("spam".into()),
        },
    )
    .await
    .unwrap();
    c.unban_guild_member(GuildId::new(1), UserId::new(2), Some("appeal"))
        .await
        .unwrap();
    c.kick_guild_member(GuildId::new(1), UserId::new(2), Some("rules"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].json()),
        (
            "PUT",
            "/api/v10/guilds/1/bans/2",
            json!({ "delete_message_seconds": 0 })
        )
    );
    assert_eq!(
        (r[1].json(), r[1].header("x-audit-log-reason")),
        (json!({ "delete_message_seconds": 3600 }), Some("spam"))
    );
    assert_eq!(
        (
            r[2].method.as_str(),
            r[2].path.as_str(),
            r[2].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/guilds/1/bans/2?", Some("appeal"))
    );
    assert_eq!(
        (
            r[3].method.as_str(),
            r[3].path.as_str(),
            r[3].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/guilds/1/members/2?", Some("rules"))
    );
}

// parity: Client.bulkBanGuildMembers:request, Client.bulkBanGuildMembers:body, Client.bulkBanGuildMembers:reason, Client.bulkBanGuildMembers:endpoint, endpoint:GUILD_BULK_BAN
#[tokio::test]
async fn bulk_ban() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "banned_users": ["2"], "failed_users": ["3"] }));
    let options = BulkBanMembersOptions {
        user_ids: vec![UserId::new(2), UserId::new(3)],
        delete_message_seconds: None,
        reason: Some("raid".into()),
    };
    let answer = c.bulk_ban_guild_members(GuildId::new(1), options).await.unwrap();
    assert_eq!(
        (answer.banned_users, answer.failed_users),
        (vec![UserId::new(2)], vec![UserId::new(3)])
    );
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("POST", "/api/v10/guilds/1/bulk-ban", Some("raid"))
    );
    assert_eq!(r.json(), json!({ "user_ids": ["2", "3"], "delete_message_seconds": 0 }));
}

// parity: Client.editGuildMember:body, Client.editGuildMember:roles-dedup, Client.editGuildMember:reason, Client.editGuildMember:response, Client.editGuildMember:endpoint
#[tokio::test]
async fn edit_guild_member() {
    let (server, c) = mock().await;
    c.guilds().add_raw(&json!({ "id": "1" }), &c, false).unwrap();
    server.respond_json(member("2"));
    let options = MemberOptions {
        avatar: Some(None),
        banner: Some(Some("data:b".into())),
        bio: Some(Some("hi".into())),
        channel_id: Some(None),
        communication_disabled_until: Some(Some("2030-01-01T00:00:00.000Z".into())),
        deaf: Some(false),
        flags: Some(1),
        mute: Some(true),
        nick: Some(None),
        roles: Some(vec![RoleId::new(5), RoleId::new(6), RoleId::new(5)]),
    };
    let m = c
        .edit_guild_member(GuildId::new(1), UserId::new(2), options, Some("cleanup"))
        .await
        .unwrap();
    assert_eq!(
        (m.id, m.guild_id, m.nick.as_deref()),
        (UserId::new(2), Some(GuildId::new(1)), Some("N"))
    );
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("PATCH", "/api/v10/guilds/1/members/2", Some("cleanup"))
    );
    assert_eq!(
        r.json(),
        json!({ "roles": ["5", "6"], "avatar": null, "banner": "data:b", "bio": "hi", "nick": null, "mute": true, "deaf": false,
                "channel_id": null, "communication_disabled_until": "2030-01-01T00:00:00.000Z", "flags": 1 })
    );
    server.respond_json(member("3"));
    let lone = c
        .edit_guild_member(GuildId::new(9), UserId::new(3), MemberOptions::default(), None)
        .await
        .unwrap();
    assert_eq!(
        lone.guild_id,
        Some(GuildId::new(9)),
        "the guild is not cached, its id is kept"
    );
    // The bot's own member: Eris's "@me", where Discord applies avatar, banner and bio.
    server.respond_json(member("9"));
    c.edit_guild_member(
        GuildId::new(9),
        MemberTarget::Me,
        MemberOptions {
            bio: Some(Some("hi".into())),
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    let me = server.requests().last().cloned().unwrap();
    assert_eq!(
        (me.method.as_str(), me.path.as_str()),
        ("PATCH", "/api/v10/guilds/9/members/@me")
    );
    assert_eq!(me.json(), json!({ "bio": "hi" }));
}

// parity: Client.editGuildVoiceState:user-default, Client.editGuildVoiceState:body, Client.editGuildVoiceState:endpoint, Client.getGuildVoiceState:user-default, Client.getGuildVoiceState:response, Client.getGuildVoiceState:endpoint, endpoint:GUILD_VOICE_STATE
#[tokio::test]
async fn voice_states() {
    let (server, c) = mock().await;
    let options = VoiceStateOptions {
        channel_id: ChannelId::new(10),
        request_to_speak_timestamp: Some(None),
        suppress: Some(false),
    };
    c.edit_guild_voice_state(GuildId::new(1), options.clone(), None)
        .await
        .unwrap();
    c.edit_guild_voice_state(GuildId::new(1), options, Some(UserId::new(2)))
        .await
        .unwrap();
    server.respond_json(json!({ "user_id": "2", "channel_id": "10", "session_id": "s", "mute": true }));
    let state = c
        .get_guild_voice_state(GuildId::new(1), Some(UserId::new(2)))
        .await
        .unwrap();
    server.respond_json(json!({ "user_id": "5", "channel_id": null }));
    c.get_guild_voice_state(GuildId::new(1), None).await.unwrap();
    assert_eq!(
        (state.id, state.channel_id, state.mute),
        (UserId::new(2), Some(ChannelId::new(10)), true)
    );
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("PATCH", "/api/v10/guilds/1/voice-states/@me")
    );
    assert_eq!(
        r[0].json(),
        json!({ "channel_id": "10", "request_to_speak_timestamp": null, "suppress": false })
    );
    assert_eq!(r[1].path, "/api/v10/guilds/1/voice-states/2");
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str()),
        ("GET", "/api/v10/guilds/1/voice-states/2")
    );
    assert_eq!(r[3].path, "/api/v10/guilds/1/voice-states/@me");
    assert!(c.guilds().is_empty(), "nothing cached");
}

// parity: Client.getGuildBan:user, Client.getGuildBan:response, Client.getGuildBan:endpoint
#[tokio::test]
async fn get_guild_ban() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "reason": "spam", "user": { "id": "2", "username": "bad", "discriminator": "0" } }));
    let ban = c.get_guild_ban(GuildId::new(1), UserId::new(2)).await.unwrap();
    assert_eq!(
        (ban.reason.as_deref(), ban.user.username.as_str()),
        (Some("spam"), "bad")
    );
    assert!(!c.users().has(&UserId::new(2)), "the user is not cached");
    assert_eq!(server.single().path, "/api/v10/guilds/1/bans/2");
}

fn bans(from: u64, n: u64) -> Value {
    Value::Array(
        (from..from + n)
            .map(|i| json!({ "reason": null, "user": { "id": i.to_string(), "username": "x", "discriminator": "0" } }))
            .collect(),
    )
}

// parity: Client.getGuildBans:query, Client.getGuildBans:users-cached, Client.getGuildBans:paging-after, Client.getGuildBans:paging-before, Client.getGuildBans:options-default, Client.getGuildBans:endpoint, endpoint:GUILD_BANS
#[tokio::test]
async fn get_guild_bans_pages() {
    let (server, c) = mock().await;
    server.respond_json(bans(1, 2));
    let all = c
        .get_guild_bans(GuildId::new(1), GetGuildBansOptions::default())
        .await
        .unwrap();
    assert_eq!(all.len(), 2);
    assert!(c.users().has(&UserId::new(1)), "users are cached");
    assert_eq!(server.requests()[0].path, "/api/v10/guilds/1/bans?");
    server.respond_json(bans(100, 1000));
    server.respond_json(bans(2000, 5));
    let paged = c
        .get_guild_bans(
            GuildId::new(1),
            GetGuildBansOptions {
                after: Some(UserId::new(50)),
                before: None,
                limit: Some(1005),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (paged.len(), paged[0].user.id, paged[1004].user.id),
        (1005, UserId::new(100), UserId::new(2004))
    );
    let r = server.requests();
    assert_eq!(
        r[1].query(),
        vec![
            ("after".to_string(), "50".to_string()),
            ("limit".to_string(), "1000".to_string())
        ]
    );
    assert_eq!(
        r[2].query(),
        vec![
            ("after".to_string(), "1099".to_string()),
            ("limit".to_string(), "5".to_string())
        ]
    );
    server.respond_json(bans(5000, 1000));
    server.respond_json(bans(4000, 2));
    let back = c
        .get_guild_bans(
            GuildId::new(1),
            GetGuildBansOptions {
                after: None,
                before: Some(UserId::new(9000)),
                limit: Some(1002),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (back[0].user.id, back[2].user.id),
        (UserId::new(4000), UserId::new(5000)),
        "the earlier page is prepended"
    );
    assert_eq!(
        server.requests()[4].query(),
        vec![
            ("before".to_string(), "5000".to_string()),
            ("limit".to_string(), "2".to_string())
        ]
    );
    // limit 0 is sent as 0, as Eris sends it.
    server.respond_json(json!([]));
    c.get_guild_bans(
        GuildId::new(1),
        GetGuildBansOptions {
            limit: Some(0),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        server.requests().last().unwrap().query(),
        vec![("limit".to_string(), "0".to_string())]
    );
}

// parity: Client.getGuildMemberPermissions:response, Client.getGuildMemberPermissions:endpoint, endpoint:GUILD_PERMISSIONS_MEMBER
#[tokio::test]
async fn member_permissions() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "permissions": "2048" }));
    let p = c
        .get_guild_member_permissions(GuildId::new(1), UserId::new(2))
        .await
        .unwrap();
    assert_eq!(p.allow, crate::constants::Permissions::SEND_MESSAGES);
    assert_eq!(server.single().path, "/api/v10/guilds/1/permissions/member/2");
}

// parity: Client.getPruneCount:query, Client.getPruneCount:include-roles-format, Client.getPruneCount:options-default, Client.getPruneCount:response, Client.getPruneCount:endpoint, Client.pruneMembers:body, Client.pruneMembers:reason, Client.pruneMembers:options-default, Client.pruneMembers:response, Client.pruneMembers:endpoint, endpoint:GUILD_PRUNE
#[tokio::test]
async fn prunes() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "pruned": 4 }));
    let n = c
        .get_prune_count(
            GuildId::new(1),
            GetPruneOptions {
                days: Some(7),
                include_roles: Some(vec![RoleId::new(5), RoleId::new(6)]),
            },
        )
        .await
        .unwrap();
    assert_eq!(n, Some(4));
    assert_eq!(
        server.requests()[0].path,
        "/api/v10/guilds/1/prune?days=7&include_roles=5%2C6"
    );
    server.respond_json(json!({ "pruned": 0 }));
    c.get_prune_count(GuildId::new(1), GetPruneOptions::default())
        .await
        .unwrap();
    // An empty role list sends no pair in Eris: no key.
    server.respond_json(json!({ "pruned": 0 }));
    c.get_prune_count(
        GuildId::new(1),
        GetPruneOptions {
            days: Some(7),
            include_roles: Some(vec![]),
        },
    )
    .await
    .unwrap();
    assert_eq!(server.requests().pop().unwrap().path, "/api/v10/guilds/1/prune?days=7");
    server.respond_json(json!({ "pruned": null }));
    let options = PruneMemberOptions {
        days: Some(30),
        include_roles: Some(vec![RoleId::new(5)]),
        compute_prune_count: Some(false),
        reason: Some("inactive".into()),
    };
    assert_eq!(c.prune_members(GuildId::new(1), options).await.unwrap(), None);
    let r = &server.requests()[3];
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("POST", "/api/v10/guilds/1/prune", Some("inactive"))
    );
    assert_eq!(
        r.json(),
        json!({ "days": 30, "compute_prune_count": false, "include_roles": ["5"] })
    );
    server.respond_json(json!({ "pruned": 2 }));
    assert_eq!(
        c.prune_members(GuildId::new(1), PruneMemberOptions::default())
            .await
            .unwrap(),
        Some(2)
    );
    assert_eq!(server.requests()[4].json(), json!({}));
}

// parity: Client.getRESTGuildMember:rest-mode, Client.getRESTGuildMember:response, Client.getRESTGuildMember:endpoint, Client.getRESTGuildMembers:rest-mode, Client.getRESTGuildMembers:query, Client.getRESTGuildMembers:options-default, Client.getRESTGuildMembers:response, Client.getRESTGuildMembers:endpoint, endpoint:GUILD_MEMBERS
#[tokio::test]
async fn rest_mode_members() {
    let (server, c) = mock().await;
    let err = c
        .get_rest_guild_member(GuildId::new(1), UserId::new(2))
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "Eris REST mode is not enabled");
    assert!(
        c.get_rest_guild_members(GuildId::new(1), GetRestGuildMembersOptions::default())
            .await
            .is_err()
    );
    assert!(server.requests().is_empty(), "no request without REST mode");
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
    server.respond_json(member("2"));
    let m = rest
        .get_rest_guild_member(GuildId::new(1), UserId::new(2))
        .await
        .unwrap();
    assert_eq!((m.id, m.guild_id), (UserId::new(2), Some(GuildId::new(1))));
    server.respond_json(json!([member("3"), member("4")]));
    let list = rest
        .get_rest_guild_members(
            GuildId::new(1),
            GetRestGuildMembersOptions {
                after: Some(UserId::new(2)),
                limit: Some(2),
            },
        )
        .await
        .unwrap();
    assert_eq!(list.iter().map(|m| m.id.get()).collect::<Vec<_>>(), vec![3, 4]);
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/guilds/1/members/2");
    assert_eq!(r[1].path, "/api/v10/guilds/1/members?limit=2&after=2");
}

// parity: Client.getSelfGuildMember:response, Client.getSelfGuildMember:endpoint, endpoint:USER_GUILD_MEMBER, Client.searchGuildMembers:query, Client.searchGuildMembers:response, Client.searchGuildMembers:endpoint, endpoint:GUILD_MEMBERS_SEARCH
#[tokio::test]
async fn self_member_and_search() {
    let (server, c) = mock().await;
    c.guilds().add_raw(&json!({ "id": "1" }), &c, false).unwrap();
    server.respond_json(member("9"));
    let me = c.get_self_guild_member(GuildId::new(1)).await.unwrap();
    assert_eq!((me.id, me.guild_id), (UserId::new(9), Some(GuildId::new(1))));
    server.respond_json(json!([member("3")]));
    let found = c.search_guild_members(GuildId::new(1), "ab c", Some(5)).await.unwrap();
    assert_eq!(found[0].id, UserId::new(3));
    server.respond(MockResponse::json(200, &json!([])));
    c.search_guild_members(GuildId::new(1), "x", None).await.unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/users/@me/guilds/1/member");
    assert_eq!(r[1].path, "/api/v10/guilds/1/members/search?query=ab%20c&limit=5");
    assert_eq!(r[2].path, "/api/v10/guilds/1/members/search?query=x");
}
