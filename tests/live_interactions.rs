//! A run of the application commands and interactions against Discord with a test bot. Ignored
//! by default; run it with the bot token in the environment (never in a file of the repository):
//!
//! ```text
//! DISCORD_TOKEN=... cargo test --all-features --test live_interactions -- --ignored --nocapture
//! ```
//!
//! It creates, reads, edits and deletes a global command and a command of the bot's first guild.
//! With `DISCORD_INTERACTIVE=1` it then waits (5 minutes by default) for someone to use
//! `/eris-rust-check` in that guild: it suggests values while the option is typed, answers with
//! a button, opens a modal when the button is pressed, and reports what the modal held
//! (`DISCORD_INTERACTIVE_WAIT` sets the first wait, in seconds). The guild command is deleted at
//! the end, even when the interactive part fails.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use eris_rust::client::rest::{InteractionContent, InteractionContentEdit, InteractionModal};
use eris_rust::constants::{
    ApplicationCommandOptionType, ApplicationCommandType, ButtonStyle, MessageFlags, TextInputStyle,
};
use eris_rust::events::Event;
use eris_rust::structures::interaction::{Interaction, ModalSubmitComponent};
use eris_rust::types::application_command::{
    ApplicationCommandCreateOptions, ApplicationCommandEditOptions, ApplicationCommandOption,
    ApplicationCommandOptionChoice,
};
use eris_rust::types::component::{
    ActionRow, Button, Component, Container, Label, ModalChoiceOption, RadioGroup, SelectMenu, StringSelectOption,
    TextDisplay, TextInput,
};
use eris_rust::{Client, ClientOptions};
use futures_util::FutureExt;
use tokio::sync::mpsc::UnboundedReceiver;

const NAME: &str = "eris-rust-check";

async fn until<T>(events: &mut UnboundedReceiver<Arc<Event>>, secs: u64, mut f: impl FnMut(&Event) -> Option<T>) -> T {
    tokio::time::timeout(Duration::from_secs(secs), async {
        loop {
            let event = events.recv().await.expect("the client is alive");
            match &*event {
                Event::Error { error, shard_id } => eprintln!("error (shard {shard_id:?}): {error}"),
                Event::Warn { message, .. } => eprintln!("warn: {message}"),
                _ => {}
            }
            if let Some(found) = f(&event) {
                return found;
            }
        }
    })
    .await
    .expect("the event in time")
}

fn check_command() -> ApplicationCommandCreateOptions {
    let mut topic = ApplicationCommandOption::new(ApplicationCommandOptionType::String, "topic", "What to check");
    topic.autocomplete = Some(true);
    let mut count = ApplicationCommandOption::new(ApplicationCommandOptionType::Integer, "count", "How many");
    count.min_value = Some(Some(1.into()));
    count.max_value = Some(Some(5.into()));
    ApplicationCommandCreateOptions {
        name: NAME.into(),
        description: "eris-rust live check".into(),
        options: Some(vec![topic, count]),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs DISCORD_TOKEN and the network"]
async fn commands_and_interactions() {
    let token = std::env::var("DISCORD_TOKEN").expect("DISCORD_TOKEN is set");
    let token = if token.starts_with("Bot ") {
        token
    } else {
        format!("Bot {token}")
    };
    let client = Client::new(token, ClientOptions::default()).expect("valid options");
    let mut events = client.subscribe();
    client.connect().await.expect("the gateway answers");
    until(&mut events, 60, |e| matches!(e, Event::Ready).then_some(())).await;
    let guild = client
        .guilds()
        .values()
        .first()
        .cloned()
        .expect("the bot is in a guild");
    eprintln!("ready; guild {} ({})", guild.name, guild.id);

    // A global command: created, read, edited through the structure, then deleted.
    let global = client
        .create_command(ApplicationCommandCreateOptions {
            name: "Eris-Rust-Global".into(),
            description: "eris-rust live check (global)".into(),
            ..Default::default()
        })
        .await
        .expect("global command created");
    assert_eq!(
        global.name.as_deref(),
        Some("eris-rust-global"),
        "chat input names are lowercased"
    );
    assert!(global.guild_id.is_none());
    let listed = client.get_commands(Some(true)).await.expect("global commands");
    assert!(listed.iter().any(|c| c.id == global.id));
    let fetched = client.get_command(global.id).await.expect("global command");
    assert_eq!(fetched.description.as_deref(), Some("eris-rust live check (global)"));
    let edited = global
        .edit(ApplicationCommandEditOptions {
            description: Some("edited".into()),
            ..Default::default()
        })
        .await
        .expect("global command edited");
    assert_eq!(edited.description.as_deref(), Some("edited"));
    edited.delete().await.expect("global command deleted");
    eprintln!("global command {}: created, listed, edited, deleted", global.id);

    // A user command and the chat input command of the guild, through a bulk overwrite.
    let mut user_command = ApplicationCommandCreateOptions {
        name: "Eris Rust Profile".into(),
        kind: Some(ApplicationCommandType::User),
        ..Default::default()
    };
    user_command.description = String::new();
    let commands = guild
        .bulk_edit_commands(vec![check_command(), user_command])
        .await
        .expect("bulk overwrite");
    assert_eq!(commands.len(), 2);
    let command = commands
        .iter()
        .find(|c| c.name.as_deref() == Some(NAME))
        .cloned()
        .expect("the chat input command");
    assert_eq!(command.guild_id, Some(guild.id));
    assert_eq!(command.options.as_ref().map(Vec::len), Some(2));
    let user = commands
        .iter()
        .find(|c| c.kind == Some(ApplicationCommandType::User))
        .expect("the user command");
    assert_eq!(
        user.name.as_deref(),
        Some("Eris Rust Profile"),
        "user command names keep their case"
    );
    let edited = guild
        .edit_command(
            command.id,
            ApplicationCommandEditOptions {
                description: Some("eris-rust live check (edited)".into()),
                ..Default::default()
            },
        )
        .await
        .expect("guild command edited");
    assert_eq!(edited.description.as_deref(), Some("eris-rust live check (edited)"));
    assert_eq!(
        guild.get_command(command.id).await.expect("guild command").id,
        command.id
    );
    assert_eq!(guild.get_commands(None).await.expect("guild commands").len(), 2);
    match guild.get_guild_command_permissions().await {
        Ok(permissions) => eprintln!("guild command permissions: {} entries", permissions.len()),
        Err(e) => eprintln!("guild command permissions: {e}"),
    }
    guild.delete_command(user.id).await.expect("user command deleted");
    eprintln!("guild commands: bulk overwrite, edit, get, list, delete");

    // The command is deleted even when the interactive part fails.
    let outcome = if std::env::var("DISCORD_INTERACTIVE").as_deref() == Ok("1") {
        AssertUnwindSafe(interactive(&mut events)).catch_unwind().await
    } else {
        Ok(())
    };
    guild.delete_command(command.id).await.expect("guild command deleted");
    assert!(guild.get_commands(None).await.expect("guild commands").is_empty());
    eprintln!("guild command deleted");
    client.disconnect(Default::default());
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

/// How long to wait for someone to use the command (`DISCORD_INTERACTIVE_WAIT`, in seconds; 300
/// by default).
fn first_wait() -> u64 {
    std::env::var("DISCORD_INTERACTIVE_WAIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300)
}

/// Waits for someone to use the command, then answers it, its button and its modal.
async fn interactive(events: &mut UnboundedReceiver<Arc<Event>>) {
    eprintln!("WAITING: use /{NAME} in the guild (type in `topic` to see suggestions)");
    let command = until(events, first_wait(), |e| match e {
        Event::InteractionCreate { interaction } => match &**interaction {
            Interaction::Autocomplete(a) => {
                let typed = a
                    .data
                    .as_ref()
                    .and_then(|d| d.options.iter().find(|o| o.focused == Some(true)))
                    .and_then(|o| o.value.as_ref().and_then(|v| v.as_str().map(str::to_string)))
                    .unwrap_or_default();
                eprintln!("autocomplete: {typed:?}");
                let a = a.clone();
                tokio::spawn(async move {
                    let choices = ["gateway", "rest", "interactions"]
                        .into_iter()
                        .filter(|c| c.starts_with(typed.as_str()))
                        .map(|c| ApplicationCommandOptionChoice::new(c, c))
                        .collect();
                    if let Err(e) = a.result(choices).await {
                        eprintln!("autocomplete answer failed: {e}");
                    }
                });
                None
            }
            Interaction::Command(c) if c.data.name == NAME => Some(c.clone()),
            _ => None,
        },
        _ => None,
    })
    .await;
    eprintln!(
        "command from {:?} with options {:?}",
        command.member.as_ref().map(|m| m.id),
        command.data.options
    );
    let row = ActionRow::new([
        Button::interaction(ButtonStyle::Primary, "eris-open-form", "Open the form"),
        Button::link("https://github.com/ZyGout/eris-rust", "Repository"),
    ]);
    command
        .create_message(
            InteractionContent {
                content: Some(format!("eris-rust live check, {}", command.base)),
                components: Some(vec![row.into()]),
                ..Default::default()
            },
            None,
        )
        .await
        .expect("answered");
    let original = command.get_original_message().await.expect("original response");
    eprintln!("answered with message {}", original.id);

    eprintln!("WAITING: press \"Open the form\"");
    let button = until(events, 300, |e| match e {
        Event::InteractionCreate { interaction } => match &**interaction {
            Interaction::Component(c) if c.data.custom_id == "eris-open-form" => Some(c.clone()),
            _ => None,
        },
        _ => None,
    })
    .await;
    assert_eq!(button.message.as_ref().map(|m| m.id), Some(original.id));
    let select = SelectMenu {
        custom_id: "eris-pick".into(),
        options: Some(vec![
            StringSelectOption {
                label: "Gateway".into(),
                value: "gateway".into(),
                ..Default::default()
            },
            StringSelectOption {
                label: "REST".into(),
                value: "rest".into(),
                ..Default::default()
            },
        ]),
        ..Default::default()
    };
    let radio = RadioGroup {
        custom_id: "eris-mood".into(),
        options: vec![
            ModalChoiceOption {
                label: "Good".into(),
                value: "good".into(),
                ..Default::default()
            },
            ModalChoiceOption {
                label: "Great".into(),
                value: "great".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut note = TextInput::new("eris-note", TextInputStyle::Paragraph);
    note.required = Some(false);
    let modal = InteractionModal {
        components: vec![
            TextDisplay::new("Fill in what you like.").into(),
            Label::new("Note", note).into(),
            Label::new("Area", Component::StringSelect(select)).into(),
            Label::new("Mood", radio).into(),
        ],
        custom_id: "eris-form".into(),
        title: "eris-rust check".into(),
    };
    if let Err(e) = button.create_modal(modal).await {
        eprintln!("the modal with radio buttons was refused ({e}); retrying with a text input only");
        let fresh = TextInput::new("eris-note", TextInputStyle::Short);
        button
            .create_modal(InteractionModal {
                components: vec![Label::new("Note", fresh).into()],
                custom_id: "eris-form".into(),
                title: "eris-rust check".into(),
            })
            .await
            .expect("modal shown");
    }
    eprintln!("WAITING: submit the form");
    let submitted = until(events, 300, |e| match e {
        Event::InteractionCreate { interaction } => match &**interaction {
            Interaction::ModalSubmit(m) if m.data.custom_id == "eris-form" => Some(m.clone()),
            _ => None,
        },
        _ => None,
    })
    .await;
    for field in submitted.data.fields() {
        eprintln!("modal field: {field:?}");
    }
    let note = match submitted.data.field("eris-note") {
        Some(ModalSubmitComponent::TextInput { value, .. }) => value.clone(),
        other => panic!("the note field: {other:?}"),
    };
    // A modal opened from a component updates that component's message: new text, no button.
    // (Discord refuses to turn a message with text into a components V2 message this way.)
    let updated = submitted
        .edit_parent(
            InteractionContent {
                content: Some(format!("Form received. Note: {note:?}")),
                components: Some(Vec::new()),
                ..Default::default()
            },
            None,
        )
        .await
        .expect("message updated");
    assert!(updated.is_none(), "the update is the first answer");
    let original = submitted.get_original_message().await.expect("updated message");
    assert!(original.content.starts_with("Form received."));
    assert_eq!(original.components.as_ref().map(Vec::len), Some(0));
    // A components V2 followup: the flag is added from the container.
    let container = |text: &str| Container {
        components: vec![TextDisplay::new(text).into()],
        accent_color: Some(Some(0x5865F2)),
        ..Default::default()
    };
    let followup = submitted
        .create_followup(
            InteractionContent {
                components: Some(vec![container("components V2 followup").into()]),
                flags: Some(MessageFlags::EPHEMERAL),
                ..Default::default()
            },
            None,
        )
        .await
        .expect("followup sent");
    assert!(followup.flags.contains(MessageFlags::IS_COMPONENTS_V2));
    let edited = submitted
        .edit_message(
            followup.id,
            InteractionContentEdit {
                components: Some(Some(vec![container("components V2 followup (edited)").into()])),
                ..Default::default()
            },
            None,
        )
        .await
        .expect("followup edited");
    assert_eq!(edited.id, followup.id);
    submitted.delete_message(followup.id).await.expect("followup deleted");
    eprintln!(
        "modal answered: message {} updated, components V2 followup {} sent, edited and deleted",
        original.id, followup.id
    );
}
