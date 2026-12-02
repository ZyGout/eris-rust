//! The cache the dispatch tests start from, and the fixtures of `parity/fixtures/events/`.
//!
//! Bot user 1; guild 100 (and the unavailable guild 101); text channel 200, voice 201, stage 202,
//! forum 203, category 204, news 205; threads 300 (in 200) and 301 (in 203); members 1, 10
//! (alice, owner) and 11 (bob, connected to 201); user 12 (carol, DM channel 400); roles 100
//! (@everyone) and 110; stage instance 500 in 202; scheduled event 600; sound 700; messages
//! 900 (with reactions) and 901 (with a poll) in 200.

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::client::{Client, ClientOptions, IntentsOption};
use crate::constants::Intents;
use crate::events::Event;
use crate::gateway::Shard;
use crate::gateway::test_support::{attach, drain, set_bot_user};
use crate::id::{ChannelId, GuildId};
use crate::structures::channel::AnyChannel;
use crate::structures::dm_channel::DmChannel;
use crate::structures::guild::Guild;

/// A client with the test cache, its shard 0 (with an open socket that records what it sends)
/// and its events.
pub(crate) struct World {
    pub client: Client,
    pub shard: Shard,
    pub events: UnboundedReceiver<Arc<Event>>,
    /// What the shard sent.
    pub sent: UnboundedReceiver<String>,
}

impl World {
    /// Feeds a packet to the shard and returns the events it emitted.
    pub fn feed(&mut self, packet: Value) -> Vec<Arc<Event>> {
        let _ = drain(&mut self.events);
        self.shard.on_packet(packet).expect("handled");
        drain(&mut self.events)
    }

    /// Feeds a dispatch event `t` with data `d`.
    pub fn dispatch(&mut self, t: &str, d: Value) -> Vec<Arc<Event>> {
        self.feed(json!({ "op": 0, "t": t, "d": d }))
    }

    /// The cached guild 100.
    pub fn guild(&self) -> Arc<Guild> {
        self.client.guilds().get(&GuildId::new(100)).expect("guild 100")
    }

    /// A cached channel.
    pub fn channel(&self, id: u64) -> AnyChannel {
        self.client.get_channel(ChannelId::new(id)).expect("cached channel")
    }
}

/// The fixture of a dispatch event (`parity/fixtures/events/<name>.json`).
pub(crate) fn fixture(name: &str) -> Value {
    let path = format!("{}/parity/fixtures/events/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON")
}

/// The `d` of a fixture.
pub(crate) fn data(name: &str) -> Value {
    fixture(name)["d"].clone()
}

fn user(id: u64, name: &str) -> Value {
    json!({ "id": id.to_string(), "username": name, "global_name": name, "discriminator": "0", "avatar": null })
}

fn member(id: u64, name: &str) -> Value {
    json!({ "user": user(id, name), "roles": ["110"], "joined_at": "2024-01-01T00:00:00.000Z", "nick": null })
}

/// The test cache with every intent.
pub(crate) fn world() -> World {
    world_with(ClientOptions {
        intents: IntentsOption::Bits(Intents::all()),
        ..Default::default()
    })
}

/// The test cache with other options.
pub(crate) fn world_with(options: ClientOptions) -> World {
    let client = Client::new("Bot test-token", options).expect("valid options");
    let shard = (*client.shards().add(Shard::new(0, &client), false)).clone();
    set_bot_user(&client);
    let guild = json!({
        "id": "100", "name": "Test Guild", "owner_id": "10", "member_count": 3, "afk_timeout": 300,
        "features": ["COMMUNITY"], "emojis": [{ "id": "800", "name": "blob", "animated": true }], "stickers": [],
        "roles": [
            { "id": "100", "name": "@everyone", "permissions": "104320577", "position": 0, "color": 0 },
            { "id": "110", "name": "Mods", "permissions": "8", "position": 1, "color": 255, "hoist": false },
        ],
        "channels": [
            { "id": "200", "type": 0, "name": "general", "position": 0, "topic": "chat", "nsfw": false, "rate_limit_per_user": 0, "last_message_id": "901" },
            { "id": "201", "type": 2, "name": "Voice", "position": 1, "bitrate": 64000, "user_limit": 0 },
            { "id": "202", "type": 13, "name": "Stage", "position": 2, "bitrate": 64000 },
            { "id": "203", "type": 15, "name": "Forum", "position": 3, "available_tags": [], "default_forum_layout": 1 },
            { "id": "204", "type": 4, "name": "Category", "position": 4 },
            { "id": "205", "type": 5, "name": "news", "position": 5 },
        ],
        "threads": [
            { "id": "300", "type": 11, "name": "thread", "parent_id": "200", "owner_id": "10", "message_count": 4, "total_message_sent": 5, "member_count": 2,
              "thread_metadata": { "archived": false, "auto_archive_duration": 1440, "archive_timestamp": "2024-01-01T00:00:00.000Z", "locked": false } },
            { "id": "301", "type": 11, "name": "post", "parent_id": "203", "owner_id": "11", "applied_tags": ["2000"],
              "thread_metadata": { "archived": false, "auto_archive_duration": 1440, "archive_timestamp": "2024-01-01T00:00:00.000Z", "locked": false } },
        ],
        "members": [member(1, "erisbot"), member(10, "alice"), member(11, "bob")],
        "presences": [{ "user": { "id": "11" }, "status": "online", "activities": [], "client_status": { "desktop": "online" } }],
        "voice_states": [{ "user_id": "11", "channel_id": "201", "session_id": "s", "deaf": false, "mute": false, "self_deaf": false, "self_mute": false, "self_video": false, "suppress": false }],
        "stage_instances": [{ "id": "500", "channel_id": "202", "topic": "AMA", "privacy_level": 2, "discoverable_disabled": false }],
        "guild_scheduled_events": [{ "id": "600", "guild_id": "100", "channel_id": "202", "name": "Town Hall", "scheduled_start_time": "2024-07-01T18:00:00Z",
                                     "privacy_level": 2, "status": 1, "entity_type": 1, "user_count": 4 }],
        "soundboard_sounds": [{ "sound_id": "700", "name": "airhorn", "volume": 1.0, "emoji_name": "📯", "available": true, "guild_id": "100" }],
    });
    client.inner.guild_shard_map.insert(GuildId::new(100), 0);
    client.guilds().add(Guild::new(&guild, &client), false);
    client
        .unavailable_guilds()
        .add_raw(&json!({ "id": "101", "unavailable": true }), &client, false)
        .expect("unavailable guild");
    let messages = client
        .get_channel(ChannelId::new(200))
        .expect("channel 200")
        .messages()
        .cloned()
        .expect("a text channel");
    messages
        .add_raw(
            &json!({
                "id": "900", "channel_id": "200", "guild_id": "100", "author": user(10, "alice"), "content": "first",
                "timestamp": "2024-06-01T11:00:00.000Z", "type": 0, "mentions": [], "mention_roles": [], "attachments": [], "embeds": [],
                "pinned": false, "tts": false, "flags": 0,
                "reactions": [
                    { "emoji": { "id": null, "name": "👍" }, "count": 2, "count_details": { "burst": 0, "normal": 2 }, "me": false, "me_burst": false, "burst_colors": [] },
                    { "emoji": { "id": "800", "name": "blob" }, "count": 1, "count_details": { "burst": 1, "normal": 0 }, "me": true, "me_burst": true, "burst_colors": ["#ffffff"] },
                ],
            }),
            &client,
            false,
        )
        .expect("message 900");
    messages
        .add_raw(
            &json!({
                "id": "901", "channel_id": "200", "guild_id": "100", "author": user(10, "alice"), "content": "",
                "timestamp": "2024-06-01T11:30:00.000Z", "type": 0, "mentions": [], "mention_roles": [], "attachments": [], "embeds": [],
                "poll": { "question": { "text": "Best?" }, "answers": [{ "answer_id": 1, "poll_media": { "text": "a" } }, { "answer_id": 2, "poll_media": { "text": "b" } }],
                          "expiry": "2024-06-02T11:30:00.000Z", "allow_multiselect": true, "layout_type": 1,
                          "results": { "is_finalized": false, "answer_counts": [{ "id": 1, "count": 3, "me_voted": true }] } },
            }),
            &client,
            false,
        )
        .expect("message 901");
    let dm = DmChannel::new(
        &json!({ "id": "400", "type": 1, "recipients": [user(12, "carol")] }),
        &client,
    );
    client.dm_channels().add(dm, false);
    client
        .inner
        .dm_channel_map
        .insert(crate::id::UserId::new(12), ChannelId::new(400));
    let sent = attach(&shard);
    let events = client.subscribe();
    World {
        client,
        shard,
        events,
        sent,
    }
}

/// The only event that `f` selects.
pub(crate) fn one<T>(events: &[Arc<Event>], f: impl Fn(&Event) -> Option<T>) -> T {
    let mut found: Vec<T> = events.iter().filter_map(|e| f(e)).collect();
    assert_eq!(found.len(), 1, "expected one matching event in {events:#?}");
    found.remove(0)
}

/// Whether no event is a "business" event (only diagnostics and the raw packet).
pub(crate) fn quiet(events: &[Arc<Event>]) -> bool {
    events
        .iter()
        .all(|e| matches!(**e, Event::RawWs { .. } | Event::Debug { .. } | Event::Warn { .. }))
}
