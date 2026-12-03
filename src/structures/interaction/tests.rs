//! Tests of the interactions: the common fields and their resolution, each kind's payload, and
//! the responses against a mock server.

mod base;
mod kinds;
mod responses;

use serde_json::{Value, json};

use crate::client::Client;
use crate::structures::guild::Guild;

/// A user payload.
pub(super) fn user(id: u64, name: &str) -> Value {
    json!({ "id": id.to_string(), "username": name, "discriminator": "0", "avatar": null })
}

/// The common fields of an interaction payload of a type (id 1, application 7, token `tok`).
pub(super) fn payload(kind: u64) -> Value {
    json!({ "id": "1", "application_id": "7", "type": kind, "token": "tok", "version": 1 })
}

/// A payload with more keys.
pub(super) fn with(mut base: Value, extra: Value) -> Value {
    if let (Some(b), Value::Object(e)) = (base.as_object_mut(), extra) {
        b.extend(e);
    }
    base
}

/// Caches guild 100 with text channel 200 (an overwrite for role 110), thread 300 and member 10.
pub(super) fn cache_guild(c: &Client) {
    let guild = json!({
        "id": "100", "name": "g", "owner_id": "10",
        "roles": [{ "id": "100", "name": "@everyone", "permissions": "0", "position": 0 }],
        "channels": [{ "id": "200", "type": 0, "name": "general", "position": 0,
                       "permission_overwrites": [{ "id": "110", "type": 0, "allow": "1024", "deny": "0" }] }],
        "threads": [{ "id": "300", "type": 11, "name": "t", "parent_id": "200",
                      "thread_metadata": { "archived": false, "auto_archive_duration": 60, "archive_timestamp": "2024-01-01T00:00:00Z", "locked": false } }],
        "members": [{ "user": user(10, "alice"), "roles": [], "joined_at": "2024-01-01T00:00:00Z", "nick": "old" }],
    });
    c.guilds().add(Guild::new(&guild, c), false);
}
