//! Auto moderation, audit logs, monetization, integrations, invites, rate limits, stage
//! instances, scheduled events, soundboard sounds, application command permissions and unknown
//! events.

use std::sync::Arc;

use serde_json::json;

use super::world::*;
use crate::events::{
    Event, PossiblyUncached, PossiblyUncachedGuildScheduledEvent, PossiblyUncachedGuildSoundboardSound,
    UpdatedStageInstance,
};
use crate::gateway::test_support::*;
use crate::id::{AutoModerationRuleId, GuildId, ScheduledEventId, SoundId, StageInstanceId};
use crate::structures::invite::{InviteChannel, InviteGuild};

// parity: dispatch:AUTO_MODERATION_ACTION_EXECUTION, Shard.wsEvent:AUTO_MODERATION_ACTION_EXECUTION-event, Shard.wsEvent:AUTO_MODERATION_ACTION_EXECUTION-missing-guild
#[tokio::test]
async fn auto_moderation_action_execution() {
    let mut w = world();
    let events = w.feed(fixture("AUTO_MODERATION_ACTION_EXECUTION"));
    let (guild, action) = one(&events, |e| match e {
        Event::AutoModerationActionExecution { guild, action } => Some((guild.id.get(), action.clone())),
        _ => None,
    });
    assert_eq!(guild, 100);
    assert_eq!(action.action.unwrap().kind.value(), 1);
    assert_eq!(action.alert_system_message_id.map(|m| m.get()), Some(903));
    assert_eq!(action.channel_id.map(|c| c.get()), Some(200));
    assert_eq!(action.content.as_deref(), Some("buy now"));
    assert_eq!(action.guild_id.map(|g| g.get()), Some(100));
    assert_eq!(
        (action.matched_content.as_deref(), action.matched_keyword.as_deref()),
        (Some("buy"), None)
    );
    assert_eq!(action.message_id.map(|m| m.get()), Some(902));
    assert_eq!(action.rule_id.map(|r| r.get()), Some(1000));
    assert_eq!(action.rule_trigger_type.map(|t| t.value()), Some(3));
    assert_eq!(action.user_id.map(|u| u.get()), Some(11));
    let events = w.dispatch("AUTO_MODERATION_ACTION_EXECUTION", json!({ "guild_id": "999" }));
    assert!(debugs(&events).contains(&(
        "Missing guild 999 in AUTO_MODERATION_ACTION_EXECUTION".to_string(),
        None
    )));
    assert!(quiet(&events));
}

// parity: dispatch:AUTO_MODERATION_RULE_CREATE, dispatch:AUTO_MODERATION_RULE_UPDATE, dispatch:AUTO_MODERATION_RULE_DELETE, Shard.wsEvent:AUTO_MODERATION_RULE_CREATE-event, Shard.wsEvent:AUTO_MODERATION_RULE_UPDATE-old, Shard.wsEvent:AUTO_MODERATION_RULE_UPDATE-event, Shard.wsEvent:AUTO_MODERATION_RULE_DELETE-event
#[tokio::test]
async fn auto_moderation_rules() {
    let mut w = world();
    let events = w.feed(fixture("AUTO_MODERATION_RULE_CREATE"));
    let rule = one(&events, |e| match e {
        Event::AutoModerationRuleCreate { rule, .. } => Some(Arc::clone(rule)),
        _ => None,
    });
    assert_eq!(rule.name.as_deref(), Some("No spam"));
    assert_eq!(
        rule.actions.as_ref().unwrap()[1].kind.value(),
        99,
        "an unknown action type is kept"
    );
    assert!(w.guild().auto_moderation_rules.has(&AutoModerationRuleId::new(1000)));
    let events = w.feed(fixture("AUTO_MODERATION_RULE_UPDATE"));
    let (rule, old) = one(&events, |e| match e {
        Event::AutoModerationRuleUpdate { rule, old_rule, .. } => Some((Arc::clone(rule), old_rule.clone())),
        _ => None,
    });
    assert_eq!(
        (rule.name.as_deref(), rule.enabled),
        (Some("No spam at all"), Some(false))
    );
    let old = old.unwrap();
    assert_eq!((old.name.as_deref(), old.enabled), (Some("No spam"), Some(true)));
    assert_eq!(old.actions.as_ref().map(Vec::len), Some(2));
    assert_eq!(old.event_type.map(|e| e.value()), Some(1));
    assert_eq!(old.exempt_roles.as_ref().map(Vec::len), Some(1));
    assert_eq!(old.exempt_channels.as_ref().map(Vec::len), Some(1));
    assert!(old.trigger_metadata.is_some());
    let events = w.feed(fixture("AUTO_MODERATION_RULE_DELETE"));
    let rule = one(&events, |e| match e {
        Event::AutoModerationRuleDelete { rule, .. } => Some(Arc::clone(rule)),
        _ => None,
    });
    assert_eq!(rule.name.as_deref(), Some("No spam at all"), "the cached rule");
    assert!(!w.guild().auto_moderation_rules.has(&AutoModerationRuleId::new(1000)));
    let events = w.feed(fixture("AUTO_MODERATION_RULE_DELETE"));
    let rule = one(&events, |e| match e {
        Event::AutoModerationRuleDelete { rule, .. } => Some(Arc::clone(rule)),
        _ => None,
    });
    assert_eq!(rule.name.as_deref(), Some("No spam"), "built from the payload");
}

// parity: Shard.wsEvent:AUTO_MODERATION_RULE_CREATE-missing-guild, Shard.wsEvent:AUTO_MODERATION_RULE_DELETE-missing-guild, Shard.wsEvent:AUTO_MODERATION_RULE_UPDATE-missing-guild, Shard.wsEvent:AUTO_MODERATION_RULE_UPDATE-uncached
#[tokio::test]
async fn auto_moderation_rules_outside_the_cache() {
    let mut w = world();
    for t in [
        "AUTO_MODERATION_RULE_CREATE",
        "AUTO_MODERATION_RULE_DELETE",
        "AUTO_MODERATION_RULE_UPDATE",
    ] {
        let events = w.dispatch(t, json!({ "id": "1", "guild_id": "999" }));
        assert!(
            debugs(&events).contains(&(format!("Missing guild 999 in {t}"), None)),
            "{t}"
        );
        assert!(quiet(&events));
    }
    let events = w.feed(fixture("AUTO_MODERATION_RULE_UPDATE"));
    let old = one(&events, |e| match e {
        Event::AutoModerationRuleUpdate { old_rule, .. } => Some(old_rule.is_none()),
        _ => None,
    });
    assert!(old);
    assert!(w.guild().auto_moderation_rules.has(&AutoModerationRuleId::new(1000)));
}

// parity: dispatch:GUILD_AUDIT_LOG_ENTRY_CREATE, Shard.wsEvent:GUILD_AUDIT_LOG_ENTRY_CREATE-event
#[tokio::test]
async fn guild_audit_log_entry_create() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_AUDIT_LOG_ENTRY_CREATE"));
    let entry = one(&events, |e| match e {
        Event::GuildAuditLogEntryCreate { guild_audit_log_entry } => Some(Arc::clone(guild_audit_log_entry)),
        _ => None,
    });
    assert_eq!(
        (entry.id.get(), entry.action_type.value(), entry.reason.as_deref()),
        (1500, 24, Some("rename"))
    );
    assert_eq!(entry.after.as_ref().unwrap()["nick"], "bobby");
}

// parity: dispatch:ENTITLEMENT_CREATE, dispatch:ENTITLEMENT_UPDATE, dispatch:ENTITLEMENT_DELETE, Shard.wsEvent:ENTITLEMENT_CREATE-event, Shard.wsEvent:ENTITLEMENT_UPDATE-event, Shard.wsEvent:ENTITLEMENT_DELETE-event
#[tokio::test]
async fn entitlements() {
    let mut w = world();
    for (name, deleted) in [
        ("ENTITLEMENT_CREATE", false),
        ("ENTITLEMENT_UPDATE", false),
        ("ENTITLEMENT_DELETE", true),
    ] {
        let events = w.feed(fixture(name));
        let entitlement = one(&events, |e| match (e, name) {
            (Event::EntitlementCreate { entitlement }, "ENTITLEMENT_CREATE")
            | (Event::EntitlementUpdate { entitlement }, "ENTITLEMENT_UPDATE")
            | (Event::EntitlementDelete { entitlement }, "ENTITLEMENT_DELETE") => Some(Arc::clone(entitlement)),
            _ => None,
        });
        assert_eq!(
            (entitlement.id.get(), entitlement.sku_id.map(|s| s.get())),
            (1200, Some(1300))
        );
        assert_eq!(entitlement.deleted, Some(deleted));
        assert!(entitlement.ends_at.is_some());
    }
}

// parity: dispatch:SUBSCRIPTION_CREATE, dispatch:SUBSCRIPTION_UPDATE, dispatch:SUBSCRIPTION_DELETE, Shard.wsEvent:SUBSCRIPTION_CREATE-event, Shard.wsEvent:SUBSCRIPTION_UPDATE-event, Shard.wsEvent:SUBSCRIPTION_DELETE-event
#[tokio::test]
async fn subscriptions() {
    let mut w = world();
    for (name, status) in [
        ("SUBSCRIPTION_CREATE", 0),
        ("SUBSCRIPTION_UPDATE", 1),
        ("SUBSCRIPTION_DELETE", 2),
    ] {
        let events = w.feed(fixture(name));
        let subscription = one(&events, |e| match (e, name) {
            (Event::SubscriptionCreate { subscription }, "SUBSCRIPTION_CREATE")
            | (Event::SubscriptionUpdate { subscription }, "SUBSCRIPTION_UPDATE")
            | (Event::SubscriptionDelete { subscription }, "SUBSCRIPTION_DELETE") => Some(Arc::clone(subscription)),
            _ => None,
        });
        assert_eq!(subscription.id.get(), 1400);
        assert_eq!(subscription.status.map(|s| s.value()), Some(status));
        assert_eq!(subscription.country.as_deref(), Some("FR"));
    }
}

// parity: dispatch:INTEGRATION_CREATE, dispatch:INTEGRATION_UPDATE, dispatch:INTEGRATION_DELETE, Shard.wsEvent:INTEGRATION_CREATE-event, Shard.wsEvent:INTEGRATION_UPDATE-event, Shard.wsEvent:INTEGRATION_DELETE-event
#[tokio::test]
async fn integrations() {
    let mut w = world();
    let events = w.feed(fixture("INTEGRATION_CREATE"));
    let (guild, integration) = one(&events, |e| match e {
        Event::IntegrationCreate { guild, integration } => Some((guild.clone(), Arc::clone(integration))),
        _ => None,
    });
    assert!(matches!(guild, PossiblyUncached::Cached(_)));
    assert_eq!(
        (integration.id.get(), integration.name.as_deref(), integration.enabled),
        (1600, Some("Twitch"), Some(true))
    );
    assert_eq!(integration.guild_id.get(), 100);
    let events = w.feed(fixture("INTEGRATION_UPDATE"));
    let integration = one(&events, |e| match e {
        Event::IntegrationUpdate { integration, .. } => Some(Arc::clone(integration)),
        _ => None,
    });
    assert_eq!(integration.enabled, Some(false));
    let events = w.dispatch("INTEGRATION_UPDATE", json!({ "id": "1", "guild_id": "999" }));
    let guild = one(&events, |e| match e {
        Event::IntegrationUpdate { guild, integration } => Some((guild.id().get(), integration.guild_id.get())),
        _ => None,
    });
    assert_eq!(guild, (999, 999));
    let events = w.feed(fixture("INTEGRATION_DELETE"));
    let (guild, deleted) = one(&events, |e| match e {
        Event::IntegrationDelete { guild, integration } => Some((guild.id().get(), *integration)),
        _ => None,
    });
    assert_eq!(
        (guild, deleted.id.get(), deleted.application_id.map(|a| a.get())),
        (100, 1600, Some(1700))
    );
}

// parity: dispatch:INVITE_CREATE, dispatch:INVITE_DELETE, Shard.wsEvent:INVITE_CREATE-event, Shard.wsEvent:INVITE_DELETE-event
#[tokio::test]
async fn invites() {
    let mut w = world();
    let events = w.feed(fixture("INVITE_CREATE"));
    let (guild, invite) = one(&events, |e| match e {
        Event::InviteCreate { guild, invite } => Some((guild.id.get(), Arc::clone(invite))),
        _ => None,
    });
    assert_eq!(
        (guild, invite.code.as_str(), invite.max_age, invite.uses),
        (100, "abcdef", Some(86400), Some(0))
    );
    assert_eq!(invite.inviter.as_ref().unwrap().id.get(), 10);
    assert!(matches!(invite.guild, Some(InviteGuild::Cached(ref g)) if g.id.get() == 100));
    assert!(matches!(invite.channel, Some(InviteChannel::Cached(ref c)) if c.id().get() == 200));
    let events = w.feed(fixture("INVITE_DELETE"));
    let invite = one(&events, |e| match e {
        Event::InviteDelete { invite, .. } => Some(Arc::clone(invite)),
        _ => None,
    });
    assert_eq!(invite.code, "abcdef");
    assert!(matches!(invite.channel, Some(InviteChannel::Cached(_))));
}

// parity: Shard.wsEvent:INVITE_CREATE-missing-guild, Shard.wsEvent:INVITE_CREATE-missing-channel, Shard.wsEvent:INVITE_DELETE-missing-guild, Shard.wsEvent:INVITE_DELETE-missing-channel
#[tokio::test]
async fn invites_outside_the_cache() {
    let mut w = world();
    for t in ["INVITE_CREATE", "INVITE_DELETE"] {
        let events = w.dispatch(t, json!({ "guild_id": "999", "channel_id": "200", "code": "x" }));
        assert!(debugs(&events).contains(&(format!("Missing guild 999 in {t}"), None)));
        let events = w.dispatch(t, json!({ "guild_id": "100", "channel_id": "999", "code": "x" }));
        assert!(debugs(&events).contains(&(format!("Missing channel 999 in {t}"), None)));
        assert!(quiet(&events));
    }
}

// parity: dispatch:RATE_LIMITED, Shard.wsEvent:RATE_LIMITED-members, Shard.wsEvent:RATE_LIMITED-event, Shard.wsEvent:RATE_LIMITED-meta-default
#[tokio::test]
async fn rate_limited() {
    let mut w = world();
    let (tx, rx) = tokio::sync::oneshot::channel();
    w.shard.inner.state.lock().unwrap().request_members.insert(
        "rl-nonce".to_string(),
        crate::gateway::shard::PendingMembers {
            members: Vec::new(),
            tx: Some(tx),
            timer: None,
        },
    );
    let events = w.feed(fixture("RATE_LIMITED"));
    let (limit, shard) = one(&events, |e| match e {
        Event::RateLimited { rate_limit, shard_id } => Some((rate_limit.clone(), *shard_id)),
        _ => None,
    });
    assert_eq!(shard, 0);
    assert_eq!((limit.opcode, limit.retry_after), (8, Some(29.5)));
    assert_eq!(
        (limit.meta.guild_id.map(|g| g.get()), limit.meta.nonce.as_deref()),
        (Some(100), Some("rl-nonce"))
    );
    assert!(
        rx.await.unwrap().is_empty(),
        "the request resolves with what it received"
    );
    let events = w.dispatch("RATE_LIMITED", json!({ "opcode": 3, "retry_after": 1 }));
    let meta = one(&events, |e| match e {
        Event::RateLimited { rate_limit, .. } => Some(rate_limit.meta.clone()),
        _ => None,
    });
    assert_eq!(meta, Default::default());
}

// parity: dispatch:STAGE_INSTANCE_CREATE, dispatch:STAGE_INSTANCE_UPDATE, dispatch:STAGE_INSTANCE_DELETE, Shard.wsEvent:STAGE_INSTANCE_CREATE-event, Shard.wsEvent:STAGE_INSTANCE_UPDATE-old, Shard.wsEvent:STAGE_INSTANCE_UPDATE-event, Shard.wsEvent:STAGE_INSTANCE_DELETE-event
#[tokio::test]
async fn stage_instances() {
    let mut w = world();
    let events = w.feed(fixture("STAGE_INSTANCE_CREATE"));
    let stage = one(&events, |e| match e {
        Event::StageInstanceCreate { stage_instance } => Some(Arc::clone(stage_instance)),
        _ => None,
    });
    assert_eq!((stage.id.get(), stage.topic.as_deref()), (501, Some("Q&A")));
    assert!(w.guild().stage_instances.has(&StageInstanceId::new(501)));
    let events = w.feed(fixture("STAGE_INSTANCE_UPDATE"));
    let (stage, old) = one(&events, |e| match e {
        Event::StageInstanceUpdate {
            stage_instance,
            old_stage_instance,
        } => Some((stage_instance.clone(), old_stage_instance.clone())),
        _ => None,
    });
    assert!(matches!(stage, UpdatedStageInstance::Cached(s) if s.topic.as_deref() == Some("AMA part 2")));
    let old = old.unwrap();
    assert_eq!(
        (
            old.topic.as_deref(),
            old.privacy_level.map(|p| p.value()),
            old.discoverable_disabled
        ),
        (Some("AMA"), Some(2), Some(false))
    );
    let events = w.dispatch(
        "STAGE_INSTANCE_UPDATE",
        json!({ "id": "502", "guild_id": "100", "channel_id": "202", "topic": "new" }),
    );
    let old = one(&events, |e| match e {
        Event::StageInstanceUpdate { old_stage_instance, .. } => Some(old_stage_instance.is_none()),
        _ => None,
    });
    assert!(old, "an uncached instance");
    let events = w.feed(fixture("STAGE_INSTANCE_DELETE"));
    let stage = one(&events, |e| match e {
        Event::StageInstanceDelete { stage_instance } => Some(Arc::clone(stage_instance)),
        _ => None,
    });
    assert_eq!(stage.topic.as_deref(), Some("AMA part 2"));
    assert!(!w.guild().stage_instances.has(&StageInstanceId::new(500)));
    let events = w.feed(fixture("STAGE_INSTANCE_DELETE"));
    let stage = one(&events, |e| match e {
        Event::StageInstanceDelete { stage_instance } => Some(Arc::clone(stage_instance)),
        _ => None,
    });
    assert_eq!(stage.topic.as_deref(), Some("AMA"), "built from the payload");
}

// parity: Shard.wsEvent:STAGE_INSTANCE_CREATE-missing-guild, Shard.wsEvent:STAGE_INSTANCE_UPDATE-missing-guild, Shard.wsEvent:STAGE_INSTANCE_DELETE-missing-guild
#[tokio::test]
async fn stage_instances_outside_the_cache() {
    let mut w = world();
    let events = w.dispatch("STAGE_INSTANCE_CREATE", json!({ "id": "1", "guild_id": "999" }));
    assert!(debugs(&events).contains(&("Missing guild 999 in STAGE_INSTANCE_CREATE".to_string(), None)));
    assert!(quiet(&events));
    let events = w.dispatch(
        "STAGE_INSTANCE_UPDATE",
        json!({ "id": "1", "guild_id": "999", "topic": "t" }),
    );
    let raw = one(&events, |e| match e {
        Event::StageInstanceUpdate {
            stage_instance: UpdatedStageInstance::Raw(raw),
            old_stage_instance: None,
        } => Some(raw.clone()),
        _ => None,
    });
    assert_eq!(raw["topic"], "t");
    let events = w.dispatch(
        "STAGE_INSTANCE_DELETE",
        json!({ "id": "1", "guild_id": "999", "channel_id": "2", "topic": "t" }),
    );
    let stage = one(&events, |e| match e {
        Event::StageInstanceDelete { stage_instance } => Some(Arc::clone(stage_instance)),
        _ => None,
    });
    assert_eq!((stage.id.get(), stage.guild_id.get()), (1, 999));
}

// parity: dispatch:GUILD_SCHEDULED_EVENT_CREATE, dispatch:GUILD_SCHEDULED_EVENT_UPDATE, dispatch:GUILD_SCHEDULED_EVENT_DELETE, Shard.wsEvent:GUILD_SCHEDULED_EVENT_CREATE-event, Shard.wsEvent:GUILD_SCHEDULED_EVENT_UPDATE-old, Shard.wsEvent:GUILD_SCHEDULED_EVENT_UPDATE-event, Shard.wsEvent:GUILD_SCHEDULED_EVENT_DELETE-event
#[tokio::test]
async fn scheduled_events() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_SCHEDULED_EVENT_CREATE"));
    let event = one(&events, |e| match e {
        Event::GuildScheduledEventCreate { event } => Some(Arc::clone(event)),
        _ => None,
    });
    assert_eq!((event.id.get(), event.name.as_deref()), (601, Some("New Event")));
    assert!(w.guild().events.has(&ScheduledEventId::new(601)));
    let events = w.feed(fixture("GUILD_SCHEDULED_EVENT_UPDATE"));
    let (event, old) = one(&events, |e| match e {
        Event::GuildScheduledEventUpdate { event, old_event } => Some((Arc::clone(event), old_event.clone())),
        _ => None,
    });
    assert_eq!(
        (event.name.as_deref(), event.status.map(|s| s.value())),
        (Some("Town Hall (live)"), Some(2))
    );
    let old = old.unwrap();
    assert_eq!(
        (
            old.name.as_deref(),
            old.status.map(|s| s.value()),
            old.channel_id.map(|c| c.get())
        ),
        (Some("Town Hall"), Some(1), Some(202))
    );
    assert_eq!(old.scheduled_start_time, Some(1_719_856_800_000));
    assert!(
        old.scheduled_end_time.is_none() && old.description.is_none() && old.image.is_none() && old.entity_id.is_none()
    );
    assert_eq!(
        (old.entity_type.map(|t| t.value()), old.privacy_level.map(|p| p.value())),
        (Some(1), Some(2))
    );
    assert!(old.entity_metadata.is_none());
    let events = w.feed(fixture("GUILD_SCHEDULED_EVENT_DELETE"));
    let event = one(&events, |e| match e {
        Event::GuildScheduledEventDelete { event } => Some(Arc::clone(event)),
        _ => None,
    });
    assert_eq!(event.name.as_deref(), Some("Town Hall (live)"));
    assert!(!w.guild().events.has(&ScheduledEventId::new(600)));
    let events = w.feed(fixture("GUILD_SCHEDULED_EVENT_DELETE"));
    let event = one(&events, |e| match e {
        Event::GuildScheduledEventDelete { event } => Some(Arc::clone(event)),
        _ => None,
    });
    assert_eq!(event.status.map(|s| s.value()), Some(4), "built from the payload");
}

// parity: Shard.wsEvent:GUILD_SCHEDULED_EVENT_CREATE-missing-guild, Shard.wsEvent:GUILD_SCHEDULED_EVENT_UPDATE-missing-guild, Shard.wsEvent:GUILD_SCHEDULED_EVENT_DELETE-missing-guild
#[tokio::test]
async fn scheduled_events_outside_the_cache() {
    let mut w = world();
    let d = json!({ "id": "9", "guild_id": "999", "name": "x" });
    let events = w.dispatch("GUILD_SCHEDULED_EVENT_CREATE", d.clone());
    assert_eq!(
        one(&events, |e| match e {
            Event::GuildScheduledEventCreate { event } => Some(event.guild_id.get()),
            _ => None,
        }),
        999
    );
    let events = w.dispatch("GUILD_SCHEDULED_EVENT_UPDATE", d.clone());
    assert!(one(&events, |e| match e {
        Event::GuildScheduledEventUpdate { old_event, .. } => Some(old_event.is_none()),
        _ => None,
    }));
    let events = w.dispatch("GUILD_SCHEDULED_EVENT_DELETE", d);
    assert_eq!(
        one(&events, |e| match e {
            Event::GuildScheduledEventDelete { event } => Some(event.id.get()),
            _ => None,
        }),
        9
    );
}

fn event_user(events: &[Arc<crate::events::Event>]) -> (String, String) {
    one(events, |e| {
        let (event, user) = match e {
            Event::GuildScheduledEventUserAdd { event, user }
            | Event::GuildScheduledEventUserRemove { event, user } => (event, user),
            _ => return None,
        };
        let event = match event {
            PossiblyUncachedGuildScheduledEvent::Cached(e) => format!("cached {} {:?}", e.id, e.user_count),
            PossiblyUncachedGuildScheduledEvent::Uncached { id, guild } => {
                format!(
                    "{id} in {} {}",
                    guild.id(),
                    if guild.cached().is_some() { "cached" } else { "uncached" }
                )
            }
        };
        let user = match user {
            PossiblyUncached::Cached(u) => format!("cached {}", u.id),
            PossiblyUncached::Uncached { id } => format!("uncached {id}"),
        };
        Some((event, user))
    })
}

// parity: dispatch:GUILD_SCHEDULED_EVENT_USER_ADD, dispatch:GUILD_SCHEDULED_EVENT_USER_REMOVE, Shard.wsEvent:GUILD_SCHEDULED_EVENT_USER_ADD-user, Shard.wsEvent:GUILD_SCHEDULED_EVENT_USER_ADD-count, Shard.wsEvent:GUILD_SCHEDULED_EVENT_USER_ADD-event, Shard.wsEvent:GUILD_SCHEDULED_EVENT_USER_ADD-missing-guild, Shard.wsEvent:GUILD_SCHEDULED_EVENT_USER_REMOVE-user, Shard.wsEvent:GUILD_SCHEDULED_EVENT_USER_REMOVE-count, Shard.wsEvent:GUILD_SCHEDULED_EVENT_USER_REMOVE-event, Shard.wsEvent:GUILD_SCHEDULED_EVENT_USER_REMOVE-missing-guild
#[tokio::test]
async fn scheduled_event_users() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_SCHEDULED_EVENT_USER_ADD"));
    assert_eq!(
        event_user(&events),
        ("cached 600 Some(5)".to_string(), "cached 11".to_string())
    );
    let events = w.feed(fixture("GUILD_SCHEDULED_EVENT_USER_REMOVE"));
    assert_eq!(
        event_user(&events),
        ("cached 600 Some(4)".to_string(), "uncached 13".to_string())
    );
    let events = w.dispatch(
        "GUILD_SCHEDULED_EVENT_USER_ADD",
        json!({ "guild_scheduled_event_id": "9", "user_id": "11", "guild_id": "100" }),
    );
    assert_eq!(event_user(&events).0, "9 in 100 cached");
    let events = w.dispatch(
        "GUILD_SCHEDULED_EVENT_USER_REMOVE",
        json!({ "guild_scheduled_event_id": "9", "user_id": "11", "guild_id": "999" }),
    );
    assert_eq!(event_user(&events).0, "9 in 999 uncached");
    let events = w.dispatch(
        "GUILD_SCHEDULED_EVENT_USER_ADD",
        json!({ "guild_scheduled_event_id": "9", "user_id": "11", "guild_id": "999" }),
    );
    assert_eq!(event_user(&events).0, "9 in 999 uncached");
}

// parity: dispatch:GUILD_SOUNDBOARD_SOUND_CREATE, dispatch:GUILD_SOUNDBOARD_SOUND_UPDATE, dispatch:GUILD_SOUNDBOARD_SOUND_DELETE, Shard.wsEvent:GUILD_SOUNDBOARD_SOUND_CREATE-id, Shard.wsEvent:GUILD_SOUNDBOARD_SOUND_CREATE-event, Shard.wsEvent:GUILD_SOUNDBOARD_SOUND_UPDATE-old, Shard.wsEvent:GUILD_SOUNDBOARD_SOUND_UPDATE-event, Shard.wsEvent:GUILD_SOUNDBOARD_SOUND_DELETE-event
#[tokio::test]
async fn soundboard_sounds() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_SOUNDBOARD_SOUND_CREATE"));
    let sound = one(&events, |e| match e {
        Event::GuildSoundboardSoundCreate { sound } => Some(Arc::clone(sound)),
        _ => None,
    });
    assert_eq!((sound.id.get(), sound.name.as_deref()), (701, Some("boing")));
    assert!(w.guild().soundboard_sounds.has(&SoundId::new(701)));
    let events = w.feed(fixture("GUILD_SOUNDBOARD_SOUND_UPDATE"));
    let (sound, old) = one(&events, |e| match e {
        Event::GuildSoundboardSoundUpdate { sound, old_sound } => Some((Arc::clone(sound), old_sound.clone())),
        _ => None,
    });
    assert_eq!((sound.name.as_deref(), sound.volume), (Some("airhorn 2"), Some(0.5)));
    let old = old.unwrap();
    assert_eq!(
        (
            old.name.as_deref(),
            old.volume,
            old.emoji_name.as_deref(),
            old.emoji_id,
            old.available
        ),
        (Some("airhorn"), Some(1.0), Some("📯"), None, Some(true))
    );
    let events = w.feed(fixture("GUILD_SOUNDBOARD_SOUND_DELETE"));
    let sound = one(&events, |e| match e {
        Event::GuildSoundboardSoundDelete { sound } => Some(sound.clone()),
        _ => None,
    });
    assert!(matches!(sound, PossiblyUncachedGuildSoundboardSound::Cached(s) if s.id.get() == 700));
    let events = w.feed(fixture("GUILD_SOUNDBOARD_SOUND_DELETE"));
    let sound = one(&events, |e| match e {
        Event::GuildSoundboardSoundDelete { sound } => Some(sound.clone()),
        _ => None,
    });
    assert!(
        matches!(sound, PossiblyUncachedGuildSoundboardSound::Uncached { id, guild } if id.get() == 700 && guild.cached().is_some())
    );
    let events = w.dispatch(
        "GUILD_SOUNDBOARD_SOUND_DELETE",
        json!({ "sound_id": "1", "guild_id": "999" }),
    );
    let sound = one(&events, |e| match e {
        Event::GuildSoundboardSoundDelete { sound } => Some(sound.clone()),
        _ => None,
    });
    assert!(matches!(sound, PossiblyUncachedGuildSoundboardSound::Uncached { guild, .. } if guild.cached().is_none()));
}

// parity: Shard.wsEvent:GUILD_SOUNDBOARD_SOUND_CREATE-missing-guild, Shard.wsEvent:GUILD_SOUNDBOARD_SOUND_UPDATE-missing-guild
#[tokio::test]
async fn soundboard_sounds_outside_the_cache() {
    let mut w = world();
    let events = w.dispatch(
        "GUILD_SOUNDBOARD_SOUND_CREATE",
        json!({ "sound_id": "5", "guild_id": "999", "name": "x" }),
    );
    assert_eq!(
        one(&events, |e| match e {
            Event::GuildSoundboardSoundCreate { sound } => Some(sound.id.get()),
            _ => None,
        }),
        5
    );
    let events = w.dispatch(
        "GUILD_SOUNDBOARD_SOUND_UPDATE",
        json!({ "sound_id": "5", "guild_id": "999", "name": "x" }),
    );
    assert!(one(&events, |e| match e {
        Event::GuildSoundboardSoundUpdate { old_sound, .. } => Some(old_sound.is_none()),
        _ => None,
    }));
    let events = w.dispatch(
        "GUILD_SOUNDBOARD_SOUND_UPDATE",
        json!({ "sound_id": "6", "guild_id": "100", "name": "x" }),
    );
    assert!(
        one(&events, |e| match e {
            Event::GuildSoundboardSoundUpdate { old_sound, .. } => Some(old_sound.is_none()),
            _ => None,
        }),
        "uncached sound"
    );
}

// parity: dispatch:GUILD_SOUNDBOARD_SOUNDS_UPDATE, Shard.wsEvent:GUILD_SOUNDBOARD_SOUNDS_UPDATE-ids, Shard.wsEvent:GUILD_SOUNDBOARD_SOUNDS_UPDATE-old, Shard.wsEvent:GUILD_SOUNDBOARD_SOUNDS_UPDATE-event, Shard.wsEvent:GUILD_SOUNDBOARD_SOUNDS_UPDATE-missing-guild
#[tokio::test]
async fn soundboard_sounds_update() {
    let mut w = world();
    let events = w.feed(fixture("GUILD_SOUNDBOARD_SOUNDS_UPDATE"));
    let (sounds, old) = one(&events, |e| match e {
        Event::GuildSoundboardSoundsUpdate { sounds, old_sounds, .. } => Some((sounds.clone(), old_sounds.clone())),
        _ => None,
    });
    assert_eq!(sounds.iter().map(|s| s.id.get()).collect::<Vec<_>>(), vec![700, 702]);
    let old = old.unwrap();
    assert_eq!(old[0].as_ref().unwrap().volume, Some(1.0));
    assert!(old[1].is_none());
    assert_eq!(
        w.guild().soundboard_sounds.len(),
        2,
        "cached sounds absent from the payload stay"
    );
    let events = w.dispatch(
        "GUILD_SOUNDBOARD_SOUNDS_UPDATE",
        json!({ "guild_id": "999", "soundboard_sounds": [{ "sound_id": "3" }] }),
    );
    let (guild, sounds, old) = one(&events, |e| match e {
        Event::GuildSoundboardSoundsUpdate {
            guild,
            sounds,
            old_sounds,
        } => Some((guild.id().get(), sounds.len(), old_sounds.is_none())),
        _ => None,
    });
    assert_eq!((guild, sounds, old), (999, 1, true));
}

// parity: dispatch:SOUNDBOARD_SOUNDS, Shard.wsEvent:SOUNDBOARD_SOUNDS-cache, Shard.wsEvent:SOUNDBOARD_SOUNDS-event, Shard.wsEvent:SOUNDBOARD_SOUNDS-liveness, Shard.wsEvent:SOUNDBOARD_SOUNDS-request
#[tokio::test]
async fn soundboard_sounds_answer() {
    let mut w = world();
    w.shard.inner.state.lock().unwrap().last_heartbeat_ack = false;
    let request = {
        let s = w.shard.clone();
        tokio::spawn(async move {
            s.request_guild_soundboard_sounds(crate::gateway::RequestGuildSoundboardSoundsOptions {
                guild_ids: vec![GuildId::new(100), GuildId::new(999)],
                timeout: None,
            })
            .await
        })
    };
    settle().await;
    assert_eq!(sent(&mut w.sent).iter().filter(|p| p["op"] == 31).count(), 1);
    let events = w.feed(fixture("SOUNDBOARD_SOUNDS"));
    let (guild, sounds) = one(&events, |e| match e {
        Event::SoundboardSounds { guild, sounds } => Some((guild.cached().is_some(), sounds.len())),
        _ => None,
    });
    assert_eq!((guild, sounds), (true, 2));
    assert!(w.guild().soundboard_sounds.has(&SoundId::new(703)));
    assert!(w.shard.last_heartbeat_ack());
    assert_eq!(
        w.shard.request_soundboard_sounds_promise().len(),
        1,
        "guild 999 has not answered"
    );
    let events = w.dispatch(
        "SOUNDBOARD_SOUNDS",
        json!({ "guild_id": "999", "soundboard_sounds": [{ "sound_id": "4" }] }),
    );
    assert!(one(&events, |e| match e {
        Event::SoundboardSounds { guild, .. } => Some(guild.cached().is_none()),
        _ => None,
    }));
    let map = request.await.unwrap().unwrap();
    assert_eq!(map[&GuildId::new(100)].as_ref().map(Vec::len), Some(2));
    assert_eq!(map[&GuildId::new(999)].as_ref().map(Vec::len), Some(1));
}

// parity: dispatch:APPLICATION_COMMAND_PERMISSIONS_UPDATE, Shard.wsEvent:APPLICATION_COMMAND_PERMISSIONS_UPDATE-event
#[tokio::test]
async fn application_command_permissions_update() {
    let mut w = world();
    let events = w.feed(fixture("APPLICATION_COMMAND_PERMISSIONS_UPDATE"));
    let raw = one(&events, |e| match e {
        Event::ApplicationCommandPermissionsUpdate {
            guild_application_command_permissions,
        } => Some(guild_application_command_permissions.clone()),
        _ => None,
    });
    assert_eq!(raw, data("APPLICATION_COMMAND_PERMISSIONS_UPDATE"));
}

// parity: dispatch:default, Shard.wsEvent:unknown-event
#[tokio::test]
async fn unknown_events() {
    let mut w = world();
    let packet = fixture("default");
    let events = w.feed(packet.clone());
    let unknown = one(&events, |e| match e {
        Event::Unknown { packet, shard_id } => Some((packet.clone(), *shard_id)),
        _ => None,
    });
    assert_eq!(unknown.0.t.as_deref(), Some("BRAND_NEW_EVENT_2030"));
    assert_eq!(unknown.0.d, packet.get("d").cloned());
    assert_eq!(unknown.1, Some(0));
    assert_eq!(
        w.shard.status(),
        crate::gateway::ShardStatus::Disconnected,
        "the shard is not closed"
    );
    assert!(w.shard.ws().is_some());
}
