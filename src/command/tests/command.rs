//! `Command`: construction, cooldowns, checks, processing and subcommands.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use indexmap::IndexMap;
use serde_json::json;

use super::{bot, guild_message_json, pause, requests, sent_contents, user};
use crate::client::rest::{AdvancedMessageContent, MessageContent};
use crate::command::{
    Command, CommandCooldownExclusions, CommandGenerator, CommandGeneratorItem, CommandMessage, CommandOptions,
    CommandReactionButtonsOptions, CommandReply, CommandRequirements, CommandResponse, HookOverride, Hooks,
    ReactionButtonType, ReactionButtonsGenerator, ReactionButtonsGeneratorItem, Requirement,
};
use crate::id::{ChannelId, GuildId, RoleId, UserId};
use crate::structures::message::Message;
use crate::test_util::MockResponse;

/// The text of a response.
fn text(response: Option<CommandResponse>) -> String {
    match response {
        Some(CommandResponse::Content(MessageContent::Text(t))) => t,
        other => panic!("expected a text response, got {other:?}"),
    }
}

/// A command answering its arguments joined by commas.
fn echo(label: &str, options: CommandOptions) -> Command {
    Command::new(
        label,
        CommandGenerator::function(|_msg, args| async move { Ok(Some(args.join(",").into())) }),
        options,
    )
    .unwrap()
}

/// A message of `author` in channel 200 of a client that is gone (no cache).
fn bare_message(author: u64) -> Arc<Message> {
    let client = crate::test_util::client();
    Arc::new(Message::new(&guild_message_json(author, "!x"), &client))
}

fn bare(author: u64) -> CommandMessage {
    CommandMessage::new(bare_message(author), "!")
}

/// A shared log the hooks and generators write to.
fn log() -> Arc<Mutex<Vec<String>>> {
    Arc::new(Mutex::new(Vec::new()))
}

fn entries(log: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    log.lock().unwrap().clone()
}

// parity: Command.constructor:texts, Command.constructor:flags, Command.constructor:lists, Command.constructor:cooldown, Command.constructor:messages, Command.constructor:buttons-none, Command.constructor:subcommands
#[test]
fn constructor_defaults() {
    let c = Command::new("ping", "pong".into(), CommandOptions::default()).unwrap();
    assert_eq!(c.label(), "ping");
    assert_eq!(c.description(), "No description");
    assert_eq!(c.full_description(), "No full description");
    assert_eq!(c.usage(), "");
    assert!(c.error_message().is_none());
    assert!(!c.case_insensitive() && !c.delete_command() && !c.args_required() && !c.guild_only() && !c.dm_only());
    assert!(!c.restart_cooldown() && !c.hidden());
    assert!(c.aliases().is_empty());
    let hooks = c.hooks();
    assert!(hooks.pre_command.is_none() && hooks.post_check.is_none());
    assert!(hooks.post_execution.is_none() && hooks.post_command.is_none());
    let req = c.requirements();
    assert!(matches!(&req.user_ids, Some(Requirement::Value(v)) if v.is_empty()));
    assert!(matches!(&req.permissions, Some(Requirement::Value(p)) if p.is_empty()));
    assert!(req.custom.is_none() && req.role_ids.is_none() && req.role_names.is_none());
    assert_eq!(c.cooldown(), 0);
    assert_eq!(c.cooldown_returns(), 0);
    assert_eq!(c.cooldown_exclusions(), &CommandCooldownExclusions::default());
    assert!(c.cooldown_message().is_none() && c.invalid_usage_message().is_none() && c.permission_message().is_none());
    assert!(c.reaction_buttons().is_none());
    assert_eq!(c.reaction_button_timeout(), 60000);
    assert_eq!(c.default_subcommand_options().to_json(), json!({}));
    assert!(c.subcommands().is_empty() && c.subcommand_aliases().is_empty());

    // Eris's `||`: empty texts and zero numbers take the defaults, empty replies count as false.
    let c = Command::new(
        "x",
        "y".into(),
        CommandOptions {
            description: Some(String::new()),
            full_description: Some(String::new()),
            reaction_button_timeout: Some(0),
            cooldown_message: Some("".into()),
            error_message: Some("".into()),
            permission_message: Some("".into()),
            ..CommandOptions::default()
        },
    )
    .unwrap();
    assert_eq!(c.description(), "No description");
    assert_eq!(c.full_description(), "No full description");
    assert_eq!(c.reaction_button_timeout(), 60000);
    assert!(c.cooldown_message().is_none() && c.error_message().is_none() && c.permission_message().is_none());

    // Given values are kept.
    let c = Command::new(
        "x",
        "y".into(),
        CommandOptions {
            aliases: Some(vec!["a".into()]),
            args_required: Some(true),
            case_insensitive: Some(true),
            cooldown: Some(5),
            cooldown_exclusions: Some(CommandCooldownExclusions {
                user_ids: vec![UserId::new(10)],
                ..Default::default()
            }),
            cooldown_message: Some("wait".into()),
            cooldown_returns: Some(2),
            default_subcommand_options: Some(Box::new(CommandOptions {
                hidden: Some(true),
                ..Default::default()
            })),
            delete_command: Some(true),
            description: Some("d".into()),
            dm_only: Some(true),
            error_message: Some("oops".into()),
            full_description: Some("full".into()),
            guild_only: Some(true),
            hidden: Some(true),
            invalid_usage_message: Some("usage".into()),
            permission_message: Some("denied".into()),
            reaction_button_timeout: Some(10),
            restart_cooldown: Some(true),
            usage: Some("<x>".into()),
            ..CommandOptions::default()
        },
    )
    .unwrap();
    assert_eq!(c.aliases(), vec!["a"]);
    assert!(c.args_required() && c.case_insensitive() && c.delete_command() && c.dm_only() && c.guild_only());
    assert!(c.hidden() && c.restart_cooldown());
    assert_eq!(
        (c.cooldown(), c.cooldown_returns(), c.reaction_button_timeout()),
        (5, 2, 10)
    );
    assert_eq!(c.cooldown_exclusions().user_ids, vec![UserId::new(10)]);
    assert_eq!((c.description(), c.full_description(), c.usage()), ("d", "full", "<x>"));
    assert!(c.cooldown_message().is_some() && c.error_message().is_some());
    assert!(c.invalid_usage_message().is_some() && c.permission_message().is_some());
    assert_eq!(c.default_subcommand_options().to_json(), json!({ "hidden": true }));
}

// parity: Command.constructor:cooldown-state
#[tokio::test]
async fn cooldown_state() {
    let msg = bare_message(10);
    let user = UserId::new(10);
    // Without cooldown there is no state, and the check always passes.
    let c = echo("x", CommandOptions::default());
    assert!(c.cooldown_check(&msg) && c.cooldown_check(&msg));
    assert!(c.users_on_cooldown().is_empty());
    // A cooldown keeps the users; restart_cooldown keeps their timers, cooldown_returns their
    // attempts.
    let c = echo(
        "x",
        CommandOptions {
            cooldown: Some(60_000),
            restart_cooldown: Some(true),
            cooldown_returns: Some(3),
            ..Default::default()
        },
    );
    assert!(c.cooldown_check(&msg));
    assert_eq!(c.users_on_cooldown(), vec![user]);
    assert_eq!(c.cooldown_entry(user), (Some(0), true));
    // Readable as Eris's cooldownAmounts and cooldownTimeouts.
    assert_eq!(c.cooldown_amounts().unwrap().get(&user), Some(&0));
    assert_eq!(c.cooldown_timeouts(), Some(vec![user]));
    let c = echo(
        "x",
        CommandOptions {
            cooldown: Some(60_000),
            ..Default::default()
        },
    );
    assert!(c.cooldown_check(&msg));
    assert_eq!(c.users_on_cooldown(), vec![user]);
    assert_eq!(c.cooldown_entry(user), (None, false));
    assert!(c.cooldown_amounts().is_none() && c.cooldown_timeouts().is_none());
}

// parity: Command.constructor:button-string, Command.constructor:button-array, Command.constructor:button-function, Command.constructor:button-cancel, Command.constructor:button-invalid
#[tokio::test]
async fn reaction_buttons_are_built() {
    let buttons = vec![
        CommandReactionButtonsOptions::edit("👍", "liked"),
        CommandReactionButtonsOptions {
            emoji: "🎲".into(),
            kind: ReactionButtonType::Edit,
            response: Some(ReactionButtonsGenerator::List(vec![
                ReactionButtonsGeneratorItem::Text("a".into()),
                ReactionButtonsGeneratorItem::Function(crate::command::options::button_function(|_m, _a, _u| async {
                    Ok(Some("b".into()))
                })),
            ])),
            filter: None,
        },
        CommandReactionButtonsOptions::edit(
            "🔢",
            ReactionButtonsGenerator::function(|msg, args, user| async move {
                Ok(Some(format!("{} {} {}", msg.id, args.join(","), user).into()))
            }),
        ),
        CommandReactionButtonsOptions::cancel("❌"),
    ];
    let c = echo(
        "x",
        CommandOptions {
            reaction_buttons: Some(buttons),
            ..Default::default()
        },
    );
    let b = c.reaction_buttons().unwrap();
    let msg = bare_message(10);
    let run = |i: usize| {
        b[i].execute(Arc::clone(&msg), vec!["p".into(), "q".into()], UserId::new(11))
            .expect("a response")
    };
    let text = |c: Option<MessageContent>| match c {
        Some(MessageContent::Text(t)) => t,
        other => panic!("{other:?}"),
    };
    assert_eq!(text(run(0).await.unwrap()), "liked");
    assert_eq!(b[1].responses.as_ref().map(Vec::len), Some(2));
    let mut seen = HashSet::new();
    for _ in 0..200 {
        seen.insert(text(run(1).await.unwrap()));
    }
    assert_eq!(seen, HashSet::from(["a".to_string(), "b".to_string()]));
    assert_eq!(text(run(2).await.unwrap()), "900 p,q 11");
    assert_eq!(b[3].kind, ReactionButtonType::Cancel);
    assert!(b[3].execute(Arc::clone(&msg), vec![], UserId::new(11)).is_none());

    // Only a cancel button may have no response. (List items are texts or functions, so Eris's
    // `index <button>:<item>` error cannot happen.)
    let err = Command::new(
        "x",
        "y".into(),
        CommandOptions {
            reaction_buttons: Some(vec![
                CommandReactionButtonsOptions::cancel("❌"),
                CommandReactionButtonsOptions {
                    emoji: "👍".into(),
                    kind: ReactionButtonType::Edit,
                    response: None,
                    filter: None,
                },
            ]),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.to_string(), "Invalid reaction button response generator (index 1)");
}

// parity: Command.constructor:generator-string, Command.constructor:generator-array, Command.constructor:generator-function, Command.constructor:generator-invalid
#[tokio::test]
async fn generators() {
    let c = Command::new("x", "pong".into(), CommandOptions::default()).unwrap();
    assert_eq!(c.response(), Some("pong"));
    assert_eq!(text(c.execute(bare(10), vec![]).await.unwrap()), "pong");

    let c = Command::new(
        "x",
        CommandGenerator::List(vec![
            CommandGeneratorItem::Text("a".into()),
            CommandGeneratorItem::Function(crate::command::options::generator_function(|_m, _a| async {
                Ok(Some("b".into()))
            })),
        ]),
        CommandOptions::default(),
    )
    .unwrap();
    assert_eq!(c.response(), None);
    let mut seen = HashSet::new();
    for _ in 0..200 {
        seen.insert(text(c.execute(bare(10), vec![]).await.unwrap()));
    }
    assert_eq!(seen, HashSet::from(["a".to_string(), "b".to_string()]));

    let c = Command::new(
        "x",
        CommandGenerator::function(|msg, args| async move {
            Ok(Some(format!("{} {} {}", msg.prefix, msg.id, args.join(",")).into()))
        }),
        CommandOptions::default(),
    )
    .unwrap();
    assert_eq!(
        text(c.execute(bare(10), vec!["a".into(), "b".into()]).await.unwrap()),
        "! 900 a,b"
    );

    // A generator is a text, a list of texts and functions, or a function: Eris's `Invalid command
    // response generator` cannot happen. An empty list fails when run, as Eris's call of a missing
    // function does.
    let c = Command::new("x", CommandGenerator::List(vec![]), CommandOptions::default()).unwrap();
    assert_eq!(
        c.execute(bare(10), vec![]).await.unwrap_err().to_string(),
        "Command response list is empty"
    );
    let from: CommandGenerator = vec!["a", "b"].into();
    assert!(matches!(from, CommandGenerator::List(ref l) if l.len() == 2));
}

// parity: Command.get:fullLabel:nested, Command.constructor:parent
#[test]
fn full_label() {
    let a = echo("a", CommandOptions::default());
    let b = a
        .register_subcommand("b", "x".into(), CommandOptions::default())
        .unwrap();
    let c = b
        .register_subcommand("c", "x".into(), CommandOptions::default())
        .unwrap();
    assert_eq!(c.full_label(), "a b c");
    assert_eq!(b.full_label(), "a b");
    assert_eq!(a.full_label(), "a");
    assert_eq!(c.parent_command(), Some(b.clone()));
    assert_eq!(b.parent_command(), Some(a.clone()));
    assert_eq!(a.parent_command(), None);
}

// parity: Command.cooldownCheck:excluded, Command.cooldownCheck:on-cooldown, Command.cooldownCheck:start
#[tokio::test(start_paused = true)]
async fn cooldown_check() {
    let msg = bare_message(10);
    let user = UserId::new(10);
    let step = |ms: u64| async move {
        tokio::time::advance(Duration::from_millis(ms)).await;
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    };
    // start, then on cooldown until it ends.
    let c = echo(
        "x",
        CommandOptions {
            cooldown: Some(1000),
            cooldown_returns: Some(2),
            ..Default::default()
        },
    );
    assert!(c.cooldown_check(&msg));
    assert_eq!(c.cooldown_entry(user).0, Some(0));
    assert!(!c.cooldown_check(&msg));
    assert!(!c.cooldown_check(&msg));
    assert_eq!(c.cooldown_entry(user).0, Some(2));
    step(999).await;
    assert!(!c.cooldown_check(&msg));
    step(1).await;
    assert!(c.users_on_cooldown().is_empty());
    assert!(c.cooldown_check(&msg));
    assert_eq!(c.cooldown_entry(user).0, Some(0));

    // restart_cooldown: each use during the cooldown starts it again.
    let c = echo(
        "x",
        CommandOptions {
            cooldown: Some(1000),
            restart_cooldown: Some(true),
            ..Default::default()
        },
    );
    assert!(c.cooldown_check(&msg));
    step(600).await;
    assert!(!c.cooldown_check(&msg));
    step(600).await;
    assert_eq!(c.users_on_cooldown(), vec![user]);
    step(400).await;
    assert!(c.users_on_cooldown().is_empty());
    assert!(c.cooldown_check(&msg));

    // excluded: always passes, never on cooldown.
    let c = echo(
        "x",
        CommandOptions {
            cooldown: Some(1000),
            cooldown_exclusions: Some(CommandCooldownExclusions {
                user_ids: vec![user],
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    assert!(c.cooldown_check(&msg) && c.cooldown_check(&msg));
    assert!(c.users_on_cooldown().is_empty());
}

// parity: Command.cooldownExclusionCheck:excluded, Command.cooldownExclusionCheck:uncached-channel
#[tokio::test]
async fn cooldown_exclusion_check() {
    let b = bot().await;
    let msg = b.guild_message(10, "!x");
    let with = |ex: CommandCooldownExclusions| {
        echo(
            "x",
            CommandOptions {
                cooldown_exclusions: Some(ex),
                ..Default::default()
            },
        )
    };
    assert!(!with(CommandCooldownExclusions::default()).cooldown_exclusion_check(&msg));
    assert!(
        with(CommandCooldownExclusions {
            channel_ids: vec![ChannelId::new(200)],
            ..Default::default()
        })
        .cooldown_exclusion_check(&msg)
    );
    assert!(
        with(CommandCooldownExclusions {
            user_ids: vec![UserId::new(10)],
            ..Default::default()
        })
        .cooldown_exclusion_check(&msg)
    );
    let guild = with(CommandCooldownExclusions {
        guild_ids: vec![GuildId::new(100)],
        ..Default::default()
    });
    assert!(guild.cooldown_exclusion_check(&msg));
    // The guild is the message's, even in a channel missing from the cache.
    assert!(guild.cooldown_exclusion_check(&b.uncached_channel_message(10, "!x")));
    // A direct message has no guild.
    assert!(!guild.cooldown_exclusion_check(&b.dm_message("!x")));
}

// parity: Command.executeCommand:post-check, Command.executeCommand:execute, Command.executeCommand:post-execution, Command.executeCommand:returns
#[tokio::test]
async fn execute_command() {
    let calls = log();
    let (l1, l2, l3) = (calls.clone(), calls.clone(), calls.clone());
    let hooks = Hooks::default()
        .post_check(move |_msg, args, passed| {
            let l = l1.clone();
            async move {
                l.lock().unwrap().push(format!("postCheck {} {passed}", args.join(",")));
                Ok(Some(HookOverride {
                    msg: None,
                    args: Some(vec!["replaced".into()]),
                }))
            }
        })
        .post_execution(move |_msg, args, success| {
            l2.lock()
                .unwrap()
                .push(format!("postExecution {} {success}", args.join(",")));
            Ok(())
        });
    let c = Command::new(
        "x",
        CommandGenerator::function(move |msg, args| {
            let l = l3.clone();
            async move {
                l.lock().unwrap().push(format!("generator {}", args.join(",")));
                Ok(Some(format!("{} {}", msg.id, args.join(",")).into()))
            }
        }),
        CommandOptions {
            hooks: Some(hooks),
            ..Default::default()
        },
    )
    .unwrap();
    let response = c.execute_command(bare(10), vec!["a".into()]).await.unwrap();
    assert_eq!(text(response), "900 replaced");
    // postExecution is called before the generator's result is awaited, as in Eris.
    assert_eq!(
        entries(&calls),
        vec!["postCheck a true", "generator replaced", "postExecution replaced true"]
    );
}

// parity: Command.permissionCheck:custom, Command.permissionCheck:user-ids, Command.permissionCheck:dm-only, Command.permissionCheck:permissions, Command.permissionCheck:role-ids, Command.permissionCheck:role-names, Command.permissionCheck:role-names-validation, Command.permissionCheck:role-names-uncached, Command.permissionCheck:no-member, Command.permissionCheck:guild-only, Command.permissionCheck:pass
#[tokio::test]
async fn permission_check() {
    let b = bot().await;
    let alice = b.command_message(10, "!x");
    let bob = b.command_message(11, "!x");
    let dm = CommandMessage::new(b.dm_message("!x"), "!");
    let with = |requirements: CommandRequirements| {
        echo(
            "x",
            CommandOptions {
                requirements: Some(requirements),
                ..Default::default()
            },
        )
    };
    let check = |c: Command, m: CommandMessage| async move { c.permission_check(&m).await.unwrap() };

    // pass
    assert!(check(echo("x", CommandOptions::default()), alice.clone()).await);
    assert!(check(echo("x", CommandOptions::default()), dm.clone()).await);
    // custom
    let custom = |ok: bool| CommandRequirements {
        custom: Some(crate::command::options::check_function(move |_m| async move { Ok(ok) })),
        ..Default::default()
    };
    assert!(!check(with(custom(false)), alice.clone()).await);
    assert!(check(with(custom(true)), alice.clone()).await);
    // user ids, fixed or computed
    let users = with(CommandRequirements {
        user_ids: Some(vec![UserId::new(10)].into()),
        ..Default::default()
    });
    assert!(check(users.clone(), alice.clone()).await);
    assert!(!check(users, bob.clone()).await);
    let users = with(CommandRequirements {
        user_ids: Some(Requirement::function(|m: CommandMessage| async move {
            Ok(vec![m.author.as_ref().unwrap().id])
        })),
        ..Default::default()
    });
    assert!(check(users, bob.clone()).await);
    // dm only, guild only
    let dm_only = echo(
        "x",
        CommandOptions {
            dm_only: Some(true),
            ..Default::default()
        },
    );
    assert!(!check(dm_only.clone(), alice.clone()).await);
    assert!(check(dm_only, dm.clone()).await);
    let guild_only = echo(
        "x",
        CommandOptions {
            guild_only: Some(true),
            ..Default::default()
        },
    );
    assert!(check(guild_only.clone(), alice.clone()).await);
    assert!(!check(guild_only, dm.clone()).await);
    // permissions: every key is required, whatever its value
    let perms = |v: bool| {
        with(CommandRequirements {
            permissions: Some(IndexMap::from([("manageMessages".to_string(), v)]).into()),
            ..Default::default()
        })
    };
    assert!(check(perms(true), alice.clone()).await);
    assert!(!check(perms(true), bob.clone()).await);
    assert!(!check(perms(false), bob.clone()).await);
    assert!(check(perms(true), dm.clone()).await);
    let computed = with(CommandRequirements {
        permissions: Some(Requirement::function(|_m| async {
            Ok(IndexMap::from([("sendMessages".to_string(), true)]))
        })),
        ..Default::default()
    });
    assert!(check(computed, bob.clone()).await);
    // role ids
    let roles = with(CommandRequirements {
        role_ids: Some(vec![RoleId::new(120)].into()),
        ..Default::default()
    });
    assert!(check(roles.clone(), alice.clone()).await);
    assert!(!check(roles.clone(), bob.clone()).await);
    assert!(check(roles, dm.clone()).await);
    // role names (a list, or a function giving one: never anything else)
    let names = with(CommandRequirements {
        role_names: Some(Requirement::function(|_m| async { Ok(vec!["Admins".to_string()]) })),
        ..Default::default()
    });
    assert!(check(names.clone(), alice.clone()).await);
    assert!(!check(names, bob.clone()).await);
    let names = with(CommandRequirements {
        role_names: Some(vec!["Mods".to_string(), "Admins".to_string()].into()),
        ..Default::default()
    });
    assert!(check(names, alice.clone()).await);
    // A role missing from the guild cache has no name (Eris throws a TypeError).
    let mut stale = guild_message_json(10, "!x");
    stale["member"]["roles"] = json!(["999", "120"]);
    let stale = CommandMessage::new(Arc::new(Message::new(&stale, b.client())), "!");
    let admins = with(CommandRequirements {
        role_names: Some(vec!["Admins".to_string()].into()),
        ..Default::default()
    });
    assert!(check(admins, stale).await);
    // A guild message without member (a webhook) has no role; Eris throws a TypeError.
    let mut webhook = guild_message_json(99, "!x");
    webhook.as_object_mut().unwrap().remove("member");
    webhook["author"] = user(99, "hook");
    let webhook = CommandMessage::new(Arc::new(Message::new(&webhook, b.client())), "!");
    assert!(webhook.member.is_none());
    let roles = with(CommandRequirements {
        role_ids: Some(vec![RoleId::new(110)].into()),
        ..Default::default()
    });
    assert!(!check(roles, webhook.clone()).await);
    let empty = with(CommandRequirements {
        role_ids: Some(Vec::<RoleId>::new().into()),
        ..Default::default()
    });
    assert!(check(empty, webhook).await);
}

// parity: Command.permissionCheck:uncached-channel
#[tokio::test]
async fn guild_requirements_without_cached_channel() {
    let b = bot().await;
    let msg = |author: u64| CommandMessage::new(b.uncached_channel_message(author, "!x"), "!");
    assert_eq!(msg(10).guild_id, Some(GuildId::new(100)));
    assert!(msg(10).channel().is_none());
    let with = |options: CommandOptions| echo("x", options);
    let check = |c: Command, m: CommandMessage| async move { c.permission_check(&m).await.unwrap() };
    // Still a guild message: dm_only fails, guild_only passes.
    assert!(check(echo("x", CommandOptions::default()), msg(11)).await);
    let dm_only = with(CommandOptions {
        dm_only: Some(true),
        ..Default::default()
    });
    assert!(!check(dm_only, msg(10)).await);
    let guild_only = with(CommandOptions {
        guild_only: Some(true),
        ..Default::default()
    });
    assert!(check(guild_only, msg(10)).await);
    // Permissions cannot be computed without the channel: refused, even for alice, who has them in
    // channel 200 (Eris skips the check and lets anyone in).
    let perms = with(CommandOptions {
        requirements: Some(CommandRequirements {
            permissions: Some(IndexMap::from([("sendMessages".to_string(), true)]).into()),
            ..Default::default()
        }),
        ..Default::default()
    });
    assert!(check(perms.clone(), b.command_message(10, "!x")).await);
    assert!(!check(perms, msg(10)).await);
    // The message has no member without its channel (as in Eris), so its roles are unknown and a
    // role requirement fails too.
    assert!(msg(10).member.is_none());
    let roles = with(CommandOptions {
        requirements: Some(CommandRequirements {
            role_ids: Some(vec![RoleId::new(120)].into()),
            ..Default::default()
        }),
        ..Default::default()
    });
    assert!(check(roles.clone(), b.command_message(10, "!x")).await);
    assert!(!check(roles, msg(10)).await);
    let names = with(CommandOptions {
        requirements: Some(CommandRequirements {
            role_names: Some(vec!["Admins".to_string()].into()),
            ..Default::default()
        }),
        ..Default::default()
    });
    assert!(!check(names, msg(10)).await);
}

/// A command whose hooks log their calls, answering with its arguments.
fn logged(log: &Arc<Mutex<Vec<String>>>, options: CommandOptions) -> Command {
    let (l1, l2) = (log.clone(), log.clone());
    let mut hooks = options.hooks.clone().unwrap_or_default();
    if hooks.post_check.is_none() {
        hooks = hooks.post_check(move |_m, args, passed| {
            let l = l1.clone();
            async move {
                l.lock().unwrap().push(format!("postCheck {} {passed}", args.join(",")));
                Ok(None)
            }
        });
    }
    let l3 = log.clone();
    let hooks = hooks.post_execution(move |_m, _a, ok| {
        l2.lock().unwrap().push(format!("postExecution {ok}"));
        Ok(())
    });
    Command::new(
        "cmd",
        CommandGenerator::function(move |_msg, args| {
            let l = l3.clone();
            async move {
                l.lock().unwrap().push(format!("run {}", args.join(",")));
                Ok(Some(args.join(",").into()))
            }
        }),
        CommandOptions {
            hooks: Some(hooks),
            ..options
        },
    )
    .unwrap()
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn deletes(requests: &[crate::test_util::RecordedRequest]) -> usize {
    requests
        .iter()
        .filter(|r| r.method == "DELETE" && r.route() == "/api/v10/channels/200/messages/900")
        .count()
}

// parity: Command.process:pre-command, Command.process:run, Command.process:no-args-run, Command.process:should-delete
#[tokio::test]
async fn process_runs_the_command() {
    let b = bot().await;
    let calls = log();
    let l = calls.clone();
    let c = logged(
        &calls,
        CommandOptions {
            delete_command: Some(true),
            hooks: Some(Hooks::default().pre_command(move |_m, args| {
                let l = l.clone();
                async move {
                    l.lock().unwrap().push(format!("preCommand {}", args.join(",")));
                    Ok(Some(HookOverride {
                        msg: None,
                        args: Some(vec!["x".into(), "y".into()]),
                    }))
                }
            })),
            ..Default::default()
        },
    );
    let response = c.process(args(&["a"]), b.command_message(10, "!cmd a")).await.unwrap();
    assert_eq!(text(response), "x,y");
    assert_eq!(
        entries(&calls),
        vec!["preCommand a", "postCheck x,y true", "run x,y", "postExecution true"]
    );
    // The bot may manage messages in channel 200, so the message is deleted.
    assert_eq!(deletes(&requests(&b.server, 1).await), 1);

    // Without arguments the command runs too (and the message is deleted).
    let c = logged(
        &log(),
        CommandOptions {
            delete_command: Some(true),
            ..Default::default()
        },
    );
    assert_eq!(
        text(c.process(vec![], b.command_message(10, "!cmd")).await.unwrap()),
        ""
    );
    assert_eq!(deletes(&requests(&b.server, 2).await), 2);

    // In a direct message nothing is deleted.
    let c = logged(
        &log(),
        CommandOptions {
            delete_command: Some(true),
            ..Default::default()
        },
    );
    let dm = CommandMessage::new(b.dm_message("!cmd"), "!");
    assert_eq!(text(c.process(args(&["a"]), dm).await.unwrap()), "a");
    pause().await;
    assert_eq!(b.server.requests().len(), 2);
}

// parity: Command.process:cooldown
#[tokio::test]
async fn process_cooldown() {
    let b = bot().await;
    let calls = log();
    let c = logged(
        &calls,
        CommandOptions {
            cooldown: Some(60_000),
            cooldown_returns: Some(1),
            cooldown_message: Some(CommandReply::function(|m| async move {
                Ok(Some(format!("wait {}", m.author.as_ref().unwrap().username).into()))
            })),
            delete_command: Some(true),
            ..Default::default()
        },
    );
    for _ in 0..3 {
        c.process(args(&["a"]), b.command_message(10, "!cmd a")).await.unwrap();
    }
    // First use runs; the second sends the message (1 attempt <= 1); the third does not.
    let r = requests(&b.server, 2).await;
    assert_eq!(sent_contents(&r), vec!["wait alice"]);
    // The message is deleted only by the first, successful, use.
    assert_eq!(deletes(&r), 1);
    assert_eq!(
        entries(&calls),
        vec![
            "postCheck a true",
            "run a",
            "postExecution true",
            "postCheck a true",
            "postCheck a true"
        ]
    );
}

#[tokio::test]
async fn the_cooldown_message_needs_an_attempt_count() {
    // Eris compares cooldownAmounts[author] <= cooldownReturns: undefined, so false, for an author
    // that postCheck swapped in without a count of their own.
    let b = bot().await;
    let calls = log();
    let swapped = b.command_message(11, "!cmd a");
    let calls_seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // The second use is refused by the cooldown, and its postCheck (with `true`, as Eris passes
    // it there) swaps in bob's message.
    let hooks = Hooks::default().post_check(move |_msg, _args, _passed| {
        let swapped = swapped.clone();
        let later = calls_seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0;
        async move {
            Ok(later.then(|| HookOverride {
                msg: Some(swapped),
                args: None,
            }))
        }
    });
    let c = logged(
        &calls,
        CommandOptions {
            cooldown: Some(60_000),
            cooldown_returns: Some(1),
            cooldown_message: Some("wait".into()),
            hooks: Some(hooks),
            ..Default::default()
        },
    );
    for _ in 0..2 {
        c.process(args(&["a"]), b.command_message(10, "!cmd a")).await.unwrap();
    }
    pause().await;
    assert!(sent_contents(&b.server.requests()).is_empty());
}

// parity: Command.process:permission
#[tokio::test]
async fn process_permission() {
    let b = bot().await;
    let calls = log();
    let c = logged(
        &calls,
        CommandOptions {
            delete_command: Some(true),
            requirements: Some(CommandRequirements {
                user_ids: Some(vec![UserId::new(10)].into()),
                ..Default::default()
            }),
            permission_message: Some("Not for you".into()),
            ..Default::default()
        },
    );
    assert!(
        c.process(args(&["a"]), b.command_message(11, "!cmd a"))
            .await
            .unwrap()
            .is_none()
    );
    let r = requests(&b.server, 2).await;
    assert_eq!(sent_contents(&r), vec!["Not for you"]);
    assert_eq!(deletes(&r), 1);
    assert_eq!(entries(&calls), vec!["postCheck a false"]);
}

// parity: Command.process:no-args-required
#[tokio::test]
async fn process_missing_arguments() {
    let b = bot().await;
    let parent = echo("parent", CommandOptions::default());
    let calls = log();
    let l = calls.clone();
    let sub = parent
        .register_subcommand(
            "sub",
            "x".into(),
            CommandOptions {
                args_required: Some(true),
                delete_command: Some(true),
                invalid_usage_message: Some("Use %prefix%%label% <x> (%prefix%)".into()),
                hooks: Some(Hooks::default().post_check(move |_m, _a, passed| {
                    let l = l.clone();
                    async move {
                        l.lock().unwrap().push(format!("postCheck {passed}"));
                        Ok(None)
                    }
                })),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        sub.process(vec![], b.command_message(10, "!parent sub"))
            .await
            .unwrap()
            .is_none()
    );
    let r = requests(&b.server, 2).await;
    assert_eq!(sent_contents(&r), vec!["Use !parent sub <x> (!)"]);
    assert_eq!(deletes(&r), 1);
    assert_eq!(entries(&calls), vec!["postCheck true"]);

    // Content objects have their content filled too.
    let c = echo(
        "cmd",
        CommandOptions {
            args_required: Some(true),
            invalid_usage_message: Some(CommandReply::function(|_m| async {
                Ok(Some(
                    AdvancedMessageContent {
                        content: Some("%label%!".into()),
                        tts: Some(true),
                        ..Default::default()
                    }
                    .into(),
                ))
            })),
            ..Default::default()
        },
    );
    c.process(vec![], b.command_message(10, "!cmd")).await.unwrap();
    let r = requests(&b.server, 3).await;
    assert_eq!(r[2].json()["content"], "cmd!");
    assert_eq!(r[2].json()["tts"], true);
}

// parity: Command.process:subcommand, Command.process:dangling-alias, Command.process:prototype-names
#[tokio::test]
async fn process_subcommands() {
    let b = bot().await;
    let parent = echo("parent", CommandOptions::default());
    let sub = parent
        .register_subcommand(
            "Sub",
            CommandGenerator::function(|m, args| async move {
                Ok(Some(
                    format!("sub {} {}", m.command().unwrap().label(), args.join(",")).into(),
                ))
            }),
            CommandOptions {
                aliases: Some(vec!["s".into()]),
                case_insensitive: Some(true),
                requirements: Some(CommandRequirements {
                    user_ids: Some(vec![UserId::new(10)].into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(sub.label(), "sub");
    let run = |words: &[&str], author: u64| {
        let msg = b.command_message(author, "!parent");
        msg.set_command(Some(parent.clone()));
        let p = parent.clone();
        let a = args(words);
        async move {
            let r = p.process(a, msg.clone()).await.unwrap();
            (r.map(|r| text(Some(r))), msg.command().unwrap().label().to_string())
        }
    };
    // By label, by lowercase label (case-insensitive), by alias: the subcommand becomes the
    // message's command and gets the remaining arguments.
    assert_eq!(run(&["sub", "a"], 10).await, (Some("sub sub a".into()), "sub".into()));
    assert_eq!(
        run(&["SUB", "a", "b"], 10).await,
        (Some("sub sub a,b".into()), "sub".into())
    );
    assert_eq!(run(&["s"], 10).await, (Some("sub sub ".into()), "sub".into()));
    // The subcommand's own checks apply.
    assert_eq!(run(&["sub", "a"], 11).await, (None, "sub".into()));
    // Another word runs the parent with every argument.
    assert_eq!(
        run(&["other", "a"], 11).await,
        (Some("other,a".into()), "parent".into())
    );
    // Words of JavaScript's Object.prototype are words like the others (Eris fails on them).
    assert_eq!(
        run(&["toString", "a"], 11).await,
        (Some("toString,a".into()), "parent".into())
    );
    assert_eq!(
        run(&["__proto__"], 11).await,
        (Some("__proto__".into()), "parent".into())
    );

    // The parent's checks apply first.
    let strict = echo(
        "strict",
        CommandOptions {
            requirements: Some(CommandRequirements {
                user_ids: Some(vec![UserId::new(99)].into()),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    strict
        .register_subcommand("sub", "sub".into(), CommandOptions::default())
        .unwrap();
    assert!(
        strict
            .process(args(&["sub"]), b.command_message(10, "!strict sub"))
            .await
            .unwrap()
            .is_none()
    );

    // An alias of a removed subcommand finds nothing: the parent runs.
    parent.unregister_subcommand("sub");
    assert_eq!(parent.subcommand_aliases().get("s").map(String::as_str), Some("sub"));
    assert_eq!(run(&["s", "x"], 10).await, (Some("s,x".into()), "parent".into()));
}

// parity: Command.process:fire-and-forget
#[tokio::test]
async fn process_replies_are_not_awaited() {
    let mut b = bot().await;
    b.server.respond(MockResponse::json(
        403,
        &json!({ "code": 50013, "message": "Missing Permissions" }),
    ));
    let c = echo(
        "cmd",
        CommandOptions {
            requirements: Some(CommandRequirements {
                user_ids: Some(vec![UserId::new(10)].into()),
                ..Default::default()
            }),
            permission_message: Some("Not for you".into()),
            ..Default::default()
        },
    );
    // process returns at once; the failed reply is emitted as error.
    assert!(
        c.process(vec![], b.command_message(11, "!cmd"))
            .await
            .unwrap()
            .is_none()
    );
    requests(&b.server, 1).await;
    let errors = b.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("Missing Permissions"), "{errors:?}");
}

// parity: Command.registerSubcommand:spaces, Command.registerSubcommand:duplicate, Command.registerSubcommand:case-insensitive, Command.registerSubcommand:duplicate-lowercase, Command.registerSubcommand:aliases, Command.registerSubcommand:returns, Command.registerSubcommand:options-default
#[test]
fn register_subcommand() {
    let parent = echo("p", CommandOptions::default());
    assert_eq!(
        parent
            .register_subcommand("a b", "x".into(), CommandOptions::default())
            .unwrap_err()
            .to_string(),
        "Subcommand label may not have spaces"
    );
    let sub = parent
        .register_subcommand(
            "sub",
            "x".into(),
            CommandOptions {
                aliases: Some(vec!["s".into(), "S2".into()]),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(parent.subcommands().get("sub"), Some(&sub));
    assert_eq!(sub.aliases(), vec!["s", "S2"]);
    assert_eq!(
        parent.subcommand_aliases(),
        IndexMap::from([
            ("s".to_string(), "sub".to_string()),
            ("S2".to_string(), "sub".to_string())
        ])
    );
    assert_eq!(
        parent
            .register_subcommand("sub", "x".into(), CommandOptions::default())
            .unwrap_err()
            .to_string(),
        "You have already registered a subcommand for sub"
    );
    let ci = parent
        .register_subcommand(
            "Loud",
            "x".into(),
            CommandOptions {
                case_insensitive: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(ci.label(), "loud");
    assert!(parent.subcommands().contains_key("loud"));
    // Eris checks duplicates before lowercasing and would replace `sub`; the port refuses.
    assert_eq!(
        parent
            .register_subcommand(
                "SUB",
                "x".into(),
                CommandOptions {
                    case_insensitive: Some(true),
                    ..Default::default()
                },
            )
            .unwrap_err()
            .to_string(),
        "You have already registered a subcommand for sub"
    );
    // Default options: none.
    let plain = parent
        .register_subcommand("plain", "x".into(), CommandOptions::default())
        .unwrap();
    assert_eq!(plain.description(), "No description");
}

// parity: Command.registerSubcommand:defaults
#[test]
fn register_subcommand_defaults() {
    let parent = echo(
        "p",
        CommandOptions {
            default_subcommand_options: Some(Box::new(CommandOptions {
                description: Some("D".into()),
                cooldown: Some(5),
                hidden: Some(true),
                ..Default::default()
            })),
            ..Default::default()
        },
    );
    let sub = parent
        .register_subcommand(
            "sub",
            "x".into(),
            CommandOptions {
                description: Some("own".into()),
                default_subcommand_options: Some(Box::new(CommandOptions {
                    hidden: Some(false),
                    cooldown: Some(9),
                    usage: Some("u".into()),
                    ..Default::default()
                })),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(sub.description(), "own");
    assert_eq!(sub.cooldown(), 5);
    assert!(sub.hidden());
    // The copied defaults replace the caller's subcommand defaults for those keys.
    assert_eq!(
        sub.default_subcommand_options().to_json(),
        json!({ "cooldown": 5, "hidden": true, "usage": "u" })
    );
}

// parity: Command.registerSubcommandAlias:missing, Command.registerSubcommandAlias:duplicate, Command.registerSubcommandAlias:register, Command.registerSubcommandAlias:label-shadowing
#[tokio::test]
async fn register_subcommand_alias() {
    let parent = echo("p", CommandOptions::default());
    let a = parent
        .register_subcommand("a", "A".into(), CommandOptions::default())
        .unwrap();
    parent
        .register_subcommand("b", "B".into(), CommandOptions::default())
        .unwrap();
    assert_eq!(
        parent.register_subcommand_alias("x", "zzz").unwrap_err().to_string(),
        "No subcommand registered for zzz"
    );
    parent.register_subcommand_alias("first", "a").unwrap();
    assert_eq!(a.aliases(), vec!["first"]);
    assert_eq!(parent.subcommand_aliases().get("first").map(String::as_str), Some("a"));
    // Eris names the label, not the alias.
    assert_eq!(
        parent.register_subcommand_alias("first", "b").unwrap_err().to_string(),
        "Alias b already registered"
    );
    // An alias equal to another subcommand's label wins.
    parent.register_subcommand_alias("b", "a").unwrap();
    assert_eq!(text(parent.process(args(&["b"]), bare(10)).await.unwrap()), "A");
}

// parity: Command.unregisterSubcommand:alias, Command.unregisterSubcommand:subcommand, Command.unregisterSubcommand:alias-of-removed-subcommand
#[test]
fn unregister_subcommand() {
    let parent = echo("p", CommandOptions::default());
    let a = parent
        .register_subcommand(
            "a",
            "A".into(),
            CommandOptions {
                aliases: Some(vec!["x".into(), "y".into()]),
                ..Default::default()
            },
        )
        .unwrap();
    parent.unregister_subcommand("x");
    assert_eq!(a.aliases(), vec!["y"]);
    assert!(!parent.subcommand_aliases().contains_key("x"));
    parent.unregister_subcommand("a");
    assert!(parent.subcommands().is_empty());
    assert_eq!(parent.subcommand_aliases().get("y").map(String::as_str), Some("a"));
    // Eris throws a TypeError here; the mapping goes.
    parent.unregister_subcommand("y");
    assert!(parent.subcommand_aliases().is_empty());
    // An unknown label changes nothing.
    parent.unregister_subcommand("nothing");
}

// parity: Command.toString:format
#[test]
fn display() {
    assert_eq!(echo("ping", CommandOptions::default()).to_string(), "[Command ping]");
}

// parity: Command.toJSON:props
#[test]
fn to_json() {
    let parent = echo(
        "p",
        CommandOptions {
            cooldown_message: Some("wait".into()),
            hooks: Some(Hooks::default().post_command(|_, _, _| Ok(()))),
            reaction_buttons: Some(vec![CommandReactionButtonsOptions::cancel("❌")]),
            ..Default::default()
        },
    );
    parent
        .register_subcommand("s", "x".into(), CommandOptions::default())
        .unwrap();
    let json = parent.to_json();
    assert_eq!(
        json.as_object().unwrap().keys().cloned().collect::<HashSet<_>>(),
        [
            "aliases",
            "argsRequired",
            "caseInsensitive",
            "cooldown",
            "cooldownExclusions",
            "cooldownMessage",
            "cooldownReturns",
            "defaultSubcommandOptions",
            "deleteCommand",
            "description",
            "dmOnly",
            "errorMessage",
            "fullDescription",
            "guildOnly",
            "hidden",
            "hooks",
            "invalidUsageMessage",
            "label",
            "permissionMessage",
            "reactionButtons",
            "reactionButtonTimeout",
            "requirements",
            "restartCooldown",
            "subcommands",
            "subcommandAliases",
            "usage",
        ]
        .into_iter()
        .map(String::from)
        .collect()
    );
    assert_eq!(json["cooldownMessage"], "wait");
    assert_eq!(json["invalidUsageMessage"], false);
    assert_eq!(json["errorMessage"], "");
    // Functions are left out, as JSON.stringify skips them: no execute, an empty hooks object.
    assert!(json.get("execute").is_none());
    assert_eq!(json["hooks"], json!({}));
    assert_eq!(json["reactionButtons"], json!([{ "emoji": "❌", "type": "cancel" }]));
    assert_eq!(json["requirements"], json!({ "permissions": {}, "userIDs": [] }));
    assert_eq!(
        json["cooldownExclusions"],
        json!({ "channelIDs": [], "guildIDs": [], "userIDs": [] })
    );
    // A subcommand names its parent by label.
    assert_eq!(json["subcommands"]["s"]["parentCommand"], "p");
    assert_eq!(json["subcommands"]["s"]["label"], "s");
    // A function reply is left out too, where an unset one has Eris's default.
    let functions = echo(
        "f",
        CommandOptions {
            cooldown_message: Some(CommandReply::function(|_| async { Ok(None) })),
            ..Default::default()
        },
    );
    let json = functions.to_json();
    assert!(json.get("cooldownMessage").is_none());
    assert_eq!(json["permissionMessage"], false);
}

#[tokio::test]
async fn the_response_starts_before_the_post_execution_hook_and_survives_its_failure() {
    let events = log();
    let (gen_log, hook_log) = (Arc::clone(&events), Arc::clone(&events));
    let c = Command::new(
        "x",
        CommandGenerator::function(move |_msg, _args| {
            let gen_log = Arc::clone(&gen_log);
            async move {
                gen_log.lock().unwrap().push("start".into());
                tokio::task::yield_now().await;
                gen_log.lock().unwrap().push("end".into());
                Ok(Some("done".into()))
            }
        }),
        CommandOptions {
            hooks: Some(Hooks {
                post_execution: Some(Arc::new(move |_msg, _args, _passed| {
                    hook_log.lock().unwrap().push("hook".into());
                    Err(crate::error::Error::Invalid("hook failed".into()))
                })),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .unwrap();
    // Eris calls the generator (which runs up to its first await), then the hook; the hook's
    // error rejects executeCommand, but the generator's promise keeps running to its end.
    let err = c.execute_command(bare(1), vec![]).await.unwrap_err();
    assert_eq!(err.to_string(), "hook failed");
    assert_eq!(entries(&events), vec!["start", "hook", "end"]);
}

#[test]
fn subcommands_are_listed_in_javascript_key_order() {
    // Eris keeps subcommands in a plain object: integer labels first, ascending.
    let c = echo("x", CommandOptions::default());
    for label in ["10", "b", "2", "a", "1"] {
        c.register_subcommand(label, "y".into(), CommandOptions::default())
            .unwrap();
    }
    assert_eq!(
        c.subcommands().keys().cloned().collect::<Vec<_>>(),
        vec!["1", "2", "10", "b", "a"]
    );
}

#[tokio::test]
async fn an_ended_cooldown_leaves_nothing_behind() {
    let c = echo(
        "x",
        CommandOptions {
            cooldown: Some(20),
            ..Default::default()
        },
    );
    assert!(c.cooldown_check(&bare(1)));
    assert_eq!(c.timer_numbers(), 1);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(c.users_on_cooldown().is_empty());
    assert_eq!(c.timer_numbers(), 0, "the timer number goes with the user");
}
