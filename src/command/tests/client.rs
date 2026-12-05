//! `CommandClient`: construction, prefixes, message handling and the command registry.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::{Bot, bot, bot_with, drain, pause, requests, sent_contents, sent_message};
use crate::client::ClientOptions;
use crate::client::rest::MessageContent;
use crate::command::{
    ArgsSplitter, CommandClient, CommandClientOptions, CommandGenerator, CommandOptions, CommandReactionButtonsOptions,
    CommandReply, CommandResponse, ErrorReply, Hooks, Prefix,
};
use crate::error::Error;
use crate::events::Event;
use crate::id::{ChannelId, GuildId, MessageId};
use crate::structures::message::Message;
use crate::test_util::MockResponse;

fn bang() -> CommandClientOptions {
    CommandClientOptions {
        prefix: "!".into(),
        default_help_command: false,
        ..CommandClientOptions::default()
    }
}

/// A command answering its arguments joined by commas.
fn echo() -> CommandGenerator {
    CommandGenerator::function(|_msg, args| async move { Ok(Some(args.join(",").into())) })
}

fn warns(b: &mut Bot) -> Vec<String> {
    drain(&mut b.events)
        .into_iter()
        .filter_map(|e| match &*e {
            Event::Warn { message, .. } => Some(message.clone()),
            _ => None,
        })
        .collect()
}

// parity: CommandClient.constructor:client, CommandClient.constructor:command-options, CommandClient.constructor:state, CommandClient.constructor:no-help
#[tokio::test]
async fn constructor() {
    let cc = CommandClient::new("Bot t", ClientOptions::default(), CommandClientOptions::default()).unwrap();
    // The client is built with the token and options, and the command client dereferences to it.
    assert_eq!(cc.options().message_limit, 100);
    assert_eq!(cc.client().token(), "Bot t");
    let o = cc.command_options();
    assert_eq!(o.args_splitter.split("a  b"), vec!["a", "b"]);
    assert!(o.default_help_command && o.ignore_bots && o.ignore_self);
    assert_eq!(o.description, "An Eris-based Discord bot");
    assert_eq!(o.name, None);
    assert_eq!(o.owner, "an unknown user");
    assert_eq!(o.prefix, Prefix::One("@mention ".into()));
    assert!(o.default_command_options.aliases.is_none());
    assert!(cc.guild_prefixes().is_empty() && cc.command_aliases().is_empty() && cc.active_messages().is_empty());
    assert!(!cc.pre_ready());
    assert_eq!(cc.commands().keys().collect::<Vec<_>>(), vec!["help"]);
    assert!(
        CommandClient::new(
            "Bot t",
            ClientOptions {
                default_image_size: 3,
                ..Default::default()
            },
            CommandClientOptions::default()
        )
        .is_err()
    );

    // Without the help command: no command, and invalid usage defaults to "Invalid usage.".
    let cc = CommandClient::new("Bot t", ClientOptions::default(), bang()).unwrap();
    assert!(cc.commands().is_empty());
    let invalid = cc.command_options().default_command_options.invalid_usage_message;
    assert!(matches!(invalid, Some(CommandReply::Content(MessageContent::Text(t))) if t == "Invalid usage."));
    // A given invalid usage message is kept.
    let cc = CommandClient::new(
        "Bot t",
        ClientOptions::default(),
        CommandClientOptions {
            default_command_options: CommandOptions {
                invalid_usage_message: Some("mine".into()),
                ..Default::default()
            },
            ..bang()
        },
    )
    .unwrap();
    let invalid = cc.command_options().default_command_options.invalid_usage_message;
    assert!(matches!(invalid, Some(CommandReply::Content(MessageContent::Text(t))) if t == "mine"));
    let given = CommandClientOptions {
        args_splitter: ArgsSplitter(Arc::new(|s| s.split(',').map(String::from).collect())),
        description: "d".into(),
        ignore_bots: false,
        ignore_self: false,
        name: Some("n".into()),
        owner: "o".into(),
        prefix: vec!["a", "b"].into(),
        ..bang()
    };
    let o = CommandClient::new("Bot t", ClientOptions::default(), given)
        .unwrap()
        .command_options();
    assert_eq!(o.args_splitter.split("x,y"), vec!["x", "y"]);
    assert!(!o.ignore_bots && !o.ignore_self && !o.default_help_command);
    assert_eq!(
        (o.description.as_str(), o.name.as_deref(), o.owner.as_str()),
        ("d", Some("n"), "o")
    );
    assert_eq!(o.prefix, Prefix::Many(vec!["a".into(), "b".into()]));
}

// parity: CommandClient.constructor:pre-ready, CommandClient.registerGuildPrefix:before-ready, CommandClient.registerGuildPrefix:after-ready
#[tokio::test]
async fn pre_ready() {
    let b = bot_with(CommandClientOptions {
        prefix: vec!["@mention ", "!"].into(),
        ..CommandClientOptions::default()
    })
    .await;
    b.cc.register_guild_prefix(GuildId::new(100), "@mention, ");
    b.cc.register_guild_prefix(GuildId::new(101), vec!["@mention?", "?"]);
    assert_eq!(
        b.cc.guild_prefixes()[&GuildId::new(100)],
        Prefix::One("@mention, ".into())
    );
    b.client().emit(Event::ShardPreReady { shard_id: 0 });
    pause().await;
    assert!(b.cc.pre_ready());
    let o = b.cc.command_options();
    assert_eq!(o.name.as_deref(), Some("**erisbot**"));
    assert_eq!(o.prefix, Prefix::Many(vec!["<@1> ".into(), "!".into()]));
    let prefixes = b.cc.guild_prefixes();
    assert_eq!(prefixes[&GuildId::new(100)], Prefix::One("<@1>, ".into()));
    assert_eq!(
        prefixes[&GuildId::new(101)],
        Prefix::Many(vec!["<@1>?".into(), "?".into()])
    );
    // After pre-ready, a guild prefix is completed at once.
    b.cc.register_guild_prefix(GuildId::new(102), "@mention");
    assert_eq!(b.cc.guild_prefixes()[&GuildId::new(102)], Prefix::One("<@1>".into()));
    b.cc.register_guild_prefix(GuildId::new(103), vec!["@mention", "x"]);
    assert_eq!(
        b.cc.guild_prefixes()[&GuildId::new(103)],
        Prefix::Many(vec!["<@1>".into(), "x".into()])
    );

    // A given name is kept; only the first shardPreReady counts.
    let b = bot_with(CommandClientOptions {
        name: Some("Bot".into()),
        ..CommandClientOptions::default()
    })
    .await;
    b.client().emit(Event::ShardPreReady { shard_id: 0 });
    b.client().emit(Event::ShardPreReady { shard_id: 1 });
    pause().await;
    let o = b.cc.command_options();
    assert_eq!(o.name.as_deref(), Some("Bot"));
    assert_eq!(o.prefix, Prefix::One("<@1> ".into()));

    // Built on a client whose shard already processed READY: completed at once.
    let server = crate::test_util::MockServer::start().await;
    let client = super::test_client(&server);
    let shard = crate::gateway::Shard::new(0, &client);
    shard.inner.state.lock().unwrap().pre_ready = true;
    client.shards().add(shard, false);
    let late = CommandClient::from_client(client, CommandClientOptions::default()).unwrap();
    assert!(late.pre_ready());
    assert_eq!(late.command_options().prefix, Prefix::One("<@1> ".into()));
    assert_eq!(late.command_options().name.as_deref(), Some("**erisbot**"));
}

// parity: CommandClient.constructor:listeners
#[tokio::test]
async fn listeners() {
    let b = bot_with(bang()).await;
    b.cc.register_command(
        "echo",
        echo(),
        CommandOptions {
            reaction_buttons: Some(vec![CommandReactionButtonsOptions::edit("👍", "edited")]),
            ..Default::default()
        },
    )
    .unwrap();
    b.server.respond_json(sent_message(950, 200, "a"));
    b.client().emit(Event::MessageCreate {
        message: b.guild_message(10, "!echo a"),
    });
    let r = requests(&b.server, 2).await;
    assert_eq!(sent_contents(&r), vec!["a"]);
    let response = Arc::clone(&b.cc.active_messages()[&MessageId::new(950)].message);
    // messageReactionAdd and messageReactionRemove both run the button.
    let emoji = crate::types::message::PartialEmoji {
        name: Some("👍".into()),
        ..Default::default()
    };
    b.client().emit(Event::MessageReactionAdd {
        message: crate::events::PossiblyUncachedMessage::Cached(Arc::clone(&response)),
        emoji: emoji.clone(),
        reactor: crate::events::PossiblyUncached::Uncached {
            id: crate::id::UserId::new(10),
        },
        burst: false,
    });
    requests(&b.server, 3).await;
    b.client().emit(Event::MessageReactionRemove {
        message: crate::events::PossiblyUncachedMessage::Cached(response),
        emoji,
        user_id: crate::id::UserId::new(10),
        burst: false,
    });
    let r = requests(&b.server, 4).await;
    let edits: Vec<_> = r.iter().filter(|r| r.method == "PATCH").collect();
    assert_eq!(edits.len(), 2);
    assert_eq!(edits[0].json()["content"], "edited");
}

// parity: CommandClient.checkPrefix:guild-prefix, CommandClient.checkPrefix:mention-normalized, CommandClient.checkPrefix:string, CommandClient.checkPrefix:array, CommandClient.checkPrefix:empty-prefix, CommandClient.checkPrefix:unsupported, CommandClient.checkPrefix:uncached-channel
#[tokio::test]
async fn check_prefix() {
    let b = bot_with(CommandClientOptions {
        prefix: "<@1> ".into(),
        ..bang()
    })
    .await;
    assert_eq!(
        b.cc.check_prefix(&b.guild_message(10, "<@1> ping")).as_deref(),
        Some("<@1> ")
    );
    assert_eq!(
        b.cc.check_prefix(&b.guild_message(10, "<@!1> ping")).as_deref(),
        Some("<@1> ")
    );
    assert_eq!(b.cc.check_prefix(&b.guild_message(10, "ping")), None);
    // A guild prefix replaces the global one in its guild only.
    b.cc.register_guild_prefix(GuildId::new(100), vec!["?", "??"]);
    assert_eq!(b.cc.check_prefix(&b.guild_message(10, "??ping")).as_deref(), Some("?"));
    assert_eq!(b.cc.check_prefix(&b.guild_message(10, "<@1> ping")), None);
    assert_eq!(b.cc.check_prefix(&b.dm_message("<@1> ping")).as_deref(), Some("<@1> "));
    // The guild is the message's, even in a channel missing from the cache.
    assert_eq!(
        b.cc.check_prefix(&b.uncached_channel_message(10, "??ping")).as_deref(),
        Some("?")
    );
    // An array gives its first match.
    b.cc.register_guild_prefix(GuildId::new(100), vec!["!", "!!"]);
    assert_eq!(b.cc.check_prefix(&b.guild_message(10, "!!ping")).as_deref(), Some("!"));
    // An empty prefix matches everything but never runs a command.
    b.cc.register_guild_prefix(GuildId::new(100), "");
    assert_eq!(b.cc.check_prefix(&b.guild_message(10, "ping")).as_deref(), Some(""));
    b.cc.register_command("ping", "pong".into(), CommandOptions::default())
        .unwrap();
    b.say(10, "ping").await;
    pause().await;
    assert!(b.server.requests().is_empty());
    // The prefix is a string or a list of strings (Eris's `Unsupported prefix format` cannot
    // happen).
    let p: Prefix = String::from("x").into();
    assert_eq!(p, Prefix::One("x".into()));
}

// parity: CommandClient.onMessageCreate:not-ready, CommandClient.onMessageCreate:no-author
#[tokio::test]
async fn ignored_messages() {
    let mut b = bot_with(bang()).await;
    b.cc.register_command("ping", "pong".into(), CommandOptions::default())
        .unwrap();
    b.client().state().ready = false;
    b.say(10, "!ping").await;
    b.client().state().ready = true;
    let mut no_author = super::guild_message_json(10, "!ping");
    no_author.as_object_mut().unwrap().remove("author");
    no_author.as_object_mut().unwrap().remove("member");
    b.cc.on_message_create(Arc::new(Message::new(&no_author, b.client())))
        .await;
    pause().await;
    assert!(b.server.requests().is_empty());
    let warns = warns(&mut b);
    assert_eq!(warns.len(), 1);
    assert!(
        warns[0].starts_with("Message 900 has author=undefined | Channel 200, timestamp "),
        "{warns:?}"
    );
}

// parity: CommandClient.onMessageCreate:filters, CommandClient.onMessageCreate:parse, CommandClient.onMessageCreate:resolve, CommandClient.onMessageCreate:response, CommandClient.onMessageCreate:message-props
#[tokio::test]
async fn message_create() {
    let b = bot_with(bang()).await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    b.cc.register_command(
        "echo",
        CommandGenerator::function(move |msg, args| {
            let s = s.clone();
            async move {
                s.lock()
                    .unwrap()
                    .push((msg.prefix.clone(), msg.command().map(|c| c.label().to_string())));
                Ok(Some(format!("[{}]", args.join(",")).into()))
            }
        }),
        CommandOptions::default(),
    )
    .unwrap();
    // The bot's own messages and other bots' are ignored, and unknown labels do nothing.
    b.say(1, "!echo self").await;
    b.say(13, "!echo bot").await;
    b.say(10, "!nothing here").await;
    b.say(10, "echo no prefix").await;
    pause().await;
    assert!(b.server.requests().is_empty());
    // The text after the prefix is trimmed and split; the prefix and the command are on the
    // message.
    b.say(10, "!  echo   a  b ").await;
    let r = requests(&b.server, 1).await;
    assert_eq!(sent_contents(&r), vec!["[a,b]"]);
    assert_eq!(r[0].route(), "/api/v10/channels/200/messages");
    assert_eq!(seen.lock().unwrap()[0], ("!".to_string(), Some("echo".to_string())));

    // Without the filters, bots and the bot itself run commands.
    let b = bot_with(CommandClientOptions {
        ignore_bots: false,
        ignore_self: false,
        ..bang()
    })
    .await;
    b.cc.register_command("echo", echo(), CommandOptions::default())
        .unwrap();
    b.say(1, "!echo self").await;
    b.say(13, "!echo bot").await;
    let r = requests(&b.server, 2).await;
    assert_eq!(sent_contents(&r).len(), 2);

    // A response that is a message already is not sent again; no response sends nothing.
    let b = bot_with(bang()).await;
    let client = b.client().clone();
    b.cc.register_command(
        "own",
        CommandGenerator::function(move |_msg, _args| {
            let client = client.clone();
            async move {
                Ok(Some(CommandResponse::from(Message::new(
                    &sent_message(951, 200, "own"),
                    &client,
                ))))
            }
        }),
        CommandOptions::default(),
    )
    .unwrap();
    b.cc.register_command(
        "quiet",
        CommandGenerator::function(|_m, _a| async { Ok(None) }),
        CommandOptions::default(),
    )
    .unwrap();
    b.say(10, "!own").await;
    b.say(10, "!quiet").await;
    pause().await;
    assert!(b.server.requests().is_empty());
}

// parity: CommandClient.onMessageCreate:buttons, CommandClient.onMessageCreate:post-command
#[tokio::test]
async fn response_buttons_and_post_command() {
    let b = bot_with(bang()).await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let c = calls.clone();
    b.cc.register_command(
        "menu",
        echo(),
        CommandOptions {
            reaction_buttons: Some(vec![
                CommandReactionButtonsOptions::edit("👍", "up"),
                CommandReactionButtonsOptions::edit("blob:800", "blob"),
            ]),
            reaction_button_timeout: Some(150),
            hooks: Some(Hooks::default().post_command(move |msg, args, sent| {
                c.lock()
                    .unwrap()
                    .push(format!("{} {} {:?}", msg.id, args.join(","), sent.map(|m| m.id.get())));
                Ok(())
            })),
            ..Default::default()
        },
    )
    .unwrap();
    b.server.respond_json(sent_message(950, 200, "x"));
    b.say(10, "!menu x y").await;
    let r = requests(&b.server, 3).await;
    // The reactions are added in order.
    let puts: Vec<_> = r
        .iter()
        .filter(|r| r.method == "PUT")
        .map(|r| r.route().to_string())
        .collect();
    assert_eq!(
        puts,
        vec![
            "/api/v10/channels/200/messages/950/reactions/%F0%9F%91%8D/@me",
            "/api/v10/channels/200/messages/950/reactions/blob%3A800/@me"
        ]
    );
    let active = b.cc.active_messages();
    let watched = &active[&MessageId::new(950)];
    assert_eq!(watched.args, vec!["x", "y"]);
    assert_eq!(watched.command.label(), "menu");
    assert_eq!(watched.message.id, MessageId::new(950));
    assert_eq!(*calls.lock().unwrap(), vec!["900 x,y Some(950)"]);
    // After the timeout the response is no longer watched and its reactions are removed.
    let r = requests(&b.server, 4).await;
    assert!(b.cc.active_messages().is_empty());
    assert_eq!(r[3].method, "DELETE");
    assert_eq!(r[3].route(), "/api/v10/channels/200/messages/950/reactions");
}

// parity: CommandClient.onMessageCreate:error
#[tokio::test]
async fn command_errors() {
    let mut b = bot_with(bang()).await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let hooks = |calls: &Arc<Mutex<Vec<String>>>| {
        let (c1, c2) = (calls.clone(), calls.clone());
        Hooks::default()
            .post_execution(move |_m, _a, ok| {
                c1.lock().unwrap().push(format!("postExecution {ok}"));
                Ok(())
            })
            .post_command(move |_m, args, sent| {
                c2.lock()
                    .unwrap()
                    .push(format!("postCommand {} {:?}", args.join(","), sent.map(|m| m.id.get())));
                Ok(())
            })
    };
    let fail =
        || CommandGenerator::function(|_m, _a| async { Err::<Option<CommandResponse>, _>(Error::custom("boom")) });
    b.cc.register_command(
        "fail",
        fail(),
        CommandOptions {
            hooks: Some(hooks(&calls)),
            error_message: Some("It failed".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.server.respond_json(sent_message(952, 200, "It failed"));
    b.say(10, "!fail a").await;
    let r = requests(&b.server, 1).await;
    assert_eq!(sent_contents(&r), vec!["It failed"]);
    assert_eq!(b.errors(), vec!["boom"]);
    // postExecution(true) runs before the generator fails, as in Eris, then false.
    assert_eq!(
        *calls.lock().unwrap(),
        vec!["postExecution true", "postExecution false", "postCommand a Some(952)"]
    );

    // A function error message gets the error; `None` sends nothing.
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    b.cc.register_command(
        "fn",
        fail(),
        CommandOptions {
            error_message: Some(ErrorReply::function(move |m, err| {
                let s = s.clone();
                async move {
                    s.lock().unwrap().push(format!("{} {err}", m.id));
                    Ok(None)
                }
            })),
            ..Default::default()
        },
    )
    .unwrap();
    b.say(10, "!fn").await;
    pause().await;
    assert_eq!(b.server.requests().len(), 1);
    assert_eq!(*seen.lock().unwrap(), vec!["900 boom"]);
    assert_eq!(b.errors(), vec!["boom"]);

    // A failure to send the error message is emitted too; without error message nothing is sent.
    b.server.respond(MockResponse::json(
        403,
        &json!({ "code": 50013, "message": "Missing Permissions" }),
    ));
    b.cc.register_command(
        "bad",
        fail(),
        CommandOptions {
            error_message: Some("x".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.say(10, "!bad").await;
    requests(&b.server, 2).await;
    let errors = b.errors();
    assert_eq!(errors.len(), 2);
    assert!(errors[1].contains("Missing Permissions"), "{errors:?}");
    b.cc.register_command("silent", fail(), CommandOptions::default())
        .unwrap();
    b.say(10, "!silent").await;
    pause().await;
    assert_eq!(b.server.requests().len(), 2);
    assert_eq!(b.errors(), vec!["boom"]);
}

// parity: CommandClient.onMessageCreate:catch-scope, CommandClient.onMessageCreate:error-hooks
#[tokio::test]
async fn error_path_scope() {
    let mut b = bot_with(bang()).await;
    // A failed send of the response takes the error path.
    b.server.respond(MockResponse::json(
        403,
        &json!({ "code": 50013, "message": "Missing Permissions" }),
    ));
    b.cc.register_command(
        "send",
        "text".into(),
        CommandOptions {
            error_message: Some("failed".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.say(10, "!send").await;
    let r = requests(&b.server, 2).await;
    assert_eq!(sent_contents(&r), vec!["text", "failed"]);
    assert_eq!(b.errors().len(), 1);

    // A postCommand hook that fails runs a second time from the error path.
    let calls = Arc::new(Mutex::new(0));
    let c = calls.clone();
    b.cc.register_command(
        "hook",
        CommandGenerator::function(|_m, _a| async { Ok(None) }),
        CommandOptions {
            hooks: Some(Hooks::default().post_command(move |_m, _a, _s| {
                *c.lock().unwrap() += 1;
                Err(Error::custom("hook failed"))
            })),
            ..Default::default()
        },
    )
    .unwrap();
    b.say(10, "!hook").await;
    pause().await;
    assert_eq!(*calls.lock().unwrap(), 2);
    assert_eq!(b.errors(), vec!["hook failed", "hook failed"]);

    // A postExecution hook that fails in the error path is emitted too (Eris leaves it
    // unhandled).
    b.cc.register_command(
        "exec",
        CommandGenerator::function(|_m, _a| async { Err::<Option<CommandResponse>, _>(Error::custom("boom")) }),
        CommandOptions {
            hooks: Some(Hooks::default().post_execution(|_m, _a, ok| {
                if ok {
                    Ok(())
                } else {
                    Err(Error::custom("post execution failed"))
                }
            })),
            ..Default::default()
        },
    )
    .unwrap();
    b.say(10, "!exec").await;
    pause().await;
    assert_eq!(b.errors(), vec!["boom", "post execution failed"]);
}

// parity: CommandClient.onMessageCreate:button-reactions-unawaited
#[tokio::test]
async fn failed_button_reactions_are_reported() {
    let mut b = bot_with(bang()).await;
    b.cc.register_command(
        "menu",
        "x".into(),
        CommandOptions {
            reaction_buttons: Some(vec![
                CommandReactionButtonsOptions::edit("👍", "up"),
                CommandReactionButtonsOptions::edit("👎", "down"),
            ]),
            ..Default::default()
        },
    )
    .unwrap();
    b.server.respond_json(sent_message(950, 200, "x"));
    b.server.respond(MockResponse::json(
        403,
        &json!({ "code": 90001, "message": "Reaction Blocked" }),
    ));
    b.say(10, "!menu").await;
    requests(&b.server, 3).await;
    let errors = b.errors();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("Reaction Blocked"), "{errors:?}");
    // The second reaction is still added, and the response is watched.
    assert!(b.cc.active_messages().contains_key(&MessageId::new(950)));
}

// parity: CommandClient.registerCommand:spaces, CommandClient.registerCommand:duplicate, CommandClient.registerCommand:alias-collision, CommandClient.registerCommand:case-insensitive, CommandClient.registerCommand:returns, CommandClient.registerCommand:options-default
#[tokio::test]
async fn register_command() {
    let b = bot_with(bang()).await;
    let err = |r: crate::error::Result<crate::command::Command>| r.unwrap_err().to_string();
    let none = CommandOptions::default;
    let ci = || CommandOptions {
        case_insensitive: Some(true),
        ..Default::default()
    };
    assert_eq!(
        err(b.cc.register_command("a b", echo(), none())),
        "Command label may not have spaces"
    );
    let ping = b.cc.register_command("ping", echo(), none()).unwrap();
    assert_eq!(b.cc.commands()["ping"], ping);
    assert_eq!(ping.description(), "No description");
    assert_eq!(
        err(b.cc.register_command("ping", echo(), none())),
        "You have already registered a command for ping"
    );
    // A case-insensitive command is stored lowercase and blocks every casing.
    let loud = b.cc.register_command("Loud", echo(), ci()).unwrap();
    assert_eq!(loud.label(), "loud");
    assert!(b.cc.commands().contains_key("loud"));
    assert_eq!(
        err(b.cc.register_command("LOUD", echo(), none())),
        "You have already registered a command for LOUD"
    );
    // A case-insensitive label is checked again once lowercased.
    assert_eq!(
        err(b.cc.register_command("PING", echo(), ci())),
        "You have already registered a command for ping"
    );
    // A label that is an alias of an existing command.
    b.cc.register_command_alias("p", "ping").unwrap();
    assert_eq!(
        err(b.cc.register_command("p", echo(), none())),
        "Alias p already registered"
    );
    b.cc.register_command_alias("l", "loud").unwrap();
    assert_eq!(
        err(b.cc.register_command("L", echo(), none())),
        "Alias L already registered"
    );
    b.cc.register_command_alias("up", "ping").unwrap();
    assert_eq!(
        err(b.cc.register_command("UP", echo(), ci())),
        "Alias ping already registered"
    );
}

// parity: CommandClient.registerCommand:defaults
#[tokio::test]
async fn register_command_defaults() {
    let b = bot_with(CommandClientOptions {
        default_command_options: CommandOptions {
            description: Some("D".into()),
            cooldown: Some(5),
            guild_only: Some(true),
            ..Default::default()
        },
        ..bang()
    })
    .await;
    let c =
        b.cc.register_command(
            "x",
            echo(),
            CommandOptions {
                description: Some("own".into()),
                default_subcommand_options: Some(Box::new(CommandOptions {
                    cooldown: Some(9),
                    usage: Some("u".into()),
                    ..Default::default()
                })),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(c.description(), "own");
    assert_eq!(c.cooldown(), 5);
    assert!(c.guild_only());
    let defaults = c.default_subcommand_options().to_json();
    assert_eq!(defaults["cooldown"], 5);
    assert_eq!(defaults["guildOnly"], true);
    assert_eq!(defaults["usage"], "u");
    assert_eq!(defaults["invalidUsageMessage"], "Invalid usage.");
    assert!(defaults.get("description").is_none());
    // The subcommands get them.
    let sub = c.register_subcommand("s", echo(), CommandOptions::default()).unwrap();
    assert_eq!((sub.cooldown(), sub.guild_only(), sub.usage()), (5, true, "u"));
}

// parity: CommandClient.registerCommand:aliases, CommandClient.registerCommand:partial-aliases
#[tokio::test]
async fn register_command_aliases() {
    let b = bot_with(bang()).await;
    let err = |r: crate::error::Result<crate::command::Command>| r.unwrap_err().to_string();
    let with = |aliases: &[&str], ci: bool| CommandOptions {
        aliases: Some(aliases.iter().map(|s| s.to_string()).collect()),
        case_insensitive: Some(ci),
        ..Default::default()
    };
    let ping =
        b.cc.register_command("ping", echo(), with(&["p", "pi"], false))
            .unwrap();
    assert_eq!(ping.aliases(), vec!["p", "pi"]);
    assert_eq!(b.cc.command_aliases()["p"], "ping");
    b.cc.register_command("Loud", echo(), with(&["LL"], true)).unwrap();
    // A case-insensitive command maps its aliases lowercased (the list keeps their casing).
    assert_eq!(b.cc.command_aliases()["ll"], "loud");
    assert_eq!(b.cc.commands()["loud"].aliases(), vec!["LL"]);
    assert_eq!(
        err(b.cc.register_command("a", echo(), with(&["ping"], false))),
        "You have already registered a command for alias ping"
    );
    assert_eq!(
        err(b.cc.register_command("a", echo(), with(&["LOUD"], false))),
        "You have already registered a command for alias LOUD"
    );
    assert_eq!(
        err(b.cc.register_command("a", echo(), with(&["p"], false))),
        "Alias p already registered"
    );
    assert_eq!(
        err(b.cc.register_command("a", echo(), with(&["LL"], false))),
        "Alias LL already registered"
    );
    assert_eq!(
        err(b.cc.register_command("a", echo(), with(&["PING"], true))),
        "You have already registered a command for alias ping"
    );
    assert_eq!(
        err(b.cc.register_command("a", echo(), with(&["P"], true))),
        "Alias p already registered"
    );
    // Every alias is checked before any is mapped (Eris maps the first ones before failing).
    assert_eq!(
        err(b.cc.register_command("a", echo(), with(&["fresh", "p"], false))),
        "Alias p already registered"
    );
    assert!(!b.cc.command_aliases().contains_key("fresh"));
    assert!(!b.cc.commands().contains_key("a"));
    // A command that fails to build maps nothing either.
    let bad = CommandOptions {
        aliases: Some(vec!["fresh".into()]),
        reaction_buttons: Some(vec![CommandReactionButtonsOptions {
            emoji: "x".into(),
            kind: Default::default(),
            response: None,
            filter: None,
        }]),
        ..Default::default()
    };
    assert!(b.cc.register_command("a", echo(), bad).is_err());
    assert!(!b.cc.command_aliases().contains_key("fresh"));
}

// parity: CommandClient.registerCommandAlias:missing, CommandClient.registerCommandAlias:lowercase, CommandClient.registerCommandAlias:duplicate, CommandClient.registerCommandAlias:register, CommandClient.registerCommandAlias:label-shadowing
#[tokio::test]
async fn register_command_alias() {
    let b = bot_with(bang()).await;
    let ping =
        b.cc.register_command("ping", "PING".into(), CommandOptions::default())
            .unwrap();
    b.cc.register_command("pong", "PONG".into(), CommandOptions::default())
        .unwrap();
    let loud =
        b.cc.register_command(
            "loud",
            "LOUD".into(),
            CommandOptions {
                case_insensitive: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        b.cc.register_command_alias("x", "Nothing").unwrap_err().to_string(),
        "No command registered for nothing"
    );
    assert_eq!(
        b.cc.register_command_alias("x", "PING").unwrap_err().to_string(),
        "No command registered for ping"
    );
    b.cc.register_command_alias("p", "ping").unwrap();
    assert_eq!(ping.aliases(), vec!["p"]);
    assert_eq!(b.cc.command_aliases()["p"], "ping");
    // Found through its lowercase label: the alias is lowercased too.
    b.cc.register_command_alias("LD", "LOUD").unwrap();
    assert_eq!(b.cc.command_aliases()["ld"], "loud");
    assert_eq!(loud.aliases(), vec!["ld"]);
    assert_eq!(
        b.cc.register_command_alias("p", "pong").unwrap_err().to_string(),
        "Alias p already registered"
    );
    // An alias equal to another command's label wins when resolving that word.
    b.cc.register_command_alias("pong", "ping").unwrap();
    assert_eq!(b.cc.resolve_command("pong"), Some(ping));
}

// parity: CommandClient.resolveCommand:exact, CommandClient.resolveCommand:case-insensitive, CommandClient.resolveCommand:none, CommandClient.resolveCommand:prototype-names
#[tokio::test]
async fn resolve_command() {
    let b = bot_with(bang()).await;
    let ping =
        b.cc.register_command(
            "ping",
            echo(),
            CommandOptions {
                aliases: Some(vec!["p".into()]),
                ..Default::default()
            },
        )
        .unwrap();
    let loud =
        b.cc.register_command(
            "loud",
            echo(),
            CommandOptions {
                aliases: Some(vec!["L".into()]),
                case_insensitive: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(b.cc.resolve_command("ping"), Some(ping.clone()));
    assert_eq!(b.cc.resolve_command("p"), Some(ping));
    assert_eq!(b.cc.resolve_command("LoUd"), Some(loud.clone()));
    assert_eq!(b.cc.resolve_command("L"), Some(loud));
    assert_eq!(b.cc.resolve_command("PING"), None);
    assert_eq!(b.cc.resolve_command("nothing"), None);
    // Eris finds Object.prototype functions for these and fails with a TypeError.
    for word in ["constructor", "toString", "__proto__", "hasOwnProperty"] {
        assert_eq!(b.cc.resolve_command(word), None);
    }
    let mut b = b;
    b.say(10, "!constructor").await;
    pause().await;
    assert!(b.server.requests().is_empty());
    assert!(b.errors().is_empty());
}

// parity: CommandClient.unregisterCommand:alias, CommandClient.unregisterCommand:command, CommandClient.unregisterCommand:alias-of-removed-command, CommandClient.unregisterCommand:alias-not-listed
#[tokio::test]
async fn unregister_command() {
    let b = bot_with(bang()).await;
    let ping =
        b.cc.register_command(
            "ping",
            echo(),
            CommandOptions {
                aliases: Some(vec!["p".into(), "pi".into()]),
                ..Default::default()
            },
        )
        .unwrap();
    b.cc.unregister_command("p");
    assert_eq!(ping.aliases(), vec!["pi"]);
    assert!(!b.cc.command_aliases().contains_key("p"));
    // Another casing removes nothing; the exact label removes the command, its aliases stay.
    b.cc.unregister_command("PING");
    assert!(b.cc.commands().contains_key("ping"));
    b.cc.unregister_command("ping");
    assert!(!b.cc.commands().contains_key("ping"));
    assert_eq!(b.cc.command_aliases()["pi"], "ping");
    assert_eq!(b.cc.resolve_command("pi"), None);
    // Eris throws a TypeError for the alias of a removed command; the mapping goes.
    b.cc.unregister_command("pi");
    assert!(b.cc.command_aliases().is_empty());
    // A case-insensitive command lists its alias as given but maps it lowercased: removing the
    // mapping leaves the list alone (Eris removes its last alias).
    let loud =
        b.cc.register_command(
            "loud",
            echo(),
            CommandOptions {
                aliases: Some(vec!["LL".into(), "Other".into()]),
                case_insensitive: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    b.cc.unregister_command("ll");
    assert_eq!(loud.aliases(), vec!["LL", "Other"]);
    assert!(!b.cc.command_aliases().contains_key("ll"));
}

// parity: CommandClient.unwatchMessage:forget, CommandClient.unwatchMessage:reactions, CommandClient.unwatchMessage:timer
#[tokio::test]
async fn unwatch_message() {
    let b = bot_with(bang()).await;
    b.cc.register_command(
        "menu",
        "x".into(),
        CommandOptions {
            reaction_buttons: Some(vec![CommandReactionButtonsOptions::cancel("❌")]),
            reaction_button_timeout: Some(150),
            ..Default::default()
        },
    )
    .unwrap();
    b.server.respond_json(sent_message(950, 200, "x"));
    b.say(10, "!menu").await;
    requests(&b.server, 2).await;
    // Without channel: forgotten, reactions left.
    b.cc.unwatch_message(MessageId::new(950), None);
    assert!(b.cc.active_messages().is_empty());
    // The expiry timer is cancelled (Eris's would remove the reactions later).
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(b.server.requests().len(), 2);
    // With a channel: the reactions are removed, and a failure is ignored.
    b.server.respond(MockResponse::json(
        404,
        &json!({ "code": 10008, "message": "Unknown Message" }),
    ));
    b.cc.unwatch_message(MessageId::new(1), Some(ChannelId::new(200)));
    let r = requests(&b.server, 3).await;
    assert_eq!(r[2].method, "DELETE");
    assert_eq!(r[2].route(), "/api/v10/channels/200/messages/1/reactions");
}

// parity: CommandClient.toString:format
#[tokio::test]
async fn display() {
    let b = bot().await;
    assert_eq!(b.cc.to_string(), "[CommandClient 1]");
    let cc = CommandClient::new("Bot t", ClientOptions::default(), bang()).unwrap();
    assert_eq!(cc.to_string(), "[CommandClient]");
}

// parity: CommandClient.toJSON:props
#[tokio::test]
async fn to_json() {
    let b = bot().await;
    b.cc.register_command(
        "menu",
        "x".into(),
        CommandOptions {
            aliases: Some(vec!["m".into()]),
            reaction_buttons: Some(vec![CommandReactionButtonsOptions::cancel("❌")]),
            ..Default::default()
        },
    )
    .unwrap();
    b.cc.register_guild_prefix(GuildId::new(100), vec!["?", "!"]);
    b.server.respond_json(sent_message(950, 200, "x"));
    b.say(10, "!menu a").await;
    requests(&b.server, 2).await;
    let json = b.cc.to_json();
    // The client's own form is kept.
    assert_eq!(json["ready"], true);
    assert!(json.get("users").is_some());
    let active = &json["activeMessages"]["950"];
    assert_eq!(active["args"], json!(["a"]));
    assert_eq!(active["command"]["label"], "menu");
    assert_eq!(active["message"]["id"], "950");
    assert_eq!(json["commandAliases"], json!({ "m": "menu" }));
    assert_eq!(json["commandOptions"]["prefix"], "!");
    assert_eq!(json["commandOptions"]["argsSplitter"], true);
    assert_eq!(
        json["commands"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<HashSet<_>>(),
        HashSet::from(["help".to_string(), "menu".to_string()])
    );
    assert_eq!(json["guildPrefixes"], json!({ "100": ["?", "!"] }));
}

#[tokio::test]
async fn other_listeners_can_tell_a_command_message() {
    // Eris sets msg.prefix and msg.command for the other messageCreate listeners.
    let b = bot_with(bang()).await;
    b.cc.register_command("ping", echo(), CommandOptions::default())
        .unwrap();
    let client = b.cc.client().clone();
    let command = Message::new(&super::guild_message_json(10, "!ping a"), &client);
    let (prefix, found) = b.cc.command_of(&command).expect("a command");
    assert_eq!((prefix.as_str(), found.label()), ("!", "ping"));
    let chat = Message::new(&super::guild_message_json(10, "hello"), &client);
    assert!(b.cc.command_of(&chat).is_none());
    let unknown = Message::new(&super::guild_message_json(10, "!nope"), &client);
    assert!(b.cc.command_of(&unknown).is_none());
}

#[tokio::test]
async fn options_and_guild_prefixes_change_at_runtime() {
    let b = bot_with(bang()).await;
    b.cc.edit_command_options(|o| o.prefix = "?".into());
    assert_eq!(b.cc.command_options().prefix, Prefix::from("?"));
    // The closure works on a copy: it may use the command client without waiting for itself.
    b.cc.edit_command_options(|o| o.description = format!("{} (edited)", b.cc.command_options().description));
    assert!(b.cc.command_options().description.ends_with("(edited)"));
    b.cc.register_guild_prefix(GuildId::new(100), "$");
    assert!(b.cc.guild_prefixes().contains_key(&GuildId::new(100)));
    assert_eq!(b.cc.remove_guild_prefix(GuildId::new(100)), Some(Prefix::from("$")));
    assert!(b.cc.guild_prefixes().is_empty());
}

#[tokio::test]
async fn invalid_default_buttons_fail_the_constructor() {
    // Eris's constructor throws while registering help with these defaults; no panic here.
    let options = CommandClientOptions {
        prefix: "!".into(),
        default_command_options: CommandOptions {
            reaction_buttons: Some(vec![CommandReactionButtonsOptions {
                emoji: "x".into(),
                kind: crate::command::ReactionButtonType::Edit,
                response: None,
                filter: None,
            }]),
            ..CommandOptions::default()
        },
        ..CommandClientOptions::default()
    };
    let result = CommandClient::new("Bot t", ClientOptions::default(), options);
    assert!(result.is_err());
}

#[tokio::test]
async fn a_hook_that_clears_the_command_gives_an_error() {
    // Eris then throws a TypeError reading `msg.command`, which its catch reports.
    let mut b = bot_with(bang()).await;
    let hooks = Hooks::default().pre_command(|msg, _args| {
        msg.set_command(None);
        async move { Ok(None) }
    });
    b.cc.register_command(
        "x",
        echo(),
        CommandOptions {
            hooks: Some(hooks),
            ..CommandOptions::default()
        },
    )
    .unwrap();
    b.say(10, "!x").await;
    let errors = b.errors();
    assert!(errors.iter().any(|e| e.contains("command was cleared")), "{errors:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn messages_take_the_cooldown_in_arrival_order() {
    // Eris's listener runs up to the cooldown check before the next message is dispatched: of two
    // quick messages, the first one runs and the second one gets the cooldown message.
    for _ in 0..10 {
        let b = bot_with(bang()).await;
        b.cc.register_command(
            "echo",
            echo(),
            CommandOptions {
                cooldown: Some(60_000),
                cooldown_message: Some("wait".into()),
                ..Default::default()
            },
        )
        .unwrap();
        b.server.respond_json(sent_message(950, 200, "first"));
        b.server.respond_json(sent_message(951, 200, "wait"));
        b.client().emit(Event::MessageCreate {
            message: b.guild_message(10, "!echo first"),
        });
        b.client().emit(Event::MessageCreate {
            message: b.guild_message(10, "!echo second"),
        });
        let mut sent = sent_contents(&requests(&b.server, 2).await);
        sent.sort();
        assert_eq!(sent, vec!["first", "wait"]);
    }
}

#[tokio::test]
async fn a_command_that_panics_leaves_the_listener_running() {
    // A panic in the part of a command that runs in the listener ends that command only, as a
    // panicking task would; the next message is still handled.
    let b = bot_with(bang()).await;
    b.cc.register_command(
        "boom",
        CommandGenerator::function(
            |_msg, _args| -> std::pin::Pin<Box<dyn std::future::Future<Output = _> + Send>> {
                panic!("a command panics")
            },
        ),
        CommandOptions::default(),
    )
    .unwrap();
    b.cc.register_command("ping", "pong".into(), CommandOptions::default())
        .unwrap();
    b.server.respond_json(sent_message(950, 200, "pong"));
    b.client().emit(Event::MessageCreate {
        message: b.guild_message(10, "!boom"),
    });
    b.client().emit(Event::MessageCreate {
        message: b.guild_message(10, "!ping"),
    });
    assert_eq!(sent_contents(&requests(&b.server, 1).await), vec!["pong"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pre_ready_during_an_edit_is_kept() {
    // The first shardPreReady lands while the closure edits a copy: the stored options are
    // completed too, instead of putting back the literal @mention.
    let b = bot_with(CommandClientOptions::default()).await;
    let client = b.client().clone();
    b.cc.edit_command_options(|o| {
        client.emit(Event::ShardPreReady { shard_id: 0 });
        std::thread::sleep(Duration::from_millis(200));
        o.description = "edited".into();
    });
    let o = b.cc.command_options();
    assert!(b.cc.pre_ready());
    assert_eq!(o.description, "edited");
    assert_eq!(o.name.as_deref(), Some("**erisbot**"));
    assert_eq!(o.prefix, Prefix::One("<@1> ".into()));
}
