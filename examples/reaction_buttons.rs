//! A command whose answer has reaction buttons: one reverses it, one picks another answer, one
//! stops listening (Eris's `examples/reactionButtons.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example reaction_buttons --features command
//! ```
//!
//! Commands are read from the message content. `MESSAGE_CONTENT` is privileged: turn on "Message
//! Content Intent" on your application's Bot page first.

use eris_rust::command::{
    CommandClientOptions, CommandOptions, CommandReactionButtonsOptions, ReactionButtonsGenerator,
    ReactionButtonsGeneratorItem,
};
use eris_rust::constants::Intents;
use eris_rust::events::Event;
use eris_rust::{ClientOptions, CommandClient};

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN to your bot's token");
    let bot = CommandClient::new(
        format!("Bot {token}"),
        ClientOptions {
            intents: (Intents::GUILDS
                | Intents::GUILD_MESSAGES
                | Intents::GUILD_MESSAGE_REACTIONS
                | Intents::DIRECT_MESSAGES
                | Intents::DIRECT_MESSAGE_REACTIONS
                | Intents::MESSAGE_CONTENT)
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

    let variations = ["Pang!", "Peng!", "Ping!", "Pong!", "Pung!"]
        .map(|text| ReactionButtonsGeneratorItem::Text(text.into()))
        .to_vec();
    bot.register_command(
        "ping",
        "Pong!".into(),
        CommandOptions {
            description: Some("Pong!".into()),
            full_description: Some(
                "This command could be used to check if the bot is up. Or entertainment when you're bored.".into(),
            ),
            reaction_buttons: Some(vec![
                // Reverse the message content
                CommandReactionButtonsOptions::edit(
                    "⬅",
                    ReactionButtonsGenerator::function(|msg, _args, _user| async move {
                        Ok(Some(msg.content.chars().rev().collect::<String>().into()))
                    }),
                ),
                // Pick a new pong variation
                CommandReactionButtonsOptions::edit("🔁", ReactionButtonsGenerator::List(variations)),
                // Stop listening for reactions
                CommandReactionButtonsOptions::cancel("⏹"),
            ]),
            reaction_button_timeout: Some(30_000), // After 30 seconds, the buttons stop working
            ..CommandOptions::default()
        },
    )?;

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
