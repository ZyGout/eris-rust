//! Tests of the scheduled event methods against a mock server.

use serde_json::json;

use super::*;
use crate::client::rest::test_support::{mock, rest_mode};
use crate::structures::guild::Guild;

const JAN_1: u64 = 1609459200000;

fn event(id: u64) -> Value {
    json!({ "id": id.to_string(), "guild_id": "1", "name": "e", "scheduled_start_time": "2021-01-01T00:00:00Z", "privacy_level": 2, "status": 1, "entity_type": 3,
            "entity_metadata": { "location": "here" } })
}

fn rule() -> GuildScheduledEventRecurrenceRuleOptions {
    GuildScheduledEventRecurrenceRuleOptions {
        by_month: Some(None),
        by_month_day: Some(vec![1]),
        by_n_weekday: Some(Some(vec![GuildScheduledEventRecurrenceRuleNWeekday {
            n: 1,
            day: GuildScheduledEventRecurrenceRuleWeekday::from_value(0),
        }])),
        by_weekday: None,
        by_year_day: None,
        count: Some(3),
        end: None,
        frequency: Some(GuildScheduledEventRecurrenceRuleFrequency::from_value(1)),
        interval: Some(1),
        start: Some(JAN_1),
    }
}

// parity: Client._formatScheduledEventRecurrence:falsy, Client._formatScheduledEventRecurrence:keys, Client._formatScheduledEventRecurrence:mutates
#[test]
fn recurrence_keys() {
    let original = rule();
    let formatted = format_scheduled_event_recurrence(&original);
    assert_eq!(
        formatted,
        json!({ "start": "2021-01-01T00:00:00.000Z", "frequency": 1, "interval": 1, "by_n_weekday": [{ "n": 1, "day": 0 }], "by_month": null, "by_month_day": [1], "count": 3 })
    );
    assert_eq!(original, rule(), "the options are not changed");
}

// parity: Client.createGuildScheduledEvent:request, Client.createGuildScheduledEvent:body, Client.createGuildScheduledEvent:recurrence, Client.createGuildScheduledEvent:reason, Client.createGuildScheduledEvent:response, Client.createGuildScheduledEvent:endpoint, endpoint:GUILD_SCHEDULED_EVENTS
#[tokio::test]
async fn create_event() {
    let (server, c) = mock().await;
    server.respond_json(event(5));
    server.respond_json(event(6));
    let mut options = GuildScheduledEventOptions::new(
        "e",
        GuildScheduledEventEntityType::from_value(3),
        GuildScheduledEventPrivacyLevel::from_value(2),
        JAN_1,
    );
    options.entity_metadata = Some(GuildScheduledEventMetadata {
        location: Some("here".into()),
    });
    options.scheduled_end_time = Some(JAN_1 + 3_600_000);
    options.description = Some("d".into());
    options.image = Some("data:i".into());
    let created = c
        .create_guild_scheduled_event(GuildId::new(1), options, Some("party"))
        .await
        .unwrap();
    assert_eq!(created.id, ScheduledEventId::new(5));
    let mut voice = GuildScheduledEventOptions::new(
        "v",
        GuildScheduledEventEntityType::from_value(2),
        GuildScheduledEventPrivacyLevel::from_value(2),
        JAN_1,
    );
    voice.channel_id = Some(ChannelId::new(10));
    voice.recurrence_rule = Some(rule());
    c.create_guild_scheduled_event(GuildId::new(1), voice, None)
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("POST", "/api/v10/guilds/1/scheduled-events", Some("party"))
    );
    assert_eq!(
        r[0].json(),
        json!({ "description": "d", "entity_metadata": { "location": "here" }, "entity_type": 3, "image": "data:i", "name": "e", "privacy_level": 2,
                "scheduled_end_time": "2021-01-01T01:00:00.000Z", "scheduled_start_time": "2021-01-01T00:00:00.000Z" })
    );
    assert_eq!(
        (
            r[1].json()["channel_id"].clone(),
            r[1].json()["recurrence_rule"]["by_month_day"].clone()
        ),
        (json!("10"), json!([1]))
    );
}

// parity: Client.editGuildScheduledEvent:body, Client.editGuildScheduledEvent:recurrence, Client.editGuildScheduledEvent:reason, Client.editGuildScheduledEvent:response, Client.editGuildScheduledEvent:endpoint, endpoint:GUILD_SCHEDULED_EVENT, Client.deleteGuildScheduledEvent:no-body, Client.deleteGuildScheduledEvent:endpoint
#[tokio::test]
async fn edit_and_delete_event() {
    let (server, c) = mock().await;
    server.respond_json(event(5));
    server.respond_json(event(5));
    let options = GuildScheduledEventEditOptions {
        channel_id: Some(None),
        description: Some(None),
        entity_metadata: Some(Some(GuildScheduledEventMetadata {
            location: Some("there".into()),
        })),
        entity_type: Some(GuildScheduledEventEntityType::from_value(3)),
        name: Some("renamed".into()),
        privacy_level: Some(GuildScheduledEventPrivacyLevel::from_value(2)),
        recurrence_rule: Some(None),
        scheduled_end_time: Some(JAN_1),
        scheduled_start_time: Some(JAN_1),
        status: Some(GuildScheduledEventStatus::from_value(2)),
        image: None,
    };
    c.edit_guild_scheduled_event(GuildId::new(1), ScheduledEventId::new(5), options, Some("move"))
        .await
        .unwrap();
    let recurring = GuildScheduledEventEditOptions {
        recurrence_rule: Some(Some(rule())),
        ..Default::default()
    };
    c.edit_guild_scheduled_event(GuildId::new(1), ScheduledEventId::new(5), recurring, None)
        .await
        .unwrap();
    c.delete_guild_scheduled_event(GuildId::new(1), ScheduledEventId::new(5))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("PATCH", "/api/v10/guilds/1/scheduled-events/5", Some("move"))
    );
    assert_eq!(
        r[0].json(),
        json!({ "channel_id": null, "description": null, "entity_metadata": { "location": "there" }, "entity_type": 3, "name": "renamed", "privacy_level": 2,
                "recurrence_rule": null, "scheduled_end_time": "2021-01-01T00:00:00.000Z", "scheduled_start_time": "2021-01-01T00:00:00.000Z", "status": 2 })
    );
    assert_eq!(
        r[1].json()["recurrence_rule"]["start"],
        json!("2021-01-01T00:00:00.000Z")
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].body.is_empty()),
        ("DELETE", "/api/v10/guilds/1/scheduled-events/5", true)
    );
}

// parity: Client.getGuildScheduledEvents:query, Client.getGuildScheduledEvents:eris-extra-keys, Client.getGuildScheduledEvents:options-default, Client.getGuildScheduledEvents:response, Client.getGuildScheduledEvents:endpoint, Client.getRESTGuildScheduledEvent:rest-mode, Client.getRESTGuildScheduledEvent:query, Client.getRESTGuildScheduledEvent:eris-extra-keys, Client.getRESTGuildScheduledEvent:options-default, Client.getRESTGuildScheduledEvent:response, Client.getRESTGuildScheduledEvent:endpoint
#[tokio::test]
async fn list_and_fetch_events() {
    let (server, c) = mock().await;
    server.respond_json(json!([event(5), event(6)]));
    server.respond_json(json!([]));
    assert_eq!(
        c.get_guild_scheduled_events(
            GuildId::new(1),
            GetGuildScheduledEventOptions {
                with_user_count: Some(true)
            }
        )
        .await
        .unwrap()
        .len(),
        2
    );
    c.get_guild_scheduled_events(GuildId::new(1), Default::default())
        .await
        .unwrap();
    assert!(
        c.get_rest_guild_scheduled_event(GuildId::new(1), ScheduledEventId::new(5), Default::default())
            .await
            .is_err()
    );
    let r = server.requests();
    assert_eq!(r.len(), 2, "no request outside REST mode");
    assert_eq!(
        (r[0].path.as_str(), r[1].path.as_str()),
        (
            "/api/v10/guilds/1/scheduled-events?with_user_count=true",
            "/api/v10/guilds/1/scheduled-events?"
        )
    );
    let (server, c) = rest_mode().await;
    server.respond_json(event(5));
    server.respond_json(event(5));
    let got = c
        .get_rest_guild_scheduled_event(
            GuildId::new(1),
            ScheduledEventId::new(5),
            GetGuildScheduledEventOptions {
                with_user_count: Some(false),
            },
        )
        .await
        .unwrap();
    assert_eq!(got.id, ScheduledEventId::new(5));
    c.get_rest_guild_scheduled_event(GuildId::new(1), ScheduledEventId::new(5), Default::default())
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[1].path.as_str()),
        (
            "/api/v10/guilds/1/scheduled-events/5?with_user_count=false",
            "/api/v10/guilds/1/scheduled-events/5?"
        )
    );
}

fn event_user(user: u64, member: bool) -> Value {
    let mut entry = json!({ "guild_scheduled_event_id": "5", "response": 1, "user": { "id": user.to_string(), "username": "u", "discriminator": "0" } });
    if member {
        entry["member"] = json!({ "nick": "nick", "roles": [], "joined_at": "2021-01-01T00:00:00Z" });
    }
    entry
}

// parity: Client.getGuildScheduledEventUsers:exception-endpoint, Client.getGuildScheduledEventUsers:query, Client.getGuildScheduledEventUsers:options-default, Client.getGuildScheduledEventUsers:member, Client.getGuildScheduledEventUsers:response, Client.getGuildScheduledEventUsers:endpoint, endpoint:GUILD_SCHEDULED_EVENT_USERS, endpoint:GUILD_SCHEDULED_EVENT_EXCEPTION_USERS
#[tokio::test]
async fn event_users() {
    let (server, c) = mock().await;
    server.respond_json(json!([event_user(2, true), event_user(3, false)]));
    let mut with_exception = event_user(2, false);
    with_exception["guild_scheduled_event_exception_id"] = json!("9");
    server.respond_json(json!([with_exception]));
    let options = GetGuildScheduledEventUsersOptions {
        after: Some(UserId::new(1)),
        before: Some(UserId::new(99)),
        limit: Some(2),
        with_member: Some(true),
        exception_id: None,
    };
    let users = c
        .get_guild_scheduled_event_users(GuildId::new(1), ScheduledEventId::new(5), options)
        .await
        .unwrap();
    assert_eq!(
        users[0].member.as_ref().unwrap().id,
        UserId::new(2),
        "the member gets the user id"
    );
    assert_eq!(users[0].member.as_ref().unwrap().nick.as_deref(), Some("nick"));
    assert!(users[1].member.is_none());
    assert_eq!(
        (
            users[0].guild_scheduled_event_exception_id,
            users[0].guild_scheduled_event_id
        ),
        (None, Some(ScheduledEventId::new(5)))
    );
    assert!(c.users().get(&UserId::new(3)).is_some(), "users cached");
    let exception = GetGuildScheduledEventUsersOptions {
        exception_id: Some(Snowflake::new(9)),
        ..Default::default()
    };
    let users = c
        .get_guild_scheduled_event_users(GuildId::new(1), ScheduledEventId::new(5), exception)
        .await
        .unwrap();
    assert_eq!(users[0].guild_scheduled_event_exception_id, Some(Snowflake::new(9)));
    let r = server.requests();
    assert_eq!(
        r[0].path,
        "/api/v10/guilds/1/scheduled-events/5/users?after=1&before=99&limit=2&with_member=true"
    );
    assert_eq!(r[1].path, "/api/v10/guilds/1/scheduled-events/5/9/users?");
}

// parity: Client.getGuildScheduledEventUsers:member
#[tokio::test]
async fn event_users_merge_into_the_cached_guild() {
    let (server, c) = mock().await;
    let guild = c
        .guilds()
        .add(Guild::new(&json!({ "id": "1", "name": "g" }), &c), false);
    server.respond_json(json!([event_user(2, true)]));
    let users = c
        .get_guild_scheduled_event_users(GuildId::new(1), ScheduledEventId::new(5), Default::default())
        .await
        .unwrap();
    assert!(Arc::ptr_eq(
        users[0].member.as_ref().unwrap(),
        &guild.members.get(&UserId::new(2)).unwrap()
    ));
}

// parity: Client.getGuildScheduledEventUserCounts:query, Client.getGuildScheduledEventUserCounts:response, Client.getGuildScheduledEventUserCounts:endpoint, endpoint:GUILD_SCHEDULED_EVENT_USER_COUNTS
#[tokio::test]
async fn event_user_counts() {
    let (server, c) = mock().await;
    server.respond_json(
        json!({ "guild_scheduled_event_count": 4, "guild_scheduled_event_exception_counts": { "9": 2 } }),
    );
    server.respond_json(json!({ "guild_scheduled_event_count": 1 }));
    let counts = c
        .get_guild_scheduled_event_user_counts(
            GuildId::new(1),
            ScheduledEventId::new(5),
            Some(vec![Snowflake::new(9), Snowflake::new(10)]),
        )
        .await
        .unwrap();
    assert_eq!(
        counts,
        GuildScheduledEventUserCounts {
            exception_counts: BTreeMap::from([(Snowflake::new(9), 2)]),
            user_count: Some(4)
        }
    );
    assert!(
        c.get_guild_scheduled_event_user_counts(GuildId::new(1), ScheduledEventId::new(5), None)
            .await
            .unwrap()
            .exception_counts
            .is_empty()
    );
    let r = server.requests();
    assert_eq!(
        r[0].path,
        "/api/v10/guilds/1/scheduled-events/5/users/counts?guild_scheduled_event_exception_ids=9&guild_scheduled_event_exception_ids=10"
    );
    assert_eq!(r[1].path, "/api/v10/guilds/1/scheduled-events/5/users/counts?");
}

// parity: Client.createGuildScheduledEventException:request, Client.createGuildScheduledEventException:body, Client.createGuildScheduledEventException:response, Client.createGuildScheduledEventException:endpoint, endpoint:GUILD_SCHEDULED_EVENT_EXCEPTIONS, Client.editGuildScheduledEventException:body, Client.editGuildScheduledEventException:response, Client.editGuildScheduledEventException:endpoint, endpoint:GUILD_SCHEDULED_EVENT_EXCEPTION, Client.deleteGuildScheduledEventException:no-body, Client.deleteGuildScheduledEventException:endpoint, Client._formatGuildScheduledEventException:fields, Client._formatGuildScheduledEventException:times
#[tokio::test]
async fn event_exceptions() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "event_exception_id": "9", "event_id": "5", "is_canceled": true, "scheduled_start_time": null, "scheduled_end_time": null }));
    server.respond_json(json!({ "event_exception_id": "9", "event_id": "5", "is_canceled": false, "scheduled_start_time": "2021-01-01T00:00:00Z" }));
    let options = CreateGuildScheduledEventExceptionOptions {
        exception: GuildScheduledEventExceptionOptions {
            is_canceled: Some(Some(true)),
            ..Default::default()
        },
        original_scheduled_start_time: JAN_1,
    };
    let created = c
        .create_guild_scheduled_event_exception(GuildId::new(1), ScheduledEventId::new(5), options)
        .await
        .unwrap();
    assert_eq!(
        (
            created.event_exception_id,
            created.is_canceled,
            created.scheduled_start_time
        ),
        (Snowflake::new(9), true, None)
    );
    let edit = GuildScheduledEventExceptionOptions {
        is_canceled: Some(None),
        scheduled_start_time: Some(Some(JAN_1)),
        scheduled_end_time: Some(None),
    };
    let edited = c
        .edit_guild_scheduled_event_exception(GuildId::new(1), ScheduledEventId::new(5), Snowflake::new(9), edit)
        .await
        .unwrap();
    assert_eq!(
        (edited.scheduled_start_time, edited.event_id),
        (Some(JAN_1), Some(ScheduledEventId::new(5)))
    );
    c.delete_guild_scheduled_event_exception(GuildId::new(1), ScheduledEventId::new(5), Snowflake::new(9))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("POST", "/api/v10/guilds/1/scheduled-events/5/exceptions")
    );
    assert_eq!(
        r[0].json(),
        json!({ "is_canceled": true, "original_scheduled_start_time": "2021-01-01T00:00:00.000Z" })
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("PATCH", "/api/v10/guilds/1/scheduled-events/5/exceptions/9")
    );
    assert_eq!(
        r[1].json(),
        json!({ "is_canceled": null, "scheduled_end_time": null, "scheduled_start_time": "2021-01-01T00:00:00.000Z" })
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].body.is_empty()),
        ("DELETE", "/api/v10/guilds/1/scheduled-events/5/exceptions/9", true)
    );
}
