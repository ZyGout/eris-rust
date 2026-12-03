//! A run of the prefix command framework against Discord with a test bot. Ignored by default; run
//! it with the bot token in the environment (never in a file of the repository):
//!
//! ```text
//! DISCORD_TOKEN=... cargo test --all-features --test live_commands -- --ignored --nocapture
//! ```
//!
//! The command client does not ignore its own messages here, so the bot sends the commands
//! itself, in the first text channel of its first guild where it may write and react: a command
//! by prefix and by mention, the help command, a failing command with its error message, a
//! cooldown, and a response with reaction buttons (added, ignored when the bot reacts, removed
//! when the response is unwatched). With `DISCORD_INTERACTIVE=1` it then waits (5 minutes by
//! default, `DISCORD_INTERACTIVE_WAIT` seconds) for someone to send `!rs menu` and press its 👍
//! button, then ❌. The messages the bot sent are deleted at the end, even when a check fails,
//! and the ones an interrupted run left are deleted first.
#![cfg(feature = "command")]

use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eris_rust::client::rest::GetMessagesOptions;
use eris_rust::command::{
    CommandClient, CommandClientOptions, CommandGenerator, CommandOptions, CommandReactionButtonsOptions,
    ReactionButtonsGenerator,
};
use eris_rust::constants::Intents;
use eris_rust::error::Error;
use eris_rust::events::{Event, UpdatedMessage};
use eris_rust::id::{ChannelId, MessageId, UserId};
use eris_rust::structures::channel::AnyChannel;
use eris_rust::structures::message::Message;
use eris_rust::{ClientOptions, client::IntentsOption};
use futures_util::FutureExt;
use tokio::sync::mpsc::UnboundedReceiver;

async fn until<T>(events: &mut UnboundedReceiver<Arc<Event>>, secs: u64, mut f: impl FnMut(&Event) -> Option<T>) -> T {
    tokio::time::timeout(Duration::from_secs(secs), async {
        loop {
            let event = events.recv().await.expect("the client is alive");
            match &*event {
                Event::Error { error, shard_id } => eprintln!("error (shard {shard_id:?}): {error}"),
                Event::Warn { message, .. } => eprintln!("warn: {message}"),
                _ => {}
            }
            if let Some(found) = f(&event) {
                return found;
            }
        }
    })
    .await
    .expect("the event in time")
}

/// The next message of the bot in the channel whose content passes `check`.
async fn reply(
    events: &mut UnboundedReceiver<Arc<Event>>,
    bot: UserId,
    channel: ChannelId,
    check: impl Fn(&str) -> bool,
) -> Arc<Message> {
    until(events, 30, |e| match e {
        Event::MessageCreate { message }
            if message.channel_id == channel
                && message.author.as_ref().is_some_and(|a| a.id == bot)
                && check(&message.content) =>
        {
            Some(Arc::clone(message))
        }
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs DISCORD_TOKEN and the network"]
async fn prefix_commands() {
    let token = std::env::var("DISCORD_TOKEN").expect("DISCORD_TOKEN is set");
    let token = if token.starts_with("Bot ") {
        token
    } else {
        format!("Bot {token}")
    };
    let bot = CommandClient::new(
        token,
        ClientOptions {
            intents: IntentsOption::Bits(Intents::ALL_NON_PRIVILEGED | Intents::MESSAGE_CONTENT),
            ..ClientOptions::default()
        },
        CommandClientOptions {
            prefix: vec!["@mention ", "!rs "].into(),
            ignore_self: false,
            ignore_bots: false,
            owner: "eris-rust".into(),
            ..CommandClientOptions::default()
        },
    )
    .expect("valid options");
    bot.register_command(
        "echo",
        CommandGenerator::function(|_msg, args| async move { Ok(Some(format!("echo: {}", args.join(" ")).into())) }),
        CommandOptions {
            description: Some("Repeats".into()),
            ..Default::default()
        },
    )
    .expect("echo");
    bot.register_command(
        "fail",
        CommandGenerator::function(|_m, _a| async { Err(Error::custom("expected failure")) }),
        CommandOptions {
            error_message: Some("fail: error message".into()),
            hidden: Some(true),
            ..Default::default()
        },
    )
    .expect("fail");
    bot.register_command(
        "slow",
        "slow: ok".into(),
        CommandOptions {
            cooldown: Some(60_000),
            cooldown_message: Some("slow: cooling down".into()),
            ..Default::default()
        },
    )
    .expect("slow");
    bot.register_command(
        "menu",
        "menu: press a button".into(),
        CommandOptions {
            reaction_buttons: Some(vec![
                CommandReactionButtonsOptions::edit(
                    "👍",
                    ReactionButtonsGenerator::function(|_m, _a, user| async move {
                        Ok(Some(format!("menu: pressed by <@{user}>").into()))
                    }),
                ),
                CommandReactionButtonsOptions::cancel("❌"),
            ]),
            reaction_button_timeout: Some(300_000),
            ..Default::default()
        },
    )
    .expect("menu");

    let mut events = bot.subscribe();
    bot.connect().await.expect("the gateway answers");
    until(&mut events, 60, |e| matches!(e, Event::Ready).then_some(())).await;
    // The command client handles shardPreReady in its own task.
    for _ in 0..50 {
        if bot.pre_ready() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(bot.pre_ready());
    let me = bot.user().expect("the bot user").id;
    let guild = bot.guilds().values().first().cloned().expect("the bot is in a guild");
    let channel = guild
        .channels
        .values()
        .into_iter()
        .find(|c| {
            matches!(**c, AnyChannel::Text(_))
                && c.permissions_of(me).is_ok_and(|p| {
                    p.has("sendMessages")
                        && p.has("addReactions")
                        && p.has("readMessageHistory")
                        && p.has("viewChannel")
                })
        })
        .map(|c| c.id())
        .expect("a text channel the bot may write in");
    eprintln!("ready; guild {} ({}), channel {channel}", guild.name, guild.id);
    // Leftovers of an interrupted run.
    let earlier = bot
        .get_messages(
            channel,
            GetMessagesOptions {
                limit: Some(50),
                ..Default::default()
            },
        )
        .await
        .expect("channel messages");
    for m in earlier {
        let ours = ["!rs ", "echo:", "fail:", "slow:", "menu:", "**"]
            .iter()
            .any(|p| m.content.starts_with(p))
            || m.content.starts_with(&format!("<@!{me}> echo"));
        if m.author.as_ref().is_some_and(|a| a.id == me) && ours {
            let _ = bot.delete_message(channel, m.id, None).await;
        }
    }

    // The messages are deleted even when a check fails.
    let sent = Mutex::new(Vec::new());
    let outcome = AssertUnwindSafe(checks(&bot, &mut events, me, channel, &sent))
        .catch_unwind()
        .await;
    for id in sent.into_inner().unwrap() {
        if let Err(e) = bot.delete_message(channel, id, None).await {
            eprintln!("delete {id}: {e}");
        }
    }
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
    eprintln!("done");
}

/// The checks, run once the bot is ready; every message the bot sends is recorded in `sent`.
async fn checks(
    bot: &CommandClient,
    events: &mut UnboundedReceiver<Arc<Event>>,
    me: UserId,
    channel: ChannelId,
    sent: &Mutex<Vec<MessageId>>,
) {
    let say = async |text: String| {
        let m = bot.create_message(channel, text, None).await.expect("message sent");
        sent.lock().unwrap().push(m.id);
    };

    // A command by prefix, then by mention (the <@! form included).
    say("!rs echo hello   world".into()).await;
    let r = reply(events, me, channel, |c| c.starts_with("echo:")).await;
    assert_eq!(r.content, "echo: hello world");
    sent.lock().unwrap().push(r.id);
    say(format!("<@!{me}> echo by mention")).await;
    let r = reply(events, me, channel, |c| c.starts_with("echo:")).await;
    assert_eq!(r.content, "echo: by mention");
    sent.lock().unwrap().push(r.id);
    eprintln!("prefix and mention commands answered");

    // The help command, its list and one command.
    say("!rs help".into()).await;
    let r = reply(events, me, channel, |c| c.contains("**Commands:**")).await;
    let username = bot.user().unwrap().username.clone();
    assert!(
        r.content
            .starts_with(&format!("**{username}** - An Eris-based Discord bot\nby eris-rust\n"))
    );
    assert!(r.content.contains("  **!rs echo** - Repeats\n"));
    assert!(!r.content.contains("fail"));
    sent.lock().unwrap().push(r.id);
    say("!rs help echo".into()).await;
    let r = reply(events, me, channel, |c| c.starts_with("**!rs echo**")).await;
    assert_eq!(r.content, "**!rs echo** \nNo full description");
    sent.lock().unwrap().push(r.id);
    eprintln!("help answered");

    // A failing command: error event and error message.
    say("!rs fail".into()).await;
    let r = reply(events, me, channel, |c| c.starts_with("fail:")).await;
    assert_eq!(r.content, "fail: error message");
    sent.lock().unwrap().push(r.id);

    // A cooldown.
    say("!rs slow".into()).await;
    let r = reply(events, me, channel, |c| c.starts_with("slow:")).await;
    assert_eq!(r.content, "slow: ok");
    sent.lock().unwrap().push(r.id);
    say("!rs slow".into()).await;
    let r = reply(events, me, channel, |c| c.starts_with("slow:")).await;
    assert_eq!(r.content, "slow: cooling down");
    sent.lock().unwrap().push(r.id);
    eprintln!("error message and cooldown answered");

    // Reaction buttons: added in order, the bot's own reactions ignored, removed when unwatched.
    say("!rs menu".into()).await;
    let menu = reply(events, me, channel, |c| c.starts_with("menu:")).await;
    sent.lock().unwrap().push(menu.id);
    let mut added = Vec::new();
    while added.len() < 2 {
        let name = until(events, 30, |e| match e {
            Event::MessageReactionAdd { message, emoji, .. } if message.id() == menu.id => emoji.name.clone(),
            _ => None,
        })
        .await;
        added.push(name);
    }
    assert_eq!(added, vec!["👍", "❌"]);
    assert!(bot.active_messages().contains_key(&menu.id));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        bot.active_messages()[&menu.id].message.content,
        "menu: press a button",
        "the bot's own reactions press nothing"
    );
    bot.unwatch_message(menu.id, Some(channel));
    until(events, 30, |e| match e {
        Event::MessageReactionRemoveAll { message } if message.id() == menu.id => Some(()),
        _ => None,
    })
    .await;
    assert!(bot.active_messages().is_empty());
    eprintln!("reaction buttons added, ignored for the bot, removed when unwatched");

    if std::env::var("DISCORD_INTERACTIVE").as_deref() == Ok("1") {
        let wait = std::env::var("DISCORD_INTERACTIVE_WAIT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(300);
        eprintln!("waiting {wait} s for someone to send `!rs menu` in <#{channel}>, then press 👍 and ❌");
        let menu = until(events, wait, |e| match e {
            Event::MessageCreate { message }
                if message.channel_id == channel
                    && message.author.as_ref().is_some_and(|a| a.id == me)
                    && message.content == "menu: press a button" =>
            {
                Some(Arc::clone(message))
            }
            _ => None,
        })
        .await;
        sent.lock().unwrap().push(menu.id);
        let pressed = until(events, wait, |e| match e {
            Event::MessageUpdate { message, .. } => match message {
                UpdatedMessage::Message(m) if m.id == menu.id && m.content.starts_with("menu: pressed by") => {
                    Some(m.content.clone())
                }
                _ => None,
            },
            _ => None,
        })
        .await;
        eprintln!("button pressed: {pressed}");
        until(events, wait, |e| match e {
            Event::MessageReactionRemoveAll { message } if message.id() == menu.id => Some(()),
            _ => None,
        })
        .await;
        assert!(!bot.active_messages().contains_key(&menu.id));
        eprintln!("cancel button: reactions removed");
    }
}
