# eris-rust

A Discord library for Rust, ported from [Eris](https://github.com/abalabahaha/eris) through its
maintained fork [`@zygout/eris`](https://github.com/ZyGout/eris): one client that combines the
REST API, the gateway with sharding and a shared cache, plus interactions, a prefix command
framework and voice (DAVE end-to-end encryption included) behind cargo features.

Every class, method, option, endpoint, constant and event of Eris is ported, and checked by
`cargo xtask parity` (see below). The crate is not published on crates.io yet.

## Installing

```toml
[dependencies]
eris-rust = { git = "https://github.com/ZyGout/eris-rust" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

| Feature | Adds |
| --- | --- |
| `voice` | Voice connections, playback, receive and DAVE. Playing most formats needs [FFmpeg](https://ffmpeg.org) on the `PATH`; nothing else to install. |
| `command` | The prefix command framework (`CommandClient`). |
| `compression` | zlib-stream compression of the gateway. |

## Ping Pong Example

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
            // MESSAGE_CONTENT is privileged: enable "Message Content Intent" on your
            // application's Bot page first
            intents: (Intents::GUILDS | Intents::GUILD_MESSAGES | Intents::MESSAGE_CONTENT)
                .into(),
            ..ClientOptions::default()
        },
    )?;

    let mut events = client.subscribe();
    client.connect().await?; // Get the bot to connect to Discord

    while let Some(event) = events.recv().await {
        match &*event {
            Event::Ready => println!("Ready!"),
            Event::Error { error, .. } => eprintln!("{error}"), // or your preferred logger
            Event::MessageCreate { message } => match message.content.as_str() {
                "!ping" => {
                    client.create_message(message.channel_id, "Pong!", None).await?;
                }
                "!pong" => {
                    client.create_message(message.channel_id, "Ping!", None).await?;
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(())
}
```

More examples are in [the examples folder](examples): Eris's ten examples, each runnable with
`DISCORD_TOKEN=... cargo run --example <name>` (plus `--features command` or `--features voice`
for the ones that need it).

## Documentation

`cargo doc --all-features --open` builds the API reference and the guides (`eris_rust::guides`):
getting started, events and intents, sending messages, slash commands, components and modals,
prefix commands, sharding, voice, errors and rate limits, lobbies and the Social SDK, OAuth2
clients, and migrating from Eris. Their sources are in [docs/guides](docs/guides), and every code
block in them is compiled by the test suite.

## How the port is checked

The port is measured against the source it replaces, `@zygout/eris` 0.21.1:

- `parity/inventory.json` lists every class, method, option, endpoint, constant, gateway event and
  documented argument of Eris, extracted from its syntax tree by `tools/extract/extract.js`.
- `parity/registry/` describes the behavior of every Eris function, one edge case per line.
- `parity/excluded.toml` names the few things left out (deprecated APIs, browser support, ETF
  encoding), one by one, with the reason.
- `cargo xtask parity` runs the test suite and fails when an inventory entry has no status, when a
  finished entry points to a missing symbol or test, when an edge case has no passing test, or when
  the code holds placeholders.

Beyond the mock servers of the test suite, the gateway, interactions, the command framework and
voice (with DAVE, a person in the call) were run against Discord with a test bot
(`tests/live_*.rs`, ignored by default). [PLAN.md](PLAN.md) records the milestones, the design,
and every place where the port deliberately differs from Eris.

## License

MIT. eris-rust is a derived work of Eris, copyright (c) 2016-2021 abalabahaha and the Eris
contributors; see [LICENSE](LICENSE).
