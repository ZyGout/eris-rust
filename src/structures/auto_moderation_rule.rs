//! `AutoModerationRule`: an auto moderation rule of a guild.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::constants::{AutoModerationEventType, AutoModerationTriggerType};
use crate::error::Result;
use crate::id::{AutoModerationRuleId, ChannelId, GuildId, RoleId, UserId};
use crate::structures::user::User;
use crate::types::auto_moderation::{AutoModerationAction, AutoModerationTriggerMetadata};
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// An auto moderation rule (Eris's `AutoModerationRule`).
    pub struct AutoModerationRule {
        /// The id.
        pub id: AutoModerationRuleId,
        /// The guild (Eris keeps the guild object).
        pub guild_id: GuildId,
        /// The user who created the rule (Eris keeps the cached user or `{ id }`).
        pub creator_id: UserId,
        /// What triggers the rule (set at creation, it cannot change).
        pub trigger_type: AutoModerationTriggerType,
        /// Name.
        pub name: Option<String>,
        /// When the rule is checked.
        pub event_type: Option<AutoModerationEventType>,
        /// Settings of the trigger.
        pub trigger_metadata: Option<AutoModerationTriggerMetadata>,
        /// What the rule does.
        pub actions: Option<Vec<AutoModerationAction>>,
        /// Whether the rule is enabled.
        pub enabled: Option<bool>,
        /// Roles the rule does not apply to.
        pub exempt_roles: Option<Vec<RoleId>>,
        /// Channels the rule does not apply to.
        pub exempt_channels: Option<Vec<ChannelId>>,
    }
    client;
}

display_id!(AutoModerationRule);

impl AutoModerationRule {
    /// A rule from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut rule = Self {
            id: json::id(data, "id").unwrap_or_default(),
            guild_id: json::id(data, "guild_id").unwrap_or_default(),
            creator_id: json::id(data, "creator_id").unwrap_or_default(),
            trigger_type: AutoModerationTriggerType::from_value(json::uint(data, "trigger_type").unwrap_or(0)),
            name: None,
            event_type: None,
            trigger_metadata: None,
            actions: None,
            enabled: None,
            exempt_roles: None,
            exempt_channels: None,
            client: client.handle(),
        };
        rule.update(data);
        rule
    }

    /// Applies a partial payload; trigger metadata and action metadata take Eris's key names.
    pub fn update(&mut self, data: &Value) {
        if json::has(data, "name") {
            self.name = json::string(data, "name");
        }
        if json::has(data, "event_type") {
            self.event_type = json::uint(data, "event_type").map(AutoModerationEventType::from_value);
        }
        if let Some(meta) = data.get("trigger_metadata") {
            self.trigger_metadata = Some(AutoModerationTriggerMetadata::from_payload(meta));
        }
        if let Some(actions) = data.get("actions").and_then(Value::as_array) {
            self.actions = Some(actions.iter().map(AutoModerationAction::from_payload).collect());
        }
        if json::has(data, "enabled") {
            self.enabled = data.get("enabled").and_then(Value::as_bool);
        }
        if json::has(data, "exempt_roles") {
            self.exempt_roles = json::typed(data, "exempt_roles");
        }
        if json::has(data, "exempt_channels") {
            self.exempt_channels = json::typed(data, "exempt_channels");
        }
    }

    /// The guild, when cached (Eris's `guild` property).
    pub fn guild(&self) -> Option<Arc<crate::structures::guild::Guild>> {
        self.client.get()?.guilds().get(&self.guild_id)
    }

    /// The creator, when cached.
    pub fn creator(&self) -> Option<Arc<User>> {
        self.client.get()?.users().get(&self.creator_id)
    }
}

impl ToJson for AutoModerationRule {
    fn to_json(&self) -> Value {
        let creator = self
            .creator()
            .map_or_else(|| serde_json::json!({ "id": self.creator_id }), |u| u.to_json());
        JsonOut::with_id(self.id.get())
            .opt("actions", self.actions.as_ref())
            .put_json("creator", creator)
            .opt("enabled", self.enabled.as_ref())
            .opt("eventType", self.event_type.as_ref())
            .opt("exemptChannels", self.exempt_channels.as_ref())
            .opt("exemptRoles", self.exempt_roles.as_ref())
            .opt("name", self.name.as_ref())
            .opt("triggerMetadata", self.trigger_metadata.as_ref())
            .put("triggerType", &self.trigger_type)
            .build()
    }
}

impl Cached for AutoModerationRule {
    type Key = AutoModerationRuleId;
    const NAME: &'static str = "AutoModerationRule";
    fn key(&self) -> AutoModerationRuleId {
        self.id
    }
}

impl FromPayload for AutoModerationRule {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<AutoModerationRuleId> {
        json::id(data, "id")
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, _: &Client) {
        self.update(data);
    }
}
