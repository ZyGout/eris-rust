//! Guild scheduled events: creating, editing and deleting them, their exceptions (occurrences of
//! a recurring event) and the users interested in them.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::constants::{
    GuildScheduledEventEntityType, GuildScheduledEventPrivacyLevel, GuildScheduledEventRecurrenceRuleFrequency,
    GuildScheduledEventRecurrenceRuleMonth, GuildScheduledEventRecurrenceRuleWeekday, GuildScheduledEventStatus,
    GuildScheduledEventUserResponse,
};
use crate::error::Result;
use crate::id::{ChannelId, GuildId, ScheduledEventId, Snowflake, UserId};
use crate::rest::endpoints;
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::member::{Member, MemberCtx};
use crate::structures::user::User;
use crate::types::guild_scheduled_event::{
    GuildScheduledEventException, GuildScheduledEventMetadata, GuildScheduledEventRecurrenceRuleNWeekday,
};
use crate::util::json::{self, JsonOut};
use crate::util::time::to_iso8601;

use super::items;

/// The recurrence of a new or edited event (`GuildScheduledEventRecurrenceRuleOptions`). Times are
/// Unix milliseconds, sent as ISO strings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildScheduledEventRecurrenceRuleOptions {
    /// Months of the year (`Some(None)` sends `null`).
    pub by_month: Option<Option<Vec<GuildScheduledEventRecurrenceRuleMonth>>>,
    /// Days of the month.
    pub by_month_day: Option<Vec<u8>>,
    /// Weekdays of a given week of the month (`Some(None)` sends `null`).
    pub by_n_weekday: Option<Option<Vec<GuildScheduledEventRecurrenceRuleNWeekday>>>,
    /// Weekdays (`Some(None)` sends `null`).
    pub by_weekday: Option<Option<Vec<GuildScheduledEventRecurrenceRuleWeekday>>>,
    /// Days of the year.
    pub by_year_day: Option<Vec<u16>>,
    /// Number of occurrences.
    pub count: Option<u64>,
    /// End of the recurrence.
    pub end: Option<u64>,
    /// Frequency.
    pub frequency: Option<GuildScheduledEventRecurrenceRuleFrequency>,
    /// Interval between occurrences, in units of the frequency.
    pub interval: Option<u64>,
    /// Start of the recurrence.
    pub start: Option<u64>,
}

/// Options of [`Client::create_guild_scheduled_event`] (`GuildScheduledEventOptions`). Times are
/// Unix milliseconds, sent as ISO strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuildScheduledEventOptions {
    /// The stage or voice channel (none for an external event).
    pub channel_id: Option<ChannelId>,
    /// Description.
    pub description: Option<String>,
    /// The location of an external event.
    pub entity_metadata: Option<GuildScheduledEventMetadata>,
    /// Where the event takes place.
    pub entity_type: GuildScheduledEventEntityType,
    /// Cover image, as a base64 data URI.
    pub image: Option<String>,
    /// Name.
    pub name: String,
    /// Who can see the event.
    pub privacy_level: GuildScheduledEventPrivacyLevel,
    /// Recurrence.
    pub recurrence_rule: Option<GuildScheduledEventRecurrenceRuleOptions>,
    /// End (required for an external event).
    pub scheduled_end_time: Option<u64>,
    /// Start.
    pub scheduled_start_time: u64,
}

impl GuildScheduledEventOptions {
    /// The options of an event with its required fields; the others are absent.
    pub fn new(
        name: impl Into<String>,
        entity_type: GuildScheduledEventEntityType,
        privacy_level: GuildScheduledEventPrivacyLevel,
        scheduled_start_time: u64,
    ) -> Self {
        Self {
            channel_id: None,
            description: None,
            entity_metadata: None,
            entity_type,
            image: None,
            name: name.into(),
            privacy_level,
            recurrence_rule: None,
            scheduled_end_time: None,
            scheduled_start_time,
        }
    }
}

/// The create options of a stage or voice event (`GuildScheduledEventOptionsDiscord`).
pub type GuildScheduledEventOptionsDiscord = GuildScheduledEventOptions;
/// The create options of an external event (`GuildScheduledEventOptionsExternal`).
pub type GuildScheduledEventOptionsExternal = GuildScheduledEventOptions;
/// The create options of any event (`GuildScheduledEventOptionsBase`).
pub type GuildScheduledEventOptionsBase = GuildScheduledEventOptions;

/// Options of [`Client::edit_guild_scheduled_event`] (`GuildScheduledEventEditOptions`). Times
/// are Unix milliseconds, sent as ISO strings; `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildScheduledEventEditOptions {
    /// The stage or voice channel (`null` when changing to an external event).
    pub channel_id: Option<Option<ChannelId>>,
    /// Description.
    pub description: Option<Option<String>>,
    /// The location of an external event.
    pub entity_metadata: Option<Option<GuildScheduledEventMetadata>>,
    /// Where the event takes place.
    pub entity_type: Option<GuildScheduledEventEntityType>,
    /// Cover image, as a base64 data URI.
    pub image: Option<String>,
    /// Name.
    pub name: Option<String>,
    /// Who can see the event.
    pub privacy_level: Option<GuildScheduledEventPrivacyLevel>,
    /// Recurrence (`Some(None)` removes it).
    pub recurrence_rule: Option<Option<GuildScheduledEventRecurrenceRuleOptions>>,
    /// End.
    pub scheduled_end_time: Option<u64>,
    /// Start.
    pub scheduled_start_time: Option<u64>,
    /// Status (to start, end or cancel the event).
    pub status: Option<GuildScheduledEventStatus>,
}

/// The edit options of a stage or voice event (`GuildScheduledEventEditOptionsDiscord`).
pub type GuildScheduledEventEditOptionsDiscord = GuildScheduledEventEditOptions;
/// The edit options of an external event (`GuildScheduledEventEditOptionsExternal`).
pub type GuildScheduledEventEditOptionsExternal = GuildScheduledEventEditOptions;
/// The edit options of any event (`GuildScheduledEventEditOptionsBase`).
pub type GuildScheduledEventEditOptionsBase = GuildScheduledEventEditOptions;

/// Options of the event lists and fetches (`GetGuildScheduledEventOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GetGuildScheduledEventOptions {
    /// Whether to include the number of interested users.
    pub with_user_count: Option<bool>,
}

/// Options of [`Client::get_guild_scheduled_event_users`] (`GetGuildScheduledEventUsersOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GetGuildScheduledEventUsersOptions {
    /// Only users after this one.
    pub after: Option<UserId>,
    /// Only users before this one.
    pub before: Option<UserId>,
    /// The users of this occurrence of a recurring event instead.
    pub exception_id: Option<Snowflake>,
    /// Maximum number of users.
    pub limit: Option<u64>,
    /// Whether to include the guild members.
    pub with_member: Option<bool>,
}

/// A user interested in an event (`GuildScheduledEventUser`).
#[derive(Debug, Clone)]
pub struct GuildScheduledEventUser {
    /// The occurrence, for a user of an exception.
    pub guild_scheduled_event_exception_id: Option<Snowflake>,
    /// The event.
    pub guild_scheduled_event_id: Option<ScheduledEventId>,
    /// The guild member, when asked (merged into the cached guild when there is one).
    pub member: Option<Arc<Member>>,
    /// The answer.
    pub response: Option<GuildScheduledEventUserResponse>,
    /// The user (cached).
    pub user: Arc<User>,
}

/// The interested user counts of an event (`GuildScheduledEventUserCounts`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildScheduledEventUserCounts {
    /// Users of each asked occurrence, by exception id.
    pub exception_counts: BTreeMap<Snowflake, u64>,
    /// Users of the whole series.
    pub user_count: Option<u64>,
}

/// Options of [`Client::edit_guild_scheduled_event_exception`]
/// (`GuildScheduledEventExceptionOptions`): times in Unix milliseconds, sent as ISO strings;
/// `Some(None)` sends `null`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuildScheduledEventExceptionOptions {
    /// Whether the occurrence is canceled.
    pub is_canceled: Option<Option<bool>>,
    /// New end time.
    pub scheduled_end_time: Option<Option<u64>>,
    /// New start time.
    pub scheduled_start_time: Option<Option<u64>>,
}

/// Options of [`Client::create_guild_scheduled_event_exception`]
/// (`CreateGuildScheduledEventExceptionOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CreateGuildScheduledEventExceptionOptions {
    /// The changes.
    pub exception: GuildScheduledEventExceptionOptions,
    /// The start time of the occurrence it changes.
    pub original_scheduled_start_time: u64,
}

fn iso(ms: u64) -> String {
    to_iso8601(ms as i64)
}

fn nullable_time(t: Option<Option<u64>>) -> Option<Option<String>> {
    t.map(|t| t.map(iso))
}

/// A recurrence rule with Discord's keys (Eris's `_formatScheduledEventRecurrence`).
pub(crate) fn format_scheduled_event_recurrence(rule: &GuildScheduledEventRecurrenceRuleOptions) -> Value {
    JsonOut::new()
        .opt("start", rule.start.map(iso).as_ref())
        .opt("end", rule.end.map(iso).as_ref())
        .opt("frequency", rule.frequency.as_ref())
        .opt("interval", rule.interval.as_ref())
        .nullable("by_weekday", &rule.by_weekday)
        .nullable("by_n_weekday", &rule.by_n_weekday)
        .nullable("by_month", &rule.by_month)
        .opt("by_month_day", rule.by_month_day.as_ref())
        .opt("by_year_day", rule.by_year_day.as_ref())
        .opt("count", rule.count.as_ref())
        .build()
}

fn exception_body(options: &GuildScheduledEventExceptionOptions, original: Option<u64>) -> Value {
    JsonOut::new()
        .nullable("is_canceled", &options.is_canceled)
        .opt("original_scheduled_start_time", original.map(iso).as_ref())
        .nullable("scheduled_end_time", &nullable_time(options.scheduled_end_time))
        .nullable("scheduled_start_time", &nullable_time(options.scheduled_start_time))
        .build()
}

impl Client {
    /// Creates a scheduled event (Eris's `createGuildScheduledEvent`).
    pub async fn create_guild_scheduled_event(
        &self,
        guild_id: GuildId,
        event: GuildScheduledEventOptions,
        reason: Option<&str>,
    ) -> Result<GuildScheduledEvent> {
        let body = JsonOut::new()
            .opt("channel_id", event.channel_id.as_ref())
            .opt("description", event.description.as_ref())
            .opt("entity_metadata", event.entity_metadata.as_ref())
            .put("entity_type", &event.entity_type)
            .opt("image", event.image.as_ref())
            .put("name", &event.name)
            .put("privacy_level", &event.privacy_level)
            .opt(
                "recurrence_rule",
                event
                    .recurrence_rule
                    .as_ref()
                    .map(format_scheduled_event_recurrence)
                    .as_ref(),
            )
            .opt("scheduled_end_time", event.scheduled_end_time.map(iso).as_ref())
            .put("scheduled_start_time", &iso(event.scheduled_start_time))
            .build();
        let answer = self
            .call("POST", endpoints::guild_scheduled_events(guild_id))
            .body(body)
            .reason(reason)
            .send()
            .await?;
        Ok(GuildScheduledEvent::new(&answer, self))
    }

    /// Edits a scheduled event (Eris's `editGuildScheduledEvent`).
    pub async fn edit_guild_scheduled_event(
        &self,
        guild_id: GuildId,
        event_id: ScheduledEventId,
        event: GuildScheduledEventEditOptions,
        reason: Option<&str>,
    ) -> Result<GuildScheduledEvent> {
        let recurrence = event
            .recurrence_rule
            .as_ref()
            .map(|r| r.as_ref().map(format_scheduled_event_recurrence));
        let body = JsonOut::new()
            .nullable("channel_id", &event.channel_id)
            .nullable("description", &event.description)
            .nullable("entity_metadata", &event.entity_metadata)
            .opt("entity_type", event.entity_type.as_ref())
            .opt("image", event.image.as_ref())
            .opt("name", event.name.as_ref())
            .opt("privacy_level", event.privacy_level.as_ref())
            .nullable("recurrence_rule", &recurrence)
            .opt("scheduled_end_time", event.scheduled_end_time.map(iso).as_ref())
            .opt("scheduled_start_time", event.scheduled_start_time.map(iso).as_ref())
            .opt("status", event.status.as_ref())
            .build();
        let answer = self
            .call("PATCH", endpoints::guild_scheduled_event(guild_id, event_id))
            .body(body)
            .reason(reason)
            .send()
            .await?;
        Ok(GuildScheduledEvent::new(&answer, self))
    }

    /// Deletes a scheduled event (Eris's `deleteGuildScheduledEvent`).
    pub async fn delete_guild_scheduled_event(&self, guild_id: GuildId, event_id: ScheduledEventId) -> Result<()> {
        self.call("DELETE", endpoints::guild_scheduled_event(guild_id, event_id))
            .done()
            .await
    }

    /// Lists the scheduled events of a guild (Eris's `getGuildScheduledEvents`).
    pub async fn get_guild_scheduled_events(
        &self,
        guild_id: GuildId,
        options: GetGuildScheduledEventOptions,
    ) -> Result<Vec<GuildScheduledEvent>> {
        let answer = self
            .call("GET", endpoints::guild_scheduled_events(guild_id))
            .body(
                JsonOut::new()
                    .opt("with_user_count", options.with_user_count.as_ref())
                    .build(),
            )
            .send()
            .await?;
        Ok(items(&answer).map(|e| GuildScheduledEvent::new(e, self)).collect())
    }

    /// Fetches a scheduled event over REST, in REST mode only (Eris's
    /// `getRESTGuildScheduledEvent`).
    pub async fn get_rest_guild_scheduled_event(
        &self,
        guild_id: GuildId,
        event_id: ScheduledEventId,
        options: GetGuildScheduledEventOptions,
    ) -> Result<GuildScheduledEvent> {
        self.require_rest_mode()?;
        let answer = self
            .call("GET", endpoints::guild_scheduled_event(guild_id, event_id))
            .body(
                JsonOut::new()
                    .opt("with_user_count", options.with_user_count.as_ref())
                    .build(),
            )
            .send()
            .await?;
        Ok(GuildScheduledEvent::new(&answer, self))
    }

    /// Lists the users interested in an event or in one of its occurrences (Eris's
    /// `getGuildScheduledEventUsers`). Users are cached first, then members are merged into the
    /// cached guild.
    pub async fn get_guild_scheduled_event_users(
        &self,
        guild_id: GuildId,
        event_id: ScheduledEventId,
        options: GetGuildScheduledEventUsersOptions,
    ) -> Result<Vec<GuildScheduledEventUser>> {
        let url = match options.exception_id {
            Some(exception) => endpoints::guild_scheduled_event_exception_users(guild_id, event_id, exception),
            None => endpoints::guild_scheduled_event_users(guild_id, event_id),
        };
        let query = JsonOut::new()
            .opt("after", options.after.as_ref())
            .opt("before", options.before.as_ref())
            .opt("limit", options.limit.as_ref())
            .opt("with_member", options.with_member.as_ref())
            .build();
        let answer = self.call("GET", url).body(query).send().await?;
        let guild = self.guilds().get(&guild_id);
        let mut users = Vec::new();
        for entry in items(&answer) {
            let user_data = entry.get("user").unwrap_or(&Value::Null);
            let user = self.users().update(user_data, self)?;
            let member = match entry.get("member").filter(|m| m.is_object()) {
                Some(member) => {
                    let mut member = member.clone();
                    member["id"] = user_data.get("id").cloned().unwrap_or(Value::Null);
                    Some(match &guild {
                        Some(g) => {
                            let ctx = MemberCtx {
                                client: self,
                                guild: Some((g.id, &g.voice_states)),
                            };
                            let member = g.members.update(&member, ctx)?;
                            g.sync_voice_member(&member);
                            member
                        }
                        None => {
                            let mut member = Member::new(
                                &member,
                                MemberCtx {
                                    client: self,
                                    guild: None,
                                },
                            )?;
                            // The guild is not cached, but its id is known: the member keeps it.
                            member.guild_id = Some(guild_id);
                            Arc::new(member)
                        }
                    })
                }
                None => None,
            };
            users.push(GuildScheduledEventUser {
                guild_scheduled_event_exception_id: json::id(entry, "guild_scheduled_event_exception_id"),
                guild_scheduled_event_id: json::id(entry, "guild_scheduled_event_id"),
                member,
                response: json::uint(entry, "response").map(GuildScheduledEventUserResponse::from_value),
                user,
            });
        }
        Ok(users)
    }

    /// Fetches the number of users interested in an event and in some of its occurrences (Eris's
    /// `getGuildScheduledEventUserCounts`).
    pub async fn get_guild_scheduled_event_user_counts(
        &self,
        guild_id: GuildId,
        event_id: ScheduledEventId,
        exception_ids: Option<Vec<Snowflake>>,
    ) -> Result<GuildScheduledEventUserCounts> {
        let query = JsonOut::new()
            .opt("guild_scheduled_event_exception_ids", exception_ids.as_ref())
            .build();
        let data = self
            .call("GET", endpoints::guild_scheduled_event_user_counts(guild_id, event_id))
            .body(query)
            .send()
            .await?;
        Ok(GuildScheduledEventUserCounts {
            exception_counts: json::typed(&data, "guild_scheduled_event_exception_counts").unwrap_or_default(),
            user_count: json::uint(&data, "guild_scheduled_event_count"),
        })
    }

    /// Creates an exception (a cancellation or a reschedule) of one occurrence of a recurring
    /// event (Eris's `createGuildScheduledEventException`).
    pub async fn create_guild_scheduled_event_exception(
        &self,
        guild_id: GuildId,
        event_id: ScheduledEventId,
        options: CreateGuildScheduledEventExceptionOptions,
    ) -> Result<GuildScheduledEventException> {
        let answer = self
            .call("POST", endpoints::guild_scheduled_event_exceptions(guild_id, event_id))
            .body(exception_body(
                &options.exception,
                Some(options.original_scheduled_start_time),
            ))
            .send()
            .await?;
        Ok(GuildScheduledEventException::from_payload(&answer))
    }

    /// Edits an exception of a recurring event (Eris's `editGuildScheduledEventException`).
    pub async fn edit_guild_scheduled_event_exception(
        &self,
        guild_id: GuildId,
        event_id: ScheduledEventId,
        exception_id: Snowflake,
        options: GuildScheduledEventExceptionOptions,
    ) -> Result<GuildScheduledEventException> {
        let answer = self
            .call(
                "PATCH",
                endpoints::guild_scheduled_event_exception(guild_id, event_id, exception_id),
            )
            .body(exception_body(&options, None))
            .send()
            .await?;
        Ok(GuildScheduledEventException::from_payload(&answer))
    }

    /// Deletes an exception of a recurring event (Eris's `deleteGuildScheduledEventException`).
    pub async fn delete_guild_scheduled_event_exception(
        &self,
        guild_id: GuildId,
        event_id: ScheduledEventId,
        exception_id: Snowflake,
    ) -> Result<()> {
        self.call(
            "DELETE",
            endpoints::guild_scheduled_event_exception(guild_id, event_id, exception_id),
        )
        .done()
        .await
    }
}

#[cfg(test)]
mod tests;
