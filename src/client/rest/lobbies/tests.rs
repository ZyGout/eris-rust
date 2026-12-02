//! Tests of the lobby methods against a mock server.

use serde_json::{Value, json};

use super::*;
use crate::client::rest::test_support::mock;

fn lobby(id: &str) -> Value {
    json!({ "id": id, "application_id": "7", "members": [{ "id": "2", "flags": 1 }] })
}

fn metadata(k: &str, v: &str) -> Metadata {
    Metadata::from([(k.to_string(), v.to_string())])
}

// parity: Client._formatLobbyMember:fields, Client._formatLobby:fields, Client._formatLobby:members
#[test]
fn formatting() {
    let member = LobbyMemberOptions {
        additional_name: Some(None),
        flags: Some(1),
        metadata: Some(Some(metadata("a", "b"))),
    };
    assert_eq!(
        format_lobby_member(&member, Some(UserId::new(2)), Some(true)),
        json!({ "additional_name": null, "flags": 1, "id": "2", "metadata": { "a": "b" }, "remove_member": true })
    );
    assert_eq!(
        format_lobby_member(&LobbyMemberOptions::default(), None, None),
        json!({})
    );
    let options = LobbyOptions {
        flags: Some(Some(1)),
        idle_timeout_seconds: Some(60),
        members: Some(vec![BulkEditLobbyMemberOptions {
            id: UserId::new(3),
            member: LobbyMemberOptions::default(),
            remove_member: None,
        }]),
        metadata: Some(None),
        name: Some(Some("L".into())),
        override_event_webhooks_url: Some(Some("https://x".into())),
    };
    assert_eq!(
        format_lobby(&options),
        json!({ "flags": 1, "idle_timeout_seconds": 60, "members": [{ "id": "3" }], "metadata": null, "name": "L", "override_event_webhooks_url": "https://x" })
    );
}

// parity: Client.addLobbyMember:request, Client.addLobbyMember:body, Client.addLobbyMember:options-default, Client.addLobbyMember:response, Client.addLobbyMember:endpoint, Client.leaveLobby:no-body, Client.leaveLobby:endpoint, Client.removeLobbyMember:no-body, Client.removeLobbyMember:endpoint, endpoint:LOBBY_MEMBER
#[tokio::test]
async fn lobby_members() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "id": "2", "flags": 1, "metadata": { "a": "b" } }));
    let m = c
        .add_lobby_member(
            LobbyId::new(1),
            UserId::new(2),
            LobbyMemberOptions {
                additional_name: None,
                flags: Some(1),
                metadata: Some(Some(metadata("a", "b"))),
            },
        )
        .await
        .unwrap();
    assert_eq!((m.id, m.lobby_id), (UserId::new(2), LobbyId::new(1)));
    server.respond_json(json!({ "id": "2" }));
    c.add_lobby_member(LobbyId::new(1), UserId::new(2), LobbyMemberOptions::default())
        .await
        .unwrap();
    c.leave_lobby(LobbyId::new(1)).await.unwrap();
    c.remove_lobby_member(LobbyId::new(1), UserId::new(2)).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].json()),
        (
            "PUT",
            "/api/v10/lobbies/1/members/2",
            json!({ "flags": 1, "metadata": { "a": "b" } })
        )
    );
    assert_eq!(r[1].json(), json!({}));
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].body.is_empty()),
        ("DELETE", "/api/v10/lobbies/1/members/@me", true)
    );
    assert_eq!(
        (r[3].method.as_str(), r[3].path.as_str(), r[3].body.is_empty()),
        ("DELETE", "/api/v10/lobbies/1/members/2", true)
    );
}

// parity: Client.bulkEditLobbyMembers:request, Client.bulkEditLobbyMembers:body, Client.bulkEditLobbyMembers:response, Client.bulkEditLobbyMembers:endpoint, endpoint:LOBBY_MEMBERS_BULK
#[tokio::test]
async fn bulk_edit_members() {
    let (server, c) = mock().await;
    server.respond_json(json!([{ "id": "2" }, { "id": "3" }]));
    let members = vec![
        BulkEditLobbyMemberOptions {
            id: UserId::new(2),
            member: LobbyMemberOptions {
                flags: Some(1),
                ..Default::default()
            },
            remove_member: None,
        },
        BulkEditLobbyMemberOptions {
            id: UserId::new(3),
            member: LobbyMemberOptions::default(),
            remove_member: Some(true),
        },
    ];
    let list = c.bulk_edit_lobby_members(LobbyId::new(1), members).await.unwrap();
    assert_eq!(
        list.iter().map(|m| (m.id.get(), m.lobby_id.get())).collect::<Vec<_>>(),
        vec![(2, 1), (3, 1)]
    );
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str()),
        ("POST", "/api/v10/lobbies/1/members/bulk")
    );
    assert_eq!(
        r.json(),
        json!([{ "flags": 1, "id": "2" }, { "id": "3", "remove_member": true }])
    );
}

// parity: Client.createLobby:body, Client.createLobby:options-default, Client.createLobby:response, Client.createLobby:endpoint, Client.createOrJoinLobby:body, Client.createOrJoinLobby:response, Client.createOrJoinLobby:endpoint, endpoint:LOBBIES
#[tokio::test]
async fn create_lobbies() {
    let (server, c) = mock().await;
    server.respond_json(lobby("1"));
    let l = c.create_lobby(LobbyOptions::default()).await.unwrap();
    assert_eq!((l.id, l.members.len()), (LobbyId::new(1), 1));
    server.respond_json(lobby("2"));
    let options = CreateOrJoinLobbyOptions {
        flags: Some(None),
        idle_timeout_seconds: Some(Some(30)),
        lobby_metadata: Some(Some(metadata("k", "v"))),
        member_metadata: None,
        name: Some(Some("room".into())),
        secret: "s3cret".into(),
    };
    assert_eq!(c.create_or_join_lobby(options).await.unwrap().id, LobbyId::new(2));
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].json()),
        ("POST", "/api/v10/lobbies", json!({}))
    );
    assert_eq!((r[1].method.as_str(), r[1].path.as_str()), ("PUT", "/api/v10/lobbies"));
    assert_eq!(
        r[1].json(),
        json!({ "flags": null, "idle_timeout_seconds": 30, "lobby_metadata": { "k": "v" }, "name": "room", "secret": "s3cret" })
    );
}

// parity: Client.createLobbyChannelInvite:no-body, Client.createLobbyChannelInvite:response, Client.createLobbyChannelInvite:endpoint, endpoint:LOBBY_MEMBER_INVITES
#[tokio::test]
async fn lobby_channel_invite() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "code": "abc" }));
    let invite = c
        .create_lobby_channel_invite(LobbyId::new(1), UserId::new(2))
        .await
        .unwrap();
    assert_eq!(invite.code, "abc");
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.body.is_empty()),
        ("POST", "/api/v10/lobbies/1/members/2/invites", true)
    );
}

// parity: Client.createLobbyMessage:content-string, Client.createLobbyMessage:body, Client.createLobbyMessage:response, Client.createLobbyMessage:endpoint, Client._formatLobbyMessage:fields, Client.getLobbyMessages:query, Client.getLobbyMessages:options-default, Client.getLobbyMessages:response, Client.getLobbyMessages:endpoint, endpoint:LOBBY_MESSAGES
#[tokio::test]
async fn lobby_messages() {
    let (server, c) = mock().await;
    let sent = json!({
        "id": "5", "application_id": "7", "author": { "id": "2", "username": "u", "discriminator": "0" }, "channel_id": "8",
        "content": "hi", "flags": 0, "lobby_id": "1", "lobby_member": { "additional_name": "Hero" }, "metadata": { "a": "b" },
        "moderation_metadata": null, "type": 0
    });
    server.respond_json(sent.clone());
    let m = c.create_lobby_message(LobbyId::new(1), "hi").await.unwrap();
    assert_eq!(
        (m.id, m.application_id, m.channel_id, m.content.as_deref()),
        (
            MessageId::new(5),
            Some(ApplicationId::new(7)),
            Some(ChannelId::new(8)),
            Some("hi")
        )
    );
    assert_eq!((m.flags, m.lobby_id, m.kind), (Some(0), Some(LobbyId::new(1)), Some(0)));
    assert_eq!(m.lobby_member.and_then(|l| l.additional_name), Some("Hero".to_string()));
    assert_eq!(
        (m.metadata, m.moderation_metadata),
        (Some(json!({ "a": "b" })), Some(Value::Null))
    );
    assert!(c.users().has(&UserId::new(2)), "the author is cached");
    server.respond_json(json!({ "id": "6", "author": { "id": "2" }, "lobby_member": null }));
    let content = LobbyMessageContent {
        content: "x".into(),
        flags: Some(4),
        metadata: Some(Some(metadata("m", "n"))),
    };
    let plain = c.create_lobby_message(LobbyId::new(1), content).await.unwrap();
    assert!(plain.lobby_member.is_none());
    server.respond_json(json!([sent]));
    assert_eq!(c.get_lobby_messages(LobbyId::new(1), Some(10)).await.unwrap().len(), 1);
    server.respond_json(Value::Null);
    assert!(c.get_lobby_messages(LobbyId::new(1), None).await.unwrap().is_empty());
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].json()),
        ("POST", "/api/v10/lobbies/1/messages", json!({ "content": "hi" }))
    );
    assert_eq!(
        r[1].json(),
        json!({ "content": "x", "flags": 4, "metadata": { "m": "n" } })
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str()),
        ("GET", "/api/v10/lobbies/1/messages?limit=10")
    );
    assert_eq!(r[3].path, "/api/v10/lobbies/1/messages?");
}

// parity: Client.deleteLobby:no-body, Client.deleteLobby:endpoint, Client.editLobby:body, Client.editLobby:response, Client.editLobby:endpoint, Client.getLobby:response, Client.getLobby:endpoint, endpoint:LOBBY
#[tokio::test]
async fn lobby_crud() {
    let (server, c) = mock().await;
    server.respond_json(lobby("1"));
    assert_eq!(c.get_lobby(LobbyId::new(1)).await.unwrap().id, LobbyId::new(1));
    server.respond_json(lobby("1"));
    c.edit_lobby(
        LobbyId::new(1),
        LobbyOptions {
            name: Some(Some("new".into())),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    c.delete_lobby(LobbyId::new(1)).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("GET", "/api/v10/lobbies/1")
    );
    assert_eq!((r[1].method.as_str(), r[1].json()), ("PATCH", json!({ "name": "new" })));
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].body.is_empty()),
        ("DELETE", "/api/v10/lobbies/1", true)
    );
}

// parity: Client.editLobbyLinkedChannel:body, Client.editLobbyLinkedChannel:response, Client.editLobbyLinkedChannel:endpoint, endpoint:LOBBY_CHANNEL_LINKING
#[tokio::test]
async fn linked_channel() {
    let (server, c) = mock().await;
    for _ in 0..3 {
        server.respond_json(lobby("1"));
    }
    c.edit_lobby_linked_channel(LobbyId::new(1), Some(Some(ChannelId::new(8))))
        .await
        .unwrap();
    c.edit_lobby_linked_channel(LobbyId::new(1), None).await.unwrap();
    c.edit_lobby_linked_channel(LobbyId::new(1), Some(None)).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].json()),
        (
            "PATCH",
            "/api/v10/lobbies/1/channel-linking",
            json!({ "channel_id": "8" })
        )
    );
    assert_eq!(r[1].json(), json!({}), "omitted to unlink");
    assert_eq!(r[2].json(), json!({ "channel_id": null }));
}

// parity: Client.editLobbyMessageModerationMetadata:raw-body, Client.editLobbyMessageModerationMetadata:endpoint, endpoint:LOBBY_MESSAGE_MODERATION_METADATA
#[tokio::test]
async fn moderation_metadata() {
    let (server, c) = mock().await;
    c.edit_lobby_message_moderation_metadata(LobbyId::new(1), MessageId::new(5), metadata("reason", "kept"))
        .await
        .unwrap();
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str()),
        ("PUT", "/api/v10/lobbies/1/messages/5/moderation-metadata")
    );
    assert_eq!(
        (r.json(), r.header("x-audit-log-reason")),
        (json!({ "reason": "kept" }), None)
    );
}
