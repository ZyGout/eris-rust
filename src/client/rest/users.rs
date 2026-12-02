//! Users: the bot's user, users over REST, connections, role connections, leaving guilds, and the
//! gateway URLs.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::client::Client;
use crate::constants::RoleConnectionMetadataType;
use crate::error::{Error, Result};
use crate::id::{ApplicationId, GuildId, UserId};
use crate::rest::endpoints;
use crate::structures::extended_user::ExtendedUser;
use crate::structures::user::User;
use crate::util::json::{self, JsonOut};

use super::{items, read};

/// Options of [`Client::edit_self`] (`EditSelfOptions`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditSelfOptions {
    /// Avatar, as a base64 data URI.
    pub avatar: Option<Option<String>>,
    /// Banner, as a base64 data URI.
    pub banner: Option<Option<String>>,
    /// Name.
    pub username: Option<String>,
}

/// A connection of the current user (`UserConnection`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UserConnection {
    /// Whether friend sync is on.
    #[serde(rename = "friendSync")]
    pub friend_sync: Option<bool>,
    /// The id of the account.
    pub id: Option<String>,
    /// Server integrations (raw).
    pub integrations: Option<Vec<Value>>,
    /// The name of the account.
    pub name: Option<String>,
    /// Whether the connection is revoked.
    pub revoked: Option<bool>,
    /// Whether activities from it are shown.
    #[serde(rename = "showActivity")]
    pub show_activity: Option<bool>,
    /// Whether it has a two-way link.
    #[serde(rename = "twoWayLink")]
    pub two_way_link: Option<bool>,
    /// The service (`twitch`, `github`...).
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// Whether it is verified.
    pub verified: Option<bool>,
    /// Who can see it.
    pub visibility: Option<u64>,
}

/// A role connection of the current user (`RoleConnection`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct RoleConnection {
    /// The metadata values.
    pub metadata: Option<BTreeMap<String, String>>,
    /// The platform name.
    #[serde(rename = "platformName")]
    pub platform_name: Option<String>,
    /// The user's name on the platform.
    #[serde(rename = "platformUsername")]
    pub platform_username: Option<String>,
}

/// Options of [`Client::edit_self_role_connection`] (`RoleConnectionOptions`). `Some(None)` sends
/// `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoleConnectionOptions {
    /// The metadata values (strings or numbers).
    pub metadata: Option<Option<Map<String, Value>>>,
    /// The platform name.
    pub platform_name: Option<Option<String>>,
    /// The user's name on the platform.
    pub platform_username: Option<Option<String>>,
}

/// A role connection metadata record of the application (`ApplicationRoleConnectionMetadata`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplicationRoleConnectionMetadata {
    /// Description.
    pub description: String,
    /// Descriptions by locale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_localizations: Option<BTreeMap<String, String>>,
    /// Key: 1 to 50 characters of `a-z`, `0-9` or `_`.
    pub key: String,
    /// Name.
    pub name: String,
    /// Names by locale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_localizations: Option<BTreeMap<String, String>>,
    /// How the value compares to the guild's requirement.
    #[serde(rename = "type")]
    pub kind: RoleConnectionMetadataType,
}

/// The gateway URL (the answer of [`Client::get_gateway`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewayInfo {
    /// The URL.
    pub url: String,
}

/// The session start limits of a bot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStartLimit {
    /// How many sessions can start at the same time.
    pub max_concurrency: u64,
    /// Sessions left.
    pub remaining: u64,
    /// Milliseconds before the limit resets.
    pub reset_after: u64,
    /// Sessions allowed.
    pub total: u64,
}

/// The bot gateway information (the answer of [`Client::get_bot_gateway`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotGateway {
    /// The session start limits.
    pub session_start_limit: SessionStartLimit,
    /// The recommended shard count.
    pub shards: u64,
    /// The URL.
    pub url: String,
}

/// A role connection with Eris's keys (Eris's `_formatRoleConnection`).
pub(crate) fn format_role_connection(connection: &Value) -> RoleConnection {
    RoleConnection {
        metadata: json::typed(connection, "metadata"),
        platform_name: json::string(connection, "platform_name"),
        platform_username: json::string(connection, "platform_username"),
    }
}

fn valid_role_connection_key(key: &str) -> bool {
    (1..=50).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl Client {
    /// Fetches the bot's user (Eris's `getSelf`).
    pub async fn get_self(&self) -> Result<ExtendedUser> {
        let answer = self.call("GET", endpoints::user("@me")).send().await?;
        Ok(ExtendedUser::new(&answer, self))
    }

    /// Edits the bot's user (Eris's `editSelf`).
    pub async fn edit_self(&self, options: EditSelfOptions) -> Result<ExtendedUser> {
        let body = JsonOut::new()
            .opt("username", options.username.as_ref())
            .nullable("avatar", &options.avatar)
            .nullable("banner", &options.banner)
            .build();
        let answer = self.call("PATCH", endpoints::user("@me")).body(body).send().await?;
        Ok(ExtendedUser::new(&answer, self))
    }

    /// Fetches a user over REST, in REST mode only (Eris's `getRESTUser`); the user is not
    /// cached.
    pub async fn get_rest_user(&self, user_id: UserId) -> Result<User> {
        self.require_rest_mode()?;
        let answer = self.call("GET", endpoints::user(user_id)).send().await?;
        Ok(User::new(&answer, self))
    }

    /// Lists the connections of the current user (Eris's `getSelfConnections`).
    pub async fn get_self_connections(&self) -> Result<Vec<UserConnection>> {
        let answer = self.call("GET", endpoints::user_connections("@me")).send().await?;
        Ok(items(&answer)
            .map(|c| UserConnection {
                friend_sync: c.get("friend_sync").and_then(Value::as_bool),
                id: json::string(c, "id"),
                integrations: json::typed(c, "integrations"),
                name: json::string(c, "name"),
                revoked: c.get("revoked").and_then(Value::as_bool),
                show_activity: c.get("show_activity").and_then(Value::as_bool),
                two_way_link: c.get("two_way_link").and_then(Value::as_bool),
                kind: json::string(c, "type"),
                verified: c.get("verified").and_then(Value::as_bool),
                visibility: json::uint(c, "visibility"),
            })
            .collect())
    }

    /// Fetches the current user's role connection for an application (Eris's
    /// `getSelfRoleConnection`).
    pub async fn get_self_role_connection(&self, application_id: ApplicationId) -> Result<RoleConnection> {
        let answer = self
            .call(
                "GET",
                endpoints::user_application_role_connection("@me", application_id),
            )
            .send()
            .await?;
        Ok(format_role_connection(&answer))
    }

    /// Changes the current user's role connection for an application (Eris's
    /// `editSelfRoleConnection`).
    pub async fn edit_self_role_connection(
        &self,
        application_id: ApplicationId,
        options: RoleConnectionOptions,
    ) -> Result<RoleConnection> {
        let body = JsonOut::new()
            .nullable("metadata", &options.metadata)
            .nullable("platform_name", &options.platform_name)
            .nullable("platform_username", &options.platform_username)
            .build();
        let answer = self
            .call(
                "PUT",
                endpoints::user_application_role_connection("@me", application_id),
            )
            .body(body)
            .send()
            .await?;
        Ok(format_role_connection(&answer))
    }

    /// Deletes the current user's role connection for an application (Eris's
    /// `deleteSelfRoleConnection`).
    pub async fn delete_self_role_connection(&self, application_id: ApplicationId) -> Result<()> {
        self.call(
            "DELETE",
            endpoints::user_application_role_connection("@me", application_id),
        )
        .done()
        .await
    }

    /// Lists the role connection metadata records of the application (Eris's
    /// `getRoleConnectionMetadataRecords`).
    pub async fn get_role_connection_metadata_records(&self) -> Result<Vec<ApplicationRoleConnectionMetadata>> {
        let application = self.application_id()?;
        read(
            self.call("GET", endpoints::role_connection_metadata_records(application))
                .send()
                .await?,
        )
    }

    /// Replaces the role connection metadata records of the application (Eris's
    /// `editRoleConnectionMetadataRecords`); a key outside `[a-z0-9_]{1,50}` fails before any
    /// request.
    pub async fn edit_role_connection_metadata_records(
        &self,
        data: Vec<ApplicationRoleConnectionMetadata>,
    ) -> Result<Vec<ApplicationRoleConnectionMetadata>> {
        if data.iter().any(|record| !valid_role_connection_key(&record.key)) {
            return Err(Error::Invalid(
                "Role connection keys can only contain lowercase characters (a-z), numbers (0-9) or underscores (_)"
                    .to_string(),
            ));
        }
        let application = self.application_id()?;
        read(
            self.call("PUT", endpoints::role_connection_metadata_records(application))
                .body(serde_json::to_value(&data)?)
                .send()
                .await?,
        )
    }

    /// Leaves a guild (Eris's `leaveGuild`).
    pub async fn leave_guild(&self, guild_id: GuildId) -> Result<()> {
        self.call("DELETE", endpoints::user_guild("@me", guild_id)).done().await
    }

    /// Fetches the gateway URL, without authorization (Eris's `getGateway`).
    pub async fn get_gateway(&self) -> Result<GatewayInfo> {
        read(
            self.call("GET", endpoints::GATEWAY.to_string())
                .no_auth()
                .send()
                .await?,
        )
    }

    /// Fetches the gateway URL, the recommended shard count and the session start limits (Eris's
    /// `getBotGateway`). A token without the `Bot ` prefix gets it, for good.
    pub async fn get_bot_gateway(&self) -> Result<BotGateway> {
        {
            let mut token = self.inner.token.write().unwrap_or_else(PoisonError::into_inner);
            if !token.starts_with("Bot ") {
                *token = format!("Bot {token}");
            }
        }
        read(self.call("GET", endpoints::GATEWAY_BOT.to_string()).send().await?)
    }
}

#[cfg(test)]
mod tests;
