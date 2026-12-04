//! Auto moderation rules.

use serde_json::{Map, Value, json};

use crate::client::Client;
use crate::constants::{AutoModerationEventType, AutoModerationTriggerType};
use crate::error::Result;
use crate::id::{AutoModerationRuleId, ChannelId, GuildId, RoleId};
use crate::rest::endpoints;
use crate::structures::auto_moderation_rule::AutoModerationRule;
use crate::types::auto_moderation::{AutoModerationAction, AutoModerationTriggerMetadata};
use crate::util::json::JsonOut;

use super::items;

/// Options of [`Client::create_auto_moderation_rule`] (`AutoModerationCreateOptions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoModerationCreateOptions {
    /// What the rule does.
    pub actions: Vec<AutoModerationAction>,
    /// Whether the rule is enabled.
    pub enabled: Option<bool>,
    /// When the rule is checked.
    pub event_type: AutoModerationEventType,
    /// Channels the rule does not apply to.
    pub exempt_channels: Option<Vec<ChannelId>>,
    /// Roles the rule does not apply to.
    pub exempt_roles: Option<Vec<RoleId>>,
    /// Name.
    pub name: String,
    /// Audit log reason.
    pub reason: Option<String>,
    /// Settings of the trigger.
    pub trigger_metadata: Option<AutoModerationTriggerMetadata>,
    /// What triggers the rule.
    pub trigger_type: AutoModerationTriggerType,
}

/// The create options (`CreateAutoModerationRuleOptions`).
pub type CreateAutoModerationRuleOptions = AutoModerationCreateOptions;

/// Options of [`Client::edit_auto_moderation_rule`] (`AutoModerationEditOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AutoModerationEditOptions {
    /// What the rule does.
    pub actions: Option<Vec<AutoModerationAction>>,
    /// Whether the rule is enabled.
    pub enabled: Option<bool>,
    /// When the rule is checked.
    pub event_type: Option<AutoModerationEventType>,
    /// Channels the rule does not apply to.
    pub exempt_channels: Option<Vec<ChannelId>>,
    /// Roles the rule does not apply to.
    pub exempt_roles: Option<Vec<RoleId>>,
    /// Name.
    pub name: Option<String>,
    /// Audit log reason.
    pub reason: Option<String>,
    /// Settings of the trigger.
    pub trigger_metadata: Option<AutoModerationTriggerMetadata>,
    /// What triggers the rule. Eris documents and sends it on edit too; Discord only accepts a
    /// trigger type when the rule is created.
    pub trigger_type: Option<AutoModerationTriggerType>,
}

/// The edit options (`EditAutoModerationRuleOptions`).
pub type EditAutoModerationRuleOptions = AutoModerationEditOptions;

/// An action with Discord's keys.
fn format_action(action: &AutoModerationAction) -> Value {
    let mut out = Map::new();
    out.insert("type".to_string(), json!(action.kind));
    if let Some(m) = &action.metadata {
        let metadata = JsonOut::new()
            .opt("channel_id", m.channel_id.as_ref())
            .opt("custom_message", m.custom_message.as_ref())
            .opt("duration_seconds", m.duration_seconds.as_ref())
            .build();
        out.insert("metadata".to_string(), metadata);
    }
    Value::Object(out)
}

/// Trigger metadata with Discord's keys.
fn format_trigger_metadata(m: &AutoModerationTriggerMetadata) -> Value {
    JsonOut::new()
        .opt("allow_list", m.allow_list.as_ref())
        .opt("keyword_filter", m.keyword_filter.as_ref())
        .opt(
            "mention_raid_protection_enabled",
            m.mention_raid_protection_enabled.as_ref(),
        )
        .opt("mention_total_limit", m.mention_total_limit.as_ref())
        .opt("presets", m.presets.as_ref())
        .opt("regex_patterns", m.regex_patterns.as_ref())
        .build()
}

/// The fields of a rule with Discord's keys (Eris's `_formatAutoModerationRule`); the reason goes
/// to the audit log header.
pub(crate) fn format_auto_moderation_rule(rule: &AutoModerationEditOptions) -> Value {
    let actions: Option<Vec<Value>> = rule
        .actions
        .as_ref()
        .map(|list| list.iter().map(format_action).collect());
    JsonOut::new()
        .opt("actions", actions.as_ref())
        .opt("enabled", rule.enabled.as_ref())
        .opt("event_type", rule.event_type.as_ref())
        .opt("exempt_channels", rule.exempt_channels.as_ref())
        .opt("exempt_roles", rule.exempt_roles.as_ref())
        .opt("name", rule.name.as_ref())
        .opt(
            "trigger_metadata",
            rule.trigger_metadata.as_ref().map(format_trigger_metadata).as_ref(),
        )
        .opt("trigger_type", rule.trigger_type.as_ref())
        .build()
}

impl From<AutoModerationCreateOptions> for AutoModerationEditOptions {
    /// The create options as edit options.
    fn from(rule: AutoModerationCreateOptions) -> Self {
        Self {
            actions: Some(rule.actions),
            enabled: rule.enabled,
            event_type: Some(rule.event_type),
            exempt_channels: rule.exempt_channels,
            exempt_roles: rule.exempt_roles,
            name: Some(rule.name),
            reason: rule.reason,
            trigger_metadata: rule.trigger_metadata,
            trigger_type: Some(rule.trigger_type),
        }
    }
}

impl Client {
    /// Creates an auto moderation rule (Eris's `createAutoModerationRule`).
    pub async fn create_auto_moderation_rule(
        &self,
        guild_id: GuildId,
        rule: AutoModerationCreateOptions,
    ) -> Result<AutoModerationRule> {
        let rule = AutoModerationEditOptions::from(rule);
        let body = format_auto_moderation_rule(&rule);
        let answer = self
            .call("POST", endpoints::auto_moderation_rules(guild_id))
            .body(body)
            .reason(rule.reason.as_deref())
            .send()
            .await?;
        Ok(AutoModerationRule::new(&answer, self))
    }

    /// Edits an auto moderation rule (Eris's `editAutoModerationRule`).
    pub async fn edit_auto_moderation_rule(
        &self,
        guild_id: GuildId,
        rule_id: AutoModerationRuleId,
        options: AutoModerationEditOptions,
    ) -> Result<AutoModerationRule> {
        let body = format_auto_moderation_rule(&options);
        let answer = self
            .call("PATCH", endpoints::auto_moderation_rule(guild_id, rule_id))
            .body(body)
            .reason(options.reason.as_deref())
            .send()
            .await?;
        Ok(AutoModerationRule::new(&answer, self))
    }

    /// Deletes an auto moderation rule (Eris's `deleteAutoModerationRule`).
    pub async fn delete_auto_moderation_rule(
        &self,
        guild_id: GuildId,
        rule_id: AutoModerationRuleId,
        reason: Option<&str>,
    ) -> Result<()> {
        self.call("DELETE", endpoints::auto_moderation_rule(guild_id, rule_id))
            .reason(reason)
            .done()
            .await
    }

    /// Fetches an auto moderation rule (Eris's `getAutoModerationRule`).
    pub async fn get_auto_moderation_rule(
        &self,
        guild_id: GuildId,
        rule_id: AutoModerationRuleId,
    ) -> Result<AutoModerationRule> {
        let answer = self
            .call("GET", endpoints::auto_moderation_rule(guild_id, rule_id))
            .send()
            .await?;
        Ok(AutoModerationRule::new(&answer, self))
    }

    /// Lists the auto moderation rules of a guild (Eris's `getAutoModerationRules`).
    pub async fn get_auto_moderation_rules(&self, guild_id: GuildId) -> Result<Vec<AutoModerationRule>> {
        let answer = self
            .call("GET", endpoints::auto_moderation_rules(guild_id))
            .send()
            .await?;
        Ok(items(&answer).map(|r| AutoModerationRule::new(r, self)).collect())
    }
}

#[cfg(test)]
mod tests;
