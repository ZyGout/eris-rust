//! Roles: creating, editing, ordering and deleting them, their permissions and member counts.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::Permissions;
use crate::error::{Error, Result};
use crate::id::{GuildId, RoleId};
use crate::rest::endpoints;
use crate::structures::permission::Permission;
use crate::structures::role::Role;
use crate::types::role::RoleColors;
use crate::util::json::JsonOut;

use super::{items, read};

/// Options of [`Client::create_role`] and [`Client::edit_role`] (`RoleOptions`). `Some(None)` sends
/// `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoleOptions {
    /// Color (0 for none).
    pub color: Option<u64>,
    /// Gradient colors.
    pub colors: Option<RoleColors>,
    /// Whether members are shown apart.
    pub hoist: Option<bool>,
    /// Icon, as a base64 data URI.
    pub icon: Option<Option<String>>,
    /// Whether anyone can mention the role.
    pub mentionable: Option<bool>,
    /// Name.
    pub name: Option<String>,
    /// Permissions (sent as a string of bits).
    pub permissions: Option<Permissions>,
    /// Unicode emoji shown as the icon.
    pub unicode_emoji: Option<Option<String>>,
}

impl From<&Role> for RoleOptions {
    /// The options that copy a role (Eris's `createRole` accepts a `Role`): its allowed
    /// permissions, colors, name, hoist, icon, mentionable and unicode emoji.
    fn from(role: &Role) -> Self {
        Self {
            color: Some(role.color),
            colors: role.colors,
            hoist: Some(role.hoist),
            icon: Some(role.icon.clone()),
            mentionable: Some(role.mentionable),
            name: Some(role.name.clone()),
            permissions: Some(role.permissions.allow),
            unicode_emoji: Some(role.unicode_emoji.clone()),
        }
    }
}

impl RoleOptions {
    fn to_body(&self) -> Value {
        let colors = self.colors.map(|c| {
            json!({
                "primary_color": c.primary_color,
                "secondary_color": c.secondary_color,
                "tertiary_color": c.tertiary_color,
            })
        });
        JsonOut::new()
            .opt("name", self.name.as_ref())
            .opt("permissions", self.permissions.map(|p| p.bits().to_string()).as_ref())
            .opt("color", self.color.as_ref())
            .opt("colors", colors.as_ref())
            .opt("hoist", self.hoist.as_ref())
            .nullable("icon", &self.icon)
            .opt("mentionable", self.mentionable.as_ref())
            .nullable("unicode_emoji", &self.unicode_emoji)
            .build()
    }
}

impl Client {
    /// Creates a role (Eris's `createRole`). With the guild cached, the role is added to its role
    /// cache, and the cached role is returned when its create event arrived first.
    pub async fn create_role(
        &self,
        guild_id: GuildId,
        options: RoleOptions,
        reason: Option<&str>,
    ) -> Result<Arc<Role>> {
        let answer = self
            .call("POST", endpoints::guild_roles(guild_id))
            .body(options.to_body())
            .reason(reason)
            .send()
            .await?;
        match self.guilds().get(&guild_id) {
            Some(guild) => guild.roles.add_raw(&answer, (self, guild_id), false),
            None => Ok(Arc::new(Role::new(&answer, guild_id, self))),
        }
    }

    /// Edits a role (Eris's `editRole`); the answer is not cached.
    pub async fn edit_role(
        &self,
        guild_id: GuildId,
        role_id: RoleId,
        options: RoleOptions,
        reason: Option<&str>,
    ) -> Result<Role> {
        let answer = self
            .call("PATCH", endpoints::guild_role(guild_id, role_id))
            .body(options.to_body())
            .reason(reason)
            .send()
            .await?;
        Ok(Role::new(&answer, guild_id, self))
    }

    /// Moves a cached role to a position, shifting the roles in between (Eris's
    /// `editRolePosition`).
    pub async fn edit_role_position(&self, guild_id: GuildId, role_id: RoleId, position: i64) -> Result<()> {
        if guild_id.get() == role_id.get() {
            return Err(Error::Invalid("Cannot move default role".to_string()));
        }
        let guild = self
            .guilds()
            .get(&guild_id)
            .ok_or_else(|| Error::Invalid(format!("Guild {guild_id} is not cached")))?;
        let role = guild
            .roles
            .get(&role_id)
            .ok_or_else(|| Error::Invalid(format!("Role {role_id} not found")))?;
        if role.position == position {
            return Ok(());
        }
        let (min, max) = (position.min(role.position), position.max(role.position));
        let mut roles = guild
            .roles
            .filter(|r| min <= r.position && r.position <= max && r.id != role_id);
        roles.sort_by_key(|r| r.position);
        if position > role.position {
            roles.push(role);
        } else {
            roles.insert(0, role);
        }
        let body = Value::Array(
            roles
                .iter()
                .enumerate()
                .map(|(i, r)| json!({ "id": r.id, "position": i as i64 + min }))
                .collect(),
        );
        self.call("PATCH", endpoints::guild_roles(guild_id))
            .body(body)
            .done()
            .await
    }

    /// Deletes a role (Eris's `deleteRole`).
    pub async fn delete_role(&self, guild_id: GuildId, role_id: RoleId, reason: Option<&str>) -> Result<()> {
        self.call("DELETE", endpoints::guild_role(guild_id, role_id))
            .reason(reason)
            .done()
            .await
    }

    /// Fetches the member count of every role of a guild (Eris's `getGuildRoleMemberCounts`).
    pub async fn get_guild_role_member_counts(&self, guild_id: GuildId) -> Result<BTreeMap<RoleId, u64>> {
        read(
            self.call("GET", endpoints::guild_role_member_counts(guild_id))
                .send()
                .await?,
        )
    }

    /// Fetches the permissions of a role in a guild (Eris's `getGuildRolePermissions`).
    pub async fn get_guild_role_permissions(&self, guild_id: GuildId, role_id: RoleId) -> Result<Permission> {
        let answer = self
            .call("GET", endpoints::guild_permissions_role(guild_id, role_id))
            .send()
            .await?;
        Ok(Permission::from_json(answer.get("permissions").unwrap_or(&Value::Null)))
    }

    /// Fetches a role over REST, in REST mode only (Eris's `getRESTGuildRole`); the role keeps
    /// the requested guild id.
    pub async fn get_rest_guild_role(&self, guild_id: GuildId, role_id: RoleId) -> Result<Role> {
        self.require_rest_mode()?;
        let answer = self
            .call("GET", endpoints::guild_role(guild_id, role_id))
            .send()
            .await?;
        Ok(Role::new(&answer, guild_id, self))
    }

    /// Lists the roles of a guild over REST, in REST mode only (Eris's `getRESTGuildRoles`); the
    /// roles keep the guild id.
    pub async fn get_rest_guild_roles(&self, guild_id: GuildId) -> Result<Vec<Role>> {
        self.require_rest_mode()?;
        let answer = self.call("GET", endpoints::guild_roles(guild_id)).send().await?;
        Ok(items(&answer).map(|r| Role::new(r, guild_id, self)).collect())
    }
}

#[cfg(test)]
mod tests;
