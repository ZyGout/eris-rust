//! Channel data: permission overwrite input, thread metadata, forum tags.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::constants::{PermissionOverwriteType, Permissions};
use crate::id::{EmojiId, Snowflake};
use crate::util::json;

/// A permission overwrite as passed to the REST API (`Overwrite`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overwrite {
    /// The role or member.
    pub id: Snowflake,
    /// Whether `id` is a role or a member.
    #[serde(rename = "type")]
    pub kind: PermissionOverwriteType,
    /// Allowed permissions.
    pub allow: Permissions,
    /// Denied permissions.
    pub deny: Permissions,
}

/// Thread metadata (`ThreadMetadata`), converted by Eris from `thread_metadata`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ThreadMetadata {
    /// Whether the thread is archived.
    pub archived: bool,
    /// When the archive status last changed (Unix milliseconds).
    #[serde(rename = "archiveTimestamp")]
    pub archive_timestamp: Option<u64>,
    /// Minutes of inactivity before the thread is archived.
    #[serde(rename = "autoArchiveDuration")]
    pub auto_archive_duration: AutoArchiveDuration,
    /// When the thread was created (Unix milliseconds), for threads created after 2022-01-09.
    #[serde(rename = "createTimestamp", skip_serializing_if = "Option::is_none")]
    pub create_timestamp: Option<Option<u64>>,
    /// Whether only moderators can unarchive the thread.
    pub locked: bool,
    /// Whether non-moderators can add members (private threads only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invitable: Option<bool>,
}

impl ThreadMetadata {
    /// Reads Discord's `thread_metadata` object.
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            archived: data.get("archived").and_then(Value::as_bool).unwrap_or(false),
            archive_timestamp: json::timestamp(data, "archive_timestamp"),
            auto_archive_duration: AutoArchiveDuration::from_value(
                json::uint(data, "auto_archive_duration").unwrap_or(0),
            ),
            create_timestamp: json::has(data, "create_timestamp").then(|| json::timestamp(data, "create_timestamp")),
            locked: data.get("locked").and_then(Value::as_bool).unwrap_or(false),
            invitable: None,
        }
    }
}

/// The default reaction of forum and media posts, as Discord sends it (`DefaultReactionEmoji`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DefaultReactionEmoji {
    /// A custom emoji.
    #[serde(default)]
    pub emoji_id: Option<EmojiId>,
    /// A unicode emoji.
    #[serde(default)]
    pub emoji_name: Option<String>,
}

/// A tag of a forum or media channel, as Discord sends it (`ForumTag`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForumTag {
    /// Id of the tag; leave it 0 for a new tag, which is then sent without id (Discord only
    /// needs a name).
    #[serde(skip_serializing_if = "Snowflake::is_zero")]
    pub id: Snowflake,
    /// Name of the tag.
    #[serde(default)]
    pub name: String,
    /// Whether only moderators can apply the tag.
    #[serde(default)]
    pub moderated: bool,
    /// A custom emoji.
    #[serde(default)]
    pub emoji_id: Option<EmojiId>,
    /// A unicode emoji.
    #[serde(default)]
    pub emoji_name: Option<String>,
}

/// How long a thread stays active without messages, in minutes (`AutoArchiveDuration`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutoArchiveDuration {
    /// 60 minutes.
    OneHour,
    /// 1440 minutes.
    OneDay,
    /// 4320 minutes.
    ThreeDays,
    /// 10080 minutes.
    OneWeek,
    /// A duration this version does not know.
    Unknown(u64),
}

impl_numeric_enum!(AutoArchiveDuration = "AutoArchiveDuration" {
    OneHour = 60 => "60",
    OneDay = 1440 => "1440",
    ThreeDays = 4320 => "4320",
    OneWeek = 10080 => "10080",
} aliases {});
