//! `ShardManager`: the shards of the client and their connection queue (Eris's
//! `ShardManager`).

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use crate::client::{Client, ClientRef};
use crate::error::Error;
use crate::events::Event;
use crate::gateway::shard::Shard;
use crate::util::collection::Collection;
use crate::util::latency::now_ms;

/// The options of the shard manager (Eris's `ShardManagerOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShardManagerOptions {
    /// How many shards may identify at the same time (`max_concurrency`); 1 by default. The
    /// client sets it from its `shard_concurrency` option, or from Discord's answer.
    pub concurrency: u32,
}

impl Default for ShardManagerOptions {
    fn default() -> Self {
        Self { concurrency: 1 }
    }
}

impl From<Option<u32>> for ShardManagerOptions {
    fn from(concurrency: Option<u32>) -> Self {
        Self {
            concurrency: concurrency.unwrap_or(1),
        }
    }
}

/// The shards of the client (Eris's `ShardManager`, a collection of shards). Dereferences to
/// the [`Collection`] of shards.
pub struct ShardManager {
    client: ClientRef,
    shards: Collection<Shard>,
    options: Mutex<ShardManagerOptions>,
    buckets: Mutex<BTreeMap<u32, i64>>,
    connect_queue: Mutex<Vec<Shard>>,
    connect_timeout: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// Held while `try_connect` runs: Eris's single thread runs it to completion, so two calls
    /// never interleave. A call that finds it held asks for one more round instead.
    trying: Mutex<()>,
    try_again: std::sync::atomic::AtomicBool,
}

impl fmt::Debug for ShardManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShardManager")
            .field("shards", &self.shards.len())
            .field("options", &self.options())
            .field("buckets", &self.buckets())
            .field("connect_queue", &self.connect_queue())
            .finish()
    }
}

/// `[ShardManager size]`, Eris's `toString`.
impl fmt::Display for ShardManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[ShardManager {}]", self.shards.len())
    }
}

impl Deref for ShardManager {
    type Target = Collection<Shard>;
    fn deref(&self) -> &Collection<Shard> {
        &self.shards
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ShardManager {
    /// An empty manager (Eris's constructor; `concurrency` defaults to 1).
    pub(crate) fn new(client: ClientRef, options: impl Into<ShardManagerOptions>) -> Self {
        Self {
            client,
            shards: Collection::new(None),
            options: Mutex::new(options.into()),
            buckets: Mutex::new(BTreeMap::new()),
            connect_queue: Mutex::new(Vec::new()),
            connect_timeout: Mutex::new(None),
            trying: Mutex::new(()),
            try_again: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// The options.
    pub fn options(&self) -> ShardManagerOptions {
        *lock(&self.options)
    }

    /// When each identify bucket (`id % concurrency`) last connected a shard (Unix
    /// milliseconds; Eris's `buckets`).
    pub fn buckets(&self) -> BTreeMap<u32, i64> {
        lock(&self.buckets).clone()
    }

    /// The ids of the shards waiting to connect (Eris's `connectQueue`).
    pub fn connect_queue(&self) -> Vec<u32> {
        lock(&self.connect_queue).iter().map(Shard::id).collect()
    }

    /// Whether a retry of the queue is planned (Eris's `connectTimeout`).
    pub fn connect_timeout(&self) -> bool {
        lock(&self.connect_timeout).is_some()
    }

    /// Sets how many shards may identify at the same time (Eris's `setConcurrency`).
    pub fn set_concurrency(&self, concurrency: u32) {
        lock(&self.options).concurrency = concurrency;
    }

    fn bucket_of(&self, id: u32) -> u32 {
        match self.options().concurrency {
            0 => 0,
            n => id % n,
        }
    }

    /// Queues a shard for connection and tries the queue (Eris's `connect`).
    pub fn connect(&self, shard: Shard) {
        lock(&self.connect_queue).push(shard);
        self.try_connect();
    }

    /// Creates the shard of an id when it does not exist yet, and queues it when it is
    /// disconnected (Eris's `spawn`). Needs a tokio runtime.
    pub fn spawn(&self, id: u32) -> Result<(), Error> {
        let client = self.client.require()?;
        let shard = match self.shards.get(&id) {
            Some(s) => (*s).clone(),
            None => (*self.shards.add(Shard::new(id, &client), false)).clone(),
        };
        if shard.status() == crate::gateway::ShardStatus::Disconnected {
            self.connect(shard);
        }
        Ok(())
    }

    /// Connects the queued shards whose identify bucket is free: a shard that starts a new
    /// session waits 5 seconds after the last connection of its bucket, and every shard waits
    /// while another of its bucket is connecting. The rest is tried again 500 ms later (Eris's
    /// `tryConnect`; Eris skips the shard after each one it connects, this checks them all).
    pub fn try_connect(&self) {
        use std::sync::atomic::Ordering;
        let Ok(_running) = self.trying.try_lock() else {
            self.try_again.store(true, Ordering::SeqCst);
            return;
        };
        loop {
            self.try_again.store(false, Ordering::SeqCst);
            self.try_connect_once();
            if !self.try_again.load(Ordering::SeqCst) {
                break;
            }
        }
    }

    fn try_connect_once(&self) {
        let queue = lock(&self.connect_queue).clone();
        if queue.is_empty() {
            return;
        }
        for shard in queue {
            let key = self.bucket_of(shard.id());
            let last = lock(&self.buckets).get(&key).copied().unwrap_or(0);
            if shard.session_id().is_none() && now_ms() - last < 5000 {
                continue;
            }
            if self.shards.some(|s| s.connecting() && self.bucket_of(s.id()) == key) {
                continue;
            }
            let _ = shard.connect();
            lock(&self.buckets).insert(key, now_ms());
            let mut queue = lock(&self.connect_queue);
            if let Some(at) = queue.iter().position(|s| s.id() == shard.id()) {
                queue.remove(at);
            }
        }
        let remaining = !lock(&self.connect_queue).is_empty();
        let mut timeout = lock(&self.connect_timeout);
        if timeout.is_none() && remaining {
            let client = self.client.clone();
            *timeout = Some(tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if let Some(client) = client.get() {
                    let shards = client.shards();
                    *lock(&shards.connect_timeout) = None;
                    shards.try_connect();
                }
            }));
        }
    }

    /// Empties the connection queue (part of Eris's `Client.disconnect`).
    pub(crate) fn clear_queue(&self) {
        lock(&self.connect_queue).clear();
    }

    /// A shard received READY or RESUMED: its bucket's 5 second window restarts and the queue
    /// is tried (Eris's `_readyPacketCB`).
    pub(crate) fn ready_packet(&self, shard_id: u32) {
        let key = self.bucket_of(shard_id);
        lock(&self.buckets).insert(key, now_ms());
        self.try_connect();
    }

    fn all_ready(&self) -> bool {
        self.shards.every(Shard::ready)
    }

    /// The client turns ready once every shard is: checked and set under the client's state
    /// lock, so two shards turning ready together emit `Ready` once (Eris's single thread runs
    /// each listener to completion).
    fn try_turn_ready(&self, client: &Client) {
        if !self.all_ready() {
            return;
        }
        {
            let mut state = client.state();
            if state.ready {
                return;
            }
            state.ready = true;
            state.start_time = now_ms();
        }
        client.emit(Event::Ready);
    }

    /// A shard turned ready (Eris's `ready` listener of `spawn`).
    pub(crate) fn on_shard_ready(&self, client: &Client, id: u32) {
        client.emit(Event::ShardReady { shard_id: id });
        self.try_turn_ready(client);
    }

    /// A shard resumed (Eris's `resume` listener of `spawn`).
    pub(crate) fn on_shard_resume(&self, client: &Client, id: u32) {
        client.emit(Event::ShardResume { shard_id: id });
        self.try_turn_ready(client);
    }

    /// A shard disconnected (Eris's `disconnect` listener of `spawn`).
    pub(crate) fn on_shard_disconnect(&self, client: &Client, error: Option<Arc<Error>>, id: u32) {
        client.emit(Event::ShardDisconnect { error, shard_id: id });
        if self.shards.some(Shard::ready) {
            return;
        }
        {
            let mut state = client.state();
            state.ready = false;
            state.start_time = 0;
        }
        client.emit(Event::Disconnect);
    }

    /// Eris's `toJSON`.
    ///
    /// As `Base.toJSON` writes them: `buckets` (a `Map`) as the list of its values, the
    /// timestamps; `connectQueue` as the queued shards' forms; `connectTimeout` `null` when no
    /// retry is planned (Eris's pending `Timeout` object, which `JSON.stringify` cannot even
    /// write, is `true` here).
    pub fn to_json(&self) -> Value {
        let buckets: Vec<i64> = self.buckets().into_values().collect();
        let queue: Vec<Shard> = lock(&self.connect_queue).iter().cloned().collect();
        let queue: Vec<Value> = queue.iter().map(Shard::to_json).collect();
        json!({
            "buckets": buckets,
            "connectQueue": queue,
            "connectTimeout": if self.connect_timeout() { Value::Bool(true) } else { Value::Null },
            "options": { "concurrency": self.options().concurrency },
        })
    }
}
