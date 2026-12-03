//! Application commands: global and guild commands and their permissions.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::client::Client;
use crate::constants::{ApplicationCommandType, Permissions};
use crate::error::{Error, Result};
use crate::id::{CommandId, GuildId};
use crate::rest::endpoints;
use crate::structures::application_command::ApplicationCommand;
use crate::types::application_command::{
    ApplicationCommandBulkEditOptions, ApplicationCommandCreateOptions, ApplicationCommandEditOptions,
    ApplicationCommandOption, ApplicationCommandPermissions, GuildApplicationCommandPermissions,
};
use crate::util::json::JsonOut;

use super::{items, read};

/// Eris's check of chat input command names.
static COMMAND_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[-_\p{L}\p{N}\p{sc=Deva}\p{sc=Thai}]{1,32}$").expect("a valid pattern"));

/// One command option with Discord's keys, its choices and sub-options included (Eris's
/// `formatCommandOption`, which converts its camelCase keys: the Rust option already has
/// Discord's).
pub fn format_command_option(option: &ApplicationCommandOption) -> Value {
    serde_json::to_value(option).unwrap_or(Value::Null)
}

fn default_member_permissions(p: &Option<Permissions>) -> Value {
    p.map_or(Value::Null, |p| Value::String(p.bits().to_string()))
}

fn options(options: &[ApplicationCommandOption]) -> Value {
    Value::Array(options.iter().map(format_command_option).collect())
}

impl ApplicationCommandEditOptions {
    fn fields(&self) -> Map<String, Value> {
        let mut out = JsonOut::new();
        out.opt("name", self.name.as_ref())
            .opt("description", self.description.as_ref())
            .nullable("contexts", &self.contexts)
            .nullable("description_localizations", &self.description_localizations)
            .opt("handler", self.handler.as_ref())
            .opt("integration_types", self.integration_types.as_ref())
            .nullable("name_localizations", &self.name_localizations)
            .opt("nsfw", self.nsfw.as_ref());
        if let Some(o) = &self.options {
            out.put_json("options", options(o));
        }
        if let Some(p) = &self.default_member_permissions {
            out.put_json("default_member_permissions", default_member_permissions(p));
        }
        into_map(out.build())
    }
}

impl ApplicationCommandCreateOptions {
    fn fields(&self) -> Map<String, Value> {
        let mut out = JsonOut::new();
        out.put("name", &self.name)
            .put("description", &self.description)
            .opt("type", self.kind.as_ref())
            .opt("id", self.id.as_ref())
            .nullable("contexts", &self.contexts)
            .nullable("description_localizations", &self.description_localizations)
            .opt("handler", self.handler.as_ref())
            .opt("integration_types", self.integration_types.as_ref())
            .nullable("name_localizations", &self.name_localizations)
            .opt("nsfw", self.nsfw.as_ref());
        if let Some(o) = &self.options {
            out.put_json("options", options(o));
        }
        if let Some(p) = &self.default_member_permissions {
            out.put_json("default_member_permissions", default_member_permissions(p));
        }
        into_map(out.build())
    }
}

fn into_map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// A command with Discord's keys (Eris's `_formatCommand`): the name of a chat input command
/// (`kind` absent or `CHAT_INPUT`) is lowercased and must match
/// `^[-_\p{L}\p{N}\p{sc=Deva}\p{sc=Thai}]{1,32}$`.
pub(crate) fn format_command(mut command: Map<String, Value>, kind: Option<ApplicationCommandType>) -> Result<Value> {
    let chat_input = kind.is_none_or(|k| k == ApplicationCommandType::ChatInput);
    if chat_input && let Some(Value::String(name)) = command.get_mut("name") {
        *name = name.to_lowercase();
        if !COMMAND_NAME.is_match(name) {
            return Err(Error::Invalid(
                "Slash Command names must match the regular expression \"^[-_\\p{L}\\p{N}\\p{sc=Deva}\\p{sc=Thai}]{1,32}$\""
                    .to_string(),
            ));
        }
    }
    Ok(Value::Object(command))
}

/// Fails with `message` when an id is missing (0), as Eris does before sending anything.
fn require_id(id: u64, message: &str) -> Result<()> {
    if id == 0 {
        Err(Error::Invalid(message.to_string()))
    } else {
        Ok(())
    }
}

impl Client {
    fn commands_from(&self, answer: &Value) -> Vec<ApplicationCommand> {
        items(answer).map(|c| ApplicationCommand::new(c, self)).collect()
    }

    /// Overwrites every global command (Eris's `bulkEditCommands`).
    pub async fn bulk_edit_commands(
        &self,
        commands: Vec<ApplicationCommandBulkEditOptions>,
    ) -> Result<Vec<ApplicationCommand>> {
        let body = commands
            .iter()
            .map(|c| format_command(c.fields(), c.kind))
            .collect::<Result<Vec<_>>>()?;
        let application = self.application_id()?;
        let answer = self
            .call("PUT", endpoints::commands(application))
            .body(Value::Array(body))
            .send()
            .await?;
        Ok(self.commands_from(&answer))
    }

    /// Overwrites every command of a guild (Eris's `bulkEditGuildCommands`).
    pub async fn bulk_edit_guild_commands(
        &self,
        guild_id: GuildId,
        commands: Vec<ApplicationCommandBulkEditOptions>,
    ) -> Result<Vec<ApplicationCommand>> {
        let body = commands
            .iter()
            .map(|c| format_command(c.fields(), c.kind))
            .collect::<Result<Vec<_>>>()?;
        let application = self.application_id()?;
        let answer = self
            .call("PUT", endpoints::guild_commands(application, guild_id))
            .body(Value::Array(body))
            .send()
            .await?;
        Ok(self.commands_from(&answer))
    }

    /// Creates a global command (Eris's `createCommand`); a command with the name of an
    /// existing one replaces it.
    pub async fn create_command(&self, command: ApplicationCommandCreateOptions) -> Result<ApplicationCommand> {
        let body = format_command(command.fields(), command.kind)?;
        let application = self.application_id()?;
        let answer = self
            .call("POST", endpoints::commands(application))
            .body(body)
            .send()
            .await?;
        Ok(ApplicationCommand::new(&answer, self))
    }

    /// Creates a guild command (Eris's `createGuildCommand`).
    pub async fn create_guild_command(
        &self,
        guild_id: GuildId,
        command: ApplicationCommandCreateOptions,
    ) -> Result<ApplicationCommand> {
        let body = format_command(command.fields(), command.kind)?;
        let application = self.application_id()?;
        let answer = self
            .call("POST", endpoints::guild_commands(application, guild_id))
            .body(body)
            .send()
            .await?;
        Ok(ApplicationCommand::new(&answer, self))
    }

    /// Deletes a global command (Eris's `deleteCommand`).
    pub async fn delete_command(&self, command_id: CommandId) -> Result<()> {
        require_id(command_id.get(), "You must provide an id of the command to delete.")?;
        let application = self.application_id()?;
        self.call("DELETE", endpoints::command(application, command_id))
            .done()
            .await
    }

    /// Deletes a guild command (Eris's `deleteGuildCommand`).
    pub async fn delete_guild_command(&self, guild_id: GuildId, command_id: CommandId) -> Result<()> {
        require_id(
            guild_id.get(),
            "You must provide an id of the guild which the command is in.",
        )?;
        require_id(command_id.get(), "You must provide an id of the command to delete.")?;
        let application = self.application_id()?;
        self.call("DELETE", endpoints::guild_command(application, guild_id, command_id))
            .done()
            .await
    }

    /// Edits a global command (Eris's `editCommand`). Without a type in the edit, the name is
    /// treated as a chat input name (lowercased and checked), as in Eris.
    pub async fn edit_command(
        &self,
        command_id: CommandId,
        command: ApplicationCommandEditOptions,
    ) -> Result<ApplicationCommand> {
        require_id(command_id.get(), "You must provide an id of the command to edit.")?;
        let body = format_command(command.fields(), command.kind)?;
        let application = self.application_id()?;
        let answer = self
            .call("PATCH", endpoints::command(application, command_id))
            .body(body)
            .send()
            .await?;
        Ok(ApplicationCommand::new(&answer, self))
    }

    /// Edits the permissions of a guild command (Eris's `editCommandPermissions`; Discord asks
    /// for a Bearer token with the `applications.commands.permissions.update` scope).
    pub async fn edit_command_permissions(
        &self,
        guild_id: GuildId,
        command_id: CommandId,
        permissions: Vec<ApplicationCommandPermissions>,
        reason: Option<&str>,
    ) -> Result<GuildApplicationCommandPermissions> {
        require_id(
            guild_id.get(),
            "You must provide an id of the guild whose permissions you want to edit.",
        )?;
        require_id(
            command_id.get(),
            "You must provide an id of the command whose permissions you want to edit.",
        )?;
        let application = self.application_id()?;
        let answer = self
            .call("PUT", endpoints::command_permissions(application, guild_id, command_id))
            .body(json!({ "permissions": permissions }))
            .reason(reason)
            .send()
            .await?;
        read(answer)
    }

    /// Edits a guild command (Eris's `editGuildCommand`).
    pub async fn edit_guild_command(
        &self,
        guild_id: GuildId,
        command_id: CommandId,
        command: ApplicationCommandEditOptions,
    ) -> Result<ApplicationCommand> {
        require_id(command_id.get(), "You must provide an id of the command to edit.")?;
        let body = format_command(command.fields(), command.kind)?;
        let application = self.application_id()?;
        let answer = self
            .call("PATCH", endpoints::guild_command(application, guild_id, command_id))
            .body(body)
            .send()
            .await?;
        Ok(ApplicationCommand::new(&answer, self))
    }

    /// Fetches a global command (Eris's `getCommand`).
    pub async fn get_command(&self, command_id: CommandId) -> Result<ApplicationCommand> {
        require_id(command_id.get(), "You must provide an id of the command to get.")?;
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::command(application, command_id))
            .send()
            .await?;
        Ok(ApplicationCommand::new(&answer, self))
    }

    /// Fetches the permissions of a guild command (Eris's `getCommandPermissions`).
    pub async fn get_command_permissions(
        &self,
        guild_id: GuildId,
        command_id: CommandId,
    ) -> Result<GuildApplicationCommandPermissions> {
        require_id(
            guild_id.get(),
            "You must provide an id of the guild whose permissions you want to get.",
        )?;
        require_id(
            command_id.get(),
            "You must provide an id of the command whose permissions you want to get.",
        )?;
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::command_permissions(application, guild_id, command_id))
            .send()
            .await?;
        read(answer)
    }

    /// Fetches the global commands (Eris's `getCommands`), with every localization when
    /// `with_localizations` is set.
    pub async fn get_commands(&self, with_localizations: Option<bool>) -> Result<Vec<ApplicationCommand>> {
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::commands(application))
            .body(
                JsonOut::new()
                    .opt("with_localizations", with_localizations.as_ref())
                    .build(),
            )
            .send()
            .await?;
        Ok(self.commands_from(&answer))
    }

    /// Fetches a guild command (Eris's `getGuildCommand`).
    pub async fn get_guild_command(&self, guild_id: GuildId, command_id: CommandId) -> Result<ApplicationCommand> {
        require_id(command_id.get(), "You must provide an id of the command to get.")?;
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::guild_command(application, guild_id, command_id))
            .send()
            .await?;
        Ok(ApplicationCommand::new(&answer, self))
    }

    /// Fetches the permissions of every command of the application in a guild (Eris's
    /// `getGuildCommandPermissions`).
    pub async fn get_guild_command_permissions(
        &self,
        guild_id: GuildId,
    ) -> Result<Vec<GuildApplicationCommandPermissions>> {
        require_id(
            guild_id.get(),
            "You must provide an id of the guild whose permissions you want to get.",
        )?;
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::guild_command_permissions(application, guild_id))
            .send()
            .await?;
        read(answer)
    }

    /// Fetches the commands of a guild (Eris's `getGuildCommands`).
    pub async fn get_guild_commands(
        &self,
        guild_id: GuildId,
        with_localizations: Option<bool>,
    ) -> Result<Vec<ApplicationCommand>> {
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::guild_commands(application, guild_id))
            .body(
                JsonOut::new()
                    .opt("with_localizations", with_localizations.as_ref())
                    .build(),
            )
            .send()
            .await?;
        Ok(self.commands_from(&answer))
    }
}

#[cfg(test)]
mod tests;
