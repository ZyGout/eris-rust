# Prefix commands

[`CommandClient`](crate::CommandClient), behind the `command` cargo feature, is a
[`Client`](crate::Client) with a small command framework for text commands such as `!ping`. It
parses the prefix and the arguments, checks permissions and cooldowns, and generates a `help`
command.

```toml
[dependencies]
eris-rust = { git = "https://github.com/ZyGout/eris-rust", features = ["command"] }
```

> Prefix commands read message content, so they need the privileged `MESSAGE_CONTENT` intent.
> For new bots, [slash commands](crate::guides::slash_commands) are usually the better choice: they need
> no intent and Discord shows them to users.

## Create the client

```rust,no_run
use eris_rust::command::CommandClientOptions;
use eris_rust::constants::Intents;
use eris_rust::{ClientOptions, CommandClient};

# async fn run() -> eris_rust::Result<()> {
let bot = CommandClient::new(
    "Bot TOKEN",
    ClientOptions {
        intents: (Intents::GUILDS
            | Intents::GUILD_MESSAGES
            | Intents::DIRECT_MESSAGES
            | Intents::MESSAGE_CONTENT)
            .into(),
        ..ClientOptions::default()
    },
    CommandClientOptions {
        prefix: vec!["!", "@mention "].into(), // "@mention " becomes the bot's mention
        description: "A bot made with eris-rust".into(),
        owner: "Your name".into(),
        ..CommandClientOptions::default()
    },
)?;

bot.connect().await?;
# Ok(())
# }
```

The command client dereferences to its [`Client`](crate::Client): `bot.subscribe()`,
`bot.create_message(...)` and every other client method work on it.

## Register commands

A command answers with a text, a list of texts (one is picked at random), or a function:

```rust,no_run
use eris_rust::command::{CommandGenerator, CommandOptions, CommandReply};
# fn run(bot: &eris_rust::CommandClient) -> eris_rust::Result<()> {

bot.register_command(
    "ping",
    "Pong!".into(),
    CommandOptions {
        description: Some("Check that the bot answers".into()),
        ..CommandOptions::default()
    },
)?;

bot.register_command(
    "roll",
    CommandGenerator::function(|_message, args| async move {
        let sides: u64 = args.first().and_then(|a| a.parse().ok()).unwrap_or(6).max(1);
        let roll = fastrand::u64(1..=sides); // the `fastrand` crate
        Ok(Some(format!("🎲 {roll}").into()))
    }),
    CommandOptions {
        description: Some("Roll a die".into()),
        usage: Some("[sides]".into()),
        aliases: Some(vec!["dice".into()]),
        cooldown: Some(3000), // milliseconds
        cooldown_message: Some(CommandReply::from("Slow down!")),
        ..CommandOptions::default()
    },
)?;
# Ok(())
# }
```

The function gets the [`CommandMessage`](crate::command::CommandMessage) (the message, with the
prefix it used) and the arguments split on spaces. It returns a
[`CommandResponse`](crate::command::CommandResponse): a text, an
[`AdvancedMessageContent`](crate::client::rest::AdvancedMessageContent), or a message it sent
itself; `None` sends nothing.

## Subcommands

```rust,no_run
use eris_rust::command::{CommandGenerator, CommandOptions};
# fn prefix_of(guild: Option<eris_rust::id::GuildId>) -> String { String::new() }
# fn run(bot: &eris_rust::CommandClient) -> eris_rust::Result<()> {

let config = bot.register_command(
    "config",
    "Use `!config show` or `!config set`".into(),
    CommandOptions::default(),
)?;

config.register_subcommand(
    "show",
    CommandGenerator::function(|message, _args| async move {
        Ok(Some(format!("Prefix: {}", prefix_of(message.guild_id)).into()))
    }),
    CommandOptions::default(),
)?;
config.register_subcommand(
    "set",
    CommandGenerator::function(|_message, args| async move {
        Ok(Some(format!("Prefix set to {}", args[0]).into()))
    }),
    CommandOptions {
        args_required: Some(true),
        usage: Some("<prefix>".into()),
        ..CommandOptions::default()
    },
)?;
# Ok(())
# }
```

With `args_required`, a command without arguments does not run: it answers its
`invalid_usage_message`, by default ``Invalid usage. Do `!help config set` to view proper
usage.`` (with the prefix and the label filled in).

## Requirements

`requirements` limits who can run a command. Members who don't match get `permission_message`,
or nothing:

```rust,no_run
use eris_rust::command::{CommandGenerator, CommandOptions, CommandRequirements, Requirement};
# fn run(bot: &eris_rust::CommandClient, purge: CommandGenerator) -> eris_rust::Result<()> {

bot.register_command(
    "purge",
    purge,
    CommandOptions {
        guild_only: Some(true),
        requirements: Some(CommandRequirements {
            // Eris's permission names, as in `Permission::has`
            permissions: Some(Requirement::Value(
                [("manageMessages".to_string(), true)].into_iter().collect(),
            )),
            ..CommandRequirements::default()
        }),
        permission_message: Some("You need the Manage Messages permission.".into()),
        ..CommandOptions::default()
    },
)?;
# Ok(())
# }
```

`role_ids`, `role_names` and `user_ids` are also available. Each of these is a value, or a
function computing it for each message (`Requirement::function`). `custom` is always a function
deciding for itself, made with
[`check_function`](crate::command::options::check_function).

## Per-server prefixes

```rust,no_run
# fn run(bot: &eris_rust::CommandClient, guild_id: eris_rust::id::GuildId) {
bot.register_guild_prefix(guild_id, "?");
# }
```

## Reaction buttons

A command can add reactions that edit its answer when clicked. See
[`examples/reaction_buttons.rs`](https://github.com/ZyGout/eris-rust/blob/main/examples/reaction_buttons.rs).
They need the `GUILD_MESSAGE_REACTIONS` and `DIRECT_MESSAGE_REACTIONS` intents.

All the command options are listed in [`CommandOptions`](crate::command::CommandOptions), and the
client options in [`CommandClientOptions`](crate::command::CommandClientOptions).
