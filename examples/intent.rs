//! Picks the gateway intents and shows what they change (Eris's `examples/intent.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example intent
//! ```

use eris_rust::constants::Intents;
use eris_rust::events::{Event, PossiblyUncached};
use eris_rust::{Client, ClientOptions};

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN to your bot's token");
    let client = Client::new(
        format!("Bot {token}"),
        ClientOptions {
            // MESSAGE_CONTENT is privileged: turn on "Message Content Intent" on your
            // application's Bot page first. Without it, message content is empty.
            intents: (Intents::GUILDS | Intents::GUILD_MESSAGES | Intents::MESSAGE_CONTENT).into(),
            ..ClientOptions::default()
        },
    )?;
    let mut events = client.subscribe();
    client.connect().await?;

    while let Some(event) = events.recv().await {
        match &*event {
            Event::Ready => println!("Ready!"),
            Event::Error { error, .. } => eprintln!("{error}"),
            // When the client joins a new guild
            Event::GuildCreate { guild } => println!("New guild: {}", guild.name),
            // When a message is created
            Event::MessageCreate { message } => match message.clean_content() {
                Ok(text) => println!("New message: {text}"),
                Err(err) => eprintln!("{err}"),
            },
            // This event never comes: the client did not ask for the GUILD_MESSAGE_TYPING
            // intent.
            Event::TypingStart {
                channel: PossiblyUncached::Cached(channel),
                user: PossiblyUncached::Cached(user),
                ..
            } => {
                println!("{} is typing in {}", user.username, channel.name().unwrap_or("a DM"));
            }
            _ => {}
        }
    }
    Ok(())
}
