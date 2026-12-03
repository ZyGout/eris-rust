# Slash commands

Slash commands are the commands users see when they type `/`. They need no intent, and they
work even when your bot cannot read messages.

## Register the commands

Register them once, when they change, not on every start.
[`bulk_edit_commands`](crate::Client::bulk_edit_commands) replaces all the global commands of
your application with the list you pass:

```rust,no_run
use eris_rust::constants::{ApplicationCommandOptionType, ApplicationCommandType};
use eris_rust::types::application_command::{
    ApplicationCommandBulkEditOptions, ApplicationCommandOption, ApplicationCommandOptionChoice,
};
# async fn run(client: eris_rust::Client) -> eris_rust::Result<()> {

let text = ApplicationCommandOptionType::String;

let mut city = ApplicationCommandOption::new(text, "city", "The city");
city.required = Some(true);
city.autocomplete = Some(true);

let mut units = ApplicationCommandOption::new(text, "units", "Metric or imperial");
units.choices = Some(Some(vec![
    ApplicationCommandOptionChoice::new("Metric", "metric"),
    ApplicationCommandOptionChoice::new("Imperial", "imperial"),
]));

client
    .bulk_edit_commands(vec![
        ApplicationCommandBulkEditOptions {
            name: "weather".into(),
            description: "Show the weather in a city".into(),
            kind: Some(ApplicationCommandType::ChatInput),
            options: Some(vec![city, units]),
            ..Default::default()
        },
        ApplicationCommandBulkEditOptions {
            name: "Report message".into(),
            kind: Some(ApplicationCommandType::Message), // A right-click menu entry on messages
            ..Default::default()
        },
    ])
    .await?;
# Ok(())
# }
```

> Global commands can take a while to show up in every client. While you develop, register them
> in a test server with
> [`bulk_edit_guild_commands`](crate::Client::bulk_edit_guild_commands)`(guild_id, commands)`:
> they update instantly.

The client also has `create_command`, `edit_command` and `delete_command` for one command at a
time, and their guild versions.

## Answer a command

Commands arrive in `Event::InteractionCreate` as an
[`Interaction::Command`](crate::structures::interaction::Interaction::Command), holding a
[`CommandInteraction`](crate::structures::interaction::CommandInteraction):

```rust,no_run
use eris_rust::events::Event;
use eris_rust::structures::interaction::{CommandInteraction, Interaction};
# async fn run(event: &Event) -> eris_rust::Result<()> {

if let Event::InteractionCreate { interaction } = event
    && let Interaction::Command(command) = &**interaction
    && command.data.name == "weather"
{
    let city = option(command, "city").unwrap_or("Paris");
    let units = option(command, "units").unwrap_or("metric");
    command
        .create_message(format!("It is sunny in {city} ({units})"), None)
        .await?;
}
# Ok(())
# }

/// The text of an option of the command.
fn option<'a>(command: &'a CommandInteraction, name: &str) -> Option<&'a str> {
    command
        .data
        .options
        .as_deref()?
        .iter()
        .find(|o| o.name == name)?
        .value
        .as_ref()?
        .as_str()
}
```

`command.member` is the member who ran the command in a server, and `command.user` the user in
a DM.

You must answer within 3 seconds. If your work takes longer, defer first, then edit the answer:

```rust,no_run
# use eris_rust::structures::interaction::CommandInteraction;
# async fn fetch_forecast(city: &str) -> String { String::new() }
# async fn run(command: &CommandInteraction, city: &str) -> eris_rust::Result<()> {
command.defer(None).await?;
let forecast = fetch_forecast(city).await; // Takes a few seconds
command
    .edit_original_message(format!("Tomorrow in {city}: {forecast}"), None)
    .await?;
# Ok(())
# }
```

## Ephemeral answers

An ephemeral answer is only visible to the user who ran the command:

```rust,no_run
use eris_rust::client::rest::InteractionContent;
use eris_rust::constants::MessageFlags;
# async fn run(command: &eris_rust::structures::interaction::CommandInteraction) -> eris_rust::Result<()> {

let answer = InteractionContent {
    content: Some("Only you can see this".into()),
    flags: Some(MessageFlags::EPHEMERAL),
    ..InteractionContent::default()
};
command.create_message(answer, None).await?;
# Ok(())
# }
```

To defer an ephemeral answer, pass the flag to `defer`:
`command.defer(Some(MessageFlags::EPHEMERAL))`.

## Follow-up messages

After the first answer, send more messages with `create_followup`:

```rust,no_run
# async fn run(command: &eris_rust::structures::interaction::CommandInteraction) -> eris_rust::Result<()> {
command.create_message("Starting the backup…", None).await?;
command.create_followup("Backup done ✅", None).await?;
# Ok(())
# }
```

## Autocomplete

When an option has `autocomplete`, Discord sends an
[`Interaction::Autocomplete`](crate::structures::interaction::Interaction::Autocomplete) as the
user types. Answer with up to 25 choices:

```rust,no_run
use eris_rust::structures::interaction::Interaction;
use eris_rust::types::application_command::ApplicationCommandOptionChoice;
# async fn run(interaction: &Interaction) -> eris_rust::Result<()> {

const CITIES: [&str; 5] = ["Paris", "Lyon", "Marseille", "Lille", "Toulouse"];

if let Interaction::Autocomplete(autocomplete) = interaction {
    let typed = autocomplete
        .data
        .iter()
        .flat_map(|data| &data.options)
        .find(|o| o.focused == Some(true))
        .and_then(|o| o.value.as_ref()?.as_str())
        .unwrap_or_default()
        .to_lowercase();
    let choices = CITIES
        .into_iter()
        .filter(|city| city.to_lowercase().starts_with(&typed))
        .map(|city| ApplicationCommandOptionChoice::new(city, city))
        .collect();
    autocomplete.result(choices).await?;
}
# Ok(())
# }
```

## Subcommands

Options of type `SubCommand` and `SubCommandGroup` group commands under one name, like
`/config show` and `/config set`. The chosen subcommand is the first option, and its own options
are nested in it:

```rust,no_run
# fn run(command: &eris_rust::structures::interaction::CommandInteraction) -> Option<()> {
let sub = command.data.options.as_deref()?.first()?;
if sub.name == "set" {
    let key = sub.options.as_deref()?.iter().find(|o| o.name == "key")?;
    // ...
}
# Some(())
# }
```

## Users, roles and channels in options

For `User`, `Role`, `Channel`, `Mentionable` and `Attachment` options, the value is an id. The
full objects are in `command.data.resolved`:

```rust,no_run
use eris_rust::id::UserId;
# fn run(command: &eris_rust::structures::interaction::CommandInteraction) -> Option<()> {

let target = command.data.options.as_deref()?.iter().find(|o| o.name == "target")?;
let user_id: UserId = target.value.as_ref()?.as_str()?.parse().ok()?;
let member = command.data.resolved.as_ref()?.members.as_ref()?.get(&user_id)?;
# Some(())
# }
```

## Who can use a command

`default_member_permissions` hides a command from members who lack a permission, and `contexts`
limits where it can be used:

```rust,no_run
use eris_rust::constants::{InteractionContextType, Permissions};
use eris_rust::types::application_command::ApplicationCommandCreateOptions;
# async fn run(client: eris_rust::Client) -> eris_rust::Result<()> {

client
    .create_command(ApplicationCommandCreateOptions {
        name: "purge".into(),
        description: "Delete recent messages".into(),
        default_member_permissions: Some(Some(Permissions::MANAGE_MESSAGES)),
        contexts: Some(Some(vec![InteractionContextType::Guild])),
        ..ApplicationCommandCreateOptions::default()
    })
    .await?;
# Ok(())
# }
```

`Some(None)` sends `null`, which resets the field. Server admins can still change these
permissions in their server settings.
