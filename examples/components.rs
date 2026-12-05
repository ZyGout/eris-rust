//! Sends a button with `!button` and select menus with `!select`, and answers their
//! interactions (Eris's `examples/components.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example components
//! ```
//!
//! `MESSAGE_CONTENT` is privileged: turn on "Message Content Intent" on your application's Bot
//! page first.

use eris_rust::client::rest::{AdvancedMessageContent, InteractionContent};
use eris_rust::constants::{ButtonStyle, ChannelType, Intents, MessageFlags};
use eris_rust::events::Event;
use eris_rust::structures::interaction::Interaction;
use eris_rust::structures::message::Message;
use eris_rust::types::component::{ActionRow, Button, Component, SelectDefaultValue, SelectMenu, StringSelectOption};
use eris_rust::{Client, ClientOptions};

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN to your bot's token");
    let client = Client::new(
        format!("Bot {token}"),
        ClientOptions {
            intents: (Intents::GUILD_MESSAGES | Intents::MESSAGE_CONTENT).into(),
            ..ClientOptions::default()
        },
    )?;
    let mut events = client.subscribe();
    client.connect().await?;

    while let Some(event) = events.recv().await {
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
        Event::Ready => println!("Ready!"),
        Event::Error { error, .. } => eprintln!("{error}"),
        Event::MessageCreate { message } => match message.content.as_str() {
            "!button" => send_button(client, message).await?,
            "!select" => send_selects(client, message).await?,
            _ => {}
        },
        Event::InteractionCreate { interaction } => {
            if let Interaction::Component(component) = &**interaction {
                // Only the user who clicked sees the answer.
                let answer = InteractionContent {
                    content: Some("Interaction Received".into()),
                    flags: Some(MessageFlags::EPHEMERAL),
                    ..InteractionContent::default()
                };
                component.create_message(answer, None).await?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Up to 5 action rows, and 5 buttons per row.
async fn send_button(client: &Client, message: &Message) -> eris_rust::Result<()> {
    let button = Button {
        disabled: Some(false), // The default
        ..Button::interaction(ButtonStyle::Primary, "click_one", "Click me!")
    };
    let content = AdvancedMessageContent {
        content: Some("Button Example".into()),
        components: Some(vec![ActionRow::new([button]).into()]),
        ..AdvancedMessageContent::default()
    };
    client.create_message(message.channel_id, content, None).await?;
    Ok(())
}

/// One select menu per action row.
async fn send_selects(client: &Client, message: &Message) -> eris_rust::Result<()> {
    let options = vec![
        StringSelectOption {
            label: "Option 1".into(),
            value: "option_1".into(),
            description: Some("[Insert description here]".into()),
            ..StringSelectOption::default()
        },
        StringSelectOption {
            label: "Option 2".into(),
            value: "option_2".into(),
            description: Some("This is only here to show off picking one".into()),
            ..StringSelectOption::default()
        },
    ];
    let strings = Component::StringSelect(SelectMenu {
        custom_id: "select_one".into(),
        placeholder: Some("Select an option".into()),
        options: Some(options),
        min_values: Some(1),
        max_values: Some(1),
        disabled: Some(false), // Whether the select menu is disabled (false by default)
        ..SelectMenu::default()
    });
    let channels = Component::ChannelSelect(SelectMenu {
        custom_id: "select_two".into(),
        channel_types: Some(vec![ChannelType::GuildText, ChannelType::GuildVoice]),
        placeholder: Some("Select a channel".into()),
        // Preselects the channel the command was sent in.
        default_values: Some(vec![SelectDefaultValue {
            id: message.channel_id.into(),
            kind: "channel".into(),
        }]),
        min_values: Some(1),
        max_values: Some(1),
        disabled: Some(false),
        ..SelectMenu::default()
    });
    let content = AdvancedMessageContent {
        content: Some("Select Menu Example".into()),
        components: Some(vec![
            ActionRow::new([strings]).into(),
            ActionRow::new([channels]).into(),
        ]),
        ..AdvancedMessageContent::default()
    };
    client.create_message(message.channel_id, content, None).await?;
    Ok(())
}
