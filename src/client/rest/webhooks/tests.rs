//! Tests of the webhook methods against a mock server.

use bytes::Bytes;
use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;
use crate::id::MessageId;
use crate::rest::FileContent;
use crate::types::component::Component;

fn webhook(id: u64) -> Value {
    json!({ "id": id.to_string(), "type": 1, "name": "hook", "avatar": null, "channel_id": "10", "guild_id": "1", "application_id": null, "token": "tok" })
}

fn message(id: u64) -> Value {
    json!({ "id": id.to_string(), "channel_id": "10", "content": "hi", "timestamp": "2021-01-01T00:00:00Z", "webhook_id": "5" })
}

// parity: Client.createChannelWebhook:request, Client.createChannelWebhook:body, Client.createChannelWebhook:reason, Client.createChannelWebhook:response, Client.createChannelWebhook:endpoint, endpoint:CHANNEL_WEBHOOKS, Client.getChannelWebhooks:response, Client.getChannelWebhooks:endpoint, Client.getGuildWebhooks:response, Client.getGuildWebhooks:endpoint, endpoint:GUILD_WEBHOOKS
#[tokio::test]
async fn create_and_list_webhooks() {
    let (server, c) = mock().await;
    server.respond_json(webhook(5));
    server.respond_json(json!([webhook(5)]));
    server.respond_json(json!([webhook(5), webhook(6)]));
    let created = c
        .create_channel_webhook(
            ChannelId::new(10),
            WebhookCreateOptions {
                avatar: Some(None),
                name: "hook".into(),
            },
            Some("ci"),
        )
        .await
        .unwrap();
    assert_eq!((created.id, created.token.as_deref()), (WebhookId::new(5), Some("tok")));
    assert_eq!(c.get_channel_webhooks(ChannelId::new(10)).await.unwrap().len(), 1);
    assert_eq!(c.get_guild_webhooks(GuildId::new(1)).await.unwrap().len(), 2);
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("POST", "/api/v10/channels/10/webhooks", Some("ci"))
    );
    assert_eq!(r[0].json(), json!({ "name": "hook", "avatar": null }));
    assert_eq!(
        (r[1].path.as_str(), r[2].path.as_str()),
        ("/api/v10/channels/10/webhooks", "/api/v10/guilds/1/webhooks")
    );
}

// parity: Client.getWebhook:with-token, Client.getWebhook:without-token, Client.getWebhook:response, Client.getWebhook:endpoint, endpoint:WEBHOOK, endpoint:WEBHOOK_TOKEN, Client.editWebhook:with-token, Client.editWebhook:without-token, Client.editWebhook:body, Client.editWebhook:reason, Client.editWebhook:response, Client.editWebhook:endpoint, Client.deleteWebhook:with-token, Client.deleteWebhook:without-token, Client.deleteWebhook:empty-token, Client.deleteWebhook:reason, Client.deleteWebhook:endpoint
#[tokio::test]
async fn webhook_with_and_without_token() {
    let (server, c) = mock().await;
    for _ in 0..4 {
        server.respond_json(webhook(5));
    }
    c.get_webhook(WebhookId::new(5), Some("tok")).await.unwrap();
    c.get_webhook(WebhookId::new(5), None).await.unwrap();
    let edit = WebhookEditOptions {
        avatar: Some(None),
        channel_id: Some(ChannelId::new(11)),
        name: Some("n".into()),
    };
    c.edit_webhook(WebhookId::new(5), edit, None, Some("move"))
        .await
        .unwrap();
    c.edit_webhook(
        WebhookId::new(5),
        WebhookEditOptions {
            name: Some("m".into()),
            ..Default::default()
        },
        Some("tok"),
        None,
    )
    .await
    .unwrap();
    c.delete_webhook(WebhookId::new(5), Some("tok"), Some("bye"))
        .await
        .unwrap();
    c.delete_webhook(WebhookId::new(5), None, None).await.unwrap();
    let r = server.requests();
    let seen: Vec<(&str, &str, bool)> = r
        .iter()
        .map(|q| (q.method.as_str(), q.path.as_str(), q.header("authorization").is_some()))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("GET", "/api/v10/webhooks/5/tok", false),
            ("GET", "/api/v10/webhooks/5", true),
            ("PATCH", "/api/v10/webhooks/5", true),
            ("PATCH", "/api/v10/webhooks/5/tok", false),
            ("DELETE", "/api/v10/webhooks/5/tok?", false),
            ("DELETE", "/api/v10/webhooks/5?", true),
        ]
    );
    assert_eq!(
        (r[2].json(), r[2].header("x-audit-log-reason")),
        (json!({ "name": "n", "avatar": null, "channel_id": "11" }), Some("move"))
    );
    assert_eq!(r[4].header("x-audit-log-reason"), Some("bye"));
    // An empty token stays a token (Eris falls back to the bot's authorization): never the
    // bot's rights for a token that came out empty.
    c.delete_webhook(WebhookId::new(5), Some(""), None).await.unwrap();
    let last = server.requests().pop().unwrap();
    assert_eq!(
        (last.path.as_str(), last.header("authorization").is_some()),
        ("/api/v10/webhooks/5/?", false)
    );
}

#[tokio::test]
async fn a_token_cannot_lead_elsewhere() {
    let (server, c) = mock().await;
    server.respond_json(webhook(5));
    c.get_webhook(WebhookId::new(5), Some("../../users/@me")).await.unwrap();
    assert_eq!(server.single().path, "/api/v10/webhooks/5/..%2F..%2Fusers%2F@me");
}

// parity: Client.executeWebhook:wait-query, Client.executeWebhook:thread-query, Client.executeWebhook:with-components-query, Client.executeWebhook:query-format, Client.executeWebhook:auth, Client.executeWebhook:thread-name, Client.executeWebhook:applied-tags, Client.executeWebhook:allowed-mentions, Client.executeWebhook:avatar-url, Client.executeWebhook:components-v2, Client.executeWebhook:eris-extra-keys, Client.executeWebhook:response-wait, Client.executeWebhook:response-no-wait, Client.executeWebhook:endpoint
#[tokio::test]
async fn execute_webhook() {
    let (server, c) = mock().await;
    server.respond_json(message(9));
    let options = WebhookPayload {
        allowed_mentions: Some(AllowedMentions {
            everyone: true,
            ..Default::default()
        }),
        applied_tags: Some(vec![Snowflake::new(4)]),
        auth: true,
        avatar_url: Some("https://a".into()),
        components: Some(vec![Component::from_value(json!({ "type": 10, "content": "x" }))]),
        content: Some("hi".into()),
        thread_id: Some(ChannelId::new(20)),
        thread_name: Some("t".into()),
        tts: Some(false),
        username: Some("bot".into()),
        wait: true,
        with_components: true,
        ..Default::default()
    };
    let sent = c.execute_webhook(WebhookId::new(5), "tok", options).await.unwrap();
    assert_eq!(sent.unwrap().id, MessageId::new(9));
    assert!(
        c.execute_webhook(
            WebhookId::new(5),
            "tok",
            WebhookPayload {
                content: Some("x".into()),
                ..Default::default()
            }
        )
        .await
        .unwrap()
        .is_none()
    );
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        (
            "POST",
            "/api/v10/webhooks/5/tok?wait=true&thread_id=20&with_components=true"
        )
    );
    assert!(r[0].header("authorization").is_some());
    assert_eq!(
        r[0].json(),
        json!({ "content": "hi", "username": "bot", "avatar_url": "https://a", "tts": false, "allowed_mentions": { "parse": ["everyone"] },
                "components": [{ "type": 10, "content": "x" }], "thread_name": "t", "applied_tags": ["4"], "flags": 32768 })
    );
    for camel in ["wait", "threadID", "withComponents", "auth", "avatarURL"] {
        assert!(r[0].json().get(camel).is_none(), "{camel}");
    }
    assert_eq!(
        (r[1].path.as_str(), r[1].header("authorization").is_none()),
        ("/api/v10/webhooks/5/tok", true)
    );
    assert_eq!(r[1].json(), json!({ "content": "x" }), "no allowed mentions unless set");
}

// parity: Client.executeWebhook:file
#[tokio::test]
async fn execute_webhook_with_files() {
    let (server, c) = mock().await;
    let file = FileContent {
        file: Bytes::from_static(b"data"),
        name: "a.txt".into(),
        field_name: None,
    };
    c.execute_webhook(
        WebhookId::new(5),
        "tok",
        WebhookPayload {
            content: Some("f".into()),
            file: Some(RequestFiles::One(file)),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let text = server.single().text();
    assert!(
        text.contains("name=\"payload_json\"")
            && text.contains("\"content\":\"f\"")
            && text.contains("filename=\"a.txt\""),
        "{text}"
    );
}

// parity: Client.executeSlackWebhook:wait-query, Client.executeSlackWebhook:thread-query, Client.executeSlackWebhook:query-format, Client.executeSlackWebhook:auth, Client.executeSlackWebhook:body, Client.executeSlackWebhook:endpoint, endpoint:WEBHOOK_TOKEN_SLACK
#[tokio::test]
async fn execute_slack_webhook() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "ok": true }));
    let payload = json!({ "text": "hello", "attachments": [] })
        .as_object()
        .unwrap()
        .clone();
    let options = SlackWebhookOptions {
        auth: true,
        payload: payload.clone(),
        thread_id: Some(ChannelId::new(20)),
        wait: true,
    };
    c.execute_slack_webhook(WebhookId::new(5), "tok", options)
        .await
        .unwrap();
    c.execute_slack_webhook(
        WebhookId::new(5),
        "tok",
        SlackWebhookOptions {
            payload,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("POST", "/api/v10/webhooks/5/tok/slack?wait=true&thread_id=20")
    );
    assert!(r[0].header("authorization").is_some());
    assert_eq!(r[0].json(), json!({ "text": "hello", "attachments": [] }));
    assert_eq!(
        (r[1].path.as_str(), r[1].header("authorization").is_none()),
        ("/api/v10/webhooks/5/tok/slack", true)
    );
}

// parity: Client.executeGitHubWebhook:wait-query, Client.executeGitHubWebhook:thread-query, Client.executeGitHubWebhook:query-format, Client.executeGitHubWebhook:auth, Client.executeGitHubWebhook:header, Client.executeGitHubWebhook:raw-body, Client.executeGitHubWebhook:options-default, Client.executeGitHubWebhook:endpoint, endpoint:WEBHOOK_TOKEN_GITHUB
#[tokio::test]
async fn execute_github_webhook() {
    let (server, c) = mock().await;
    let payload = json!({ "action": "opened", "reason": "kept in the body" });
    let options = GitHubWebhookOptions {
        auth: true,
        thread_id: Some(ChannelId::new(20)),
        wait: Some(false),
    };
    c.execute_github_webhook(WebhookId::new(5), "tok", "issues", payload.clone(), options)
        .await
        .unwrap();
    c.execute_github_webhook(WebhookId::new(5), "tok", "push", payload.clone(), Default::default())
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("POST", "/api/v10/webhooks/5/tok/github?wait=false&thread_id=20")
    );
    assert_eq!(
        (r[0].header("x-github-event"), r[0].header("authorization").is_some()),
        (Some("issues"), true)
    );
    assert_eq!(
        (r[0].json(), r[0].header("x-audit-log-reason")),
        (payload, None),
        "the payload is sent as is"
    );
    assert_eq!(
        (
            r[1].path.as_str(),
            r[1].header("authorization").is_none(),
            r[1].header("x-github-event")
        ),
        ("/api/v10/webhooks/5/tok/github", true, Some("push"))
    );
}

// parity: Client.getWebhookMessage:no-auth, Client.getWebhookMessage:thread-query, Client.getWebhookMessage:response, Client.getWebhookMessage:endpoint, endpoint:WEBHOOK_MESSAGE, Client.deleteWebhookMessage:no-auth, Client.deleteWebhookMessage:thread-query, Client.deleteWebhookMessage:endpoint
#[tokio::test]
async fn get_and_delete_webhook_messages() {
    let (server, c) = mock().await;
    server.respond_json(message(9));
    server.respond_json(message(9));
    assert_eq!(
        c.get_webhook_message(WebhookId::new(5), "tok", MessageId::new(9), Some(ChannelId::new(20)))
            .await
            .unwrap()
            .id,
        MessageId::new(9)
    );
    c.get_webhook_message(WebhookId::new(5), "tok", MessageId::new(9), None)
        .await
        .unwrap();
    c.delete_webhook_message(WebhookId::new(5), "tok", MessageId::new(9), Some(ChannelId::new(20)))
        .await
        .unwrap();
    c.delete_webhook_message(WebhookId::new(5), "tok", MessageId::new(9), None)
        .await
        .unwrap();
    let r = server.requests();
    let seen: Vec<(&str, &str, bool)> = r
        .iter()
        .map(|q| (q.method.as_str(), q.path.as_str(), q.header("authorization").is_none()))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("GET", "/api/v10/webhooks/5/tok/messages/9?thread_id=20", true),
            ("GET", "/api/v10/webhooks/5/tok/messages/9?", true),
            ("DELETE", "/api/v10/webhooks/5/tok/messages/9?thread_id=20", true),
            ("DELETE", "/api/v10/webhooks/5/tok/messages/9?", true),
        ]
    );
}

// parity: Client.editWebhookMessage:no-auth, Client.editWebhookMessage:allowed-mentions, Client.editWebhookMessage:thread-query, Client.editWebhookMessage:with-components-query, Client.editWebhookMessage:query-format, Client.editWebhookMessage:components-v2, Client.editWebhookMessage:response, Client.editWebhookMessage:endpoint, Client.editWebhookMessage:body, Client.editWebhookMessage:eris-extra-keys
#[tokio::test]
async fn edit_webhook_message() {
    let (server, c) = mock().await;
    server.respond_json(message(9));
    server.respond_json(message(9));
    let options = WebhookPayloadEdit {
        allowed_mentions: Some(AllowedMentions::default()),
        attachments: Some(None),
        components: Some(Some(vec![Component::from_value(
            json!({ "type": 17, "components": [] }),
        )])),
        content: Some(None),
        embeds: Some(Some(vec![])),
        flags: Some(None),
        poll: Some(None),
        thread_id: Some(ChannelId::new(20)),
        with_components: true,
        file: None,
    };
    let edited = c
        .edit_webhook_message(WebhookId::new(5), "tok", MessageId::new(9), options)
        .await
        .unwrap();
    assert_eq!(edited.id, MessageId::new(9));
    c.edit_webhook_message(
        WebhookId::new(5),
        "tok",
        MessageId::new(9),
        WebhookPayloadEdit {
            content: Some(Some("x".into())),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        (
            "PATCH",
            "/api/v10/webhooks/5/tok/messages/9?thread_id=20&with_components=true"
        )
    );
    assert!(r[0].header("authorization").is_none());
    assert_eq!(
        r[0].json(),
        json!({ "content": null, "embeds": [], "components": [{ "type": 17, "components": [] }], "attachments": null, "flags": 32768, "poll": null, "allowed_mentions": { "parse": [] } })
    );
    assert_eq!(
        (r[1].path.as_str(), r[1].json()),
        ("/api/v10/webhooks/5/tok/messages/9", json!({ "content": "x" }))
    );
}

// parity: Client.editWebhookMessage:file
#[tokio::test]
async fn edit_webhook_message_with_files() {
    let (server, c) = mock().await;
    server.respond_json(message(9));
    let file = FileContent {
        file: Bytes::from_static(b"data"),
        name: "b.txt".into(),
        field_name: None,
    };
    let options = WebhookPayloadEdit {
        content: Some(Some("f".into())),
        file: Some(RequestFiles::One(file)),
        ..Default::default()
    };
    c.edit_webhook_message(WebhookId::new(5), "tok", MessageId::new(9), options)
        .await
        .unwrap();
    let text = server.single().text();
    assert!(
        text.contains("name=\"payload_json\"")
            && text.contains("\"content\":\"f\"")
            && text.contains("filename=\"b.txt\""),
        "{text}"
    );
}
