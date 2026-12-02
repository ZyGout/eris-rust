//! Webhooks, as Discord sends them (`Webhook`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constants::WebhookType;
use crate::id::{ApplicationId, ChannelId, GuildId, WebhookId};
use crate::types::user::PartialUser;

/// A webhook (`Webhook`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Webhook {
    /// The application of an application webhook.
    #[serde(default)]
    pub application_id: Option<ApplicationId>,
    /// Default avatar hash.
    #[serde(default)]
    pub avatar: Option<String>,
    /// The channel it posts to.
    #[serde(default)]
    pub channel_id: Option<ChannelId>,
    /// The guild it posts to.
    #[serde(default)]
    pub guild_id: Option<GuildId>,
    /// Id.
    pub id: WebhookId,
    /// Default name.
    #[serde(default)]
    pub name: Option<String>,
    /// The followed channel of a channel follower webhook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_channel: Option<WebhookSourceChannel>,
    /// The guild of the followed channel of a channel follower webhook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_guild: Option<WebhookSourceGuild>,
    /// Secure token of an incoming webhook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Type.
    #[serde(rename = "type")]
    pub kind: WebhookType,
    /// URL of an incoming webhook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The creator, when the bot can see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<PartialUser>,
    /// Fields this version does not know, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The followed channel of a channel follower webhook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookSourceChannel {
    /// Id.
    pub id: ChannelId,
    /// Name.
    #[serde(default)]
    pub name: String,
}

/// The guild of the followed channel of a channel follower webhook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookSourceGuild {
    /// Icon hash.
    #[serde(default)]
    pub icon: Option<String>,
    /// Id.
    pub id: GuildId,
    /// Name.
    #[serde(default)]
    pub name: String,
}
