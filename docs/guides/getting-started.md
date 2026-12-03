# Getting started

This guide takes you from nothing to a bot that answers in your server.

## 1. Create the application

Open the [Discord Developer Portal](https://discord.com/developers/applications), click **New
Application** and give it a name. On the **Bot** page, click **Reset Token** and copy the token.

> **Keep the token secret.** It is the password of your bot. Never commit it or share it: keep it
> in an environment variable, or in a `.env` file that git ignores.

## 2. Invite the bot

On the **OAuth2** page, open the URL generator, tick the `bot` and `applications.commands` scopes,
pick the permissions your bot needs, then open the generated URL to add the bot to a server.

## 3. Add the crate

You need a recent stable Rust (the crate uses edition 2024) and a Tokio runtime:

```toml
[dependencies]
eris-rust = { git = "https://github.com/ZyGout/eris-rust" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

The default build has the client, REST, the gateway with sharding, the cache and interactions.
Cargo features add the rest:

| Feature | Adds |
| --- | --- |
| `voice` | Voice connections, playback, receive and DAVE end-to-end encryption ([Voice](crate::guides::voice)). Playing most formats needs [FFmpeg](https://ffmpeg.org) on the `PATH`. |
| `command` | The prefix command framework ([Prefix commands](crate::guides::prefix_commands)). |
| `compression` | zlib-stream compression of the gateway (the `compress` option). |

## 4. Write the bot

In `src/main.rs`:

```rust,no_run
use eris_rust::constants::Intents;
use eris_rust::events::Event;
use eris_rust::{Client, ClientOptions};

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN");
    let client = Client::new(
        format!("Bot {token}"),
        ClientOptions {
            intents: (Intents::GUILDS | Intents::GUILD_MESSAGES | Intents::MESSAGE_CONTENT)
                .into(),
            ..ClientOptions::default()
        },
    )?;

    let mut events = client.subscribe();
    client.connect().await?;

    while let Some(event) = events.recv().await {
        match &*event {
            Event::Ready => {
                let me = client.user().expect("known once ready");
                println!("Logged in as {}", me.username);
            }
            Event::MessageCreate { message } if message.content == "!ping" => {
                client.create_message(message.channel_id, "Pong!", None).await?;
            }
            Event::Error { error, .. } => eprintln!("{error}"),
            _ => {}
        }
    }
    Ok(())
}
```

The token starts with `Bot `: that is how Discord tells a bot token from a user's OAuth2 token
(`Bearer `, see [OAuth2 clients](crate::guides::oauth2)).

## 5. Run it

```sh
DISCORD_TOKEN=your-token cargo run
```

Send `!ping` in your server: the bot answers `Pong!`.

> `MESSAGE_CONTENT` is a privileged intent: turn on **Message Content Intent** on the **Bot** page
> of your application, or Discord refuses the connection. Without it, `message.content` is empty
> except in DMs and in messages that mention the bot. [Slash commands](crate::guides::slash_commands)
> need no intent at all.

## Events are a stream

Eris's client is an `EventEmitter`; here, [`Client::subscribe`](crate::Client::subscribe) gives
a receiver of every [`Event`](crate::events::Event), in order. Subscribe before
[`connect`](crate::Client::connect) so you miss nothing; every subscriber gets every event.

The loop above handles one event at a time, so a slow answer holds the next events back. Eris
runs its listeners without waiting for them; to do the same, give each event its own task. The
[`Client`](crate::Client) is a cheap handle to share:

```rust,no_run
# use eris_rust::events::Event;
# use eris_rust::Client;
# async fn run(client: Client) {
let mut events = client.subscribe();
while let Some(event) = events.recv().await {
    let client = client.clone();
    tokio::spawn(async move {
        if let Err(err) = handle(&client, &event).await {
            eprintln!("{err}");
        }
    });
}
# }
async fn handle(client: &Client, event: &Event) -> eris_rust::Result<()> {
    if let Event::MessageCreate { message } = event {
        if message.content == "!ping" {
            client.create_message(message.channel_id, "Pong!", None).await?;
        }
    }
    Ok(())
}
```

Errors are values: every method that calls Discord returns a [`Result`](crate::Result). Nothing
stops the process unless your code decides to, and problems the client recovers from, such as a
dropped connection, come as [`Event::Error`](crate::events::Event::Error).

## How the crate is organized

- [`Client`](crate::Client) is the entry point. It connects to the gateway, keeps the cache and
  has one method per Discord route, named as in Eris in snake_case: `create_message`,
  `ban_guild_member`, `get_guild_audit_log`.
- Structures such as [`Guild`](crate::structures::guild::Guild),
  [`Message`](crate::structures::message::Message) and
  [`Member`](crate::structures::member::Member) hold what Discord sends, with snake_case fields.
  Their methods call the client for you: `message.add_reaction("👍")` is
  `client.add_message_reaction(message.channel_id, message.id, "👍")`.
- The cache lives in [`Collection`](crate::util::collection::Collection)s keyed by id:
  `client.guilds().get(&id)`, `guild.members.get(&id)`,
  `guild.channels.filter(|c| c.kind() == ChannelType::GuildText)`. They hand out `Arc`s, cheap to
  keep.
- [`constants`](crate::constants) holds the enums and flags of the API: channel types, intents,
  permissions, component types.
- Ids are typed: a [`ChannelId`](crate::id::ChannelId) cannot be passed where a
  [`UserId`](crate::id::UserId) is expected.

## Next steps

- [Events and intents](crate::guides::events_and_intents): pick the intents your bot needs.
- [Sending messages](crate::guides::sending_messages): embeds, files, replies and mentions.
- [Slash commands](crate::guides::slash_commands): the commands users see when they type `/`.
- The [examples](https://github.com/ZyGout/eris-rust/tree/main/examples) folder: a complete bot
  for each topic.
