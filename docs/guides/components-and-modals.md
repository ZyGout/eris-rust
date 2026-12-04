# Components and modals

Components are the interactive parts of a message: buttons and select menus. Modals are pop-up
forms. Both send an interaction when a user uses them.

Every component is a variant of [`Component`](crate::types::component::Component), with
Discord's fields in snake_case (`custom_id`, `min_values`). The structs of the variants convert
into it with `.into()`, except `SelectMenu`, which five kinds of select menus share: wrap it in
its variant, such as `Component::StringSelect(...)`.

## Buttons

Buttons live in an action row, up to 5 per row:

```rust,no_run
use eris_rust::client::rest::AdvancedMessageContent;
use eris_rust::constants::ButtonStyle;
use eris_rust::types::component::{ActionRow, Button};
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {

let row = ActionRow::new([
    Button::interaction(ButtonStyle::Success, "rules_accept", "Accept"),
    Button::link("https://example.com/rules", "Read the rules"),
]);
let content = AdvancedMessageContent {
    content: Some("Accept the rules to get access".into()),
    components: Some(vec![row.into()]),
    ..AdvancedMessageContent::default()
};
client.create_message(channel_id, content, None).await?;
# Ok(())
# }
```

Link buttons open a URL and send no interaction. `Button::premium(sku_id)` sells a SKU.

## Handle a click

Clicks arrive as an
[`Interaction::Component`](crate::structures::interaction::Interaction::Component), holding a
[`ComponentInteraction`](crate::structures::interaction::ComponentInteraction).
`data.custom_id` tells which component was used:

```rust,no_run
use eris_rust::client::rest::InteractionContent;
use eris_rust::constants::MessageFlags;
use eris_rust::structures::interaction::Interaction;
# async fn run(client: eris_rust::Client, interaction: &Interaction, member_role: eris_rust::id::RoleId) -> eris_rust::Result<()> {

if let Interaction::Component(click) = interaction
    && click.data.custom_id == "rules_accept"
    && let (Some(guild_id), Some(member)) = (click.guild_id, &click.member)
{
    client.add_guild_member_role(guild_id, member.id, member_role, None).await?;
    let answer = InteractionContent {
        content: Some("Welcome in!".into()),
        flags: Some(MessageFlags::EPHEMERAL),
        ..InteractionContent::default()
    };
    click.create_message(answer, None).await?;
}
# Ok(())
# }
```

To change the message that holds the button instead of answering, use `edit_parent`.
`defer_update` acknowledges the click without changing anything yet.

```rust,no_run
use eris_rust::client::rest::InteractionContent;
# async fn run(click: &eris_rust::structures::interaction::ComponentInteraction) -> eris_rust::Result<()> {

let accepted = InteractionContent {
    content: Some("Accepted ✅".into()),
    components: Some(vec![]),
    ..InteractionContent::default()
};
click.edit_parent(accepted, None).await?;
# Ok(())
# }
```

## Select menus

```rust,no_run
use eris_rust::client::rest::AdvancedMessageContent;
use eris_rust::types::component::{ActionRow, Component, SelectMenu, StringSelectOption};
use eris_rust::types::message::PartialEmoji;
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {

let choice = |label: &str, value: &str, emoji: &str| StringSelectOption {
    label: label.into(),
    value: value.into(),
    emoji: Some(PartialEmoji {
        name: Some(emoji.into()),
        ..PartialEmoji::default()
    }),
    ..StringSelectOption::default()
};
let roles = Component::StringSelect(SelectMenu {
    custom_id: "roles".into(),
    placeholder: Some("Choose…".into()),
    min_values: Some(0),
    max_values: Some(2),
    options: Some(vec![choice("News", "news", "📰"), choice("Events", "events", "🎉")]),
    ..SelectMenu::default()
});
let content = AdvancedMessageContent {
    content: Some("Pick your roles".into()),
    components: Some(vec![ActionRow::new([roles]).into()]),
    ..AdvancedMessageContent::default()
};
client.create_message(channel_id, content, None).await?;
# Ok(())
# }
```

The chosen values are in `click.data.values`. `UserSelect`, `RoleSelect`, `MentionableSelect`
and `ChannelSelect` let users pick Discord objects instead, and `default_values` preselects some.

## Modals

A modal opens in answer to a command or a component. Each input sits in a
[`Label`](crate::types::component::Label):

```rust,no_run
use eris_rust::client::rest::InteractionModal;
use eris_rust::constants::TextInputStyle;
use eris_rust::types::component::{Label, TextInput};
# async fn run(command: &eris_rust::structures::interaction::CommandInteraction) -> eris_rust::Result<()> {

let text = TextInput {
    max_length: Some(1000),
    ..TextInput::new("text", TextInputStyle::Paragraph)
};
command
    .create_modal(InteractionModal {
        custom_id: "feedback".into(),
        title: "Send feedback".into(),
        components: vec![Label::new("What should we improve?", text).into()],
    })
    .await?;
# Ok(())
# }
```

The answers come back as an
[`Interaction::ModalSubmit`](crate::structures::interaction::Interaction::ModalSubmit).
[`field`](crate::structures::interaction::ModalSubmitInteractionData::field) finds an input by
its custom id, inside its label:

```rust,no_run
use eris_rust::client::rest::InteractionContent;
use eris_rust::constants::MessageFlags;
use eris_rust::structures::interaction::{Interaction, ModalSubmitComponent};
# async fn run(interaction: &Interaction) -> eris_rust::Result<()> {

if let Interaction::ModalSubmit(modal) = interaction
    && modal.data.custom_id == "feedback"
{
    if let Some(ModalSubmitComponent::TextInput { value, .. }) = modal.data.field("text") {
        println!("{value}");
    }
    let thanks = InteractionContent {
        content: Some("Thanks!".into()),
        flags: Some(MessageFlags::EPHEMERAL),
        ..InteractionContent::default()
    };
    modal.create_message(thanks, None).await?;
}
# Ok(())
# }
```

Modals can also hold text displays, select menus, file uploads, radio groups and checkboxes.

## Components V2

A components V2 message is made of components only: no `content`, `embeds`, `poll` or stickers.
You get containers, sections, text, images, files and separators to lay out rich messages.
Discord needs the `IS_COMPONENTS_V2` flag on it, and the client adds that flag for you as soon as
a top-level component is anything other than an action row, on every method that sends or edits
a message:

```rust,no_run
use eris_rust::client::rest::AdvancedMessageContent;
use eris_rust::types::component::{
    ActionRow, Button, Container, Section, Separator, TextDisplay, Thumbnail, UnfurledMediaItem,
};
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId, icon_url: String, changelog_url: String) -> eris_rust::Result<()> {

let release = Section {
    components: vec![TextDisplay::new("## Release 0.20\nFull API coverage").into()],
    accessory: Some(Box::new(
        Thumbnail {
            media: UnfurledMediaItem::new(icon_url),
            ..Thumbnail::default()
        }
        .into(),
    )),
    ..Section::default()
};
let card = Container {
    accent_color: Some(Some(0xE9B13A)),
    components: vec![
        release.into(),
        Separator {
            divider: Some(true),
            ..Separator::default()
        }
        .into(),
        ActionRow::new([Button::link(changelog_url, "Changelog")]).into(),
    ],
    ..Container::default()
};
let content = AdvancedMessageContent {
    components: Some(vec![card.into()]),
    ..AdvancedMessageContent::default()
};
client.create_message(channel_id, content, None).await?;
# Ok(())
# }
```

Set `flags: Some(MessageFlags::IS_COMPONENTS_V2)` yourself only for a components V2 message made
of action rows alone, since the client can't tell it apart from a classic message. Images and
files sent with the message are shown only where a component points to them with
`attachment://<file name>`.

### Editing a message into components V2

An edit can add the `IS_COMPONENTS_V2` flag but never remove it. When you turn a classic message
into a components V2 message, also clear what it had, or Discord refuses the edit. In an edit,
`Some(None)` sends `null`:

```rust,no_run
use eris_rust::client::rest::AdvancedMessageContentEdit;
use eris_rust::types::component::TextDisplay;
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId, message_id: eris_rust::id::MessageId) -> eris_rust::Result<()> {

let edit = AdvancedMessageContentEdit {
    content: Some(None),
    embeds: Some(Some(vec![])),
    components: Some(Some(vec![TextDisplay::new("Poll closed, thanks for voting!").into()])),
    ..AdvancedMessageContentEdit::default()
};
client.edit_message(channel_id, message_id, edit).await?;
# Ok(())
# }
```

On the same message, `SUPPRESS_EMBEDS` is the only other flag an edit can change, and it can be
both set and unset.

The full example, with a modal, is
[`examples/components_v2.rs`](https://github.com/ZyGout/eris-rust/blob/main/examples/components_v2.rs).
Discord's [component reference](https://discord.com/developers/docs/components/reference) lists
every component and its fields.
