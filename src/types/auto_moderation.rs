//! Auto moderation data: trigger metadata and actions, converted by Eris to `camelCase`.

use serde::Serialize;
use serde_json::Value;

use crate::constants::{AutoModerationActionType, AutoModerationKeywordPresetType};
use crate::id::ChannelId;
use crate::util::json;

/// What triggers a rule (`AutoModerationTriggerMetadata`), with Eris's key names.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct AutoModerationTriggerMetadata {
    /// Words that trigger the rule (`keyword_filter`).
    #[serde(rename = "keywordFilter", skip_serializing_if = "Option::is_none")]
    pub keyword_filter: Option<Vec<String>>,
    /// Regular expressions that trigger the rule (`regex_patterns`).
    #[serde(rename = "regexPatterns", skip_serializing_if = "Option::is_none")]
    pub regex_patterns: Option<Vec<String>>,
    /// Word lists of Discord.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presets: Option<Vec<AutoModerationKeywordPresetType>>,
    /// Words exempt from the rule (`allow_list`).
    #[serde(rename = "allowList", skip_serializing_if = "Option::is_none")]
    pub allow_list: Option<Vec<String>>,
    /// Number of mentions that triggers the rule (`mention_total_limit`).
    #[serde(rename = "mentionTotalLimit", skip_serializing_if = "Option::is_none")]
    pub mention_total_limit: Option<u64>,
    /// Whether mention raids are detected (`mention_raid_protection_enabled`).
    #[serde(rename = "mentionRaidProtectionEnabled", skip_serializing_if = "Option::is_none")]
    pub mention_raid_protection_enabled: Option<bool>,
}

impl AutoModerationTriggerMetadata {
    /// Reads Discord's `trigger_metadata`.
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            keyword_filter: json::typed(data, "keyword_filter"),
            regex_patterns: json::typed(data, "regex_patterns"),
            presets: json::typed(data, "presets"),
            allow_list: json::typed(data, "allow_list"),
            mention_total_limit: json::uint(data, "mention_total_limit"),
            mention_raid_protection_enabled: data.get("mention_raid_protection_enabled").and_then(Value::as_bool),
        }
    }
}

/// The settings of an action (`AutoModerationActionMetadata`), with Eris's key names.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct AutoModerationActionMetadata {
    /// Channel of an alert message (`channel_id`).
    #[serde(rename = "channelID", skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<ChannelId>,
    /// Length of a timeout in seconds (`duration_seconds`).
    #[serde(rename = "durationSeconds", skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<u64>,
    /// Message shown to the blocked member (`custom_message`).
    #[serde(rename = "customMessage", skip_serializing_if = "Option::is_none")]
    pub custom_message: Option<String>,
}

impl AutoModerationActionMetadata {
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            channel_id: json::id(data, "channel_id"),
            duration_seconds: json::uint(data, "duration_seconds"),
            custom_message: json::string(data, "custom_message"),
        }
    }
}

/// An action of a rule (`AutoModerationAction`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutoModerationAction {
    /// Kind of action.
    #[serde(rename = "type")]
    pub kind: AutoModerationActionType,
    /// Its settings, when it has some.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<AutoModerationActionMetadata>,
}

impl AutoModerationAction {
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            kind: AutoModerationActionType::from_value(json::uint(data, "type").unwrap_or(0)),
            metadata: json::non_null(data, "metadata").map(AutoModerationActionMetadata::from_payload),
        }
    }
}
