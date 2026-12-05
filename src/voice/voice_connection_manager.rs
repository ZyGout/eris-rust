//! `VoiceConnectionManager`: the voice connections of a client, by guild (Eris's
//! `VoiceConnectionManager`).

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use indexmap::IndexMap;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

use super::voice_connection::{VoiceConnectData, VoiceConnection, VoiceConnectionEvent, VoiceConnectionOptions};
use crate::error::{Error, Result};
use crate::gateway::Shard;
use crate::id::{ChannelId, GuildId, UserId};

/// Options of a join (Eris's `JoinVoiceChannelOptions`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JoinVoiceChannelOptions {
    /// Whether end-to-end encryption (DAVE) is enabled (default `true`).
    pub dave_encryption: Option<bool>,
    /// Decryption failures before a DAVE recovery (default 36).
    pub decryption_failure_tolerance: Option<u32>,
    /// Whether the connection only plays Opus (default: the client's `opus_only`).
    pub opus_only: Option<bool>,
    /// Whether the bot deafens itself.
    pub self_deaf: bool,
    /// Whether the bot mutes itself.
    pub self_mute: bool,
    /// Whether the connection plays a shared stream.
    pub shared: bool,
}

/// A voice server update with what the shard adds (Eris's `VoiceServerUpdateData`).
#[derive(Clone, Default)]
pub struct VoiceServerUpdateData {
    /// The guild.
    pub guild_id: GuildId,
    /// The voice server, `None` while Discord allocates one.
    pub endpoint: Option<String>,
    /// The voice token.
    pub token: Option<String>,
    /// The shard's session.
    pub session_id: Option<String>,
    /// The bot user.
    pub user_id: Option<UserId>,
    /// The shard that received the update.
    pub shard: Option<Shard>,
}

impl fmt::Debug for VoiceServerUpdateData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VoiceServerUpdateData")
            .field("guild_id", &self.guild_id)
            .field("endpoint", &self.endpoint)
            .field("session_id", &self.session_id)
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

/// A join waiting for the voice server.
struct PendingJoin {
    channel_id: ChannelId,
    options: JoinVoiceChannelOptions,
    waiters: Vec<oneshot::Sender<Result<VoiceConnection>>>,
    timeout: Option<AbortHandle>,
    /// Whether the voice server answered (the connection's events settle the join).
    waiting: bool,
}

#[derive(Default)]
struct ManagerState {
    connections: IndexMap<GuildId, VoiceConnection>,
    pending: HashMap<GuildId, PendingJoin>,
    /// Tests: the connections it creates use `ws://`.
    #[cfg(test)]
    insecure: bool,
}

/// The voice connections of a client (Eris's `VoiceConnectionManager`, a collection of
/// connections by guild). Cloning gives a handle to the same connections.
#[derive(Clone, Default)]
pub struct VoiceConnectionManager(Arc<Mutex<ManagerState>>);

impl fmt::Debug for VoiceConnectionManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let st = self.state();
        f.debug_struct("VoiceConnectionManager")
            .field("connections", &st.connections.keys().collect::<Vec<_>>())
            .field("pending", &st.pending.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Whether the test transport is plain UDP (tests only).
fn insecure(_st: &ManagerState) -> bool {
    #[cfg(test)]
    return _st.insecure;
    #[cfg(not(test))]
    false
}

impl VoiceConnectionManager {
    /// An empty manager (Eris's constructor).
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, ManagerState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tests: the connections it creates connect with `ws://`.
    #[cfg(test)]
    pub(crate) fn set_insecure(&self) {
        self.state().insecure = true;
    }

    /// The connection of a guild.
    pub fn get(&self, guild_id: GuildId) -> Option<VoiceConnection> {
        self.state().connections.get(&guild_id).cloned()
    }

    /// Every connection.
    pub fn values(&self) -> Vec<VoiceConnection> {
        self.state().connections.values().cloned().collect()
    }

    /// The number of connections.
    pub fn len(&self) -> usize {
        self.state().connections.len()
    }

    /// Whether there is no connection.
    pub fn is_empty(&self) -> bool {
        self.state().connections.is_empty()
    }

    /// Whether a guild has a connection (Eris's manager is a `Collection`: `has`).
    pub fn has(&self, guild_id: GuildId) -> bool {
        self.state().connections.contains_key(&guild_id)
    }

    /// The guilds with a connection (`keys`).
    pub fn keys(&self) -> Vec<GuildId> {
        self.state().connections.keys().copied().collect()
    }

    /// Takes a connection out of the manager without disconnecting it (`remove`); `leave`
    /// disconnects and removes.
    pub fn remove(&self, guild_id: GuildId) -> Option<VoiceConnection> {
        self.state().connections.shift_remove(&guild_id)
    }

    /// The first connection that satisfies the predicate (`find`).
    pub fn find(&self, mut f: impl FnMut(&VoiceConnection) -> bool) -> Option<VoiceConnection> {
        self.values().into_iter().find(|c| f(c))
    }

    /// The connections that satisfy the predicate (`filter`).
    pub fn filter(&self, mut f: impl FnMut(&VoiceConnection) -> bool) -> Vec<VoiceConnection> {
        self.values().into_iter().filter(|c| f(c)).collect()
    }

    /// The guilds with a pending join, and the channel each waits for.
    pub fn pending_guilds(&self) -> Vec<(GuildId, ChannelId)> {
        self.state().pending.iter().map(|(g, p)| (*g, p.channel_id)).collect()
    }

    /// Adds a connection (Eris's `add`): an existing connection of the guild is kept and
    /// returned.
    pub fn add(&self, connection: VoiceConnection) -> VoiceConnection {
        self.state()
            .connections
            .entry(connection.id())
            .or_insert(connection)
            .clone()
    }

    /// Joins a channel of a guild (Eris's `join`): an existing connection with a socket switches
    /// to it and resolves once ready; otherwise the join waits 10 seconds for the voice server
    /// update. A second join of the same guild waits for the same connection (Eris forgets the
    /// first one).
    pub async fn join(
        &self,
        guild_id: GuildId,
        channel_id: ChannelId,
        options: JoinVoiceChannelOptions,
    ) -> Result<VoiceConnection> {
        if let Some(connection) = self.get(guild_id).filter(VoiceConnection::has_ws) {
            connection.switch_channel(Some(channel_id), false);
            // Eris listens only to a connection that is not ready.
            if connection.ready() {
                return Ok(connection);
            }
            // Hooked synchronously, as Eris's `once` listeners: an error disconnects the
            // connection when it happens, even if this future is dropped before.
            let (tx, rx) = oneshot::channel();
            let weak = Arc::downgrade(&connection.inner);
            let mut tx = Some(tx);
            let hook = connection.events().once(move |event| {
                let result = match event {
                    VoiceConnectionEvent::Ready => Ok(()),
                    VoiceConnectionEvent::Disconnect(error) => Err(error
                        .as_ref()
                        .map_or_else(|| "Disconnected".to_string(), ToString::to_string)),
                    VoiceConnectionEvent::Error(error) => {
                        if let Some(inner) = weak.upgrade() {
                            VoiceConnection { inner }.disconnect(None, false);
                        }
                        Err(error.to_string())
                    }
                    _ => return false,
                };
                if let Some(tx) = tx.take() {
                    let _ = tx.send(result);
                }
                true
            });
            // Ready meanwhile, before the hook was in place: nothing more to wait for.
            if connection.ready() {
                connection.events().off(hook);
                return Ok(connection);
            }
            return match rx.await {
                Ok(Ok(())) => Ok(connection),
                Ok(Err(e)) => Err(Error::Voice(e)),
                Err(_) => Err(Error::Voice("Disconnected".into())),
            };
        }
        let (tx, rx) = oneshot::channel();
        {
            let mut st = self.state();
            // An entry whose voice server answered waits on a connection's events; once that
            // connection left the manager (`remove`), nothing settles it any more. Eris writes a
            // fresh entry for each such join: its old waiters fail, and this join starts over.
            if st.pending.get(&guild_id).is_some_and(|p| p.waiting) && !st.connections.contains_key(&guild_id) {
                st.pending.remove(&guild_id);
            }
            match st.pending.get_mut(&guild_id) {
                Some(pending) => {
                    pending.channel_id = channel_id;
                    pending.options = options;
                    pending.waiters.push(tx);
                }
                None => {
                    let manager = self.clone();
                    let timeout = tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        let pending = {
                            let mut st = manager.state();
                            match st.pending.get(&guild_id) {
                                Some(p) if !p.waiting => st.pending.remove(&guild_id),
                                _ => None,
                            }
                        };
                        if let Some(p) = pending {
                            for waiter in p.waiters {
                                let _ = waiter.send(Err(Error::Voice("Voice connection timeout".into())));
                            }
                        }
                    })
                    .abort_handle();
                    st.pending.insert(
                        guild_id,
                        PendingJoin {
                            channel_id,
                            options,
                            waiters: vec![tx],
                            timeout: Some(timeout),
                            waiting: false,
                        },
                    );
                }
            }
        }
        rx.await.unwrap_or_else(|_| Err(Error::Voice("Disconnected".into())))
    }

    /// Leaves the voice connection of a guild (Eris's `leave`): disconnected, destroyed and
    /// removed.
    pub fn leave(&self, guild_id: GuildId) {
        let Some(connection) = self.get(guild_id) else {
            return;
        };
        connection.disconnect(None, false);
        connection.destroy();
        self.state().connections.shift_remove(&guild_id);
    }

    /// Switches the connection of a guild to another channel (Eris's `switch`).
    pub fn switch(&self, guild_id: GuildId, channel_id: ChannelId) {
        if let Some(connection) = self.get(guild_id) {
            connection.switch_channel(Some(channel_id), false);
        }
    }

    /// A voice server update (Eris's `voiceServerUpdate`): connects the guild's connection,
    /// created for a pending join; the join settles once on the connection's ready, disconnect
    /// or error.
    pub fn voice_server_update(&self, data: VoiceServerUpdateData) {
        let guild_id = data.guild_id;
        let (existing, pending_info, insecure) = {
            let mut st = self.state();
            let pending = st.pending.get_mut(&guild_id);
            let pending_info = pending.map(|p| {
                if let Some(t) = p.timeout.take() {
                    t.abort();
                }
                let first = !p.waiting;
                p.waiting = true;
                (p.channel_id, p.options.clone(), first)
            });
            (st.connections.get(&guild_id).cloned(), pending_info, insecure(&st))
        };
        let connection = match existing {
            Some(c) => c,
            None => {
                let Some((_, options, _)) = &pending_info else {
                    return;
                };
                // Built without the manager's lock: a new connection may probe for FFmpeg,
                // which runs processes.
                let connection = VoiceConnection::new(
                    guild_id,
                    VoiceConnectionOptions {
                        shared: options.shared,
                        shard: data.shard.clone(),
                        opus_only: options.opus_only.unwrap_or(false),
                        dave_encryption: options.dave_encryption,
                        decryption_failure_tolerance: options.decryption_failure_tolerance,
                    },
                );
                if insecure {
                    #[cfg(test)]
                    connection.set_insecure();
                }
                self.state().connections.entry(guild_id).or_insert(connection).clone()
            }
        };
        let channel = pending_info.as_ref().map(|p| p.0);
        let settle_join = pending_info.is_some_and(|p| p.2);
        if settle_join {
            // Settled from the connection's own events, as they are emitted (Eris's `once`
            // listeners): a leave followed by a join finds no stale pending join.
            let manager = self.clone();
            let weak = Arc::downgrade(&connection.inner);
            connection.events().once(move |event| {
                let result = match event {
                    VoiceConnectionEvent::Ready => Ok(()),
                    VoiceConnectionEvent::Disconnect(error) => Err(error
                        .as_ref()
                        .map_or_else(|| "Disconnected".to_string(), ToString::to_string)),
                    VoiceConnectionEvent::Error(error) => {
                        if let Some(inner) = weak.upgrade() {
                            VoiceConnection { inner }.disconnect(None, false);
                        }
                        Err(error.to_string())
                    }
                    _ => return false,
                };
                let pending = manager.state().pending.remove(&guild_id);
                let connection = weak.upgrade().map(|inner| VoiceConnection { inner });
                for waiter in pending.into_iter().flat_map(|p| p.waiters) {
                    let _ = waiter.send(match (&result, &connection) {
                        (Ok(()), Some(c)) => Ok(c.clone()),
                        (Ok(()), None) => Err(Error::Voice("Disconnected".into())),
                        (Err(e), _) => Err(Error::Voice(e.clone())),
                    });
                }
                true
            });
        }
        connection.connect(VoiceConnectData {
            channel_id: channel.or_else(|| connection.channel_id()),
            endpoint: data.endpoint,
            token: data.token,
            session_id: data.session_id,
            user_id: data.user_id,
        });
    }

    /// Eris's `toJSON`: the pending joins (guild, channel and options).
    pub fn to_json(&self) -> Value {
        let st = self.state();
        json!({
            "pendingGuilds": st.pending.iter().map(|(g, p)| {
                // The options as given (the keys set only), `waiting` once the voice server
                // answered, and `timeout`, null once cleared (a pending timer is `true`: Eris's
                // Timeout object has no JSON form).
                let mut options = serde_json::Map::new();
                if let Some(v) = p.options.dave_encryption {
                    options.insert("daveEncryption".into(), json!(v));
                }
                if let Some(v) = p.options.decryption_failure_tolerance {
                    options.insert("decryptionFailureTolerance".into(), json!(v));
                }
                if let Some(v) = p.options.opus_only {
                    options.insert("opusOnly".into(), json!(v));
                }
                for (key, set) in [
                    ("selfDeaf", p.options.self_deaf),
                    ("selfMute", p.options.self_mute),
                    ("shared", p.options.shared),
                ] {
                    if set {
                        options.insert(key.into(), json!(true));
                    }
                }
                let mut entry = json!({
                    "channelID": p.channel_id,
                    "options": options,
                    "timeout": if p.timeout.is_some() { json!(true) } else { Value::Null },
                });
                if p.waiting {
                    entry["waiting"] = json!(true);
                }
                (g.to_string(), entry)
            }).collect::<serde_json::Map<_, _>>(),
        })
    }
}

#[cfg(test)]
mod tests;

/// `[VoiceConnectionManager]`, Eris's `toString`.
impl fmt::Display for VoiceConnectionManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[VoiceConnectionManager]")
    }
}
