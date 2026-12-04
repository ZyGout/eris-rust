# Sharding

A gateway connection, a shard, can hold up to 2,500 servers. Past that, Discord requires your
bot to open several shards, each one receiving the events of part of the servers. The client
does it for you: one [`Client`](crate::Client) runs as many shards as you ask for.

## Let Discord choose

```rust
use eris_rust::ClientOptions;
use eris_rust::client::MaxShards;

let options = ClientOptions {
    max_shards: MaxShards::Auto,
    ..ClientOptions::default()
};
```

With `MaxShards::Auto`, the client asks Discord for the recommended shard count when it connects.
It also starts the shards as fast as Discord allows (`shard_concurrency`, `Auto` by default), and
waits for every shard before it emits `Event::Ready`.

## Watch the shards

Each shard is a [`Shard`](crate::gateway::Shard) in
[`client.shards()`](crate::Client::shards), keyed by its id:

```rust,no_run
use eris_rust::events::Event;
# async fn run(client: eris_rust::Client) {

let mut events = client.subscribe();
while let Some(event) = events.recv().await {
    match &*event {
        Event::ShardReady { shard_id } => println!("Shard {shard_id} is ready"),
        Event::ShardDisconnect { error, shard_id } => {
            eprintln!("Shard {shard_id} disconnected: {error:?}");
        }
        Event::ShardResume { shard_id } => println!("Shard {shard_id} resumed"),
        _ => {}
    }
}

// The latency is known once a heartbeat was acknowledged.
let latencies = client.shards().map(|shard| match shard.latency() {
    Some(ms) => format!("{}: {ms} ms", shard.id()),
    None => format!("{}: no heartbeat yet", shard.id()),
});
# }
```

A guild knows its shard: `guild.shard_id`, or `guild.shard()` for the shard itself.

## Split across processes

When one process is not enough, run several, each with its own range of shards. Every process
must use the same `max_shards`:

```rust
use eris_rust::ClientOptions;
use eris_rust::client::MaxShards;

// Process 1 of 2
let options = ClientOptions {
    max_shards: MaxShards::Count(16),
    first_shard_id: 0,
    last_shard_id: Some(7),
    ..ClientOptions::default()
};

// Process 2 of 2: first_shard_id 8, last_shard_id Some(15)
```

Each process only caches the servers of its shards. To get data from the others, send it between
your processes, for example over a message queue or Redis.

> Shards in the same rate limit bucket start one after the other, 5 seconds apart. With
> `ShardConcurrency::Auto`, the client reads how many can start at once from Discord, so large
> bots start much faster.

## Reconnecting

When a shard loses its connection, it resumes the session, so no event is lost. If that fails, it
opens a new session. Set `autoreconnect: false` to handle reconnection yourself.

## Large servers

Discord does not send the full member list of large servers. To get every member, set
`get_all_users: true` with the `GUILD_MEMBERS` intent. Startup then takes longer, since each
shard downloads the member lists. To fetch the members of one server when you need them, use
`guild.fetch_members(...)` instead:

```rust,no_run
use eris_rust::gateway::RequestGuildMembersOptions;
# async fn run(guild: &eris_rust::structures::guild::Guild) -> eris_rust::Result<()> {

let members = guild.fetch_members(RequestGuildMembersOptions::default()).await?;
println!("{} members", members.len());
# Ok(())
# }
```
