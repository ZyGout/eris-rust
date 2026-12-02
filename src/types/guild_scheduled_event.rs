//! Guild scheduled event data: entity metadata, exceptions, RSVPs, recurrence rules.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::constants::{
    GuildScheduledEventRecurrenceRuleFrequency, GuildScheduledEventRecurrenceRuleMonth,
    GuildScheduledEventRecurrenceRuleWeekday, GuildScheduledEventUserResponse,
};
use crate::id::{ScheduledEventId, Snowflake, UserId};
use crate::util::json;

/// The metadata of an external event (`GuildScheduledEventMetadata`), as Discord sends it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GuildScheduledEventMetadata {
    /// Where the event takes place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

/// An exception of a recurring event (`GuildScheduledEventException`), converted by Eris's
/// `Client._formatGuildScheduledEventException`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct GuildScheduledEventException {
    /// Id of the exception.
    #[serde(rename = "eventExceptionID")]
    pub event_exception_id: Snowflake,
    /// The event.
    #[serde(rename = "eventID", skip_serializing_if = "Option::is_none")]
    pub event_id: Option<ScheduledEventId>,
    /// Whether this occurrence is canceled.
    #[serde(rename = "isCanceled")]
    pub is_canceled: bool,
    /// New end time of the occurrence (Unix milliseconds).
    #[serde(rename = "scheduledEndTime")]
    pub scheduled_end_time: Option<u64>,
    /// New start time of the occurrence (Unix milliseconds).
    #[serde(rename = "scheduledStartTime")]
    pub scheduled_start_time: Option<u64>,
}

impl GuildScheduledEventException {
    /// Converts Discord's exception object (Eris's `Client._formatGuildScheduledEventException`).
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            event_exception_id: json::id(data, "event_exception_id").unwrap_or_default(),
            event_id: json::id(data, "event_id"),
            is_canceled: data.get("is_canceled").and_then(Value::as_bool).unwrap_or(false),
            scheduled_end_time: json::timestamp(data, "scheduled_end_time"),
            scheduled_start_time: json::timestamp(data, "scheduled_start_time"),
        }
    }
}

/// The RSVP of the current user (`GuildScheduledEventUserRSVP`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct GuildScheduledEventUserRsvp {
    /// The exception the answer is for (`None` for the whole series).
    #[serde(rename = "guildScheduledEventExceptionID")]
    pub guild_scheduled_event_exception_id: Option<Snowflake>,
    /// The answer.
    pub response: Option<GuildScheduledEventUserResponse>,
    /// The user.
    #[serde(rename = "userID")]
    pub user_id: Option<UserId>,
}

impl GuildScheduledEventUserRsvp {
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            guild_scheduled_event_exception_id: json::id(data, "guild_scheduled_event_exception_id"),
            response: json::uint(data, "response").map(GuildScheduledEventUserResponse::from_value),
            user_id: json::id(data, "user_id"),
        }
    }
}

/// A weekday of a month (`GuildScheduledEventRecurrenceRuleNWeekday`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildScheduledEventRecurrenceRuleNWeekday {
    /// The week of the month (1 to 5).
    pub n: u8,
    /// The day.
    pub day: GuildScheduledEventRecurrenceRuleWeekday,
}

/// The recurrence of an event (`GuildScheduledEventRecurrenceRule`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct GuildScheduledEventRecurrenceRule {
    /// Months of the year.
    #[serde(rename = "byMonth")]
    pub by_month: Option<Vec<GuildScheduledEventRecurrenceRuleMonth>>,
    /// Days of the month.
    #[serde(rename = "byMonthDay")]
    pub by_month_day: Option<Vec<u8>>,
    /// Weekdays of a given week of the month.
    #[serde(rename = "byNWeekday")]
    pub by_n_weekday: Option<Vec<GuildScheduledEventRecurrenceRuleNWeekday>>,
    /// Weekdays.
    #[serde(rename = "byWeekday")]
    pub by_weekday: Option<Vec<GuildScheduledEventRecurrenceRuleWeekday>>,
    /// Days of the year.
    #[serde(rename = "byYearDay")]
    pub by_year_day: Option<Vec<u16>>,
    /// Number of occurrences.
    pub count: Option<u64>,
    /// End of the recurrence (Unix milliseconds).
    pub end: Option<u64>,
    /// Frequency.
    pub frequency: Option<GuildScheduledEventRecurrenceRuleFrequency>,
    /// Interval between occurrences, in units of the frequency.
    pub interval: Option<u64>,
    /// Start of the recurrence (Unix milliseconds).
    pub start: Option<u64>,
}

impl GuildScheduledEventRecurrenceRule {
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            by_month: json::typed(data, "by_month"),
            by_month_day: json::typed(data, "by_month_day"),
            by_n_weekday: json::typed(data, "by_n_weekday"),
            by_weekday: json::typed(data, "by_weekday"),
            by_year_day: json::typed(data, "by_year_day"),
            count: json::uint(data, "count"),
            end: json::timestamp(data, "end"),
            frequency: json::uint(data, "frequency").map(GuildScheduledEventRecurrenceRuleFrequency::from_value),
            interval: json::uint(data, "interval"),
            start: json::timestamp(data, "start"),
        }
    }
}
