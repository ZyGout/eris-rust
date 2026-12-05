//! Presence data: statuses, client statuses, activities.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constants::{ActivityFlags, ActivityType, StatusDisplayType};
use crate::id::{ApplicationId, EmojiId};

/// A presence status (`Status`, `SelfStatus` and `UserStatus` of `index.d.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Status {
    /// `online`.
    Online,
    /// `idle`.
    Idle,
    /// `dnd` (do not disturb).
    Dnd,
    /// `invisible` (only for the bot's own status).
    Invisible,
    /// `offline`.
    #[default]
    Offline,
    /// A status this version does not know.
    Unknown(String),
}

impl Status {
    /// The string Discord uses.
    pub fn as_str(&self) -> &str {
        match self {
            Status::Online => "online",
            Status::Idle => "idle",
            Status::Dnd => "dnd",
            Status::Invisible => "invisible",
            Status::Offline => "offline",
            Status::Unknown(s) => s,
        }
    }
}

impl From<&str> for Status {
    fn from(s: &str) -> Self {
        match s {
            "online" => Status::Online,
            "idle" => Status::Idle,
            "dnd" => Status::Dnd,
            "invisible" => Status::Invisible,
            "offline" => Status::Offline,
            other => Status::Unknown(other.to_string()),
        }
    }
}

impl Serialize for Status {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Status {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        Ok(Status::from(s.as_ref()))
    }
}

/// The status of a user on each client (`ClientStatus`); Eris fills the missing ones with
/// `offline`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClientStatus {
    /// Status on desktop.
    #[serde(default)]
    pub desktop: Status,
    /// Status on mobile.
    #[serde(default)]
    pub mobile: Status,
    /// Status on the web client.
    #[serde(default)]
    pub web: Status,
    /// The other platforms Discord sends (such as `embedded`), kept as received (Eris keeps the
    /// whole object).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// The images of an activity.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActivityAssets {
    /// Large image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_image: Option<String>,
    /// Text of the large image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_text: Option<String>,
    /// Small image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_image: Option<String>,
    /// Text of the small image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_text: Option<String>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The emoji of a custom status.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActivityEmoji {
    /// Whether the emoji is animated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animated: Option<bool>,
    /// Id of a custom emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<EmojiId>,
    /// Name of the emoji.
    #[serde(default)]
    pub name: String,
}

/// The party of an activity.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActivityParty {
    /// Id of the party.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Current and maximum size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[u64; 2]>,
}

/// The secrets of an activity.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActivitySecrets {
    /// Secret to join the party.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<String>,
    /// Secret to spectate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectate: Option<String>,
    /// Secret of the instanced match.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "match")]
    pub match_: Option<String>,
}

/// The start and end of an activity (Unix milliseconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActivityTimestamps {
    /// When the activity ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
    /// When the activity started.
    #[serde(default)]
    pub start: u64,
}

/// An activity, as Discord sends it (`Activity`, which extends `ActivityPartial`).
///
/// It is typed where Eris keeps Discord's object as is: in its JSON form, a key received as
/// `null` is left out, and a missing `created_at` reads 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    /// Name of the activity.
    #[serde(default)]
    pub name: String,
    /// Kind of activity.
    #[serde(rename = "type", default = "playing")]
    pub kind: ActivityType,
    /// Stream URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When the activity was added (Unix milliseconds).
    #[serde(default)]
    pub created_at: u64,
    /// The application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_id: Option<ApplicationId>,
    /// Labels of the buttons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buttons: Option<Vec<String>>,
    /// Images.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<ActivityAssets>,
    /// What the user is doing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Link of the details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details_url: Option<String>,
    /// Custom status emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<ActivityEmoji>,
    /// Activity flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<ActivityFlags>,
    /// Whether the activity is an instanced game session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<bool>,
    /// The party.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party: Option<ActivityParty>,
    /// Secrets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secrets: Option<ActivitySecrets>,
    /// The party status, or the custom status text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Link of the state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_url: Option<String>,
    /// Which field the status shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_display_type: Option<StatusDisplayType>,
    /// Start and end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamps: Option<ActivityTimestamps>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn playing() -> ActivityType {
    ActivityType::Playing
}

impl Activity {
    /// Reads one activity. Eris keeps the activities exactly as Discord sends them, so one that
    /// does not fit this type is kept too: its name, type and creation time are read when they
    /// can be, and every other key goes to `extra`, as received. A value that is not an object
    /// gives `None`.
    pub(crate) fn from_value_lenient(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        if let Ok(activity) = serde_json::from_value(value.clone()) {
            return Some(activity);
        }
        let mut extra = object.clone();
        let name = extra.remove("name");
        let kind = extra.remove("type");
        let created_at = extra.remove("created_at");
        Some(Self {
            name: name.as_ref().and_then(Value::as_str).unwrap_or_default().to_string(),
            kind: kind
                .as_ref()
                .and_then(crate::util::json::value_u64)
                .map_or(ActivityType::Playing, ActivityType::from_value),
            url: None,
            created_at: created_at
                .as_ref()
                .and_then(crate::util::json::value_u64)
                .unwrap_or_default(),
            application_id: None,
            buttons: None,
            assets: None,
            details: None,
            details_url: None,
            emoji: None,
            flags: None,
            instance: None,
            party: None,
            secrets: None,
            state: None,
            state_url: None,
            status_display_type: None,
            timestamps: None,
            extra,
        })
    }

    /// Reads a list of activities, one by one (see [`Activity::from_value_lenient`]); `None` when
    /// the value is not an array.
    pub(crate) fn list_lenient(value: &Value) -> Option<Vec<Self>> {
        value
            .as_array()
            .map(|items| items.iter().filter_map(Self::from_value_lenient).collect())
    }
}

/// `deserialize_with` for an optional list of activities read one by one.
fn lenient_activities<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<Activity>>, D::Error> {
    let value = <Option<Value> as Deserialize>::deserialize(deserializer)?;
    Ok(value.as_ref().and_then(Activity::list_lenient))
}

/// The activity of the bot's own presence (`ActivityPartial`): name, kind, state, URL.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActivityPartial {
    /// Name.
    pub name: String,
    /// Kind (playing when absent).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ActivityType>,
    /// Custom status text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Stream URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A presence (`Presence`): activities, client statuses and status.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Presence {
    /// Activities.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_activities"
    )]
    pub activities: Option<Vec<Activity>>,
    /// Status per client.
    #[serde(rename = "clientStatus", default, skip_serializing_if = "Option::is_none")]
    pub client_status: Option<ClientStatus>,
    /// Overall status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
}

/// The bot's own presence, as the shards send it (`ClientPresence`). The client starts
/// `offline`, with no activity, not AFK.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClientPresence {
    /// Activities (`null` until set).
    pub activities: Option<Vec<ActivityPartial>>,
    /// Whether the bot is AFK.
    pub afk: bool,
    /// Always `null` on the client; a shard sends the time when the status is `idle`.
    pub since: Option<u64>,
    /// Status.
    pub status: Status,
}
