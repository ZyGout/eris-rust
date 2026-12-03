//! Tests of the dispatch handlers: every event is fed from its fixture (`parity/fixtures/events/`)
//! through the shard, then the registry cases of `wsEvent` one by one.

mod channels;
mod guilds;
mod interactions;
mod members;
mod messages;
mod misc;
mod threads;
#[cfg(feature = "voice")]
mod voice;
mod world;
