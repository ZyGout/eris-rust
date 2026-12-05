//! `GuildIntegration`: an integration of a guild (Twitch, YouTube, bot, subscription).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::client::Client;
use crate::constants::{GuildIntegrationExpireBehavior, GuildIntegrationType};
use crate::error::Result;
use crate::id::{GuildId, IntegrationId, RoleId};
use crate::structures::user::User;
use crate::types::application::IntegrationApplication;
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

/// The account of an integration (`GuildIntegration.account`): the Twitch or YouTube account, or
/// the bot application.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct IntegrationAccount {
    /// Id of the account.
    #[serde(default)]
    pub id: String,
    /// Name of the account.
    #[serde(default)]
    pub name: String,
}

structure! {
    /// An integration of a guild (Eris's `GuildIntegration`).
    pub struct GuildIntegration {
        /// The id.
        pub id: IntegrationId,
        /// The guild (Eris keeps the guild object).
        pub guild_id: GuildId,
        /// Name.
        pub name: Option<String>,
        /// Kind (`twitch`, `youtube`, `discord`, `guild_subscription`).
        pub kind: Option<GuildIntegrationType>,
        /// Role of the subscribers.
        pub role_id: Option<RoleId>,
        /// The user of the integration, added to the user cache.
        pub user: Option<Arc<User>>,
        /// The account.
        pub account: Option<IntegrationAccount>,
        /// Whether it is enabled.
        pub enabled: Option<bool>,
        /// Whether it is syncing.
        pub syncing: Option<bool>,
        /// What happens when a subscription expires.
        pub expire_behavior: Option<GuildIntegrationExpireBehavior>,
        /// Grace period before expiry, in days.
        pub expire_grace_period: Option<u64>,
        /// Whether emoticons are synced.
        pub enable_emoticons: Option<bool>,
        /// Number of subscribers.
        pub subscriber_count: Option<u64>,
        /// Last sync (ISO 8601, kept as sent).
        pub synced_at: Option<String>,
        /// Whether it was revoked.
        pub revoked: Option<bool>,
        /// The bot application.
        pub application: Option<IntegrationApplication>,
        /// OAuth2 scopes of the bot.
        pub scopes: Option<Vec<String>>,
    }
    client;
    seen;
}

/// The properties Eris assigns only when a payload has their key (`null` included); the first
/// four in its constructor only.
const SEEN: &[json::SeenKey] = &[
    ("account", "account", true),
    ("name", "name", true),
    ("roleID", "role_id", true),
    ("type", "type", true),
    ("application", "application", false),
    ("enabled", "enabled", false),
    ("expireBehavior", "expire_behavior", false),
    ("expireGracePeriod", "expire_grace_period", false),
    ("revoked", "revoked", false),
    ("subscriberCount", "subscriber_count", false),
    ("syncedAt", "synced_at", false),
    ("syncing", "syncing", false),
];

display_id!(GuildIntegration);

impl GuildIntegration {
    /// The guild, when cached (Eris's `guild` property).
    pub fn guild(&self) -> Option<std::sync::Arc<crate::structures::guild::Guild>> {
        self.client.get()?.guilds().get(&self.guild_id)
    }

    /// An integration of a guild from a payload.
    pub fn new(data: &Value, guild_id: GuildId, client: &Client) -> Self {
        let mut i = Self {
            id: json::id(data, "id").unwrap_or_default(),
            guild_id,
            name: json::string(data, "name"),
            kind: json::string(data, "type").map(GuildIntegrationType::from),
            role_id: json::id(data, "role_id"),
            user: json::non_null(data, "user")
                .filter(|u| json::is_truthy(u))
                .and_then(|u| client.users().add_raw(u, client, false).ok()),
            account: json::typed(data, "account"),
            enabled: None,
            syncing: None,
            expire_behavior: None,
            expire_grace_period: None,
            enable_emoticons: None,
            subscriber_count: None,
            synced_at: None,
            revoked: None,
            application: None,
            scopes: None,
            client: client.handle(),
            seen: json::Seen::default(),
        };
        i.seen.note_table(data, SEEN, true);
        i.update(data);
        i
    }

    /// Applies a partial payload: each field changes only when present (Eris also resets
    /// `enabled` when absent and stores `enable_emoticons` only when true).
    pub fn update(&mut self, data: &Value) {
        self.seen.note_table(data, SEEN, false);
        if json::has(data, "enabled") {
            self.enabled = data.get("enabled").and_then(Value::as_bool);
        }
        if json::has(data, "syncing") {
            self.syncing = data.get("syncing").and_then(Value::as_bool);
        }
        if json::has(data, "expire_behavior") {
            self.expire_behavior = json::uint(data, "expire_behavior").map(GuildIntegrationExpireBehavior::from_value);
        }
        if json::has(data, "expire_grace_period") {
            self.expire_grace_period = json::uint(data, "expire_grace_period");
        }
        if json::has(data, "enable_emoticons") {
            self.enable_emoticons = data.get("enable_emoticons").and_then(Value::as_bool);
        }
        if json::has(data, "subscriber_count") {
            self.subscriber_count = json::uint(data, "subscriber_count");
        }
        if json::has(data, "synced_at") {
            self.synced_at = json::string(data, "synced_at");
        }
        if json::has(data, "revoked") {
            self.revoked = data.get("revoked").and_then(Value::as_bool);
        }
        if json::has(data, "application") {
            self.application = json::typed::<IntegrationApplication>(data, "application").map(|mut a| {
                a.raw = data.get("application").cloned();
                a
            });
        }
        if json::has(data, "scopes") {
            self.scopes = json::typed(data, "scopes");
        }
    }
}

impl ToJson for GuildIntegration {
    fn to_json(&self) -> Value {
        let r = |key| self.seen.has_json(SEEN, key);
        // Eris keeps the application object as received.
        let application = self.application.as_ref().map(|a| {
            a.raw
                .clone()
                .unwrap_or_else(|| serde_json::to_value(a).unwrap_or(Value::Null))
        });
        JsonOut::with_id(self.id.get())
            .seen("account", self.account.as_ref(), r("account"))
            .seen("application", application.as_ref(), r("application"))
            .seen("enabled", self.enabled.as_ref(), r("enabled"))
            .opt("enableEmoticons", self.enable_emoticons.as_ref())
            .seen("expireBehavior", self.expire_behavior.as_ref(), r("expireBehavior"))
            .seen(
                "expireGracePeriod",
                self.expire_grace_period.as_ref(),
                r("expireGracePeriod"),
            )
            .seen("name", self.name.as_ref(), r("name"))
            .seen("revoked", self.revoked.as_ref(), r("revoked"))
            .seen("roleID", self.role_id.as_ref(), r("roleID"))
            .seen("subscriberCount", self.subscriber_count.as_ref(), r("subscriberCount"))
            .seen("syncedAt", self.synced_at.as_ref(), r("syncedAt"))
            .seen("syncing", self.syncing.as_ref(), r("syncing"))
            .seen("type", self.kind.as_ref(), r("type"))
            .opt("user", self.user.as_ref().map(|u| u.to_json()).as_ref())
            .build()
    }
}

impl Cached for GuildIntegration {
    type Key = IntegrationId;
    const NAME: &'static str = "GuildIntegration";
    fn key(&self) -> IntegrationId {
        self.id
    }
}

impl FromPayload for GuildIntegration {
    type Ctx<'a> = (&'a Client, GuildId);
    fn key_of(data: &Value) -> Option<IntegrationId> {
        json::id(data, "id")
    }
    fn build(data: &Value, (client, guild): Self::Ctx<'_>) -> Result<Self> {
        Ok(Self::new(data, guild, client))
    }
    fn apply(&mut self, data: &Value, _: Self::Ctx<'_>) {
        self.update(data);
    }
}
