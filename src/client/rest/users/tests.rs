//! Tests of the user and gateway methods against a mock server.

use serde_json::json;

use super::*;
use crate::client::rest::test_support::{mock, rest_mode};
use crate::test_util::{MockServer, client_for};

fn user(id: u64) -> Value {
    json!({ "id": id.to_string(), "username": "bot", "discriminator": "0", "verified": true, "mfa_enabled": false, "bot": true })
}

fn record(key: &str) -> ApplicationRoleConnectionMetadata {
    ApplicationRoleConnectionMetadata {
        description: "d".into(),
        description_localizations: None,
        key: key.into(),
        name: "n".into(),
        name_localizations: Some(BTreeMap::from([("fr".to_string(), "nom".to_string())])),
        kind: RoleConnectionMetadataType::from_value(7),
    }
}

// parity: Client.getSelf:response, Client.getSelf:endpoint, Client.editSelf:body, Client.editSelf:response, Client.editSelf:endpoint, endpoint:USER
#[tokio::test]
async fn self_user() {
    let (server, c) = mock().await;
    server.respond_json(user(1));
    server.respond_json(user(1));
    assert_eq!(c.get_self().await.unwrap().id, UserId::new(1));
    let options = EditSelfOptions {
        avatar: Some(None),
        banner: Some(Some("data:b".into())),
        username: Some("bot".into()),
    };
    assert_eq!(c.edit_self(options).await.unwrap().verified, Some(true));
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("GET", "/api/v10/users/@me")
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("PATCH", "/api/v10/users/@me")
    );
    assert_eq!(
        r[1].json(),
        json!({ "username": "bot", "avatar": null, "banner": "data:b" })
    );
}

// parity: Client.getRESTUser:rest-mode, Client.getRESTUser:response, Client.getRESTUser:endpoint
#[tokio::test]
async fn rest_user() {
    let (server, c) = mock().await;
    assert!(c.get_rest_user(UserId::new(2)).await.is_err());
    assert!(server.requests().is_empty());
    let (server, c) = rest_mode().await;
    server.respond_json(user(2));
    assert_eq!(c.get_rest_user(UserId::new(2)).await.unwrap().id, UserId::new(2));
    assert!(c.users().get(&UserId::new(2)).is_none(), "not cached");
    assert_eq!(server.single().path, "/api/v10/users/2");
}

// parity: Client.getSelfConnections:response, Client.getSelfConnections:endpoint, endpoint:USER_CONNECTIONS
#[tokio::test]
async fn connections() {
    let (server, c) = mock().await;
    server.respond_json(json!([{ "id": "abc", "name": "me", "type": "github", "verified": true, "friend_sync": false, "show_activity": true,
                                 "two_way_link": false, "visibility": 1, "revoked": false, "integrations": [] }]));
    let list = c.get_self_connections().await.unwrap();
    assert_eq!(
        list[0],
        UserConnection {
            friend_sync: Some(false),
            id: Some("abc".into()),
            integrations: Some(vec![]),
            name: Some("me".into()),
            revoked: Some(false),
            show_activity: Some(true),
            two_way_link: Some(false),
            kind: Some("github".into()),
            verified: Some(true),
            visibility: Some(1),
        }
    );
    assert!(
        c.get_self_connections().await.unwrap().is_empty(),
        "an empty answer is an empty list"
    );
    assert_eq!(server.requests()[0].path, "/api/v10/users/@me/connections");
}

// parity: Client.getSelfRoleConnection:response, Client.getSelfRoleConnection:endpoint, Client.editSelfRoleConnection:body, Client.editSelfRoleConnection:response, Client.editSelfRoleConnection:endpoint, Client.deleteSelfRoleConnection:no-body, Client.deleteSelfRoleConnection:endpoint, endpoint:USER_APPLICATION_ROLE_CONNECTION, Client._formatRoleConnection:fields
#[tokio::test]
async fn role_connections() {
    let answer = json!({ "platform_name": "Game", "platform_username": "player", "metadata": { "level": "5" } });
    let (server, c) = mock().await;
    server.respond_json(answer.clone());
    server.respond_json(answer);
    let got = c.get_self_role_connection(ApplicationId::new(7)).await.unwrap();
    assert_eq!(
        got,
        RoleConnection {
            metadata: Some(BTreeMap::from([("level".to_string(), "5".to_string())])),
            platform_name: Some("Game".into()),
            platform_username: Some("player".into())
        }
    );
    let metadata = json!({ "level": 5 }).as_object().unwrap().clone();
    let options = RoleConnectionOptions {
        metadata: Some(Some(metadata)),
        platform_name: Some(Some("Game".into())),
        platform_username: Some(None),
    };
    c.edit_self_role_connection(ApplicationId::new(7), options)
        .await
        .unwrap();
    c.delete_self_role_connection(ApplicationId::new(7)).await.unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/users/@me/applications/7/role-connection");
    assert_eq!(
        (r[1].method.as_str(), r[1].json()),
        (
            "PUT",
            json!({ "metadata": { "level": 5 }, "platform_name": "Game", "platform_username": null })
        )
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].body.is_empty()),
        ("DELETE", "/api/v10/users/@me/applications/7/role-connection", true)
    );
}

// parity: Client.getRoleConnectionMetadataRecords:response, Client.getRoleConnectionMetadataRecords:endpoint, Client.editRoleConnectionMetadataRecords:key-check, Client.editRoleConnectionMetadataRecords:key-absent, Client.editRoleConnectionMetadataRecords:body, Client.editRoleConnectionMetadataRecords:endpoint, endpoint:ROLE_CONNECTION_METADATA_RECORDS
#[tokio::test]
async fn role_connection_metadata() {
    let (server, c) = mock().await;
    let records = vec![record("level"), record("is_cool_2")];
    let raw = serde_json::to_value(&records).unwrap();
    server.respond_json(raw.clone());
    server.respond_json(raw.clone());
    assert_eq!(c.get_role_connection_metadata_records().await.unwrap(), records);
    for bad in ["Level", "a-b", "", &"x".repeat(51)] {
        let err = c
            .edit_role_connection_metadata_records(vec![record("ok"), record(bad)])
            .await
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Role connection keys can only contain lowercase characters (a-z), numbers (0-9) or underscores (_)",
            "{bad}"
        );
    }
    assert_eq!(server.requests().len(), 1, "refused before any request");
    c.edit_role_connection_metadata_records(records).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[1].method.as_str(), r[1].path.as_str()),
        (
            "/api/v10/applications/7/role-connections/metadata",
            "PUT",
            "/api/v10/applications/7/role-connections/metadata"
        )
    );
    assert_eq!(r[1].json(), raw);
}

// parity: Client.leaveGuild:no-body, Client.leaveGuild:endpoint, endpoint:USER_GUILD
#[tokio::test]
async fn leave_guild() {
    let (server, c) = mock().await;
    c.leave_guild(GuildId::new(1)).await.unwrap();
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.body.is_empty()),
        ("DELETE", "/api/v10/users/@me/guilds/1", true)
    );
}

// parity: Client.getGateway:response, Client.getGateway:endpoint, endpoint:GATEWAY, Client.getBotGateway:bot-prefix, Client.getBotGateway:response, Client.getBotGateway:endpoint, endpoint:GATEWAY_BOT
#[tokio::test]
async fn gateway() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    *c.inner.token.write().unwrap() = "raw".to_string();
    server.respond_json(json!({ "url": "wss://gateway.discord.gg" }));
    server.respond_json(json!({ "url": "wss://gateway.discord.gg", "shards": 2, "session_start_limit": { "total": 1000, "remaining": 999, "reset_after": 5, "max_concurrency": 1 } }));
    server.respond_json(json!({ "url": "wss://gateway.discord.gg", "shards": 2, "session_start_limit": { "total": 1000, "remaining": 998, "reset_after": 5, "max_concurrency": 1 } }));
    assert_eq!(c.get_gateway().await.unwrap().url, "wss://gateway.discord.gg");
    let bot = c.get_bot_gateway().await.unwrap();
    assert_eq!((bot.shards, bot.session_start_limit.remaining), (2, 999));
    c.get_bot_gateway().await.unwrap();
    assert_eq!(c.token(), "Bot raw", "the prefix is added once, for good");
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[0].header("authorization")),
        ("/api/v10/gateway", None)
    );
    assert_eq!(
        (r[1].path.as_str(), r[1].header("authorization")),
        ("/api/v10/gateway/bot", Some("Bot raw"))
    );
    assert_eq!(r[2].header("authorization"), Some("Bot raw"));
}
