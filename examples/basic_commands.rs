//! Prefix commands with the command framework: a fixed answer, a random one, a function, a
//! subcommand and aliases (Eris's `examples/basicCommands.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example basic_commands --features command
//! ```
//!
//! Commands are read from the message content. `MESSAGE_CONTENT` is privileged: turn on "Message
//! Content Intent" on your application's Bot page first.

use eris_rust::command::{CommandClientOptions, CommandGenerator, CommandOptions};
use eris_rust::constants::Intents;
use eris_rust::events::Event;
use eris_rust::{ClientOptions, CommandClient};

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN to your bot's token");
    let bot = CommandClient::new(
        format!("Bot {token}"),
        ClientOptions {
            intents: (Intents::GUILDS | Intents::GUILD_MESSAGES | Intents::DIRECT_MESSAGES | Intents::MESSAGE_CONTENT)
                .into(),
            ..ClientOptions::default()
        },
        CommandClientOptions {
            description: "A test bot made with eris-rust".into(),
            owner: "somebody".into(),
            prefix: "!".into(),
            ..CommandClientOptions::default()
        },
    )?;

    bot.register_command_alias("halp", "help")?; // Alias !halp to !help

    // Responds with "Pong!" when someone says "!ping"
    bot.register_command(
        "ping",
        "Pong!".into(),
        CommandOptions {
            description: Some("Pong!".into()),
            full_description: Some(
                "This command could be used to check if the bot is up. Or entertainment when you're bored.".into(),
            ),
            ..CommandOptions::default()
        },
    )?;

    // Responds with a random version of "Ping!" when someone says "!pong"
    bot.register_command(
        "pong",
        vec!["Pang!", "Peng!", "Ping!", "Pung!"].into(),
        CommandOptions {
            description: Some("Ping!".into()),
            full_description: Some(
                "This command could also be used to check if the bot is up. Or entertainment when you're bored.".into(),
            ),
            ..CommandOptions::default()
        },
    )?;

    // Says whatever is after the command label
    let echo = bot.register_command(
        "echo",
        CommandGenerator::function(|_msg, args| async move {
            if args.is_empty() {
                // The user just typed "!echo"
                return Ok(Some("Invalid input".into()));
            }
            Ok(Some(args.join(" ").into()))
        }),
        CommandOptions {
            description: Some("Make the bot say something".into()),
            full_description: Some("The bot will echo whatever is after the command label.".into()),
            usage: Some("<text>".into()),
            ..CommandOptions::default()
        },
    )?;

    // A subcommand: "!echo reverse <text>"
    echo.register_subcommand(
        "reverse",
        CommandGenerator::function(|_msg, args| async move {
            if args.is_empty() {
                return Ok(Some("Invalid input".into()));
            }
            Ok(Some(args.join(" ").chars().rev().collect::<String>().into()))
        }),
        CommandOptions {
            description: Some("Make the bot say something in reverse".into()),
            full_description: Some("The bot will echo, in reverse, whatever is after the command label.".into()),
            usage: Some("<text>".into()),
            ..CommandOptions::default()
        },
    )?;
    echo.register_subcommand_alias("backwards", "reverse")?; // Alias "!echo backwards" to "!echo reverse"

    let mut events = bot.subscribe();
    bot.connect().await?;
    while let Some(event) = events.recv().await {
        match &*event {
            Event::Ready => println!("Ready!"),
            Event::Error { error, .. } => eprintln!("{error}"),
            _ => {}
        }
    }
    Ok(())
}
