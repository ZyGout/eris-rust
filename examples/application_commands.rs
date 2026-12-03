//! Creates slash and context menu commands, then answers, edits and deletes them when they are
//! used (Eris's `examples/applicationCommands.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example application_commands
//! ```
//!
//! Use guild commands (`create_guild_command`) to test: they update at once, while global
//! commands can take up to an hour.

use eris_rust::constants::{ApplicationCommandOptionType, ApplicationCommandType, Intents};
use eris_rust::events::Event;
use eris_rust::structures::interaction::Interaction;
use eris_rust::types::application_command::{
    ApplicationCommandCreateOptions, ApplicationCommandEditOptions, ApplicationCommandOption,
    ApplicationCommandOptionChoice,
};
use eris_rust::{Client, ClientOptions};

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN to your bot's token");
    let client = Client::new(
        format!("Bot {token}"),
        ClientOptions {
            intents: Intents::empty().into(), // Interactions need no intent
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
        Event::Ready => {
            println!("Ready!");
            if client.get_commands(None).await?.is_empty() {
                create_commands(client).await?;
            }
        }
        Event::Error { error, .. } => eprintln!("{error}"),
        Event::InteractionCreate { interaction } => {
            if let Interaction::Command(command) = &**interaction {
                command.create_message("interaction received", None).await?;
                match command.data.name.as_str() {
                    "test_edit_command" => {
                        let edit = ApplicationCommandEditOptions {
                            name: Some("edited_test_command".into()),
                            description: Some("Test command that was edited by running test_edit_command".into()),
                            ..ApplicationCommandEditOptions::default()
                        };
                        client.edit_command(command.data.id, edit).await?;
                    }
                    "test_delete_command" => client.delete_command(command.data.id).await?,
                    _ => {}
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// One command at a time, to show each kind; `bulk_edit_commands` creates them all in one
/// request.
async fn create_commands(client: &Client) -> eris_rust::Result<()> {
    let mut animal =
        ApplicationCommandOption::new(ApplicationCommandOptionType::String, "animal", "The type of animal");
    animal.required = Some(true);
    animal.choices = Some(Some(vec![
        ApplicationCommandOptionChoice::new("Dog", "animal_dog"),
        ApplicationCommandOptionChoice::new("Cat", "animal_cat"),
        ApplicationCommandOptionChoice::new("Penguin", "animal_penguin"),
    ]));
    let only_smol = ApplicationCommandOption::new(
        ApplicationCommandOptionType::Boolean,
        "only_smol",
        "Whether to show only baby animals",
    );
    client
        .create_command(ApplicationCommandCreateOptions {
            name: "test_chat_input".into(),
            description: "Test command to show how to make commands".into(),
            kind: Some(ApplicationCommandType::ChatInput), // The default, but clearer
            options: Some(vec![animal, only_smol]),
            ..ApplicationCommandCreateOptions::default()
        })
        .await?;

    // Context menus: right-click on a user or a message. They have no description.
    for (name, kind) in [
        ("Test User Menu", ApplicationCommandType::User),
        ("Test Message Menu", ApplicationCommandType::Message),
    ] {
        client
            .create_command(ApplicationCommandCreateOptions {
                name: name.into(),
                kind: Some(kind),
                ..ApplicationCommandCreateOptions::default()
            })
            .await?;
    }

    for (name, description) in [
        ("test_edit_command", "Test command to show off how to edit commands"),
        ("test_delete_command", "Test command to show off how to delete commands"),
    ] {
        client
            .create_command(ApplicationCommandCreateOptions {
                name: name.into(),
                description: description.into(),
                ..ApplicationCommandCreateOptions::default()
            })
            .await?;
    }
    Ok(())
}
