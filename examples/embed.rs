//! Answers `!embed` with an embed (Eris's `examples/embed.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example embed
//! ```
//!
//! `MESSAGE_CONTENT` is privileged: turn on "Message Content Intent" on your application's Bot
//! page first.

use eris_rust::client::rest::{
    AdvancedMessageContent, EmbedAuthorOptions, EmbedFieldOptions, EmbedFooterOptions, EmbedOptions,
};
use eris_rust::constants::Intents;
use eris_rust::events::Event;
use eris_rust::structures::message::Message;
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
    let mut events = client.subscribe();
    client.connect().await?;

    while let Some(event) = events.recv().await {
        match &*event {
            Event::Ready => println!("Ready!"),
            Event::Error { error, .. } => eprintln!("{error}"),
            Event::MessageCreate { message } if message.content == "!embed" => {
                let client = client.clone();
                let message = message.clone();
                tokio::spawn(async move {
                    if let Err(err) = send_embed(&client, &message).await {
                        eprintln!("{err}");
                    }
                });
            }
            _ => {}
        }
    }
    Ok(())
}

async fn send_embed(client: &Client, message: &Message) -> eris_rust::Result<()> {
    let author = message.author.as_ref().map(|user| EmbedAuthorOptions {
        name: user.username.clone(),
        icon_url: user.avatar_url().ok(),
        ..EmbedAuthorOptions::default()
    });
    let embed = EmbedOptions {
        title: Some("I'm an embed!".into()),
        description: Some("Here is some more info, with **awesome** formatting.\nPretty *neat*, huh?".into()),
        author,
        color: Some(0x008000), // Color, as a number
        fields: Some(vec![
            EmbedFieldOptions {
                name: "Some extra info.".into(),
                value: "Some extra value.".into(),
                inline: Some(true), // Whether several fields share a line
            },
            EmbedFieldOptions {
                name: "Some more extra info.".into(),
                value: "Another extra value.".into(),
                inline: Some(true),
            },
        ]),
        footer: Some(EmbedFooterOptions {
            text: "Created with eris-rust.".into(),
            ..EmbedFooterOptions::default()
        }),
        ..EmbedOptions::default()
    };
    let content = AdvancedMessageContent {
        embeds: Some(vec![embed]),
        ..AdvancedMessageContent::default()
    };
    client.create_message(message.channel_id, content, None).await?;
    Ok(())
}
