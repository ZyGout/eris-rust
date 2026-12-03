//! Reaction buttons (`onMessageReactionEvent`).

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::{Bot, bot_with, pause, requests, sent_message};
use crate::client::rest::MessageContent;
use crate::command::{
    CommandClientOptions, CommandGenerator, CommandOptions, CommandReactionButtonsOptions, ReactionButtonType,
    ReactionButtonsGenerator,
};
use crate::events::{MessageChannel, PossiblyUncachedMessage, UncachedMessage};
use crate::id::{ChannelId, EmojiId, MessageId, UserId};
use crate::structures::message::Message;
use crate::test_util::{MockResponse, RecordedRequest};
use crate::types::message::PartialEmoji;

fn emoji(name: &str) -> PartialEmoji {
    PartialEmoji {
        name: Some(name.into()),
        ..Default::default()
    }
}

/// A bot whose `menu` command answers with message 950 in channel `channel`, watched with the
/// given buttons. Returns the watched response.
async fn menu(buttons: Vec<CommandReactionButtonsOptions>, channel: u64) -> (Bot, Arc<Message>) {
    let b = bot_with(CommandClientOptions {
        prefix: "!".into(),
        default_help_command: false,
        ..CommandClientOptions::default()
    })
    .await;
    b.cc.register_command(
        "menu",
        CommandGenerator::function(|_m, args| async move { Ok(Some(args.join(",").into())) }),
        CommandOptions {
            reaction_buttons: Some(buttons.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    b.server.respond_json(sent_message(950, channel, "a,b"));
    if channel == 200 {
        b.say(10, "!menu a b").await;
    } else {
        b.cc.on_message_create(b.dm_message("!menu a b")).await;
    }
    requests(&b.server, 1 + buttons.len()).await;
    let response = Arc::clone(&b.cc.active_messages()[&MessageId::new(950)].message);
    (b, response)
}

fn edits(requests: &[RecordedRequest]) -> Vec<(String, String)> {
    requests
        .iter()
        .filter(|r| r.method == "PATCH")
        .map(|r| {
            (
                r.route().to_string(),
                r.json()["content"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// A generator that logs `(message id, args, user)` and answers `text`.
fn logging(log: &Arc<Mutex<Vec<String>>>, text: &'static str) -> ReactionButtonsGenerator {
    let log = log.clone();
    ReactionButtonsGenerator::function(move |msg, args, user| {
        let log = log.clone();
        async move {
            log.lock()
                .unwrap()
                .push(format!("{} {} {}", msg.id, args.join(","), user));
            Ok(Some(text.into()))
        }
    })
}

// parity: CommandClient.onMessageReactionEvent:ignored, CommandClient.onMessageReactionEvent:reactor, CommandClient.onMessageReactionEvent:emoji, CommandClient.onMessageReactionEvent:button, CommandClient.onMessageReactionEvent:edit, CommandClient.onMessageReactionEvent:toggle
#[tokio::test]
async fn edit_buttons() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let filtered = Arc::new(Mutex::new(Vec::new()));
    let f = filtered.clone();
    let (b, response) = menu(
        vec![
            CommandReactionButtonsOptions::edit("👍", logging(&calls, "up")),
            CommandReactionButtonsOptions {
                emoji: "blob:800".into(),
                kind: ReactionButtonType::Edit,
                response: Some(logging(&calls, "blob")),
                filter: Some(Arc::new(move |msg: &Message, emoji: &str, user: UserId| {
                    f.lock().unwrap().push(format!("{} {emoji} {user}", msg.id));
                    user != UserId::new(11)
                })),
            },
        ],
        200,
    )
    .await;
    let cached = || PossiblyUncachedMessage::Cached(Arc::clone(&response));
    // Ignored: the bot's own reaction, an unknown emoji, a message not watched, before ready.
    b.cc.on_message_reaction_event(cached(), emoji("👍"), UserId::new(1))
        .await;
    b.cc.on_message_reaction_event(cached(), emoji("👎"), UserId::new(10))
        .await;
    let other = Arc::new(Message::new(&sent_message(951, 200, "x"), b.client()));
    b.cc.on_message_reaction_event(PossiblyUncachedMessage::Cached(other), emoji("👍"), UserId::new(10))
        .await;
    b.client().state().ready = false;
    b.cc.on_message_reaction_event(cached(), emoji("👍"), UserId::new(10))
        .await;
    b.client().state().ready = true;
    pause().await;
    assert_eq!(b.server.requests().len(), 3);
    assert!(calls.lock().unwrap().is_empty());

    // A unicode emoji is keyed by its name; the response edits the message, and the edited
    // message becomes the watched one.
    b.server.respond_json(
        json!({ "id": "950", "channel_id": "200", "content": "up", "author": super::user(1, "erisbot") }),
    );
    b.cc.on_message_reaction_event(cached(), emoji("👍"), UserId::new(10))
        .await;
    let r = requests(&b.server, 4).await;
    assert_eq!(
        edits(&r),
        vec![("/api/v10/channels/200/messages/950".to_string(), "up".to_string())]
    );
    assert_eq!(b.cc.active_messages()[&MessageId::new(950)].message.content, "up");
    // A custom emoji is keyed by name:id; its filter gets the message, the key and the user.
    let custom = PartialEmoji {
        id: Some(EmojiId::new(800)),
        name: Some("blob".into()),
        animated: None,
    };
    b.cc.on_message_reaction_event(cached(), custom.clone(), UserId::new(11))
        .await;
    b.cc.on_message_reaction_event(cached(), custom, UserId::new(10)).await;
    let r = requests(&b.server, 5).await;
    assert_eq!(edits(&r)[1].1, "blob");
    assert_eq!(*filtered.lock().unwrap(), vec!["950 blob:800 11", "950 blob:800 10"]);
    // The button gets the message, the command arguments and the user id.
    assert_eq!(*calls.lock().unwrap(), vec!["950 a,b 10", "950 a,b 10"]);

    // Adding and removing a reaction both press the button (through the events, the reactor of
    // an add is a member or an uncached id, of a remove an id).
    b.client().emit(crate::events::Event::MessageReactionRemove {
        message: cached(),
        emoji: emoji("👍"),
        user_id: UserId::new(12),
        burst: false,
    });
    requests(&b.server, 6).await;
    let member = b
        .client()
        .guilds()
        .get(&crate::id::GuildId::new(100))
        .unwrap()
        .members
        .get(&UserId::new(11))
        .unwrap();
    b.client().emit(crate::events::Event::MessageReactionAdd {
        message: cached(),
        emoji: emoji("👍"),
        reactor: crate::events::PossiblyUncached::Cached(member),
        burst: false,
    });
    requests(&b.server, 7).await;
    assert_eq!(
        calls.lock().unwrap()[2..],
        ["950 a,b 12".to_string(), "950 a,b 11".to_string()]
    );
}

// parity: CommandClient.onMessageReactionEvent:placeholder, CommandClient.onMessageReactionEvent:cancel
#[tokio::test]
async fn cancel_buttons() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    // In a direct message (an uncached message here), the watched response stands in for the
    // message, and cancelling leaves the reactions.
    let (b, _) = menu(
        vec![CommandReactionButtonsOptions {
            response: Some(logging(&calls, "closed")),
            ..CommandReactionButtonsOptions::cancel("❌")
        }],
        400,
    )
    .await;
    let uncached = PossiblyUncachedMessage::Uncached(UncachedMessage {
        id: MessageId::new(950),
        channel: MessageChannel::Uncached {
            id: ChannelId::new(400),
            guild_id: None,
        },
        guild_id: None,
    });
    b.cc.on_message_reaction_event(uncached, emoji("❌"), UserId::new(12))
        .await;
    let r = requests(&b.server, 3).await;
    assert!(b.cc.active_messages().is_empty());
    assert_eq!(
        edits(&r),
        vec![("/api/v10/channels/400/messages/950".to_string(), "closed".to_string())]
    );
    assert_eq!(*calls.lock().unwrap(), vec!["950 a,b 12"]);

    // In a guild channel the reactions are removed; a cancel button without response edits
    // nothing.
    let (b, response) = menu(vec![CommandReactionButtonsOptions::cancel("❌")], 200).await;
    b.cc.on_message_reaction_event(PossiblyUncachedMessage::Cached(response), emoji("❌"), UserId::new(10))
        .await;
    let r = requests(&b.server, 3).await;
    assert!(b.cc.active_messages().is_empty());
    assert_eq!(r[2].method, "DELETE");
    assert_eq!(r[2].route(), "/api/v10/channels/200/messages/950/reactions");
    assert!(edits(&r).is_empty());
}

// parity: CommandClient.onMessageReactionEvent:errors
#[tokio::test]
async fn button_errors_are_ignored() {
    let failing = ReactionButtonsGenerator::function(|_m, _a, _u| async {
        Err::<Option<MessageContent>, _>(crate::error::Error::custom("boom"))
    });
    let quiet = ReactionButtonsGenerator::function(|_m, _a, _u| async { Ok(None) });
    let (mut b, response) = menu(
        vec![
            CommandReactionButtonsOptions::edit("1️⃣", failing),
            CommandReactionButtonsOptions::edit("2️⃣", quiet),
            CommandReactionButtonsOptions::edit("3️⃣", "edit"),
        ],
        200,
    )
    .await;
    let cached = || PossiblyUncachedMessage::Cached(Arc::clone(&response));
    b.cc.on_message_reaction_event(cached(), emoji("1️⃣"), UserId::new(10))
        .await;
    b.cc.on_message_reaction_event(cached(), emoji("2️⃣"), UserId::new(10))
        .await;
    pause().await;
    assert_eq!(b.server.requests().len(), 4);
    b.server.respond(MockResponse::json(
        403,
        &json!({ "code": 50005, "message": "Cannot edit" }),
    ));
    b.cc.on_message_reaction_event(cached(), emoji("3️⃣"), UserId::new(10))
        .await;
    requests(&b.server, 5).await;
    assert!(b.errors().is_empty());
    // The response stays watched, unchanged.
    assert_eq!(b.cc.active_messages()[&MessageId::new(950)].message.content, "a,b");
}
