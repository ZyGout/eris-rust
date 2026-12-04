# Errors and rate limits

## Request errors

Every method that calls Discord returns a [`Result`](crate::Result). When Discord refuses the
request, the error is an [`Error::Rest`](crate::Error::Rest) holding a
[`DiscordRestError`](crate::errors::DiscordRestError), whose `code()` is Discord's
[JSON error code](https://discord.com/developers/docs/topics/opcodes-and-status-codes#json-json-error-codes):

```rust,no_run
use eris_rust::Error;
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {

match client.create_message(channel_id, "Hello", None).await {
    Ok(_) => {}
    Err(Error::Rest(err)) if err.code() == 50013 => {
        eprintln!("Missing permissions in {channel_id}");
    }
    Err(err) => return Err(err),
}
# Ok(())
# }
```

| Code | Meaning |
| --- | --- |
| `10003` | Unknown channel |
| `10008` | Unknown message: it was deleted |
| `10062` | Unknown interaction: you answered after 3 seconds, or twice |
| `50001` | Missing access: the bot cannot see the channel |
| `50007` | Cannot send messages to this user: DMs closed, or no shared server |
| `50013` | Missing permissions |
| `50035` | Invalid form body: the error's message lists each invalid field |

When Discord answers with an HTTP error and no JSON body, such as a `502`, the error is an
[`Error::Http`](crate::Error::Http) whose `code()` is the HTTP status. The other variants of
[`Error`](crate::Error) say what else failed: a timeout, a lost connection, an answer that is
not valid JSON or ended early, an invalid argument (Eris's thrown errors, with the same
messages).

Unlike a promise nobody awaits, a `Result` you ignore is a compiler warning: handle it with `?`,
`match`, or log it.

## Gateway errors

Connection problems come as `Event::Error`, with the id of the shard. The client reconnects on
its own, so log them and move on:

```rust,no_run
use eris_rust::events::Event;
# fn run(event: &Event) {

if let Event::Error { error, shard_id } = event {
    eprintln!("Shard {shard_id:?}: {error}");
}
# }
```

`Event::Warn` reports things that work but look wrong, and `Event::Debug` traces everything:
match it when you investigate.

## Rate limits

Discord limits how many requests a bot can make per route. The client tracks these limits from
the response headers and queues your requests, so you never need to wait yourself: a burst of 50
`create_message` calls is sent as fast as Discord allows. If Discord still answers
`429 Too Many Requests`, the client waits and retries.

A `502 Bad Gateway` is retried up to 3 times before the call returns the error.

The `rest` options tune the request handler:

```rust
use eris_rust::ClientOptions;
use eris_rust::rest::RestOptions;

let options = ClientOptions {
    rest: RestOptions {
        request_timeout: 30_000, // ms before a request fails with a timeout
        latency_threshold: 30_000, // clock offset (ms) that triggers the "your clock" warning
        ..RestOptions::default()
    },
    ..ClientOptions::default()
};
```

The gateway has its own limits, such as 120 commands per minute per shard. The client spaces out
what it sends to stay under them. When Discord still rate limits a gateway request, such as a
request for guild members, the client emits `Event::RateLimited`.
