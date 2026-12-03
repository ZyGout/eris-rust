//! Runs 16 shards in one client and reports each one as it gets ready (Eris's
//! `examples/sharding.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example sharding
//! ```
//!
//! `GUILD_MEMBERS` and `GUILD_PRESENCES` are privileged: turn them on on your application's Bot
//! page first.

use std::time::Instant;

use eris_rust::client::MaxShards;
use eris_rust::constants::Intents;
use eris_rust::events::Event;
use eris_rust::{Client, ClientOptions};

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN to your bot's token");
    let client = Client::new(
        format!("Bot {token}"),
        ClientOptions {
            first_shard_id: 0,
            last_shard_id: Some(15),
            max_shards: MaxShards::Count(16),
            get_all_users: false,
            intents: (Intents::GUILDS | Intents::GUILD_MEMBERS | Intents::GUILD_PRESENCES).into(),
            ..ClientOptions::default()
        },
    )?;
    let mut events = client.subscribe();
    let started = Instant::now();
    client.connect().await?;

    while let Some(event) = events.recv().await {
        match &*event {
            // Every shard is ready
            Event::Ready => println!("Ready! ({:?})", started.elapsed()),
            Event::Error { error, shard_id } => eprintln!("shard {shard_id:?}: {error}"),
            Event::ShardReady { shard_id } => println!("Shard {shard_id} ready!"),
            _ => {}
        }
    }
    Ok(())
}
