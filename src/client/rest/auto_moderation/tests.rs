//! Tests of the auto moderation methods against a mock server.

use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;
use crate::constants::{AutoModerationActionType, AutoModerationKeywordPresetType};
use crate::types::auto_moderation::AutoModerationActionMetadata;

fn rule(id: u64) -> Value {
    json!({ "id": id.to_string(), "guild_id": "1", "creator_id": "2", "name": "r", "event_type": 1, "trigger_type": 1, "enabled": true,
            "trigger_metadata": { "keyword_filter": ["bad"] }, "actions": [{ "type": 1, "metadata": {} }], "exempt_roles": [], "exempt_channels": [] })
}

fn actions() -> Vec<AutoModerationAction> {
    vec![
        AutoModerationAction {
            kind: AutoModerationActionType::from_value(1),
            metadata: Some(AutoModerationActionMetadata {
                custom_message: Some("no".into()),
                ..Default::default()
            }),
        },
        AutoModerationAction {
            kind: AutoModerationActionType::from_value(2),
            metadata: Some(AutoModerationActionMetadata {
                channel_id: Some(ChannelId::new(10)),
                ..Default::default()
            }),
        },
        AutoModerationAction {
            kind: AutoModerationActionType::from_value(3),
            metadata: Some(AutoModerationActionMetadata {
                duration_seconds: Some(60),
                ..Default::default()
            }),
        },
        AutoModerationAction {
            kind: AutoModerationActionType::from_value(4),
            metadata: None,
        },
    ]
}

// parity: Client._formatAutoModerationRule:fields, Client._formatAutoModerationRule:reason, Client._formatAutoModerationRule:actions, Client._formatAutoModerationRule:trigger-metadata, Client._formatAutoModerationRule:missing-objects, Client.createAutoModerationRule:request, Client.createAutoModerationRule:body, Client.createAutoModerationRule:response, Client.createAutoModerationRule:endpoint, endpoint:AUTO_MODERATION_RULES
#[tokio::test]
async fn create_rule() {
    let (server, c) = mock().await;
    server.respond_json(rule(5));
    let options = AutoModerationCreateOptions {
        actions: actions(),
        enabled: Some(true),
        event_type: AutoModerationEventType::from_value(1),
        exempt_channels: Some(vec![ChannelId::new(11)]),
        exempt_roles: Some(vec![RoleId::new(3)]),
        name: "r".into(),
        reason: Some("safety".into()),
        trigger_metadata: Some(AutoModerationTriggerMetadata {
            keyword_filter: Some(vec!["bad".into()]),
            regex_patterns: Some(vec!["b.d".into()]),
            presets: Some(vec![AutoModerationKeywordPresetType::from_value(1)]),
            allow_list: Some(vec!["ok".into()]),
            mention_total_limit: Some(5),
            mention_raid_protection_enabled: Some(true),
        }),
        trigger_type: AutoModerationTriggerType::from_value(1),
    };
    let created = c.create_auto_moderation_rule(GuildId::new(1), options).await.unwrap();
    assert_eq!(created.id, AutoModerationRuleId::new(5));
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("POST", "/api/v10/guilds/1/auto-moderation/rules", Some("safety"))
    );
    assert_eq!(
        r.json(),
        json!({
            "actions": [
                { "type": 1, "metadata": { "custom_message": "no" } },
                { "type": 2, "metadata": { "channel_id": "10" } },
                { "type": 3, "metadata": { "duration_seconds": 60 } },
                { "type": 4 }
            ],
            "enabled": true, "event_type": 1, "exempt_channels": ["11"], "exempt_roles": ["3"], "name": "r",
            "trigger_metadata": { "allow_list": ["ok"], "keyword_filter": ["bad"], "mention_raid_protection_enabled": true, "mention_total_limit": 5, "presets": [1], "regex_patterns": ["b.d"] },
            "trigger_type": 1
        })
    );
}

// parity: Client.editAutoModerationRule:body, Client.editAutoModerationRule:response, Client.editAutoModerationRule:endpoint, endpoint:AUTO_MODERATION_RULE, Client.deleteAutoModerationRule:reason, Client.deleteAutoModerationRule:endpoint, Client.getAutoModerationRule:response, Client.getAutoModerationRule:endpoint, Client.getAutoModerationRules:response, Client.getAutoModerationRules:endpoint
#[tokio::test]
async fn edit_fetch_and_delete_rules() {
    let (server, c) = mock().await;
    server.respond_json(rule(5));
    server.respond_json(rule(5));
    server.respond_json(json!([rule(5), rule(6)]));
    let options = AutoModerationEditOptions {
        enabled: Some(false),
        name: Some("off".into()),
        reason: Some("pause".into()),
        ..Default::default()
    };
    c.edit_auto_moderation_rule(GuildId::new(1), AutoModerationRuleId::new(5), options)
        .await
        .unwrap();
    assert_eq!(
        c.get_auto_moderation_rule(GuildId::new(1), AutoModerationRuleId::new(5))
            .await
            .unwrap()
            .name
            .as_deref(),
        Some("r")
    );
    assert_eq!(c.get_auto_moderation_rules(GuildId::new(1)).await.unwrap().len(), 2);
    c.delete_auto_moderation_rule(GuildId::new(1), AutoModerationRuleId::new(5), Some("gone"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("PATCH", "/api/v10/guilds/1/auto-moderation/rules/5", Some("pause"))
    );
    assert_eq!(
        r[0].json(),
        json!({ "enabled": false, "name": "off" }),
        "missing objects stay missing"
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("GET", "/api/v10/guilds/1/auto-moderation/rules/5")
    );
    assert_eq!(r[2].path, "/api/v10/guilds/1/auto-moderation/rules");
    assert_eq!(
        (
            r[3].method.as_str(),
            r[3].path.as_str(),
            r[3].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/guilds/1/auto-moderation/rules/5?", Some("gone"))
    );
}
