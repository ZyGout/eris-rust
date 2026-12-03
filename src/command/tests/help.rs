//! The default `help` command.

use super::{bot_with, requests, sent_contents};
use crate::client::rest::MessageContent;
use crate::command::{CommandClientOptions, CommandOptions, CommandReply, CommandRequirements};
use crate::events::Event;
use crate::id::UserId;

fn options() -> CommandClientOptions {
    CommandClientOptions {
        prefix: "!".into(),
        ..CommandClientOptions::default()
    }
}

/// Only alice (user 10) may use it.
fn alice_only() -> Option<CommandRequirements> {
    Some(CommandRequirements {
        user_ids: Some(vec![UserId::new(10)].into()),
        ..Default::default()
    })
}

// parity: CommandClient.constructor:help
#[tokio::test]
async fn help_is_registered() {
    let b = bot_with(options()).await;
    let help = &b.cc.commands()["help"];
    assert_eq!(help.description(), "This help text");
    assert_eq!(
        help.full_description(),
        "This command is used to view information of different bot commands, including this one."
    );
    // Registered before the invalid usage default, which the other commands get.
    assert!(help.invalid_usage_message().is_none());
    let invalid = b.cc.command_options().default_command_options.invalid_usage_message;
    assert!(matches!(
        invalid,
        Some(CommandReply::Content(MessageContent::Text(t))) if t == "Invalid usage. Do `%prefix%help %label%` to view proper usage."
    ));
    let other =
        b.cc.register_command(
            "need",
            "x".into(),
            CommandOptions {
                args_required: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(other.invalid_usage_message().is_some());
    b.say(10, "!need").await;
    let r = requests(&b.server, 1).await;
    assert_eq!(
        sent_contents(&r),
        vec!["Invalid usage. Do `!help need` to view proper usage."]
    );
}

// parity: CommandClient.constructor:help-list
#[tokio::test]
async fn help_lists_the_commands() {
    let b = bot_with(CommandClientOptions {
        owner: "Zy".into(),
        ..options()
    })
    .await;
    b.client().emit(Event::ShardPreReady { shard_id: 0 });
    super::pause().await;
    b.cc.register_command(
        "ping",
        "pong".into(),
        CommandOptions {
            description: Some("Pings".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.cc.register_command(
        "secret",
        "x".into(),
        CommandOptions {
            hidden: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    b.cc.register_command(
        "mine",
        "x".into(),
        CommandOptions {
            requirements: alice_only(),
            ..Default::default()
        },
    )
    .unwrap();
    b.say(11, "!help").await;
    b.say(10, "!help").await;
    let r = requests(&b.server, 2).await;
    let texts = sent_contents(&r);
    let bob = "**erisbot** - An Eris-based Discord bot\nby Zy\n\n**Commands:**\n  **!help** - This help text\n  **!ping** - Pings\n\nType !help <command> for more info on a command.";
    let alice = "**erisbot** - An Eris-based Discord bot\nby Zy\n\n**Commands:**\n  **!help** - This help text\n  **!ping** - Pings\n  **!mine** - No description\n\nType !help <command> for more info on a command.";
    assert_eq!(texts, vec![bob, alice]);

    // Without owner, no "by" line.
    let b = bot_with(CommandClientOptions {
        owner: String::new(),
        name: Some("Bot".into()),
        description: "Does things".into(),
        ..options()
    })
    .await;
    b.say(10, "!help").await;
    let r = requests(&b.server, 1).await;
    assert_eq!(
        sent_contents(&r),
        vec![
            "Bot - Does things\n\n**Commands:**\n  **!help** - This help text\n\nType !help <command> for more info on a command."
        ]
    );
}

// parity: CommandClient.constructor:help-command, CommandClient.constructor:help-command-text, CommandClient.constructor:help-lookup-exact, CommandClient.constructor:help-subcommands-hidden
#[tokio::test]
async fn help_for_one_command() {
    let b = bot_with(options()).await;
    let tool =
        b.cc.register_command(
            "tool",
            "x".into(),
            CommandOptions {
                aliases: Some(vec!["t".into(), "tl".into()]),
                usage: Some("<thing>".into()),
                full_description: Some("Uses a tool.".into()),
                case_insensitive: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    let fix = tool
        .register_subcommand(
            "fix",
            "x".into(),
            CommandOptions {
                description: Some("Fixes".into()),
                aliases: Some(vec!["f".into()]),
                ..Default::default()
            },
        )
        .unwrap();
    tool.register_subcommand(
        "hide",
        "x".into(),
        CommandOptions {
            description: Some("Hidden".into()),
            hidden: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    tool.register_subcommand(
        "mine",
        "x".into(),
        CommandOptions {
            requirements: alice_only(),
            ..Default::default()
        },
    )
    .unwrap();
    fix.register_subcommand("deep", "x".into(), CommandOptions::default())
        .unwrap();
    for text in [
        "!help t",
        "!help tool f",
        "!help tool nothing",
        "!help nothing",
        "!help TOOL",
    ] {
        b.say(11, text).await;
    }
    let texts = sent_contents(&b.server.requests());
    assert_eq!(
        texts,
        vec![
            // Hidden subcommands are listed; the ones the author may not use are not.
            "**!tool** <thing>\nUses a tool.\n\n**Aliases:** t, tl\n\n**Subcommands:**\n  **fix** - Fixes\n  **hide** - Hidden",
            "**!tool fix** \nNo full description\n\n**Aliases:** f\n\n**Subcommands:**\n  **deep** - No description",
            "Command not found",
            "Command not found",
            // No lowercase lookup, even for a case-insensitive command.
            "Command not found",
        ]
    );
}
