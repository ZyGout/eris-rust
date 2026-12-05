//! Tests of the command framework, against a small cache and the mock HTTP server.
//!
//! Bot user 1; guild 100 with text channel 200 and roles 100 (`@everyone`: view and send), 110
//! (`Mods`: manage messages) and 120 (`Admins`); members 1 (the bot, Mods), 10 (alice, Mods and
//! Admins) and 11 (bob, no role); user 12 (carol) with DM channel 400; user 13 (another bot).

mod client;
mod command;
mod help;
mod reactions;

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

use super::{CommandClient, CommandClientOptions, CommandMessage, split_whitespace};
use crate::client::{Client, ClientOptions};
use crate::events::Event;
use crate::id::{ChannelId, UserId};
use crate::rest::RestOptions;
use crate::structures::dm_channel::DmChannel;
use crate::structures::guild::Guild;
use crate::structures::message::Message;
use crate::test_util::{MockServer, RecordedRequest};

/// A command client on the test cache, its mock server and its events.
pub(crate) struct Bot {
    pub cc: CommandClient,
    pub server: MockServer,
    pub events: UnboundedReceiver<Arc<Event>>,
}

impl Bot {
    pub fn client(&self) -> &Client {
        self.cc.client()
    }

    /// A message of `author` in channel 200 (guild 100) with its member payload.
    pub fn guild_message(&self, author: u64, content: &str) -> Arc<Message> {
        Arc::new(Message::new(&guild_message_json(author, content), self.client()))
    }

    /// A message of `author` in channel 250 of guild 100, a channel missing from the cache.
    pub fn uncached_channel_message(&self, author: u64, content: &str) -> Arc<Message> {
        let mut data = guild_message_json(author, content);
        data["channel_id"] = json!("250");
        Arc::new(Message::new(&data, self.client()))
    }

    /// A direct message of carol (user 12) in channel 400.
    pub fn dm_message(&self, content: &str) -> Arc<Message> {
        Arc::new(Message::new(
            &json!({
                "id": "950", "channel_id": "400", "author": user(12, "carol"), "content": content,
                "timestamp": "2024-06-01T12:00:00.000Z", "type": 0, "mentions": [], "mention_roles": [],
                "attachments": [], "embeds": [], "pinned": false, "tts": false, "flags": 0,
            }),
            self.client(),
        ))
    }

    /// A command message of `author` in channel 200 with prefix `!`.
    pub fn command_message(&self, author: u64, content: &str) -> CommandMessage {
        CommandMessage::new(self.guild_message(author, content), "!")
    }

    /// Runs `onMessageCreate` for a guild message.
    pub async fn say(&self, author: u64, content: &str) {
        self.cc.on_message_create(self.guild_message(author, content)).await;
    }

    /// The `error` events received so far.
    pub fn errors(&mut self) -> Vec<String> {
        drain(&mut self.events)
            .into_iter()
            .filter_map(|e| match &*e {
                Event::Error { error, .. } => Some(error.to_string()),
                _ => None,
            })
            .collect()
    }
}

pub(crate) fn drain<T>(rx: &mut UnboundedReceiver<T>) -> Vec<T> {
    let mut out = Vec::new();
    while let Ok(item) = rx.try_recv() {
        out.push(item);
    }
    out
}

pub(crate) fn user(id: u64, name: &str) -> Value {
    json!({ "id": id.to_string(), "username": name, "discriminator": "0", "avatar": null, "bot": id == 1 || id == 13 })
}

fn member(id: u64, name: &str, roles: &[&str]) -> Value {
    json!({ "user": user(id, name), "roles": roles, "joined_at": "2024-01-01T00:00:00.000Z", "nick": null })
}

/// The roles of a test member.
fn roles_of(author: u64) -> Vec<&'static str> {
    match author {
        1 => vec!["110"],
        10 => vec!["110", "120"],
        _ => vec![],
    }
}

fn name_of(author: u64) -> &'static str {
    match author {
        1 => "erisbot",
        10 => "alice",
        11 => "bob",
        12 => "carol",
        _ => "other",
    }
}

/// The payload of a guild message of `author` in channel 200.
pub(crate) fn guild_message_json(author: u64, content: &str) -> Value {
    json!({
        "id": "900", "channel_id": "200", "guild_id": "100", "author": user(author, name_of(author)), "content": content,
        "member": { "roles": roles_of(author), "joined_at": "2024-01-01T00:00:00.000Z", "nick": null },
        "timestamp": "2024-06-01T12:00:00.000Z", "type": 0, "mentions": [], "mention_roles": [], "attachments": [],
        "embeds": [], "pinned": false, "tts": false, "flags": 0,
    })
}

/// The payload of a message Discord answers with when the bot sends one.
pub(crate) fn sent_message(id: u64, channel: u64, content: &str) -> Value {
    json!({
        "id": id.to_string(), "channel_id": channel.to_string(), "author": user(1, "erisbot"), "content": content,
        "timestamp": "2024-06-01T12:00:01.000Z", "type": 0, "mentions": [], "mention_roles": [], "attachments": [],
        "embeds": [], "pinned": false, "tts": false, "flags": 0,
    })
}

/// A client on the test cache whose REST requests go to `server`, ready, with bot user 1.
pub(crate) fn test_client(server: &MockServer) -> Client {
    let client = Client::new(
        "Bot test-token",
        ClientOptions {
            rest: RestOptions {
                domain: server.domain(),
                ..RestOptions::default()
            },
            ..ClientOptions::default()
        },
    )
    .expect("valid options");
    client.set_user(&user(1, "erisbot"));
    let guild = json!({
        "id": "100", "name": "Test Guild", "owner_id": "10", "member_count": 3,
        "roles": [
            { "id": "100", "name": "@everyone", "permissions": "3072", "position": 0, "color": 0 },
            { "id": "110", "name": "Mods", "permissions": "8192", "position": 1, "color": 0 },
            { "id": "120", "name": "Admins", "permissions": "0", "position": 2, "color": 0 },
        ],
        "channels": [
            { "id": "200", "type": 0, "name": "general", "position": 0, "nsfw": false, "rate_limit_per_user": 0 },
        ],
        "members": [member(1, "erisbot", &["110"]), member(10, "alice", &["110", "120"]), member(11, "bob", &[])],
    });
    client.guilds().add(Guild::new(&guild, &client), false);
    client.dm_channels().add(
        DmChannel::new(
            &json!({ "id": "400", "type": 1, "recipients": [user(12, "carol")] }),
            &client,
        ),
        false,
    );
    client.inner.dm_channel_map.insert(UserId::new(12), ChannelId::new(400));
    client.state().ready = true;
    client
}

/// A command client with options on the test cache.
pub(crate) async fn bot_with(options: CommandClientOptions) -> Bot {
    let server = MockServer::start().await;
    let client = test_client(&server);
    let events = client.subscribe();
    let cc = CommandClient::from_client(client, options).unwrap();
    Bot { cc, server, events }
}

/// A command client with prefix `!` and the default help command.
pub(crate) async fn bot() -> Bot {
    bot_with(CommandClientOptions {
        prefix: "!".into(),
        ..CommandClientOptions::default()
    })
    .await
}

/// The requests of the mock server once there are `n` of them (waits up to 5 s), then a short
/// pause to catch any extra one.
pub(crate) async fn requests(server: &MockServer, n: usize) -> Vec<RecordedRequest> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while server.requests().len() < n {
        assert!(
            tokio::time::Instant::now() < deadline,
            "expected {n} requests, got {:#?}",
            server.requests()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_millis(30)).await;
    server.requests()
}

/// The content of the messages sent (`POST /channels/<id>/messages`), in order.
pub(crate) fn sent_contents(requests: &[RecordedRequest]) -> Vec<String> {
    requests
        .iter()
        .filter(|r| r.method == "POST" && r.route().ends_with("/messages"))
        .map(|r| r.json()["content"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Lets spawned tasks run for a moment (no request expected).
pub(crate) async fn pause() {
    tokio::time::sleep(Duration::from_millis(50)).await;
}

#[test]
fn whitespace_split_matches_javascript() {
    assert_eq!(split_whitespace(""), vec![""]);
    assert_eq!(split_whitespace("a  b\tc"), vec!["a", "b", "c"]);
    assert_eq!(split_whitespace(" a "), vec!["", "a", ""]);
    assert_eq!(
        split_whitespace("a\u{00A0}b\u{3000}c\u{FEFF}d"),
        vec!["a", "b", "c", "d"]
    );
    assert_eq!(super::js_trim("\u{FEFF} a \n"), "a");
}

#[test]
fn replace_expands_javascript_dollar_patterns() {
    use super::js_replace_all;
    assert_eq!(js_replace_all("Do %prefix%help", "%prefix%", "!"), "Do !help");
    assert_eq!(js_replace_all("%prefix%x", "%prefix%", "$$"), "$x", "$$ is one $");
    assert_eq!(js_replace_all("a%p%b", "%p%", "[$&]"), "a[%p%]b");
    assert_eq!(js_replace_all("a%p%b", "%p%", "[$`|$']"), "a[a|b]b");
    assert_eq!(js_replace_all("%p% %p%", "%p%", "$1$"), "$1$ $1$", "other $ stay");
    assert_eq!(js_replace_all("none", "%p%", "$$"), "none");
}
