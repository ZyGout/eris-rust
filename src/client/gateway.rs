//! The gateway methods of the client: connecting the shards, disconnecting them, and the bot's
//! presence.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::client::{Client, ClientApplication, MaxShards, ShardConcurrency};
use crate::constants::GATEWAY_VERSION;
use crate::error::{Error, Result};
use crate::gateway::DisconnectOptions;
use crate::rest::endpoints;
use crate::structures::extended_user::ExtendedUser;
use crate::types::presence::{ActivityPartial, Status};
use crate::util::collection::ToJson;

/// Eris's `sleep` (a `setTimeout`): waits `ms` milliseconds. Like Node's timers, a delay below
/// 1 ms, not a number, or above 2^31 - 1 ms waits 1 ms (so no delay can overflow a `Duration`).
pub(crate) async fn sleep(ms: f64) {
    let ms = if (1.0..=2_147_483_647.0).contains(&ms) { ms } else { 1.0 };
    tokio::time::sleep(Duration::from_secs_f64(ms / 1000.0)).await;
}

impl Client {
    /// Eris's `voiceConnections` in `toJSON`: the pending joins of the voice connection manager.
    fn voice_connections_json(&self) -> Value {
        #[cfg(feature = "voice")]
        return self.voice_connections().to_json();
        #[cfg(not(feature = "voice"))]
        json!({ "pendingGuilds": {} })
    }
}

/// Whether an error is a 401 answer: Discord refused the token.
fn refused_token(error: &Error) -> bool {
    match error {
        Error::Http(e) => e.request.status == 401,
        Error::Rest(e) => e.request.status == 401,
        _ => false,
    }
}

impl Client {
    /// Fetches the gateway URL, then creates the shards and queues them for connection (Eris's
    /// `connect`). Returns once the shards are created, before they are ready: subscribe to the
    /// events to know when they are.
    ///
    /// `GET /gateway/bot` is used when the shard count or the concurrency comes from Discord,
    /// `GET /gateway` otherwise. With `autoreconnect`, a failure is retried after the
    /// `reconnect_delay`, except when Discord refuses the token (401). Needs a tokio runtime.
    pub async fn connect(&self) -> Result<()> {
        loop {
            match self.connect_once().await {
                Ok(()) => return Ok(()),
                Err(error) => {
                    if !self.options().autoreconnect || refused_token(&error) {
                        return Err(error);
                    }
                    let (last, attempts) = {
                        let state = self.state();
                        (state.last_reconnect_delay, state.reconnect_attempts)
                    };
                    let delay = self.options().reconnect_delay.delay(last, attempts);
                    self.debug(
                        format!("Failed to get the gateway, retrying in {delay}ms: {error}"),
                        None,
                    );
                    sleep(delay).await;
                    let mut state = self.state();
                    state.last_reconnect_delay = delay;
                    state.reconnect_attempts += 1;
                }
            }
        }
    }

    async fn connect_once(&self) -> Result<()> {
        let auto_shards = self.options().max_shards == MaxShards::Auto && !self.state().auto_shards_resolved;
        let auto_concurrency = self.options().shard_concurrency == ShardConcurrency::Auto;
        let data = if auto_shards || (auto_concurrency && self.bot()) {
            {
                let mut token = self
                    .inner
                    .token
                    .write()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if !token.starts_with("Bot ") {
                    *token = format!("Bot {token}");
                }
            }
            self.call("GET", endpoints::GATEWAY_BOT.to_string()).send().await?
        } else {
            self.call("GET", endpoints::GATEWAY.to_string())
                .no_auth()
                .send()
                .await?
        };
        let url = data.get("url").and_then(Value::as_str).filter(|u| !u.is_empty());
        let shards = data.get("shards").and_then(Value::as_u64).filter(|s| *s != 0);
        let Some(url) = url.filter(|_| !auto_shards || shards.is_some()) else {
            return Err(Error::Invalid("Invalid response from gateway REST call".to_string()));
        };
        let mut url = url.split('?').next().unwrap_or("").to_string();
        if !url.ends_with('/') {
            url.push('/');
        }
        let mut gateway_url = format!("{url}?v={GATEWAY_VERSION}&encoding=json");
        if self.options().compress() {
            gateway_url.push_str("&compress=zlib-stream");
        }
        self.state().gateway_url = Some(gateway_url);
        if auto_shards {
            let Some(shards) = shards.and_then(|s| u32::try_from(s).ok()) else {
                return Err(Error::Invalid(
                    "Failed to autoshard due to lack of data from Discord.".to_string(),
                ));
            };
            self.inner
                .shard_count
                .store(shards, std::sync::atomic::Ordering::Relaxed);
            let mut state = self.state();
            state.auto_shards_resolved = true;
            if state.last_shard_id.is_none() {
                state.last_shard_id = Some(shards - 1);
            }
        }
        if auto_concurrency
            && let Some(concurrency) = data
                .get("session_start_limit")
                .and_then(|l| l.get("max_concurrency"))
                .and_then(Value::as_u64)
        {
            self.shards()
                .set_concurrency(u32::try_from(concurrency).unwrap_or(u32::MAX));
        }
        let first = self.options().first_shard_id;
        let last = self.state().last_shard_id;
        if let Some(last) = last {
            for id in first..=last {
                self.shards().spawn(id)?;
            }
        }
        Ok(())
    }

    /// Disconnects every shard (Eris's `disconnect`): `Reconnect::Auto` or `Reconnect::Yes`
    /// keeps the sessions, `Reconnect::No` forgets them. The connection queue is emptied.
    pub fn disconnect(&self, options: DisconnectOptions) {
        self.state().ready = false;
        for shard in self.shards().values() {
            let _ = shard.disconnect(options, None);
        }
        self.shards().clear_queue();
    }

    /// Sets the AFK flag of the bot's presence on every shard (Eris's `editAFK`).
    pub fn edit_afk(&self, afk: bool) {
        self.state().presence.afk = afk;
        for shard in self.shards().values() {
            let _ = shard.edit_afk(afk);
        }
    }

    /// Sets the bot's status and activities on every shard (Eris's `editStatus`): `None` keeps
    /// the current value, an empty list removes the activities. Eris's forms map as follows:
    /// `editStatus(activities)` is `edit_status(None, Some(activities))`, a single activity is a
    /// list of one, and `null` activities are an empty list.
    pub fn edit_status(&self, status: Option<Status>, activities: Option<Vec<ActivityPartial>>) {
        {
            let mut state = self.state();
            if let Some(status) = status.clone().filter(|s| !s.as_str().is_empty()) {
                state.presence.status = status;
            }
            if let Some(activities) = &activities {
                state.presence.activities = Some(activities.clone());
            }
        }
        for shard in self.shards().values() {
            let _ = shard.edit_status(status.clone(), activities.clone());
        }
    }

    /// Stores the bot user of READY (Eris's `client.user`), and its plain user in the user
    /// cache.
    pub(crate) fn set_user(&self, data: &Value) -> Arc<ExtendedUser> {
        let user = Arc::new(ExtendedUser::new(data, self));
        let _ = self.users().update(data, self);
        *self
            .inner
            .user
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::clone(&user));
        user
    }

    /// Updates the bot user from a USER_UPDATE payload.
    pub(crate) fn update_user(&self, data: &Value) {
        let mut slot = self
            .inner
            .user
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(user) = slot.as_mut() {
            Arc::make_mut(user).update(data);
        }
    }

    /// Stores the application of READY.
    pub(crate) fn set_application(&self, data: Option<&Value>) {
        let application = data.and_then(|a| {
            Some(ClientApplication {
                id: crate::util::json::id(a, "id")?,
                flags: crate::util::json::uint(a, "flags"),
            })
        });
        *self
            .inner
            .application_id
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = application.as_ref().map(|a| a.id);
        self.state().application = application;
    }

    /// Eris's `toJSON`. The token and the WebSocket header values are never included;
    /// `groupChannels`, `notes`, `userGuildSettings` and `userSettings` are never set, so never
    /// serialized.
    pub fn to_json(&self) -> Value {
        // The shards lock their own state and may lock the client's: serialize the shard manager
        // (and its queued shards) first, so the client's state is never held while a shard is
        // locked. Eris's `shards` is the ShardManager, whose JSON form is its own.
        let shards = self.shards().to_json();
        let state = self.state();
        let map = |pairs: Vec<(String, String)>| -> Value {
            Value::Object(pairs.into_iter().map(|(k, v)| (k, Value::String(v))).collect())
        };
        let application = state
            .application
            .as_ref()
            .map(|a| json!({ "id": a.id.to_string(), "flags": a.flags }));
        let options = self.options();
        let disable_events: serde_json::Map<String, Value> = options
            .disable_events
            .iter()
            .map(|e| (e.clone(), Value::Bool(true)))
            .collect();
        let mut ws = serde_json::Map::new();
        if let Some(timeout) = options.ws.handshake_timeout {
            ws.insert("handshakeTimeout".into(), json!(timeout));
        }
        // The handshake header values can carry credentials (a proxy's authorization): like the
        // token, they stay out of the JSON form; only their names are written.
        if !options.ws.headers.is_empty() {
            let names: Vec<&str> = options.ws.headers.iter().map(|(k, _)| k.as_str()).collect();
            ws.insert("headers".into(), json!(names));
        }
        // Eris replaces maxShards "auto" with Discord's count at the first connect.
        let max_shards = if options.max_shards == MaxShards::Auto && !state.auto_shards_resolved {
            json!("auto")
        } else {
            json!(self.max_shards())
        };
        // Base.toJSON skips what is still undefined: the application before READY, the gateway
        // URL before connect, the last shard id while maxShards is an unresolved "auto" (with 0
        // shards Eris's last shard id is -1).
        let last_shard_id = match state.last_shard_id {
            Some(n) => Some(json!(n)),
            None if options.max_shards == MaxShards::Count(0) => Some(json!(-1)),
            None => None,
        };
        let undefined = (
            application.is_none(),
            state.gateway_url.is_none(),
            last_shard_id.is_none(),
        );
        let mut out = json!({
            "application": application,
            "bot": state.bot,
            "channelGuildMap": map(self.inner.channel_guild_map.entries().into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
            "gatewayURL": state.gateway_url,
            "guilds": self.guilds().to_json(),
            "guildShardMap": Value::Object(self.inner.guild_shard_map.entries().into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect()),
            "lastConnect": state.last_connect,
            "lastReconnectDelay": state.last_reconnect_delay,
            "options": {
                "allowedMentions": crate::client::rest::messages::format_allowed_mentions(&options.allowed_mentions)
                    .unwrap_or(Value::Null),
                "autoreconnect": options.autoreconnect,
                "compress": options.compress(),
                "connectionTimeout": options.connection_timeout,
                "defaultImageFormat": options.default_image_format,
                "defaultImageSize": options.default_image_size,
                "disableEvents": disable_events,
                "firstShardID": options.first_shard_id,
                "getAllUsers": options.get_all_users,
                "guildCreateTimeout": options.guild_create_timeout,
                "intents": self.intents().bits(),
                "largeThreshold": options.large_threshold,
                "lastShardID": last_shard_id,
                // Infinity (no limit) is written null by JSON.stringify.
                "maxReconnectAttempts": options.max_reconnect_attempts,
                "maxResumeAttempts": options.max_resume_attempts,
                "maxShards": max_shards,
                "messageLimit": options.message_limit,
                "opusOnly": options.opus_only,
                "requestTimeout": options.request_timeout,
                "restMode": options.rest_mode,
                "seedVoiceConnections": options.seed_voice_connections,
                "shardConcurrency": match options.shard_concurrency {
                    crate::client::ShardConcurrency::Auto => json!("auto"),
                    crate::client::ShardConcurrency::Count(n) => json!(n),
                },
                "ws": ws,
            },
            "presence": state.presence,
            "dmChannelMap": map(self.inner.dm_channel_map.entries().into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
            "dmChannels": self.dm_channels().to_json(),
            "ready": state.ready,
            "reconnectAttempts": state.reconnect_attempts,
            "requestHandler": self.request_handler().to_json(),
            "shards": shards,
            "startTime": state.start_time,
            "unavailableGuilds": self.unavailable_guilds().to_json(),
            "users": self.users().to_json(),
            "voiceConnections": self.voice_connections_json(),
        });
        if let Some(o) = out.as_object_mut() {
            if undefined.0 {
                o.shift_remove("application");
            }
            if undefined.1 {
                o.shift_remove("gatewayURL");
            }
            if undefined.2
                && let Some(options) = o.get_mut("options").and_then(Value::as_object_mut)
            {
                options.shift_remove("lastShardID");
            }
        }
        out
    }
}

/// `[Client <bot user id>]`, Eris's `toString`; `[Client]` before the bot user is known (Eris
/// throws then).
impl fmt::Display for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.user() {
            Some(user) => write!(f, "[Client {}]", user.id),
            None => f.write_str("[Client]"),
        }
    }
}

#[cfg(test)]
mod tests;
