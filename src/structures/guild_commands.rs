//! The application command methods of [`Guild`]: each calls the matching guild command method of
//! the [`Client`](crate::Client) with the guild's id.

use crate::error::Result;
use crate::id::CommandId;
use crate::structures::application_command::ApplicationCommand;
use crate::structures::guild::Guild;
use crate::types::application_command::{
    ApplicationCommandBulkEditOptions, ApplicationCommandCreateOptions, ApplicationCommandEditOptions,
    ApplicationCommandPermissions, GuildApplicationCommandPermissions,
};

impl Guild {
    /// Overwrites every command of the guild (Eris's `bulkEditCommands`).
    pub async fn bulk_edit_commands(
        &self,
        commands: Vec<ApplicationCommandBulkEditOptions>,
    ) -> Result<Vec<ApplicationCommand>> {
        self.client.require()?.bulk_edit_guild_commands(self.id, commands).await
    }

    /// Creates a command of the guild (Eris's `createCommand`).
    pub async fn create_command(&self, command: ApplicationCommandCreateOptions) -> Result<ApplicationCommand> {
        self.client.require()?.create_guild_command(self.id, command).await
    }

    /// Deletes a command of the guild (Eris's `deleteCommand`).
    pub async fn delete_command(&self, command_id: CommandId) -> Result<()> {
        self.client.require()?.delete_guild_command(self.id, command_id).await
    }

    /// Edits a command of the guild (Eris's `editCommand`).
    pub async fn edit_command(
        &self,
        command_id: CommandId,
        command: ApplicationCommandEditOptions,
    ) -> Result<ApplicationCommand> {
        self.client
            .require()?
            .edit_guild_command(self.id, command_id, command)
            .await
    }

    /// Edits the permissions of a command in the guild (Eris's `editCommandPermissions`, which
    /// takes the command id first; `index.d.ts` omits it).
    pub async fn edit_command_permissions(
        &self,
        command_id: CommandId,
        permissions: Vec<ApplicationCommandPermissions>,
        reason: Option<&str>,
    ) -> Result<GuildApplicationCommandPermissions> {
        self.client
            .require()?
            .edit_command_permissions(self.id, command_id, permissions, reason)
            .await
    }

    /// Fetches a command of the guild (Eris's `getCommand`).
    pub async fn get_command(&self, command_id: CommandId) -> Result<ApplicationCommand> {
        self.client.require()?.get_guild_command(self.id, command_id).await
    }

    /// Fetches the permissions of a command in the guild (Eris's `getCommandPermissions`, which
    /// takes the command id; `index.d.ts` omits it).
    pub async fn get_command_permissions(&self, command_id: CommandId) -> Result<GuildApplicationCommandPermissions> {
        self.client
            .require()?
            .get_command_permissions(self.id, command_id)
            .await
    }

    /// Fetches the commands of the guild (Eris's `getCommands`).
    pub async fn get_commands(&self, with_localizations: Option<bool>) -> Result<Vec<ApplicationCommand>> {
        self.client
            .require()?
            .get_guild_commands(self.id, with_localizations)
            .await
    }

    /// Fetches the permissions of every command of the application in the guild (Eris's
    /// `getGuildCommandPermissions`).
    pub async fn get_guild_command_permissions(&self) -> Result<Vec<GuildApplicationCommandPermissions>> {
        self.client.require()?.get_guild_command_permissions(self.id).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::client::rest::test_support::mock;
    use crate::constants::ApplicationCommandPermissionType;
    use crate::id::Snowflake;

    // parity: Guild.bulkEditCommands:delegates, Guild.createCommand:delegates, Guild.deleteCommand:delegates, Guild.editCommand:delegates, Guild.editCommandPermissions:delegates, Guild.getCommand:delegates, Guild.getCommandPermissions:delegates, Guild.getCommands:delegates, Guild.getGuildCommandPermissions:delegates
    #[tokio::test]
    async fn command_delegations() {
        let (server, c) = mock().await;
        let g = c
            .guilds()
            .add(Guild::new(&json!({ "id": "1", "name": "g" }), &c), false);
        let cmd = CommandId::new(5);
        let create = ApplicationCommandCreateOptions {
            name: "a".into(),
            description: "A".into(),
            ..Default::default()
        };
        let _ = g.bulk_edit_commands(vec![create.clone()]).await;
        let _ = g.create_command(create).await;
        let _ = g.delete_command(cmd).await;
        let _ = g.edit_command(cmd, Default::default()).await;
        let permission = ApplicationCommandPermissions {
            id: Snowflake::new(2),
            permission: false,
            kind: ApplicationCommandPermissionType::User,
        };
        let _ = g.edit_command_permissions(cmd, vec![permission], Some("r")).await;
        let _ = g.get_command(cmd).await;
        let _ = g.get_command_permissions(cmd).await;
        let _ = g.get_commands(Some(true)).await;
        let _ = g.get_guild_command_permissions().await;
        let seen: Vec<_> = server
            .requests()
            .iter()
            .map(|r| format!("{} {}", r.method, r.route()))
            .collect();
        assert_eq!(
            seen,
            [
                "PUT /api/v10/applications/7/guilds/1/commands",
                "POST /api/v10/applications/7/guilds/1/commands",
                "DELETE /api/v10/applications/7/guilds/1/commands/5",
                "PATCH /api/v10/applications/7/guilds/1/commands/5",
                "PUT /api/v10/applications/7/guilds/1/commands/5/permissions",
                "GET /api/v10/applications/7/guilds/1/commands/5",
                "GET /api/v10/applications/7/guilds/1/commands/5/permissions",
                "GET /api/v10/applications/7/guilds/1/commands",
                "GET /api/v10/applications/7/guilds/1/commands/permissions",
            ]
        );
    }
}
