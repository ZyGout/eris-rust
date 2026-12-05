//! Answers `!ping` with `Pong!` and `!pong` with `Ping!` (Eris's `examples/pingpong.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example pingpong
//! ```
//!
//! `MESSAGE_CONTENT` is privileged: turn on "Message Content Intent" on your application's Bot
//! page first.

use eris_rust::constants::Intents;
use eris_rust::events::Event;
use eris_rust::{Client, ClientOptions};

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN to your bot's token");
    let client = Client::new(
        format!("Bot {token}"),
        ClientOptions {
            intents: (Intents::GUILDS | Intents::GUILD_MESSAGES | Intents::DIRECT_MESSAGES | Intents::MESSAGE_CONTENT)
                .into(),
            ..ClientOptions::default()
        },
    )?;

    // Subscribe before connecting, so no event is missed.
    let mut events = client.subscribe();
    client.connect().await?; // Get the bot to connect to Discord

    while let Some(event) = events.recv().await {
        // Each event in its own task: a slow answer does not hold the next events back. Unlike
        // Eris's listeners, which start in order on one thread, two quick commands may be
        // answered out of order.
        let client = client.clone();
        tokio::spawn(async move {
            if let Err(err) = handle(&client, &event).await {
                eprintln!("{err}");
            }
        });
    }
    Ok(())
}

async fn handle(client: &Client, event: &Event) -> eris_rust::Result<()> {
    match event {
        Event::Ready => println!("Ready!"),                 // When the bot is ready
        Event::Error { error, .. } => eprintln!("{error}"), // or your preferred logger
        Event::MessageCreate { message } => match message.content.as_str() {
            // Send a message in the same channel with "Pong!"
            "!ping" => {
                client.create_message(message.channel_id, "Pong!", None).await?;
            }
            // Otherwise, if the message is "!pong", respond with "Ping!"
            "!pong" => {
                client.create_message(message.channel_id, "Ping!", None).await?;
            }
            _ => {}
        },
        _ => {}
    }
    Ok(())
}
