//! Tests of the thread methods against a mock server.

use bytes::Bytes;
use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;
use crate::rest::FileContent;
use crate::types::component::Component;

fn thread(id: u64) -> Value {
    json!({ "id": id.to_string(), "type": 11, "guild_id": "1", "parent_id": "10", "name": "t",
            "thread_metadata": { "archived": false, "auto_archive_duration": 60, "archive_timestamp": "2021-01-01T00:00:00Z", "locked": false } })
}

fn member(user: u64) -> Value {
    json!({ "id": "20", "user_id": user.to_string(), "join_timestamp": "2021-01-01T00:00:00Z", "flags": 0 })
}

fn message(id: u64) -> Value {
    json!({ "id": id.to_string(), "channel_id": "20", "content": "first", "timestamp": "2021-01-01T00:00:00Z" })
}

fn base(name: &str) -> CreateThreadOptions {
    CreateThreadOptions {
        name: name.into(),
        ..Default::default()
    }
}

// parity: Client.createThread:body, Client.createThread:reason, Client.createThread:response, Client.createThread:endpoint, endpoint:THREAD_WITHOUT_MESSAGE
#[tokio::test]
async fn create_thread_without_message() {
    let (server, c) = mock().await;
    server.respond_json(thread(20));
    let options = CreateThreadWithoutMessageOptions {
        thread: CreateThreadOptions {
            auto_archive_duration: Some(AutoArchiveDuration::OneHour),
            name: "t".into(),
            rate_limit_per_user: Some(5),
            reason: Some("why".into()),
        },
        invitable: Some(false),
        kind: Some(ChannelType::GuildPrivateThread),
    };
    let channel = c.create_thread(ChannelId::new(10), options, None).await.unwrap();
    assert_eq!(channel.id(), ChannelId::new(20));
    assert!(channel.as_thread().is_some(), "typed by Channel.from");
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("POST", "/api/v10/channels/10/threads", Some("why"))
    );
    assert_eq!(
        r.json(),
        json!({ "auto_archive_duration": 60, "invitable": false, "name": "t", "rate_limit_per_user": 5, "type": 12 })
    );
}

// parity: Client.createThread:message-allowed-mentions, Client.createThread:message-sticker-ids, Client.createThread:message-components-v2, Client.createThread:eris-extra-keys
#[tokio::test]
async fn create_forum_post() {
    let (server, c) = mock().await;
    server.respond_json(thread(20));
    server.respond_json(thread(21));
    let post = CreateForumThreadOptions {
        thread: base("post"),
        applied_tags: Some(vec![Snowflake::new(4)]),
        message: ForumThreadMessage {
            content: Some("hello".into()),
            sticker_ids: Some(vec![StickerId::new(7)]),
            ..Default::default()
        },
    };
    c.create_thread(ChannelId::new(10), post, None).await.unwrap();
    let v2 = CreateForumThreadOptions {
        thread: base("v2"),
        message: ForumThreadMessage {
            allowed_mentions: Some(AllowedMentions {
                everyone: true,
                ..Default::default()
            }),
            components: Some(vec![Component::from_value(json!({ "type": 10, "content": "x" }))]),
            ..Default::default()
        },
        ..Default::default()
    };
    c.create_thread(ChannelId::new(10), v2, None).await.unwrap();
    let r = server.requests();
    assert_eq!(
        r[0].json(),
        json!({ "applied_tags": ["4"], "message": { "allowed_mentions": { "parse": ["roles", "users"] }, "content": "hello", "sticker_ids": ["7"] }, "name": "post" })
    );
    let message = &r[1].json()["message"];
    assert_eq!(message["flags"], json!(32768));
    assert_eq!(
        message["allowed_mentions"],
        json!({ "parse": ["everyone"] }),
        "given mentions replace the default"
    );
    for camel in ["allowedMentions", "stickerIDs", "embed"] {
        assert!(message.get(camel).is_none());
    }
}

// parity: Client.createThread:file, Client.createThread:reason-with-file
#[tokio::test]
async fn create_forum_post_with_files() {
    let (server, c) = mock().await;
    server.respond_json(thread(20));
    let post = CreateForumThreadOptions {
        thread: CreateThreadOptions {
            reason: Some("r".into()),
            ..base("post")
        },
        ..Default::default()
    };
    let file = FileContent {
        file: Bytes::from_static(b"img"),
        name: "a.png".into(),
        field_name: None,
    };
    c.create_thread(ChannelId::new(10), post, Some(RequestFiles::One(file)))
        .await
        .unwrap();
    let r = server.single();
    let text = r.text();
    assert!(
        text.contains("name=\"payload_json\"")
            && text.contains("\"name\":\"post\"")
            && text.contains("filename=\"a.png\""),
        "{text}"
    );
    assert_eq!(
        r.header("x-audit-log-reason"),
        Some("r"),
        "the reason is kept as a header"
    );
}

// parity: Client.createThreadWithMessage:body, Client.createThreadWithMessage:reason, Client.createThreadWithMessage:response, Client.createThreadWithMessage:endpoint, endpoint:THREAD_WITH_MESSAGE
#[tokio::test]
async fn create_thread_from_message() {
    let (server, c) = mock().await;
    server.respond_json(thread(20));
    let options = CreateThreadOptions {
        auto_archive_duration: Some(AutoArchiveDuration::OneDay),
        name: "t".into(),
        rate_limit_per_user: Some(2),
        reason: Some("r".into()),
    };
    let channel = c
        .create_thread_with_message(ChannelId::new(10), MessageId::new(5), options)
        .await
        .unwrap();
    assert!(channel.as_thread().is_some());
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("POST", "/api/v10/channels/10/messages/5/threads", Some("r"))
    );
    assert_eq!(
        r.json(),
        json!({ "auto_archive_duration": 1440, "name": "t", "rate_limit_per_user": 2 })
    );
}

// parity: Client.getActiveGuildThreads:response, Client.getActiveGuildThreads:endpoint, endpoint:THREADS_GUILD_ACTIVE
#[tokio::test]
async fn active_guild_threads() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "threads": [thread(20), thread(21)], "members": [member(2)] }));
    server.respond_json(json!({ "threads": [], "members": [], "first_messages": [message(3)] }));
    let listed = c.get_active_guild_threads(GuildId::new(1)).await.unwrap();
    assert_eq!(
        (
            listed.threads.len(),
            listed.members.len(),
            listed.first_messages.is_none()
        ),
        (2, 1, true)
    );
    assert_eq!(listed.members[0].id, UserId::new(2));
    let with_first = c.get_active_guild_threads(GuildId::new(1)).await.unwrap();
    assert_eq!(with_first.first_messages.unwrap()[0].id, MessageId::new(3));
    assert_eq!(server.requests()[0].path, "/api/v10/guilds/1/threads/active");
}

// parity: Client.getArchivedThreads:type-path, Client.getArchivedThreads:query, Client.getArchivedThreads:options-default, Client.getArchivedThreads:response, Client.getArchivedThreads:endpoint, endpoint:THREADS_ARCHIVED
#[tokio::test]
async fn archived_threads() {
    let (server, c) = mock().await;
    server.respond_json(
        json!({ "threads": [thread(20)], "members": [], "has_more": true, "first_messages": [message(3)] }),
    );
    server.respond_json(json!({ "threads": [], "members": [] }));
    let options = GetArchivedThreadsOptions {
        before: Some(1609459200000),
        limit: Some(2),
    };
    let listed = c
        .get_archived_threads(ChannelId::new(10), ArchivedThreadType::Public, options)
        .await
        .unwrap();
    assert!(listed.has_more);
    assert_eq!(
        (listed.list.threads.len(), listed.list.first_messages.map(|m| m.len())),
        (1, Some(1))
    );
    let private = c
        .get_archived_threads(ChannelId::new(10), ArchivedThreadType::Private, Default::default())
        .await
        .unwrap();
    assert!(!private.has_more);
    let r = server.requests();
    assert_eq!(
        r[0].path,
        "/api/v10/channels/10/threads/archived/public?before=2021-01-01T00%3A00%3A00.000Z&limit=2"
    );
    assert_eq!(r[1].path, "/api/v10/channels/10/threads/archived/private?");
}

// parity: Client.getJoinedPrivateArchivedThreads:query, Client.getJoinedPrivateArchivedThreads:options-default, Client.getJoinedPrivateArchivedThreads:response, Client.getJoinedPrivateArchivedThreads:endpoint, endpoint:THREADS_ARCHIVED_JOINED
#[tokio::test]
async fn joined_private_archived_threads() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "threads": [thread(20)], "members": [member(2)], "has_more": false }));
    server.respond_json(json!({ "threads": [], "members": [] }));
    let listed = c
        .get_joined_private_archived_threads(
            ChannelId::new(10),
            GetArchivedThreadsOptions {
                limit: Some(1),
                before: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (listed.has_more, listed.list.threads.len(), listed.list.members.len()),
        (false, 1, 1)
    );
    c.get_joined_private_archived_threads(ChannelId::new(10), Default::default())
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        r[0].path,
        "/api/v10/channels/10/users/@me/threads/archived/private?limit=1"
    );
    assert_eq!(r[1].path, "/api/v10/channels/10/users/@me/threads/archived/private?");
}

// parity: Client.getThreadMember:query, Client.getThreadMember:response, Client.getThreadMember:endpoint, Client.getThreadMembers:query, Client.getThreadMembers:options-default, Client.getThreadMembers:response, Client.getThreadMembers:endpoint, endpoint:THREAD_MEMBERS
#[tokio::test]
async fn thread_members() {
    let (server, c) = mock().await;
    server.respond_json(member(2));
    server.respond_json(json!([member(2), member(3)]));
    server.respond_json(json!([]));
    let m = c
        .get_thread_member(ChannelId::new(20), UserId::new(2), Some(true))
        .await
        .unwrap();
    assert_eq!(m.id, UserId::new(2));
    let options = GetThreadMembersOptions {
        after: Some(UserId::new(1)),
        limit: Some(2),
        with_member: Some(false),
    };
    assert_eq!(
        c.get_thread_members(ChannelId::new(20), options).await.unwrap().len(),
        2
    );
    c.get_thread_members(ChannelId::new(20), Default::default())
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/channels/20/thread-members/2?with_member=true");
    assert_eq!(
        r[1].path,
        "/api/v10/channels/20/thread-members?after=1&limit=2&with_member=false"
    );
    assert_eq!(r[2].path, "/api/v10/channels/20/thread-members?");
}

// parity: Client.joinThread:user-default, Client.joinThread:no-body, Client.joinThread:endpoint, Client.leaveThread:user-default, Client.leaveThread:no-body, Client.leaveThread:endpoint, endpoint:THREAD_MEMBER
#[tokio::test]
async fn join_and_leave() {
    let (server, c) = mock().await;
    c.join_thread(ChannelId::new(20), None).await.unwrap();
    c.join_thread(ChannelId::new(20), Some(UserId::new(2))).await.unwrap();
    c.leave_thread(ChannelId::new(20), None).await.unwrap();
    c.leave_thread(ChannelId::new(20), Some(UserId::new(2))).await.unwrap();
    let r = server.requests();
    let seen: Vec<(&str, &str, bool)> = r
        .iter()
        .map(|q| (q.method.as_str(), q.path.as_str(), q.body.is_empty()))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("PUT", "/api/v10/channels/20/thread-members/@me", true),
            ("PUT", "/api/v10/channels/20/thread-members/2", true),
            ("DELETE", "/api/v10/channels/20/thread-members/@me", true),
            ("DELETE", "/api/v10/channels/20/thread-members/2", true),
        ]
    );
}

// parity: Client.searchThreads:query, Client.searchThreads:options-default, Client.searchThreads:response, Client.searchThreads:endpoint, endpoint:THREADS_SEARCH
#[tokio::test]
async fn search_threads() {
    let (server, c) = mock().await;
    server.respond_json(json!({
        "threads": [thread(20)], "members": [member(2)], "first_messages": [message(3)],
        "has_more": 1, "total_results": 4, "documents_indexed": 9
    }));
    server.respond_json(json!({ "retry_after": 1.5 }));
    let options = SearchThreadsOptions {
        archived: Some(true),
        limit: Some(5),
        max_id: Some(ChannelId::new(99)),
        min_id: Some(ChannelId::new(1)),
        name: Some("a b".into()),
        offset: Some(0),
        slop: Some(2),
        sort_by: Some("relevance".into()),
        sort_order: Some("desc".into()),
        tag_ids: Some(vec![Snowflake::new(4), Snowflake::new(5)]),
        tag_setting: Some(ThreadSearchTagSetting::MatchAll),
    };
    let r = c.search_threads(ChannelId::new(10), options).await.unwrap();
    assert!(r.indexed && r.has_more);
    assert_eq!(
        (
            r.threads.len(),
            r.members.len(),
            r.first_messages.len(),
            r.total_results,
            r.documents_indexed
        ),
        (1, 1, 1, 4, Some(9))
    );
    let waiting = c.search_threads(ChannelId::new(10), Default::default()).await.unwrap();
    assert_eq!(
        (
            waiting.indexed,
            waiting.retry_after,
            waiting.total_results,
            waiting.has_more,
            waiting.threads.len()
        ),
        (false, Some(1.5), 0, false, 0)
    );
    let q = server.requests();
    assert_eq!(
        q[0].path,
        "/api/v10/channels/10/threads/search?archived=true&limit=5&max_id=99&min_id=1&name=a%20b&offset=0&slop=2&sort_by=relevance&sort_order=desc&tag=4&tag=5&tag_setting=match_all"
    );
    assert_eq!(q[1].path, "/api/v10/channels/10/threads/search?");
}
