//! Role data: colors and tags.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::id::{ApplicationId, IntegrationId, SkuId};
use crate::util::json;

/// The gradient colors of a role (`RoleColors`), converted by Eris from `colors`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct RoleColors {
    /// First color.
    #[serde(rename = "primaryColor")]
    pub primary_color: u64,
    /// Second color, for gradients.
    #[serde(rename = "secondaryColor")]
    pub secondary_color: Option<u64>,
    /// Third color, for holographic roles.
    #[serde(rename = "tertiaryColor")]
    pub tertiary_color: Option<u64>,
}

impl RoleColors {
    /// Reads Discord's `colors` object.
    pub(crate) fn from_payload(data: &Value) -> Self {
        Self {
            primary_color: json::uint(data, "primary_color").unwrap_or(0),
            secondary_color: json::uint(data, "secondary_color"),
            tertiary_color: json::uint(data, "tertiary_color"),
        }
    }
}

/// The tags of a role, as Discord sends them (`RoleTags`). Discord sends the boolean tags as
/// `null` when they are true and leaves them out otherwise; the port reads each present one as

/// A boolean tag: Discord sends a true tag as `null` (the key's presence is the value).
fn present_tag<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Option::<bool>::deserialize(d)?.unwrap_or(true))
}

/// `true`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RoleTags {
    /// The bot of a bot role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<ApplicationId>,
    /// The integration of an integration role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration_id: Option<IntegrationId>,
    /// Whether this is the booster role.
    #[serde(
        default,
        deserialize_with = "present_tag",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub premium_subscriber: bool,
    /// The subscription listing of a subscription role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription_listing_id: Option<SkuId>,
    /// Whether the role can be purchased.
    #[serde(
        default,
        deserialize_with = "present_tag",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub available_for_purchase: bool,
    /// Whether the role is a linked role.
    #[serde(
        default,
        deserialize_with = "present_tag",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub guild_connections: bool,
    /// The other tags Discord sends, kept as received (Eris keeps the whole object).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

impl RoleTags {
    /// Reads Discord's `tags` object: a present boolean tag (`null` or `true`) is true.
    pub(crate) fn from_payload(data: &Value) -> Self {
        let flag = |key: &str| data.get(key).is_some_and(|v| v.is_null() || v.as_bool() == Some(true));
        Self {
            bot_id: json::id(data, "bot_id"),
            integration_id: json::id(data, "integration_id"),
            premium_subscriber: flag("premium_subscriber"),
            subscription_listing_id: json::id(data, "subscription_listing_id"),
            available_for_purchase: flag("available_for_purchase"),
            guild_connections: flag("guild_connections"),
            extra: data
                .as_object()
                .map(|o| {
                    o.iter()
                        .filter(|(k, _)| {
                            ![
                                "bot_id",
                                "integration_id",
                                "premium_subscriber",
                                "subscription_listing_id",
                                "available_for_purchase",
                                "guild_connections",
                            ]
                            .contains(&k.as_str())
                        })
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}
