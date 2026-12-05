//! Tests of the message history methods against a mock server.

use bytes::Bytes;
use serde_json::{Value, json};

use super::*;
use crate::client::rest::test_support::mock;
use crate::events::Event;
use crate::rest::FileContent;
use crate::types::component::Component;

/// A message id from the moment the tests started, the same for every call.
fn fresh(n: u64) -> MessageId {
    static BASE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let base = *BASE.get_or_init(|| (now_ms() as u64 - 1_420_070_400_000) << 22);
    MessageId::new(base + n)
}

fn message(id: impl std::fmt::Display) -> Value {
    json!({ "id": id.to_string(), "channel_id": "10", "content": "c", "timestamp": crate::util::time::to_iso8601(now_ms()) })
}

fn page(ids: impl Iterator<Item = u64>) -> Value {
    Value::Array(ids.map(message).collect())
}

// parity: Client.editMessage:content-string, Client.editMessage:content-coerced, Client.editMessage:allowed-mentions, Client.editMessage:sticker-ids, Client.editMessage:components-v2, Client.editMessage:other-keys, Client.editMessage:response, Client.editMessage:endpoint, Client.editMessage:eris-extra-keys, endpoint:CHANNEL_MESSAGE
#[tokio::test]
async fn edit_message() {
    let (server, c) = mock().await;
    server.respond_json(message(1));
    let m = c
        .edit_message(ChannelId::new(10), MessageId::new(1), "new")
        .await
        .unwrap();
    assert_eq!(m.id, MessageId::new(1));
    server.respond_json(message(1));
    let content = AdvancedMessageContentEdit {
        allowed_mentions: None,
        attachments: Some(None),
        components: Some(Some(vec![Component::from_value(
            json!({ "type": 17, "components": [] }),
        )])),
        content: Some(None),
        embeds: Some(Some(vec![])),
        file: None,
        flags: Some(None),
        poll: Some(()),
        sticker_ids: Some(vec![]),
    };
    c.edit_message(ChannelId::new(10), MessageId::new(1), content)
        .await
        .unwrap();
    server.respond_json(message(1));
    let flags_only = AdvancedMessageContentEdit {
        flags: Some(Some(MessageFlags::SUPPRESS_EMBEDS)),
        ..Default::default()
    };
    c.edit_message(ChannelId::new(10), MessageId::new(1), flags_only)
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("PATCH", "/api/v10/channels/10/messages/1")
    );
    assert_eq!(
        r[0].json(),
        json!({ "content": "new", "allowed_mentions": { "parse": ["roles", "users"] } })
    );
    assert_eq!(
        r[1].json(),
        json!({ "content": null, "embeds": [], "flags": 32768, "components": [{ "type": 17, "components": [] }], "attachments": null, "poll": null,
                "allowed_mentions": { "parse": ["roles", "users"] }, "sticker_ids": [] })
    );
    assert_eq!(
        r[2].json(),
        json!({ "flags": 4 }),
        "no allowed mentions when neither content nor embeds change"
    );
    for camel in ["allowedMentions", "stickerIDs"] {
        assert!(r[1].json().get(camel).is_none());
    }
}

// parity: Client.editMessage:file
#[tokio::test]
async fn edit_message_with_files() {
    let (server, c) = mock().await;
    server.respond_json(message(1));
    let content = AdvancedMessageContentEdit {
        content: Some(Some("x".into())),
        file: Some(RequestFiles::One(FileContent {
            file: Bytes::from_static(b"f"),
            name: "f.txt".into(),
            field_name: None,
        })),
        ..Default::default()
    };
    c.edit_message(ChannelId::new(10), MessageId::new(1), content)
        .await
        .unwrap();
    let t = server.single().text();
    assert!(
        t.contains("name=\"payload_json\"") && t.contains("\"content\":\"x\"") && t.contains("filename=\"f.txt\""),
        "{t}"
    );
    assert!(!t.contains("\"file\""), "the file is not in the JSON");
}

// parity: Client.deleteMessage:reason, Client.deleteMessage:endpoint, Client.getMessage:response, Client.getMessage:endpoint
#[tokio::test]
async fn get_and_delete_message() {
    let (server, c) = mock().await;
    server.respond_json(message(5));
    assert_eq!(
        c.get_message(ChannelId::new(10), MessageId::new(5)).await.unwrap().id,
        MessageId::new(5)
    );
    c.delete_message(ChannelId::new(10), MessageId::new(5), Some("spam"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("GET", "/api/v10/channels/10/messages/5")
    );
    assert_eq!(
        (
            r[1].method.as_str(),
            r[1].path.as_str(),
            r[1].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/channels/10/messages/5?", Some("spam"))
    );
}

// parity: Client.deleteMessages:empty, Client.deleteMessages:single, Client.deleteMessages:too-old, Client.deleteMessages:batches, Client.deleteMessages:body, Client.deleteMessages:caller-array, Client.deleteMessages:endpoint-1, Client.deleteMessages:endpoint-2, endpoint:CHANNEL_BULK_DELETE
#[tokio::test]
async fn delete_messages() {
    let (server, c) = mock().await;
    c.delete_messages(ChannelId::new(10), vec![], None).await.unwrap();
    assert!(server.requests().is_empty());
    c.delete_messages(ChannelId::new(10), vec![fresh(1)], Some("one"))
        .await
        .unwrap();
    assert_eq!(
        server.requests()[0].route(),
        format!("/api/v10/channels/10/messages/{}", fresh(1))
    );
    let old = MessageId::new(1);
    let err = c
        .delete_messages(ChannelId::new(10), vec![fresh(1), old], None)
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "Message 1 is more than 2 weeks old.");
    assert_eq!(server.requests().len(), 1, "refused before any request");
    let ids: Vec<MessageId> = (0..201).map(fresh).collect();
    c.delete_messages(ChannelId::new(10), ids.clone(), Some("clean"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(r.len(), 4);
    assert_eq!(
        (
            r[1].method.as_str(),
            r[1].path.as_str(),
            r[1].header("x-audit-log-reason")
        ),
        ("POST", "/api/v10/channels/10/messages/bulk-delete", Some("clean"))
    );
    assert_eq!(r[1].json()["messages"].as_array().unwrap().len(), 100);
    assert_eq!(r[2].json()["messages"].as_array().unwrap().len(), 100);
    assert_eq!(
        (r[3].method.as_str(), r[3].route()),
        ("DELETE", format!("/api/v10/channels/10/messages/{}", ids[200]).as_str()),
        "the last single id is deleted alone"
    );
    // A long purge: one request per 100, sent one after the other without nesting a call each.
    let ids: Vec<MessageId> = (0..10_000).map(fresh).collect();
    c.delete_messages(ChannelId::new(10), ids, None).await.unwrap();
    assert_eq!(server.requests().len(), 4 + 100);
}

// parity: Client.getMessages:limit-default, Client.getMessages:single-request, Client.getMessages:query, Client.getMessages:message-error, Client.getMessages:options-default, Client.getMessages:endpoint-1, endpoint:CHANNEL_MESSAGES
#[tokio::test]
async fn get_messages_single_page() {
    let (server, c) = mock().await;
    server.respond_json(page(1..=3));
    let list = c
        .get_messages(ChannelId::new(10), GetMessagesOptions::default())
        .await
        .unwrap();
    assert_eq!(list.len(), 3, "every message builds");
    server.respond_json(page(1..=1));
    let options = GetMessagesOptions {
        after: Some(MessageId::new(1)),
        around: Some(MessageId::new(2)),
        before: Some(MessageId::new(3)),
        limit: Some(10),
    };
    c.get_messages(ChannelId::new(10), options).await.unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/channels/10/messages?limit=50");
    assert_eq!(
        r[1].path,
        "/api/v10/channels/10/messages?limit=10&before=3&after=1&around=2"
    );
}

// parity: Client.getMessages:paging-before, Client.getMessages:paging-trim, Client.getMessages:paging-end, Client.getMessages:paging-debug, Client.getMessages:paging-around, Client.getMessages:paging-no-catch, Client.getMessages:endpoint-2
#[tokio::test]
async fn get_messages_pages_backwards() {
    let (server, c) = mock().await;
    let mut rx = c.subscribe();
    server.respond_json(page((901..=1000).rev()));
    server.respond_json(page((801..=900).rev()));
    let list = c
        .get_messages(
            ChannelId::new(10),
            GetMessagesOptions {
                before: Some(MessageId::new(1001)),
                around: Some(MessageId::new(5)),
                limit: Some(150),
                after: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (list.len(), list[0].id.get(), list[149].id.get()),
        (150, 1000, 851),
        "newest first, the last page cut"
    );
    let r = server.requests();
    assert_eq!(
        r[0].query(),
        vec![
            ("limit".to_string(), "100".to_string()),
            ("before".to_string(), "1001".to_string())
        ]
    );
    assert_eq!(
        r[1].query(),
        vec![
            ("limit".to_string(), "100".to_string()),
            ("before".to_string(), "901".to_string())
        ]
    );
    let debug: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|e| match &*e {
            Event::Debug { message, .. } if message.starts_with("Getting") => Some(message.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        debug,
        vec!["Getting 50 more messages during getMessages for 10: 1001 undefined"]
    );
    server.respond_json(page((1..=100).rev()));
    server.respond_json(page((1..=20).rev()));
    let short = c
        .get_messages(
            ChannelId::new(10),
            GetMessagesOptions {
                limit: Some(500),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(short.len(), 120, "a short page ends the paging");
}

// parity: Client.getMessages:paging-after, Client.getMessages:paging-both
#[tokio::test]
async fn get_messages_pages_forwards() {
    let (server, c) = mock().await;
    server.respond_json(page((101..=200).rev()));
    server.respond_json(page((201..=300).rev()));
    let list = c
        .get_messages(
            ChannelId::new(10),
            GetMessagesOptions {
                after: Some(MessageId::new(100)),
                limit: Some(150),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (list.len(), list[0].id.get(), list[149].id.get()),
        (150, 250, 101),
        "the newest kept and prepended"
    );
    assert_eq!(
        server.requests()[1].query(),
        vec![
            ("limit".to_string(), "100".to_string()),
            ("after".to_string(), "200".to_string())
        ]
    );
    server.respond_json(page((101..=200).rev()));
    server.respond_json(page((150..=160).rev()));
    c.get_messages(
        ChannelId::new(10),
        GetMessagesOptions {
            after: Some(MessageId::new(100)),
            before: Some(MessageId::new(999)),
            limit: Some(150),
            around: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        server.requests()[3].query(),
        vec![
            ("limit".to_string(), "100".to_string()),
            ("before".to_string(), "101".to_string()),
            ("after".to_string(), "200".to_string())
        ]
    );
}

// parity: Client.getMessageReaction:encode, Client.getMessageReaction:limit-default, Client.getMessageReaction:query, Client.getMessageReaction:options-default, Client.getMessageReaction:response, Client.getMessageReaction:endpoint, Client.removeMessageReactionEmoji:encode, Client.removeMessageReactionEmoji:endpoint, endpoint:CHANNEL_MESSAGE_REACTION
#[tokio::test]
async fn reaction_lists() {
    let (server, c) = mock().await;
    server.respond_json(json!([{ "id": "2", "username": "u", "discriminator": "0" }]));
    let users = c
        .get_message_reaction(
            ChannelId::new(10),
            MessageId::new(1),
            "👍",
            GetMessageReactionOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(users[0].id, UserId::new(2));
    assert!(!c.users().has(&UserId::new(2)), "not cached");
    server.respond_json(json!([]));
    let options = GetMessageReactionOptions {
        after: Some(UserId::new(5)),
        limit: Some(3),
        kind: Some(ReactionType::from_value(1)),
    };
    c.get_message_reaction(ChannelId::new(10), MessageId::new(1), "party:9", options)
        .await
        .unwrap();
    c.remove_message_reaction_emoji(ChannelId::new(10), MessageId::new(1), "👍")
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        r[0].path,
        "/api/v10/channels/10/messages/1/reactions/%F0%9F%91%8D?limit=100"
    );
    assert_eq!(
        r[1].path,
        "/api/v10/channels/10/messages/1/reactions/party%3A9?limit=3&after=5&type=1"
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str()),
        ("DELETE", "/api/v10/channels/10/messages/1/reactions/%F0%9F%91%8D")
    );
}

// parity: Client.removeMessageReaction:encode, Client.removeMessageReaction:user-default, Client.removeMessageReaction:endpoint, Client.removeMessageReactions:no-body, Client.removeMessageReactions:endpoint, endpoint:CHANNEL_MESSAGE_REACTIONS
#[tokio::test]
async fn remove_reactions() {
    let (server, c) = mock().await;
    c.remove_message_reaction(ChannelId::new(10), MessageId::new(1), "👍", None)
        .await
        .unwrap();
    c.remove_message_reaction(ChannelId::new(10), MessageId::new(1), "👍", Some(UserId::new(2)))
        .await
        .unwrap();
    c.remove_message_reactions(ChannelId::new(10), MessageId::new(1))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("DELETE", "/api/v10/channels/10/messages/1/reactions/%F0%9F%91%8D/@me")
    );
    assert_eq!(r[1].path, "/api/v10/channels/10/messages/1/reactions/%F0%9F%91%8D/2");
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].body.is_empty()),
        ("DELETE", "/api/v10/channels/10/messages/1/reactions", true)
    );
}

// parity: Client.crosspostMessage:no-body, Client.crosspostMessage:response, Client.crosspostMessage:endpoint, endpoint:CHANNEL_CROSSPOST, Client.endPoll:no-body, Client.endPoll:response, Client.endPoll:endpoint, endpoint:POLL_END, Client.pinMessage:no-body, Client.pinMessage:endpoint, Client.unpinMessage:no-body, Client.unpinMessage:endpoint, endpoint:CHANNEL_PIN
#[tokio::test]
async fn crosspost_poll_and_pins() {
    let (server, c) = mock().await;
    server.respond_json(message(1));
    server.respond_json(message(2));
    assert_eq!(
        c.crosspost_message(ChannelId::new(10), MessageId::new(1))
            .await
            .unwrap()
            .id,
        MessageId::new(1)
    );
    assert_eq!(
        c.end_poll(ChannelId::new(10), MessageId::new(2)).await.unwrap().id,
        MessageId::new(2)
    );
    c.pin_message(ChannelId::new(10), MessageId::new(3)).await.unwrap();
    c.unpin_message(ChannelId::new(10), MessageId::new(3)).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].body.is_empty()),
        ("POST", "/api/v10/channels/10/messages/1/crosspost", true)
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("POST", "/api/v10/channels/10/polls/2/expire")
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].body.is_empty()),
        ("PUT", "/api/v10/channels/10/messages/pins/3", true)
    );
    assert_eq!(
        (r[3].method.as_str(), r[3].path.as_str()),
        ("DELETE", "/api/v10/channels/10/messages/pins/3")
    );
}

// parity: Client.getPins:query, Client.getPins:paged, Client.getPins:endpoint, endpoint:CHANNEL_PINS, RequestHandler.request:query-dates-iso
#[tokio::test]
async fn pins_page() {
    let (server, c) = mock().await;
    server.respond_json(
        json!({ "has_more": true, "items": [{ "pinned_at": "2021-01-01T00:00:00Z", "message": message(4) }] }),
    );
    let pins = c
        .get_pins(
            ChannelId::new(10),
            GetPinsOptions {
                before: Some(1609459200000),
                limit: Some(1),
            },
        )
        .await
        .unwrap();
    assert!(pins.has_more);
    assert_eq!(
        (pins.items[0].pinned_at, pins.items[0].message.id),
        (Some(1609459200000), MessageId::new(4))
    );
    assert_eq!(
        server.single().path,
        "/api/v10/channels/10/messages/pins?before=2021-01-01T00%3A00%3A00.000Z&limit=1"
    );
}

// parity: Client.purgeChannel:zero-limit, Client.purgeChannel:string-filter, Client.purgeChannel:filter, Client.purgeChannel:scan, Client.purgeChannel:limit-counts-scanned, Client.purgeChannel:short-page-stop, Client.purgeChannel:delete, Client.purgeChannel:result, Client.purgeChannel:invalid-limit
#[tokio::test]
async fn purge_channel() {
    let (server, c) = mock().await;
    assert_eq!(
        c.purge_channel(
            ChannelId::new(10),
            PurgeChannelOptions {
                limit: 0,
                ..Default::default()
            }
        )
        .await
        .unwrap(),
        0
    );
    assert!(server.requests().is_empty());
    let mut list: Vec<Value> = (0..5).map(|i| message(fresh(10 - i))).collect();
    list[1]["content"] = json!("keep me");
    server.respond_json(Value::Array(list.clone()));
    let options = PurgeChannelOptions {
        limit: 3,
        filter: Some(PurgeFilter::Contains("c".into())),
        reason: Some("cleanup".into()),
        ..Default::default()
    };
    assert_eq!(
        c.purge_channel(ChannelId::new(10), options).await.unwrap(),
        2,
        "three scanned, two kept"
    );
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/channels/10/messages?limit=100");
    assert_eq!(
        r[1].json()["messages"],
        json!([fresh(10).to_string(), fresh(8).to_string()])
    );
    assert_eq!(r[1].header("x-audit-log-reason"), Some("cleanup"));
    server.respond_json(Value::Array(list));
    let only_one = PurgeChannelOptions {
        limit: -1,
        filter: Some(PurgeFilter::Func(std::sync::Arc::new(|m: &Message| {
            m.content == "keep me"
        }))),
        ..Default::default()
    };
    assert_eq!(c.purge_channel(ChannelId::new(10), only_one).await.unwrap(), 1);
    assert_eq!(server.requests()[3].method, "DELETE", "a single id is deleted alone");
}

// parity: Client.purgeChannel:unlimited, Client.purgeChannel:two-weeks-stop, Client.purgeChannel:positional-args
#[tokio::test]
async fn purge_stops_at_two_weeks() {
    let (server, c) = mock().await;
    let mut list: Vec<Value> = (0..100).map(|i| message(fresh(200 - i))).collect();
    list[2]["timestamp"] = json!("2020-01-01T00:00:00Z");
    server.respond_json(Value::Array(list));
    let options = PurgeChannelOptions {
        limit: -1,
        before: Some(fresh(500)),
        ..Default::default()
    };
    assert_eq!(c.purge_channel(ChannelId::new(10), options).await.unwrap(), 2);
    assert_eq!(
        server.requests()[0].query()[1],
        ("before".to_string(), fresh(500).to_string())
    );
}

// parity: Client.getPollAnswerVoters:query, Client.getPollAnswerVoters:options-default, Client.getPollAnswerVoters:response, Client.getPollAnswerVoters:endpoint, endpoint:POLL_ANSWER_VOTERS
#[tokio::test]
async fn poll_voters() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "users": [{ "id": "2", "username": "u", "discriminator": "0" }] }));
    let voters = c
        .get_poll_answer_voters(
            ChannelId::new(10),
            MessageId::new(1),
            3,
            GetPollAnswerVotersOptions {
                after: Some(UserId::new(1)),
                limit: Some(5),
            },
        )
        .await
        .unwrap();
    assert_eq!(voters[0].id, UserId::new(2));
    server.respond_json(json!({ "users": [] }));
    c.get_poll_answer_voters(
        ChannelId::new(10),
        MessageId::new(1),
        3,
        GetPollAnswerVotersOptions::default(),
    )
    .await
    .unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/channels/10/polls/1/answers/3?after=1&limit=5");
    assert_eq!(r[1].path, "/api/v10/channels/10/polls/1/answers/3?");
}

// parity: Client.searchGuildMessages:query, Client.searchGuildMessages:options-default, Client.searchGuildMessages:indexing, Client.searchGuildMessages:response, Client.searchGuildMessages:endpoint, endpoint:GUILD_MESSAGES_SEARCH
#[tokio::test]
async fn search_messages() {
    let (server, c) = mock().await;
    server.respond_json(json!({
        "doing_deep_historical_index": 1, "documents_indexed": 50, "total_results": 2,
        "messages": [[message(1)], [message(2)]], "threads": [{ "id": "20", "type": 11, "guild_id": "1" }],
        "members": [{ "id": "20", "user_id": "2" }]
    }));
    let options = SearchGuildMessagesOptions {
        attachment_extensions: Some(vec!["png".into()]),
        author_ids: Some(vec![UserId::new(2)]),
        author_types: Some(vec!["-bot".into()]),
        channel_ids: Some(vec![ChannelId::new(10), ChannelId::new(11)]),
        content: Some("hi there".into()),
        has: Some(vec!["link".into()]),
        include_nsfw: Some(true),
        limit: Some(25),
        max_id: Some(MessageId::new(9)),
        min_id: Some(MessageId::new(1)),
        offset: Some(0),
        sort_by: Some("timestamp".into()),
        sort_order: Some("asc".into()),
        ..Default::default()
    };
    let r = c.search_guild_messages(GuildId::new(1), options).await.unwrap();
    assert!(r.doing_deep_historical_index && r.indexed);
    assert_eq!(
        (
            r.documents_indexed,
            r.total_results,
            r.messages.len(),
            r.threads.len(),
            r.members.len()
        ),
        (Some(50), 2, 2, 1, 1)
    );
    assert_eq!(
        server.requests()[0].path,
        "/api/v10/guilds/1/messages/search?attachment_extension=png&author_id=2&author_type=-bot&channel_id=10&channel_id=11&content=hi%20there&has=link&include_nsfw=true&limit=25&max_id=9&min_id=1&offset=0&sort_by=timestamp&sort_order=asc"
    );
    server.respond_json(json!({ "retry_after": 2.5 }));
    let waiting = c
        .search_guild_messages(GuildId::new(1), SearchGuildMessagesOptions::default())
        .await
        .unwrap();
    assert_eq!(
        (
            waiting.indexed,
            waiting.retry_after,
            waiting.total_results,
            waiting.doing_deep_historical_index
        ),
        (false, Some(2.5), 0, false)
    );
    assert_eq!(server.requests()[1].path, "/api/v10/guilds/1/messages/search?");
}

// parity: Client.editDMMessageModerationMetadata:raw-body, Client.editDMMessageModerationMetadata:endpoint, endpoint:PARTNER_SDK_DM_MESSAGE_MODERATION_METADATA
#[tokio::test]
async fn dm_moderation_metadata() {
    let (server, c) = mock().await;
    let metadata = Metadata::from([("reason".to_string(), "kept".to_string())]);
    c.edit_dm_message_moderation_metadata(UserId::new(1), UserId::new(2), MessageId::new(3), metadata)
        .await
        .unwrap();
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str()),
        ("PUT", "/api/v10/partner-sdk/dms/1/2/messages/3/moderation-metadata")
    );
    assert_eq!(
        (r.json(), r.header("x-audit-log-reason")),
        (json!({ "reason": "kept" }), None)
    );
}

#[tokio::test]
async fn forward_paging_debug_text_follows_eris() {
    // Eris passes `before` on as `(_before || !_after) && id`: `false` once paging forward.
    let (server, c) = mock().await;
    let mut rx = c.subscribe();
    server.respond_json(page((101..=200).rev()));
    server.respond_json(page((201..=300).rev()));
    server.respond_json(page((301..=400).rev()));
    c.get_messages(
        ChannelId::new(10),
        GetMessagesOptions {
            after: Some(MessageId::new(100)),
            limit: Some(300),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let debug: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|e| match &*e {
            Event::Debug { message, .. } if message.starts_with("Getting") => Some(message.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        debug,
        vec![
            "Getting 200 more messages during getMessages for 10: undefined 100",
            "Getting 100 more messages during getMessages for 10: false 200",
        ]
    );
}
