//! MESSAGE_*, reactions, polls and TYPING_START.

use std::sync::Arc;

use serde_json::json;

use super::world::*;
use crate::events::{Event, MessageChannel, PossiblyUncached, PossiblyUncachedMessage, UpdatedMessage};
use crate::id::{ChannelId, MessageId, UserId};
use crate::structures::channel::AnyChannel;

fn cached(w: &World, channel: u64, id: u64) -> Option<Arc<crate::structures::message::Message>> {
    w.channel(channel).messages()?.get(&MessageId::new(id))
}

fn uncached(message: &PossiblyUncachedMessage) -> (u64, u64, Option<u64>, Option<u64>, bool) {
    match message {
        PossiblyUncachedMessage::Uncached(m) => (
            m.id.get(),
            m.channel.id().get(),
            m.channel.guild_id().map(|g| g.get()),
            m.guild_id.map(|g| g.get()),
            matches!(m.channel, MessageChannel::Cached(_)),
        ),
        PossiblyUncachedMessage::Cached(m) => panic!("cached {m:?}"),
    }
}

// parity: dispatch:MESSAGE_CREATE, Shard.wsEvent:MESSAGE_CREATE-cached-channel, Shard.wsEvent:MESSAGE_CREATE-event
#[tokio::test]
async fn message_create() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_CREATE"));
    let m = one(&events, |e| match e {
        Event::MessageCreate { message } => Some(Arc::clone(message)),
        _ => None,
    });
    assert_eq!(m.id.get(), 905);
    assert_eq!(m.content, "hello <@10> in <#201>");
    assert_eq!(m.author.as_ref().unwrap().username, "bob");
    assert_eq!(m.mentions[0].id.get(), 10);
    assert_eq!(m.channel_mentions(), vec![ChannelId::new(201)]);
    assert_eq!(
        m.member.as_ref().unwrap().id.get(),
        11,
        "the member joins the guild cache"
    );
    assert_eq!(m.guild_id.map(|g| g.get()), Some(100));
    assert_eq!(m.timestamp, 1_717_243_200_000);
    assert!(cached(&w, 200, 905).is_some(), "cached in the channel");
    match w.channel(200) {
        AnyChannel::Text(t) => assert_eq!(t.last_message_id, Some(MessageId::new(905))),
        other => panic!("{other:?}"),
    }
}

// parity: Shard.wsEvent:MESSAGE_CREATE-thread-counts, Shard.wsEvent:MESSAGE_CREATE-uncached-channel
#[tokio::test]
async fn message_create_in_a_thread_and_an_uncached_channel() {
    let mut w = world();
    w.dispatch("MESSAGE_CREATE", json!({ "id": "950", "channel_id": "300", "guild_id": "100", "author": { "id": "10", "username": "alice" }, "content": "x", "timestamp": "2024-06-01T12:00:00Z" }));
    let thread = w.channel(300);
    let t = thread.as_thread().unwrap();
    assert_eq!((t.message_count, t.total_message_sent), (Some(5), Some(6)));
    assert_eq!(t.last_message_id, Some(MessageId::new(950)));
    let events = w.dispatch("MESSAGE_CREATE", json!({ "id": "951", "channel_id": "999", "author": { "id": "13", "username": "dave" }, "content": "y", "timestamp": "2024-06-01T12:00:00Z" }));
    let m = one(&events, |e| match e {
        Event::MessageCreate { message } => Some(Arc::clone(message)),
        _ => None,
    });
    assert_eq!(m.channel_id.get(), 999);
    assert!(w.client.get_channel(ChannelId::new(999)).is_none());
}

// parity: dispatch:MESSAGE_UPDATE, Shard.wsEvent:MESSAGE_UPDATE-cached-message
#[tokio::test]
async fn message_update() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_UPDATE"));
    let (message, old) = one(&events, |e| match e {
        Event::MessageUpdate { message, old_message } => Some((message.clone(), old_message.clone())),
        _ => None,
    });
    let UpdatedMessage::Message(m) = message else {
        panic!("a cached message")
    };
    assert_eq!(m.content, "edited");
    assert_eq!(m.edited_timestamp, Some(1_717_243_500_000));
    let old = old.expect("the old message");
    assert_eq!(old.content, "first");
    assert_eq!(old.edited_timestamp, None);
    assert_eq!(old.pinned, Some(false));
    assert_eq!(old.tts, Some(false));
    assert!(old.mentions.is_empty() && old.role_mentions.is_empty() && old.channel_mentions.is_empty());
    assert!(old.attachments.is_empty() && old.embeds.is_empty() && old.poll.is_none() && old.mentioned_by.is_none());
    assert_eq!(old.flags.bits(), 0);
    assert_eq!(cached(&w, 200, 900).unwrap().content, "edited");
}

// A message whose resolved channels hold its own channel (a channel select menu defaulting to the
// channel it is posted in): updating it reads that channel while its message cache is locked for
// the update, which must not wait for itself.
#[tokio::test]
async fn message_update_resolving_its_own_channel() {
    let mut w = world();
    let mut packet = fixture("MESSAGE_UPDATE");
    packet["d"]["resolved"] = json!({ "channels": { "200": { "id": "200", "type": 0, "name": "general" } } });
    let runtime = tokio::runtime::Handle::current();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _runtime = runtime.enter();
        let events = w.feed(packet);
        let _ = tx.send(events.len());
    });
    let events = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the update does not deadlock");
    assert!(events > 0);
}

// parity: Shard.wsEvent:MESSAGE_UPDATE-uncached-channel, Shard.wsEvent:MESSAGE_UPDATE-partial, Shard.wsEvent:MESSAGE_UPDATE-uncached-full
#[tokio::test]
async fn message_update_without_cache() {
    let mut w = world();
    let events = w.dispatch(
        "MESSAGE_UPDATE",
        json!({ "id": "1", "channel_id": "999", "embeds": [] }),
    );
    let message = one(&events, |e| match e {
        Event::MessageUpdate {
            message,
            old_message: None,
        } => Some(message.clone()),
        _ => None,
    });
    let UpdatedMessage::Partial { data, channel } = message else {
        panic!("partial")
    };
    assert_eq!(data["id"], "1");
    assert!(matches!(channel, PossiblyUncached::Uncached { id } if id.get() == 999));
    // A cached channel, a message without timestamp: the partial update, not cached.
    let events = w.dispatch(
        "MESSAGE_UPDATE",
        json!({ "id": "2", "channel_id": "200", "embeds": [] }),
    );
    let message = one(&events, |e| match e {
        Event::MessageUpdate {
            message,
            old_message: None,
        } => Some(message.clone()),
        _ => None,
    });
    let UpdatedMessage::Partial { channel, .. } = message else {
        panic!("partial")
    };
    assert!(matches!(channel, PossiblyUncached::Cached(c) if c.id().get() == 200));
    assert!(cached(&w, 200, 2).is_none());
    // With a timestamp the message is cached.
    let events = w.dispatch(
        "MESSAGE_UPDATE",
        json!({ "id": "3", "channel_id": "200", "content": "c", "timestamp": "2024-06-01T12:00:00Z" }),
    );
    let message = one(&events, |e| match e {
        Event::MessageUpdate {
            message,
            old_message: None,
        } => Some(message.clone()),
        _ => None,
    });
    assert!(matches!(message, UpdatedMessage::Message(m) if m.content == "c"));
    assert!(cached(&w, 200, 3).is_some());
}

// parity: dispatch:MESSAGE_DELETE, Shard.wsEvent:MESSAGE_DELETE-cached, Shard.wsEvent:MESSAGE_DELETE-uncached, Shard.wsEvent:MESSAGE_DELETE-thread-count
#[tokio::test]
async fn message_delete() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_DELETE"));
    let m = one(&events, |e| match e {
        Event::MessageDelete { message } => Some(message.clone()),
        _ => None,
    });
    assert!(matches!(m, PossiblyUncachedMessage::Cached(m) if m.content == "first"));
    assert!(cached(&w, 200, 900).is_none());
    // Not cached: a placeholder with the cached channel, or the ids.
    let events = w.dispatch(
        "MESSAGE_DELETE",
        json!({ "id": "77", "channel_id": "200", "guild_id": "100" }),
    );
    let m = one(&events, |e| match e {
        Event::MessageDelete { message } => Some(message.clone()),
        _ => None,
    });
    assert_eq!(uncached(&m), (77, 200, Some(100), Some(100), true));
    let events = w.dispatch(
        "MESSAGE_DELETE",
        json!({ "id": "78", "channel_id": "999", "guild_id": "100" }),
    );
    let m = one(&events, |e| match e {
        Event::MessageDelete { message } => Some(message.clone()),
        _ => None,
    });
    assert_eq!(uncached(&m), (78, 999, Some(100), Some(100), false));
    let events = w.dispatch("MESSAGE_DELETE", json!({ "id": "79", "channel_id": "998" }));
    let m = one(&events, |e| match e {
        Event::MessageDelete { message } => Some(message.clone()),
        _ => None,
    });
    assert_eq!(uncached(&m), (79, 998, None, None, false));
    let events = w.dispatch(
        "MESSAGE_DELETE",
        json!({ "id": "80", "channel_id": "300", "guild_id": "100" }),
    );
    assert_eq!(w.channel(300).as_thread().unwrap().message_count, Some(3));
    // The event's thread is the thread as it now is (Eris's live object).
    let m = one(&events, |e| match e {
        Event::MessageDelete { message } => Some(message.clone()),
        _ => None,
    });
    let PossiblyUncachedMessage::Uncached(m) = m else {
        panic!("not cached")
    };
    let MessageChannel::Cached(channel) = &m.channel else {
        panic!("a cached thread")
    };
    assert_eq!(channel.as_thread().unwrap().message_count, Some(3));
}

// parity: dispatch:MESSAGE_DELETE_BULK, Shard.wsEvent:MESSAGE_DELETE_BULK-event, Shard.wsEvent:MESSAGE_DELETE_BULK-thread-count
#[tokio::test]
async fn message_delete_bulk() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_DELETE_BULK"));
    let messages = one(&events, |e| match e {
        Event::MessageDeleteBulk { messages } => Some(messages.clone()),
        _ => None,
    });
    assert!(matches!(&messages[0], PossiblyUncachedMessage::Cached(m) if m.id.get() == 900));
    // The placeholder channel is never the cached one.
    assert_eq!(uncached(&messages[1]), (909, 200, Some(100), Some(100), false));
    w.dispatch(
        "MESSAGE_DELETE_BULK",
        json!({ "ids": ["1", "2", "3"], "channel_id": "300", "guild_id": "100" }),
    );
    assert_eq!(w.channel(300).as_thread().unwrap().message_count, Some(1));
}

// parity: dispatch:MESSAGE_REACTION_ADD, Shard.wsEvent:MESSAGE_REACTION_ADD-member, Shard.wsEvent:MESSAGE_REACTION_ADD-key, Shard.wsEvent:MESSAGE_REACTION_ADD-existing, Shard.wsEvent:MESSAGE_REACTION_ADD-event
#[tokio::test]
async fn message_reaction_add() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_REACTION_ADD"));
    let (message, emoji, reactor, burst) = one(&events, |e| match e {
        Event::MessageReactionAdd {
            message,
            emoji,
            reactor,
            burst,
        } => Some((message.clone(), emoji.clone(), reactor.clone(), *burst)),
        _ => None,
    });
    let PossiblyUncachedMessage::Cached(m) = message else {
        panic!("cached")
    };
    let reaction = &m.reactions["👍"];
    assert_eq!(
        (reaction.count, reaction.count_details.normal, reaction.me),
        (3, 3, false)
    );
    assert_eq!(emoji.name.as_deref(), Some("👍"));
    assert!(matches!(reactor, PossiblyUncached::Cached(member) if member.id.get() == 11));
    assert!(!burst);
}

// parity: Shard.wsEvent:MESSAGE_REACTION_ADD-existing-me, Shard.wsEvent:MESSAGE_REACTION_ADD-new, Shard.wsEvent:MESSAGE_REACTION_ADD-uncached, Shard.wsEvent:MESSAGE_REACTION_ADD-reactor-placeholder
#[tokio::test]
async fn message_reaction_add_by_the_bot_and_uncached() {
    let mut w = world();
    let react = |user: &str, emoji: serde_json::Value, burst: bool| json!({ "user_id": user, "channel_id": "200", "message_id": "900", "guild_id": "100", "emoji": emoji, "burst": burst, "burst_colors": ["#000000"], "type": u8::from(burst) });
    w.dispatch(
        "MESSAGE_REACTION_ADD",
        react("1", json!({ "id": null, "name": "👍" }), false),
    );
    w.dispatch(
        "MESSAGE_REACTION_ADD",
        react("1", json!({ "id": "800", "name": "blob" }), true),
    );
    w.dispatch(
        "MESSAGE_REACTION_ADD",
        react("1", json!({ "id": "801", "name": "cat" }), true),
    );
    let m = cached(&w, 200, 900).unwrap();
    assert!(m.reactions["👍"].me && !m.reactions["👍"].me_burst);
    let blob = &m.reactions["blob:800"];
    assert_eq!((blob.count, blob.count_details.burst, blob.me_burst), (2, 2, true));
    assert_eq!(blob.burst_colors, vec!["#000000"]);
    let cat = &m.reactions["cat:801"];
    assert_eq!(
        (
            cat.count,
            cat.count_details.burst,
            cat.count_details.normal,
            cat.me,
            cat.me_burst
        ),
        (1, 1, 0, false, true)
    );
    assert_eq!(cat.kind.map(|k| k.value()), Some(1));
    // An uncached message in an uncached channel, without member.
    let events = w.dispatch("MESSAGE_REACTION_ADD", json!({ "user_id": "13", "channel_id": "999", "message_id": "5", "guild_id": "100", "emoji": { "id": null, "name": "x" } }));
    let (message, reactor) = one(&events, |e| match e {
        Event::MessageReactionAdd { message, reactor, .. } => Some((message.clone(), reactor.clone())),
        _ => None,
    });
    assert_eq!(uncached(&message), (5, 999, Some(100), Some(100), false));
    assert!(matches!(reactor, PossiblyUncached::Uncached { id } if id == UserId::new(13)));
}

// parity: dispatch:MESSAGE_REACTION_REMOVE, Shard.wsEvent:MESSAGE_REACTION_REMOVE-existing, Shard.wsEvent:MESSAGE_REACTION_REMOVE-event
#[tokio::test]
async fn message_reaction_remove() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_REACTION_REMOVE"));
    let (message, emoji, user_id, burst) = one(&events, |e| match e {
        Event::MessageReactionRemove {
            message,
            emoji,
            user_id,
            burst,
        } => Some((message.clone(), emoji.clone(), *user_id, *burst)),
        _ => None,
    });
    let PossiblyUncachedMessage::Cached(m) = message else {
        panic!("cached")
    };
    assert_eq!(
        (m.reactions["👍"].count, m.reactions["👍"].count_details.normal),
        (1, 1)
    );
    assert_eq!((emoji.name.as_deref(), user_id.get(), burst), (Some("👍"), 11, false));
}

// parity: Shard.wsEvent:MESSAGE_REACTION_REMOVE-zero, Shard.wsEvent:MESSAGE_REACTION_REMOVE-me, Shard.wsEvent:MESSAGE_REACTION_REMOVE-missing-reaction, Shard.wsEvent:MESSAGE_REACTION_REMOVE-uncached
#[tokio::test]
async fn message_reaction_remove_cases() {
    let mut w = world();
    let remove = |user: &str, emoji: serde_json::Value, burst: bool| json!({ "user_id": user, "channel_id": "200", "message_id": "900", "guild_id": "100", "emoji": emoji, "burst": burst });
    // The bot's burst reaction is the last one of its kind: the reaction goes away.
    w.dispatch(
        "MESSAGE_REACTION_REMOVE",
        remove("1", json!({ "id": "800", "name": "blob" }), true),
    );
    assert!(!cached(&w, 200, 900).unwrap().reactions.contains_key("blob:800"));
    // The bot removes one of two: me becomes false.
    w.dispatch(
        "MESSAGE_REACTION_ADD",
        remove("1", json!({ "id": null, "name": "👍" }), false),
    );
    w.dispatch(
        "MESSAGE_REACTION_REMOVE",
        remove("1", json!({ "id": null, "name": "👍" }), false),
    );
    let m = cached(&w, 200, 900).unwrap();
    assert_eq!((m.reactions["👍"].count, m.reactions["👍"].me), (2, false));
    // A burst removal by the bot clears only me_burst.
    w.dispatch(
        "MESSAGE_REACTION_ADD",
        remove("1", json!({ "id": null, "name": "👍" }), false),
    );
    w.dispatch(
        "MESSAGE_REACTION_ADD",
        remove("1", json!({ "id": null, "name": "👍" }), true),
    );
    w.dispatch(
        "MESSAGE_REACTION_REMOVE",
        remove("1", json!({ "id": null, "name": "👍" }), true),
    );
    let m = cached(&w, 200, 900).unwrap();
    assert!(m.reactions["👍"].me && !m.reactions["👍"].me_burst);
    // Unknown reaction: unchanged.
    let before = cached(&w, 200, 900).unwrap().reactions.clone();
    w.dispatch(
        "MESSAGE_REACTION_REMOVE",
        remove("11", json!({ "id": null, "name": "🦀" }), false),
    );
    assert_eq!(cached(&w, 200, 900).unwrap().reactions, before);
    let events = w.dispatch(
        "MESSAGE_REACTION_REMOVE",
        json!({ "user_id": "11", "channel_id": "200", "message_id": "7", "guild_id": "100", "emoji": { "name": "x" } }),
    );
    let m = one(&events, |e| match e {
        Event::MessageReactionRemove { message, .. } => Some(message.clone()),
        _ => None,
    });
    assert_eq!(uncached(&m), (7, 200, Some(100), Some(100), true));
}

// parity: dispatch:MESSAGE_REACTION_REMOVE_ALL, Shard.wsEvent:MESSAGE_REACTION_REMOVE_ALL-cached, Shard.wsEvent:MESSAGE_REACTION_REMOVE_ALL-uncached, Shard.wsEvent:MESSAGE_REACTION_REMOVE_ALL-event
#[tokio::test]
async fn message_reaction_remove_all() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_REACTION_REMOVE_ALL"));
    let m = one(&events, |e| match e {
        Event::MessageReactionRemoveAll { message } => Some(message.clone()),
        _ => None,
    });
    assert!(matches!(m, PossiblyUncachedMessage::Cached(m) if m.reactions.is_empty()));
    let events = w.dispatch(
        "MESSAGE_REACTION_REMOVE_ALL",
        json!({ "channel_id": "400", "message_id": "8" }),
    );
    let m = one(&events, |e| match e {
        Event::MessageReactionRemoveAll { message } => Some(message.clone()),
        _ => None,
    });
    assert_eq!(uncached(&m), (8, 400, None, None, true));
}

// parity: dispatch:MESSAGE_REACTION_REMOVE_EMOJI, Shard.wsEvent:MESSAGE_REACTION_REMOVE_EMOJI-cached, Shard.wsEvent:MESSAGE_REACTION_REMOVE_EMOJI-uncached, Shard.wsEvent:MESSAGE_REACTION_REMOVE_EMOJI-event
#[tokio::test]
async fn message_reaction_remove_emoji() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_REACTION_REMOVE_EMOJI"));
    let (m, emoji) = one(&events, |e| match e {
        Event::MessageReactionRemoveEmoji { message, emoji } => Some((message.clone(), emoji.clone())),
        _ => None,
    });
    let PossiblyUncachedMessage::Cached(m) = m else {
        panic!("cached")
    };
    assert_eq!(m.reactions.keys().collect::<Vec<_>>(), vec!["👍"]);
    assert_eq!(
        (emoji.name.as_deref(), emoji.id.map(|i| i.get())),
        (Some("blob"), Some(800))
    );
    let events = w.dispatch(
        "MESSAGE_REACTION_REMOVE_EMOJI",
        json!({ "channel_id": "999", "message_id": "8", "guild_id": "100", "emoji": { "name": "x" } }),
    );
    let m = one(&events, |e| match e {
        Event::MessageReactionRemoveEmoji { message, .. } => Some(message.clone()),
        _ => None,
    });
    assert_eq!(uncached(&m), (8, 999, Some(100), Some(100), false));
}

fn answer_counts(w: &World) -> Vec<(u64, u64, bool)> {
    cached(w, 200, 901)
        .unwrap()
        .poll
        .as_ref()
        .unwrap()
        .results
        .as_ref()
        .unwrap()
        .answer_counts
        .iter()
        .map(|a| (a.id, a.count, a.me_voted))
        .collect()
}

// parity: dispatch:MESSAGE_POLL_VOTE_ADD, Shard.wsEvent:MESSAGE_POLL_VOTE_ADD-counted, Shard.wsEvent:MESSAGE_POLL_VOTE_ADD-new-answer, Shard.wsEvent:MESSAGE_POLL_VOTE_ADD-event, Shard.wsEvent:MESSAGE_POLL_VOTE_ADD-uncached, Shard.wsEvent:MESSAGE_POLL_VOTE_ADD-no-poll, Shard.wsEvent:MESSAGE_POLL_VOTE_ADD-no-results
#[tokio::test]
async fn message_poll_vote_add() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_POLL_VOTE_ADD"));
    let (message, user, answer) = one(&events, |e| match e {
        Event::MessagePollVoteAdd {
            message,
            user,
            answer_id,
        } => Some((message.clone(), user.clone(), *answer_id)),
        _ => None,
    });
    assert!(matches!(message, PossiblyUncachedMessage::Cached(_)));
    assert!(matches!(user, PossiblyUncached::Cached(u) if u.id.get() == 1));
    assert_eq!(answer, 2);
    assert_eq!(answer_counts(&w), vec![(1, 3, true), (2, 1, true)]);
    w.dispatch(
        "MESSAGE_POLL_VOTE_ADD",
        json!({ "user_id": "11", "channel_id": "200", "message_id": "901", "answer_id": 1 }),
    );
    assert_eq!(answer_counts(&w), vec![(1, 4, true), (2, 1, true)]);
    // No poll, or a poll without results: unchanged; an uncached message: a placeholder.
    let before = cached(&w, 200, 900).unwrap().poll.clone();
    w.dispatch(
        "MESSAGE_POLL_VOTE_ADD",
        json!({ "user_id": "11", "channel_id": "200", "message_id": "900", "answer_id": 1 }),
    );
    assert_eq!(cached(&w, 200, 900).unwrap().poll, before);
    let messages = w.channel(200).messages().cloned().unwrap();
    messages.modify(&MessageId::new(901), |m| m.poll.as_mut().unwrap().results = None);
    w.dispatch(
        "MESSAGE_POLL_VOTE_ADD",
        json!({ "user_id": "11", "channel_id": "200", "message_id": "901", "answer_id": 1 }),
    );
    assert!(cached(&w, 200, 901).unwrap().poll.as_ref().unwrap().results.is_none());
    let events = w.dispatch(
        "MESSAGE_POLL_VOTE_ADD",
        json!({ "user_id": "13", "channel_id": "999", "message_id": "4", "guild_id": "100", "answer_id": 1 }),
    );
    let (message, user) = one(&events, |e| match e {
        Event::MessagePollVoteAdd { message, user, .. } => Some((message.clone(), user.clone())),
        _ => None,
    });
    assert_eq!(uncached(&message), (4, 999, Some(100), Some(100), false));
    assert!(matches!(user, PossiblyUncached::Uncached { id } if id.get() == 13));
}

// parity: dispatch:MESSAGE_POLL_VOTE_REMOVE, Shard.wsEvent:MESSAGE_POLL_VOTE_REMOVE-counted, Shard.wsEvent:MESSAGE_POLL_VOTE_REMOVE-event, Shard.wsEvent:MESSAGE_POLL_VOTE_REMOVE-missing-answer, Shard.wsEvent:MESSAGE_POLL_VOTE_REMOVE-no-poll, Shard.wsEvent:MESSAGE_POLL_VOTE_REMOVE-uncached
#[tokio::test]
async fn message_poll_vote_remove() {
    let mut w = world();
    let events = w.feed(fixture("MESSAGE_POLL_VOTE_REMOVE"));
    let answer = one(&events, |e| match e {
        Event::MessagePollVoteRemove { answer_id, .. } => Some(*answer_id),
        _ => None,
    });
    assert_eq!(answer, 1);
    assert_eq!(answer_counts(&w), vec![(1, 2, false)]);
    w.dispatch(
        "MESSAGE_POLL_VOTE_REMOVE",
        json!({ "user_id": "11", "channel_id": "200", "message_id": "901", "answer_id": 9 }),
    );
    assert_eq!(answer_counts(&w), vec![(1, 2, false)]);
    let before = cached(&w, 200, 900).unwrap().poll.clone();
    w.dispatch(
        "MESSAGE_POLL_VOTE_REMOVE",
        json!({ "user_id": "11", "channel_id": "200", "message_id": "900", "answer_id": 1 }),
    );
    assert_eq!(cached(&w, 200, 900).unwrap().poll, before);
    let events = w.dispatch(
        "MESSAGE_POLL_VOTE_REMOVE",
        json!({ "user_id": "13", "channel_id": "999", "message_id": "4", "answer_id": 1 }),
    );
    let message = one(&events, |e| match e {
        Event::MessagePollVoteRemove { message, .. } => Some(message.clone()),
        _ => None,
    });
    assert_eq!(uncached(&message), (4, 999, None, None, false));
}

// parity: dispatch:TYPING_START, Shard.wsEvent:TYPING_START-member, Shard.wsEvent:TYPING_START-event, Shard.wsEvent:TYPING_START-dm, Shard.wsEvent:TYPING_START-member-missing, Shard.wsEvent:TYPING_START-listeners
#[tokio::test]
async fn typing_start() {
    let mut w = world();
    let events = w.feed(fixture("TYPING_START"));
    let (channel, user, member) = one(&events, |e| match e {
        Event::TypingStart { channel, user, member } => Some((channel.clone(), user.clone(), member.clone())),
        _ => None,
    });
    assert!(matches!(channel, PossiblyUncached::Cached(c) if c.id().get() == 200));
    assert!(matches!(user, PossiblyUncached::Cached(u) if u.username == "bob"));
    assert_eq!(member.unwrap().id.get(), 11);
    // A DM, from an uncached user: no member.
    let events = w.dispatch(
        "TYPING_START",
        json!({ "channel_id": "400", "user_id": "13", "timestamp": 1 }),
    );
    let (channel, user, member) = one(&events, |e| match e {
        Event::TypingStart { channel, user, member } => Some((channel.clone(), user.clone(), member.clone())),
        _ => None,
    });
    assert!(matches!(channel, PossiblyUncached::Cached(c) if matches!(*c, AnyChannel::Dm(_))));
    assert!(matches!(user, PossiblyUncached::Uncached { id } if id.get() == 13));
    assert!(member.is_none());
    // A cached guild without member object (Eris throws).
    let events = w.dispatch(
        "TYPING_START",
        json!({ "channel_id": "999", "guild_id": "100", "user_id": "13", "timestamp": 1 }),
    );
    let member = one(&events, |e| match e {
        Event::TypingStart { member, channel, .. } => Some((member.is_none(), channel.id())),
        _ => None,
    });
    assert_eq!(member, (true, ChannelId::new(999)));
    // Without subscriber the member cache is still updated.
    drop(std::mem::replace(
        &mut w.events,
        tokio::sync::mpsc::unbounded_channel().1,
    ));
    w.shard
        .ws_event(json!({ "t": "TYPING_START", "d": { "channel_id": "200", "guild_id": "100", "user_id": "13", "member": { "user": { "id": "13", "username": "dave" }, "roles": [] } } }))
        .unwrap();
    assert!(w.guild().members.has(&UserId::new(13)));
}
