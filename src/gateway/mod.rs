//! The gateway: [`Shard`] (one WebSocket connection to Discord) and [`ShardManager`] (the
//! shards of the client and their connection queue). The handlers of the dispatch events, which
//! keep the cache up to date and emit the client events, are in `dispatch`.

mod cache;
pub(crate) mod connection;
pub(crate) mod dispatch;
pub(crate) mod shard;
mod shard_manager;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(feature = "compression")]
pub(crate) mod zlib;

pub use connection::WsOptions;
pub use shard::{
    DisconnectOptions, GuildChannelInfoOptions, GuildSoundboardSounds, Reconnect, RequestGuildMembersOptions,
    RequestGuildSoundboardSoundsOptions, Shard, ShardStatus,
};
pub use shard_manager::{ShardManager, ShardManagerOptions};
