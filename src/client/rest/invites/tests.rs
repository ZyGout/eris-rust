//! Tests of the invite methods against a mock server.

use serde_json::{Value, json};

use super::*;
use crate::client::rest::test_support::mock;
use crate::test_util::MockResponse;

fn invite(code: &str) -> Value {
    json!({ "code": code, "uses": 1, "channel": { "id": "10", "name": "general", "type": 0 } })
}

// parity: Client.createChannelInvite:request, Client.createChannelInvite:body, Client.createChannelInvite:reason, Client.createChannelInvite:options-default, Client.createChannelInvite:response, Client.createChannelInvite:endpoint-1, endpoint:CHANNEL_INVITES
#[tokio::test]
async fn create_channel_invite() {
    let (server, c) = mock().await;
    server.respond_json(invite("abc"));
    let i = c
        .create_channel_invite(ChannelId::new(10), CreateChannelInviteOptions::default(), None)
        .await
        .unwrap();
    assert_eq!(i.code, "abc");
    server.respond_json(invite("def"));
    let options = CreateChannelInviteOptions {
        max_age: Some(60),
        max_uses: Some(5),
        temporary: Some(true),
        unique: Some(false),
        role_ids: Some(vec![RoleId::new(3)]),
        target_application_id: Some(ApplicationId::new(7)),
        target_type: Some(InviteTargetType::EmbeddedApplication),
        target_user_id: Some(UserId::new(2)),
        target_user_ids: Some(vec![UserId::new(4)]),
        target_users_file: None,
    };
    c.create_channel_invite(ChannelId::new(10), options, Some("event"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].json()),
        ("POST", "/api/v10/channels/10/invites", json!({}))
    );
    assert_eq!(r[1].header("x-audit-log-reason"), Some("event"));
    assert_eq!(
        r[1].json(),
        json!({ "max_age": 60, "max_uses": 5, "role_ids": ["3"], "target_application_id": "7", "target_type": 2, "target_user_id": "2", "target_user_ids": ["4"], "temporary": true, "unique": false })
    );
}

// parity: Client.createChannelInvite:target-users-file, Client.createChannelInvite:endpoint-2, Client._formatTargetUsersFile:list, Client._formatTargetUsersFile:field, Client._formatTargetUsersFile:buffer, Client.editInviteTargetUsers:multipart, Client.editInviteTargetUsers:endpoint, endpoint:INVITE_TARGET_USERS
#[tokio::test]
async fn target_users_files() {
    let (server, c) = mock().await;
    server.respond_json(invite("abc"));
    let options = CreateChannelInviteOptions {
        max_age: Some(0),
        target_users_file: Some(TargetUsers::Ids(vec![UserId::new(1), UserId::new(2)])),
        ..Default::default()
    };
    c.create_channel_invite(ChannelId::new(10), options, Some("why"))
        .await
        .unwrap();
    c.edit_invite_target_users("abc", TargetUsers::Csv(Bytes::from_static(b"user_id\n9")))
        .await
        .unwrap();
    let r = server.requests();
    let t = r[0].text();
    assert_eq!(r[0].header("x-audit-log-reason"), Some("why"));
    assert!(
        t.contains("name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{\"max_age\":0}"),
        "{t}"
    );
    assert!(
        t.contains(
            "name=\"target_users_file\"; filename=\"target_users.csv\"\r\nContent-Type: text/csv\r\n\r\nuser_id\n1\n2"
        ),
        "{t}"
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("PUT", "/api/v10/invites/abc/target-users")
    );
    let t = r[1].text();
    assert!(
        t.contains("filename=\"target_users.csv\"") && t.contains("\r\n\r\nuser_id\n9") && !t.contains("payload_json"),
        "{t}"
    );
}

// parity: Client.getInvite:options-object, Client.getInvite:legacy-args, Client.getInvite:query, Client.getInvite:response, Client.getInvite:endpoint, Client.deleteInvite:reason, Client.deleteInvite:endpoint, endpoint:INVITE
#[tokio::test]
async fn get_and_delete_invite() {
    let (server, c) = mock().await;
    server.respond_json(invite("abc"));
    let options = GetInviteOptions {
        guild_scheduled_event_id: Some(ScheduledEventId::new(5)),
        target_channel_id: Some(ChannelId::new(6)),
        target_message_id: Some(MessageId::new(7)),
        with_counts: Some(true),
    };
    assert_eq!(c.get_invite("abc", options).await.unwrap().code, "abc");
    c.delete_invite("abc", Some("spam")).await.unwrap();
    let r = server.requests();
    assert_eq!(
        r[0].path,
        "/api/v10/invites/abc?guild_scheduled_event_id=5&target_channel_id=6&target_message_id=7&with_counts=true"
    );
    assert_eq!(
        (
            r[1].method.as_str(),
            r[1].path.as_str(),
            r[1].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/invites/abc?", Some("spam"))
    );
}

// parity: Client.getChannelInvites:response, Client.getChannelInvites:endpoint, Client.getGuildInvites:response, Client.getGuildInvites:endpoint, endpoint:GUILD_INVITES
#[tokio::test]
async fn list_invites() {
    let (server, c) = mock().await;
    server.respond_json(json!([invite("a"), invite("b")]));
    server.respond_json(json!([invite("c")]));
    let channel = c.get_channel_invites(ChannelId::new(10)).await.unwrap();
    let guild = c.get_guild_invites(GuildId::new(1)).await.unwrap();
    assert_eq!((channel.len(), guild[0].code.as_str()), (2, "c"));
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("GET", "/api/v10/channels/10/invites")
    );
    assert_eq!(r[1].path, "/api/v10/guilds/1/invites");
}

// parity: Client.addInviteTargetUser:request, Client.addInviteTargetUser:endpoint, Client.removeInviteTargetUser:no-body, Client.removeInviteTargetUser:endpoint, endpoint:INVITE_TARGET_USER, Client.bulkAddInviteTargetUsers:request, Client.bulkAddInviteTargetUsers:body, Client.bulkAddInviteTargetUsers:endpoint, endpoint:INVITE_TARGET_USERS_BULK_ADD, Client.bulkRemoveInviteTargetUsers:request, Client.bulkRemoveInviteTargetUsers:body, Client.bulkRemoveInviteTargetUsers:endpoint, endpoint:INVITE_TARGET_USERS_BULK_DELETE
#[tokio::test]
async fn target_users() {
    let (server, c) = mock().await;
    c.add_invite_target_user("abc", UserId::new(2)).await.unwrap();
    c.remove_invite_target_user("abc", UserId::new(2)).await.unwrap();
    c.bulk_add_invite_target_users("abc", vec![UserId::new(2), UserId::new(3)])
        .await
        .unwrap();
    c.bulk_remove_invite_target_users("abc", vec![UserId::new(3)])
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].body.is_empty()),
        ("PUT", "/api/v10/invites/abc/target-users/2", true)
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str(), r[1].body.is_empty()),
        ("DELETE", "/api/v10/invites/abc/target-users/2", true)
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].json()),
        (
            "POST",
            "/api/v10/invites/abc/target-users/bulk-add",
            json!({ "user_ids": ["2", "3"] })
        )
    );
    assert_eq!(
        (r[3].path.as_str(), r[3].json()),
        (
            "/api/v10/invites/abc/target-users/bulk-delete",
            json!({ "user_ids": ["3"] })
        )
    );
}

// parity: Client.getInviteTargetUsers:parse, Client.getInviteTargetUsers:non-string, Client.getInviteTargetUsers:endpoint, Client.getInviteTargetUsersJobStatus:response, Client.getInviteTargetUsersJobStatus:endpoint, endpoint:INVITE_TARGET_USERS_JOB_STATUS
#[tokio::test]
async fn target_users_reads() {
    let (server, c) = mock().await;
    server.respond(MockResponse {
        status: 200,
        headers: vec![("content-type".into(), "text/csv".into())],
        body: b"user_id\r\n 1 \r\n\r\n2\n".to_vec(),
    });
    assert_eq!(c.get_invite_target_users("abc").await.unwrap(), vec!["1", "2"]);
    server.respond_json(json!({ "not": "csv" }));
    assert!(c.get_invite_target_users("abc").await.unwrap().is_empty());
    server.respond_json(json!({
        "completed_at": "2021-01-01T00:00:00Z", "created_at": null, "error_message": "bad row",
        "processed_users": 3, "status": 2, "total_users": 4
    }));
    let job = c.get_invite_target_users_job_status("abc").await.unwrap();
    assert_eq!(
        (job.completed_at, job.created_at, job.error_message.as_deref()),
        (Some(1609459200000), None, Some("bad row"))
    );
    assert_eq!(
        (job.processed_users, job.status, job.total_users),
        (Some(3), Some(InviteTargetUsersJobStatus::from_value(2)), Some(4))
    );
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/invites/abc/target-users");
    assert_eq!(r[2].path, "/api/v10/invites/abc/target-users/job-status");
}
