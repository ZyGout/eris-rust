//! Tests of the message methods against a mock server.

use bytes::Bytes;
use serde_json::{Value, json};

use super::*;
use crate::client::rest::test_support::mock;
use crate::rest::FileContent;
use crate::test_util::MockServer;
use crate::types::component::Component;

fn message(id: &str) -> Value {
    json!({ "id": id, "channel_id": "10", "content": "sent", "author": { "id": "5", "username": "bot", "discriminator": "0" } })
}

// parity: Client._formatAllowedMentions:default, Client._formatAllowedMentions:everyone, Client._formatAllowedMentions:roles-true, Client._formatAllowedMentions:roles-list, Client._formatAllowedMentions:users-true, Client._formatAllowedMentions:users-list, Client._formatAllowedMentions:replied-user, Client._formatAllowedMentions:parse-always
#[test]
fn allowed_mentions_formatting() {
    let c = crate::test_util::client();
    assert_eq!(
        c.allowed_mentions(None).unwrap(),
        json!({ "parse": ["roles", "users"] }),
        "the client default"
    );
    let all = AllowedMentions {
        everyone: true,
        replied_user: Some(false),
        roles: Some(MentionTargets::All),
        users: Some(MentionTargets::All),
    };
    assert_eq!(
        format_allowed_mentions(&all).unwrap(),
        json!({ "parse": ["everyone", "roles", "users"], "replied_user": false })
    );
    let lists = AllowedMentions {
        roles: Some(MentionTargets::Only(vec![RoleId::new(1)])),
        users: Some(MentionTargets::Only(vec![UserId::new(2)])),
        ..AllowedMentions::default()
    };
    assert_eq!(
        format_allowed_mentions(&lists).unwrap(),
        json!({ "parse": [], "roles": ["1"], "users": ["2"] })
    );
    assert_eq!(
        format_allowed_mentions(&AllowedMentions::default()).unwrap(),
        json!({ "parse": [] })
    );
    let too_many_roles = AllowedMentions {
        roles: Some(MentionTargets::Only(vec![RoleId::new(1); 101])),
        ..AllowedMentions::default()
    };
    assert_eq!(
        format_allowed_mentions(&too_many_roles).unwrap_err().to_string(),
        "Allowed role mentions cannot exceed 100."
    );
    let too_many_users = AllowedMentions {
        users: Some(MentionTargets::Only(vec![UserId::new(1); 101])),
        ..AllowedMentions::default()
    };
    assert_eq!(
        format_allowed_mentions(&too_many_users).unwrap_err().to_string(),
        "Allowed user mentions cannot exceed 100."
    );
}

// parity: Client._addComponentsV2Flag:v2, Client._addComponentsV2Flag:action-rows-only, Client._addComponentsV2Flag:null-components, Client._addComponentsV2Flag:returns
#[test]
fn components_v2_flag() {
    let mut rows = json!({ "components": [{ "type": 1 }], "flags": 4 });
    add_components_v2_flag(&mut rows);
    assert_eq!(rows["flags"], 4);
    let mut v2 = json!({ "components": [null, { "type": 1 }, { "type": 10 }], "flags": 4 });
    add_components_v2_flag(&mut v2);
    assert_eq!(v2["flags"], 4 | 32768);
    let mut none = json!({ "components": "x" });
    add_components_v2_flag(&mut none);
    assert_eq!(none, json!({ "components": "x" }));
}

// parity: Client._formatSharedClientTheme:fields, Client._formatSharedClientTheme:falsy
#[test]
fn shared_client_theme_formatting() {
    let theme = SharedClientThemeOptions {
        base_mix: 50,
        base_theme: Some(None),
        colors: vec!["ff0000".into()],
        gradient_angle: 90,
    };
    assert_eq!(
        format_shared_client_theme(&theme),
        json!({ "base_mix": 50, "base_theme": null, "colors": ["ff0000"], "gradient_angle": 90 })
    );
    let unset = SharedClientThemeOptions {
        base_theme: None,
        ..theme
    };
    assert!(
        format_shared_client_theme(&unset).get("base_theme").is_none(),
        "an absent theme field is not sent"
    );
}

// parity: Client.createMessage:content-string, Client.createMessage:content-coerced, Client.createMessage:allowed-mentions, Client.createMessage:response, Client.createMessage:endpoint, endpoint:CHANNEL_MESSAGES
#[tokio::test]
async fn create_message_from_text() {
    let (server, c) = mock().await;
    server.respond_json(message("1"));
    let m = c.create_message(ChannelId::new(10), "hello", None).await.unwrap();
    assert_eq!((m.id, m.content.as_str()), (MessageId::new(1), "sent"));
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str()),
        ("POST", "/api/v10/channels/10/messages")
    );
    assert_eq!(r.header("authorization"), Some("Bot test-token"));
    assert_eq!(
        r.json(),
        json!({ "content": "hello", "allowed_mentions": { "parse": ["roles", "users"] } })
    );
}

// parity: Client.createMessage:enforce-nonce, Client.createMessage:sticker-ids, Client.createMessage:shared-client-theme, Client.createMessage:message-reference, Client.createMessage:other-keys, Client.createMessage:components-v2, Client.createMessage:eris-extra-keys
#[tokio::test]
async fn create_message_with_every_option() {
    let (server, c) = mock().await;
    server.respond_json(message("2"));
    let content = AdvancedMessageContent {
        allowed_mentions: Some(AllowedMentions {
            everyone: true,
            ..AllowedMentions::default()
        }),
        attachments: Some(vec![PartialAttachment {
            id: PartialAttachmentId::Index(0),
            description: Some("alt".into()),
            ..PartialAttachment::default()
        }]),
        components: Some(vec![Component::from_value(json!({ "type": 10, "content": "v2" }))]),
        content: Some("hi".into()),
        embeds: Some(vec![EmbedOptions {
            title: Some("T".into()),
            ..EmbedOptions::default()
        }]),
        enforce_nonce: Some(true),
        flags: Some(MessageFlags::SUPPRESS_EMBEDS),
        message_reference: Some(MessageReferenceOptions::Reply(MessageReferenceReply {
            message_id: MessageId::new(3),
            channel_id: Some(ChannelId::new(10)),
            guild_id: Some(GuildId::new(100)),
            fail_if_not_exists: Some(false),
            kind: None,
        })),
        nonce: Some(json!("n1")),
        poll: Some(PollCreateOptions {
            question: PollMedia {
                text: Some("Q?".into()),
                emoji: None,
            },
            answers: vec![],
            duration: 24,
            allow_multiselect: false,
            layout_type: None,
        }),
        shared_client_theme: Some(SharedClientThemeOptions {
            base_mix: 1,
            base_theme: None,
            colors: vec![],
            gradient_angle: 0,
        }),
        sticker_ids: Some(vec![StickerId::new(9)]),
        tts: Some(false),
        file: None,
    };
    c.create_message(ChannelId::new(10), content, None).await.unwrap();
    let body = server.single().json();
    assert_eq!(
        body,
        json!({
            "content": "hi", "tts": false, "nonce": "n1", "flags": 4 | 32768, "components": [{ "type": 10, "content": "v2" }],
            "poll": { "question": { "text": "Q?" }, "answers": [], "duration": 24, "allow_multiselect": false },
            "attachments": [{ "id": 0, "description": "alt" }], "embeds": [{ "title": "T" }],
            "allowed_mentions": { "parse": ["everyone"] }, "enforce_nonce": true, "sticker_ids": ["9"],
            "shared_client_theme": { "base_mix": 1, "colors": [], "gradient_angle": 0 },
            "message_reference": { "message_id": "3", "channel_id": "10", "guild_id": "100", "fail_if_not_exists": false }
        })
    );
    for camel in [
        "allowedMentions",
        "enforceNonce",
        "stickerIDs",
        "sharedClientTheme",
        "messageReference",
    ] {
        assert!(body.get(camel).is_none(), "{camel} is not sent");
    }
    server.respond_json(message("4"));
    let forward = AdvancedMessageContent {
        message_reference: Some(MessageReferenceOptions::Forward(MessageReferenceForward {
            message_id: MessageId::new(5),
            channel_id: ChannelId::new(11),
            guild_id: None,
        })),
        ..AdvancedMessageContent::default()
    };
    c.create_message(ChannelId::new(10), forward, None).await.unwrap();
    assert_eq!(
        server.requests()[1].json()["message_reference"],
        json!({ "type": 1, "message_id": "5", "channel_id": "11" })
    );
}

// parity: Client.createMessage:file, Client.createMessage:no-content
#[tokio::test]
async fn create_message_with_files() {
    let (server, c) = mock().await;
    server.respond_json(message("1"));
    let file = RequestFiles::One(FileContent {
        file: Bytes::from_static(b"data"),
        name: "a.txt".into(),
        field_name: None,
    });
    c.create_message(ChannelId::new(10), "with file", Some(file.clone()))
        .await
        .unwrap();
    let t = server.single().text();
    assert!(
        t.contains("name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{\"content\":\"with file\""),
        "{t}"
    );
    assert!(t.contains("name=\"files[0]\"; filename=\"a.txt\""), "{t}");
    server.respond_json(message("2"));
    c.create_message(ChannelId::new(10), MessageContent::Empty, Some(file))
        .await
        .unwrap();
    let t = server.requests()[1].text();
    assert!(
        !t.contains("payload_json") && t.contains("filename=\"a.txt\""),
        "only the file: {t}"
    );
}

// parity: Client.addMessageReaction:request, Client.addMessageReaction:endpoint, Client.addMessageReaction:encode, Client.addMessageReaction:custom-emoji, endpoint:CHANNEL_MESSAGE_REACTION_USER
#[tokio::test]
async fn add_message_reaction() {
    let server = MockServer::start().await;
    let c = crate::test_util::client_for(&server);
    c.add_message_reaction(ChannelId::new(10), MessageId::new(20), "👍")
        .await
        .unwrap();
    c.add_message_reaction(ChannelId::new(10), MessageId::new(20), "%F0%9F%91%8D")
        .await
        .unwrap();
    c.add_message_reaction(ChannelId::new(10), MessageId::new(20), "party:30")
        .await
        .unwrap();
    let paths: Vec<String> = server
        .requests()
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert_eq!(
        paths,
        [
            "PUT /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D/@me",
            "PUT /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D/@me",
            "PUT /api/v10/channels/10/messages/20/reactions/party%3A30/@me",
        ]
    );
    assert!(
        c.add_message_reaction(ChannelId::new(10), MessageId::new(20), "%E0")
            .await
            .is_err()
    );
    c.add_message_reaction(ChannelId::new(10), MessageId::new(20), "%41/../../guilds/1")
        .await
        .unwrap();
    assert_eq!(
        server.requests()[3].path,
        "/api/v10/channels/10/messages/20/reactions/A%2F..%2F..%2Fguilds%2F1/@me",
        "an encoded reaction cannot leave its segment"
    );
}

#[test]
fn partial_attachments_name_an_upload_or_an_attachment() {
    let new = PartialAttachment {
        id: PartialAttachmentId::Index(1),
        filename: Some("a.ogg".into()),
        duration_secs: Some(1.5),
        waveform: Some("AA==".into()),
        ..Default::default()
    };
    assert_eq!(
        serde_json::to_value(&new).unwrap(),
        json!({ "id": 1, "filename": "a.ogg", "duration_secs": 1.5, "waveform": "AA==" })
    );
    let kept = PartialAttachment {
        id: PartialAttachmentId::Id(crate::id::AttachmentId::new(5)),
        is_spoiler: Some(true),
        title: Some("t".into()),
        ..Default::default()
    };
    assert_eq!(
        serde_json::to_value(&kept).unwrap(),
        json!({ "id": "5", "is_spoiler": true, "title": "t" })
    );
}
