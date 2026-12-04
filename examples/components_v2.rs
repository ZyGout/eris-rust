//! A `/profile` command answered with a components V2 card, whose button opens a modal with a
//! label, a text input and a checkbox (Eris's `examples/componentsV2.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example components_v2
//! ```

use eris_rust::client::rest::{InteractionContent, InteractionModal};
use eris_rust::constants::{
    ApplicationCommandType, ButtonStyle, Intents, MessageFlags, SeparatorSpacingSize, TextInputStyle,
};
use eris_rust::events::Event;
use eris_rust::structures::interaction::{
    CommandInteraction, ComponentInteraction, Interaction, ModalSubmitComponent, ModalSubmitInteraction,
};
use eris_rust::types::application_command::ApplicationCommandCreateOptions;
use eris_rust::types::component::{
    ActionRow, Button, Checkbox, Container, Label, Section, Separator, TextDisplay, TextInput, Thumbnail,
    UnfurledMediaItem,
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
            // Creating a command that already exists updates it.
            client
                .create_command(ApplicationCommandCreateOptions {
                    name: "profile".into(),
                    description: "Show your profile card".into(),
                    kind: Some(ApplicationCommandType::ChatInput),
                    ..ApplicationCommandCreateOptions::default()
                })
                .await?;
        }
        Event::Error { error, .. } => eprintln!("{error}"),
        Event::InteractionCreate { interaction } => match &**interaction {
            Interaction::Command(command) if command.data.name == "profile" => profile(command).await?,
            Interaction::Component(component) if component.data.custom_id == "edit_bio" => {
                bio_modal(component).await?;
            }
            Interaction::ModalSubmit(modal) if modal.data.custom_id == "bio_modal" => bio_saved(modal).await?,
            _ => {}
        },
        _ => {}
    }
    Ok(())
}

/// A container makes this a components V2 message: the library adds the `IS_COMPONENTS_V2`
/// flag itself, and content and embeds are not allowed.
async fn profile(command: &CommandInteraction) -> eris_rust::Result<()> {
    // A command comes from a member or a user; nothing to show if neither could be read.
    let Some(user) = command
        .member
        .as_ref()
        .and_then(|member| member.user.clone())
        .or_else(|| command.user.clone())
    else {
        return Ok(());
    };
    let name = user.global_name.as_deref().unwrap_or(&user.username);
    let since = user.id.created_at() / 1000;
    // Text with an image on its right
    let header = Section {
        components: vec![TextDisplay::new(format!("## {name}\nOn Discord since <t:{since}:D>")).into()],
        accessory: Some(Box::new(
            Thumbnail {
                media: UnfurledMediaItem::new(user.dynamic_avatar_url(Some("png"), Some(256))?),
                ..Thumbnail::default()
            }
            .into(),
        )),
        ..Section::default()
    };
    let card = Container {
        accent_color: Some(Some(0x5865F2)), // A box with an accent color, like an embed
        components: vec![
            header.into(),
            Separator {
                divider: Some(true),
                spacing: Some(SeparatorSpacingSize::Small),
                ..Separator::default()
            }
            .into(),
            ActionRow::new([Button::interaction(ButtonStyle::Primary, "edit_bio", "Edit bio")]).into(),
        ],
        ..Container::default()
    };
    let answer = InteractionContent {
        components: Some(vec![card.into()]),
        ..InteractionContent::default()
    };
    command.create_message(answer, None).await?;
    Ok(())
}

async fn bio_modal(component: &ComponentInteraction) -> eris_rust::Result<()> {
    let bio = TextInput {
        max_length: Some(200),
        ..TextInput::new("bio", TextInputStyle::Paragraph)
    };
    component
        .create_modal(InteractionModal {
            custom_id: "bio_modal".into(),
            title: "Edit bio".into(),
            components: vec![
                TextDisplay::new("Tell the others a bit about yourself.").into(),
                // A label wraps one input, with a title and a description
                Label {
                    description: Some("Up to 200 characters".into()),
                    ..Label::new("Bio", bio)
                }
                .into(),
                Label::new(
                    "Show it to everyone",
                    Checkbox {
                        custom_id: "public".into(),
                        ..Checkbox::default()
                    },
                )
                .into(),
            ],
        })
        .await
}

/// Each label comes back with the value of its input.
async fn bio_saved(modal: &ModalSubmitInteraction) -> eris_rust::Result<()> {
    let bio = match modal.data.field("bio") {
        Some(ModalSubmitComponent::TextInput { value, .. }) => value.as_str(),
        _ => "",
    };
    let public = matches!(
        modal.data.field("public"),
        Some(ModalSubmitComponent::Checkbox { value: true, .. })
    );
    let answer = InteractionContent {
        content: Some(format!("New bio: {bio}")),
        // Only the user sees it unless the box was checked
        flags: (!public).then_some(MessageFlags::EPHEMERAL),
        ..InteractionContent::default()
    };
    modal.create_message(answer, None).await?;
    Ok(())
}
