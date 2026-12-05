//! User data: avatar decorations, collectibles, primary guild.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::id::{GuildId, SkuId, UserId};

/// The avatar decoration of a user, as Discord sends it (`AvatarDecorationData`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AvatarDecorationData {
    /// Hash of the decoration image.
    #[serde(default, deserialize_with = "crate::util::serde::null_as_default")]
    pub asset: String,
    /// SKU of the decoration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sku_id: Option<SkuId>,
    /// The other keys Discord sends (such as `expires_at`), kept as received like Eris keeps the
    /// whole object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The collectibles of a user, as Discord sends them (`UserCollectibles`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UserCollectibles {
    /// The nameplate shown in the member list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nameplate: Option<UserCollectiblesNameplate>,
    /// The other collectibles Discord sends, kept as received like Eris keeps the whole object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A nameplate collectible (`UserCollectiblesNameplate`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UserCollectiblesNameplate {
    /// Path of the nameplate assets (the file name is appended to it).
    #[serde(default, deserialize_with = "crate::util::serde::null_as_default")]
    pub asset: String,
    /// Label (accessibility text).
    #[serde(default, deserialize_with = "crate::util::serde::null_as_default")]
    pub label: String,
    /// Background color palette.
    #[serde(default, deserialize_with = "crate::util::serde::null_as_default")]
    pub palette: String,
    /// SKU of the nameplate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sku_id: Option<SkuId>,
    /// The other keys Discord sends (such as `expires_at`), kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The guild tag a user shows (`PrimaryGuild`), converted by Eris from `primary_guild`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct PrimaryGuild {
    /// Hash of the tag badge.
    pub badge: Option<String>,
    /// Whether the user shows the tag.
    #[serde(rename = "identityEnabled")]
    pub identity_enabled: Option<bool>,
    /// The guild of the tag.
    #[serde(rename = "identityGuildID")]
    pub identity_guild_id: Option<GuildId>,
    /// Text of the tag.
    pub tag: Option<String>,
}

impl PrimaryGuild {
    /// Reads Discord's `primary_guild` object (or Eris's camelCase form of it).
    pub(crate) fn from_payload(data: &serde_json::Value) -> Self {
        use crate::util::json;
        Self {
            badge: json::string(data, "badge"),
            identity_enabled: data
                .get("identity_enabled")
                .or_else(|| data.get("identityEnabled"))
                .and_then(serde_json::Value::as_bool),
            identity_guild_id: json::id(data, "identity_guild_id").or_else(|| json::id(data, "identityGuildID")),
            tag: json::string(data, "tag"),
        }
    }
}

/// A user object as Discord sends it inside other objects (`PartialUser`): emoji authors, clip
/// participants, application owners and bots, team members. Eris's camelCase keys are read too.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PartialUser {
    /// Banner color.
    #[serde(default, alias = "accentColor", skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<u64>,
    /// Avatar hash.
    #[serde(default)]
    pub avatar: Option<String>,
    /// Avatar decoration.
    #[serde(default, alias = "avatarDecorationData", skip_serializing_if = "Option::is_none")]
    pub avatar_decoration_data: Option<AvatarDecorationData>,
    /// Banner hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    /// Collectibles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collectibles: Option<UserCollectibles>,
    /// Discriminator (`"0"` for migrated users).
    #[serde(default)]
    pub discriminator: String,
    /// Id.
    pub id: UserId,
    /// The guild tag the user shows.
    #[serde(
        default,
        alias = "primaryGuild",
        deserialize_with = "primary_guild",
        serialize_with = "primary_guild_out",
        skip_serializing_if = "Option::is_none"
    )]
    pub primary_guild: Option<PrimaryGuild>,
    /// Name.
    #[serde(default)]
    pub username: String,
    /// The other fields of the user object (display name, flags, bot...), kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A user object as Discord sends it keeps Discord's keys (Eris keeps these objects as received);
/// only a `User`'s own `primaryGuild` has Eris's camelCase form.
fn primary_guild_out<S: serde::Serializer>(guild: &Option<PrimaryGuild>, s: S) -> Result<S::Ok, S::Error> {
    guild
        .as_ref()
        .map(|g| {
            serde_json::json!({
                "identity_guild_id": g.identity_guild_id,
                "identity_enabled": g.identity_enabled,
                "tag": g.tag,
                "badge": g.badge,
            })
        })
        .serialize(s)
}

fn primary_guild<'de, D: Deserializer<'de>>(d: D) -> Result<Option<PrimaryGuild>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(value.filter(|v| !v.is_null()).map(|v| PrimaryGuild::from_payload(&v)))
}
