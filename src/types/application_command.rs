//! Application command options, choices and permissions (`ApplicationCommandOptions` and the
//! `ApplicationCommand*` interfaces of `index.d.ts`), read and written with Discord's keys, and
//! the options of the command methods of the client.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

use crate::constants::{
    ApplicationCommandOptionType, ApplicationCommandPermissionType, ApplicationCommandType, ApplicationIntegrationType,
    ChannelType, EntryPointCommandHandlerType, InteractionContextType, Permissions,
};
use crate::id::{ApplicationId, CommandId, GuildId, Snowflake};

/// Localized names or descriptions, by locale.
pub type Localizations = BTreeMap<String, String>;

/// The value of a choice or of an option of an interaction: a string, an integer, a number or
/// a boolean.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OptionValue {
    /// A boolean (`BOOLEAN` options).
    Bool(bool),
    /// An integer (`INTEGER` options; also `NUMBER` options holding a whole number).
    Integer(i64),
    /// A number (`NUMBER` options).
    Number(f64),
    /// A string (`STRING` options, and the ids of `USER`, `CHANNEL`, `ROLE`, `MENTIONABLE` and
    /// `ATTACHMENT` options).
    String(String),
}

impl OptionValue {
    /// The string, for a string value.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    /// The number, for an integer or number value.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Integer(i) => Some(*i as f64),
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// The integer, for an integer value.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Integer(i) => Some(*i),
            _ => None,
        }
    }

    /// The boolean, for a boolean value.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

impl From<&str> for OptionValue {
    fn from(s: &str) -> Self {
        Self::String(s.to_string())
    }
}

impl From<String> for OptionValue {
    fn from(s: String) -> Self {
        Self::String(s)
    }
}

impl From<i64> for OptionValue {
    fn from(i: i64) -> Self {
        Self::Integer(i)
    }
}

impl From<f64> for OptionValue {
    fn from(n: f64) -> Self {
        Self::Number(n)
    }
}

impl From<bool> for OptionValue {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}

/// An option of a command (`ApplicationCommandOptions`: a sub-command
/// (`ApplicationCommandOptionsSubCommand`), a group of sub-commands
/// (`ApplicationCommandOptionsSubCommandGroup`) or an option with a value
/// (`ApplicationCommandOption`, `ApplicationCommandOptionWithChoices`,
/// `ApplicationCommandOptionWithMinMax` and the autocomplete variants)). The fields that do not
/// apply to its type stay `None`. Written with Discord's keys, which is what Eris's
/// `formatCommandOption` converts its camelCase keys to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplicationCommandOption {
    /// The type.
    #[serde(rename = "type")]
    pub kind: ApplicationCommandOptionType,
    /// The name.
    pub name: String,
    /// The description.
    #[serde(default)]
    pub description: String,
    /// Whether autocomplete interactions suggest the values (string, integer and number options
    /// without choices).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autocomplete: Option<bool>,
    /// The channel types offered (channel options).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_types: Option<Vec<ChannelType>>,
    /// The choices (string, integer and number options; `Some(None)` sends `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub choices: Option<Option<Vec<ApplicationCommandOptionChoice>>>,
    /// Localized descriptions (`Some(None)` sends `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub description_localizations: Option<Option<Localizations>>,
    /// The file types accepted: `image`, `video`, `audio` or a dot-prefixed extension
    /// (attachment options).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_types: Option<Vec<String>>,
    /// The longest string accepted (string options).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u32>,
    /// The highest value accepted (integer and number options; `Some(None)` sends `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub max_value: Option<Option<Number>>,
    /// The shortest string accepted (string options).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_length: Option<u32>,
    /// The lowest value accepted (integer and number options; `Some(None)` sends `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub min_value: Option<Option<Number>>,
    /// Localized names (`Some(None)` sends `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub name_localizations: Option<Option<Localizations>>,
    /// The options of a sub-command, or the sub-commands of a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<ApplicationCommandOption>>,
    /// Whether the option must be given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    /// The other keys Discord sends (such as `name_localized` and `description_localized`),
    /// kept as received like Eris keeps the option objects; sent back as they are.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ApplicationCommandOption {
    /// An option of a type, with its name and description and nothing else set.
    pub fn new(kind: ApplicationCommandOptionType, name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            kind,
            name: name.into(),
            description: description.into(),
            autocomplete: None,
            channel_types: None,
            choices: None,
            description_localizations: None,
            file_types: None,
            max_length: None,
            max_value: None,
            min_length: None,
            min_value: None,
            name_localizations: None,
            options: None,
            required: None,
            extra: Map::new(),
        }
    }
}

/// A choice of a string, integer or number option (`ApplicationCommandOptionChoice`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplicationCommandOptionChoice {
    /// The name shown.
    pub name: String,
    /// Localized names (`Some(None)` sends `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub name_localizations: Option<Option<Localizations>>,
    /// The value.
    pub value: OptionValue,
    /// The other keys Discord sends (such as `name_localized`), kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ApplicationCommandOptionChoice {
    /// A choice.
    pub fn new(name: impl Into<String>, value: impl Into<OptionValue>) -> Self {
        Self {
            name: name.into(),
            name_localizations: None,
            value: value.into(),
            extra: Map::new(),
        }
    }
}

/// What [`Client::edit_command`](crate::Client::edit_command) and
/// [`Client::edit_guild_command`](crate::Client::edit_guild_command) change
/// (`ApplicationCommandEditOptions`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ApplicationCommandEditOptions {
    /// Where the command can be used.
    pub contexts: Option<Option<Vec<InteractionContextType>>>,
    /// The permissions needed by default (`Some(None)`: everyone; an empty set: administrators
    /// only).
    pub default_member_permissions: Option<Option<Permissions>>,
    /// The description.
    pub description: Option<String>,
    /// Localized descriptions.
    pub description_localizations: Option<Option<Localizations>>,
    /// How a `PRIMARY_ENTRY_POINT` command is handled.
    pub handler: Option<EntryPointCommandHandlerType>,
    /// The installation contexts (global commands).
    pub integration_types: Option<Vec<ApplicationIntegrationType>>,
    /// The name (lowercased and checked for chat input commands, see
    /// [`Client::create_command`](crate::Client::create_command)).
    pub name: Option<String>,
    /// Localized names.
    pub name_localizations: Option<Option<Localizations>>,
    /// Whether the command is age-restricted.
    pub nsfw: Option<bool>,
    /// The options.
    pub options: Option<Vec<ApplicationCommandOption>>,
    /// The type of the command edited (Eris reads a `type` key of the edit). It only decides
    /// whether a new name is checked as a chat input name (when absent or `CHAT_INPUT`) and is
    /// not sent: Discord cannot change the type of a command.
    /// [`ApplicationCommand::edit`](crate::structures::application_command::ApplicationCommand::edit)
    /// fills it from the command.
    pub kind: Option<ApplicationCommandType>,
}

/// A command to create (`ApplicationCommandCreateOptions`), or one command of a bulk overwrite
/// (`ApplicationCommandBulkEditOptions`, which adds `id`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ApplicationCommandCreateOptions {
    /// The name (lowercased and checked for chat input commands).
    pub name: String,
    /// The description (empty for user and message commands).
    pub description: String,
    /// The type (chat input when absent).
    pub kind: Option<ApplicationCommandType>,
    /// The id of an existing command, to update it in a bulk overwrite.
    pub id: Option<CommandId>,
    /// Where the command can be used.
    pub contexts: Option<Option<Vec<InteractionContextType>>>,
    /// The permissions needed by default (`Some(None)`: everyone; an empty set: administrators
    /// only).
    pub default_member_permissions: Option<Option<Permissions>>,
    /// Localized descriptions.
    pub description_localizations: Option<Option<Localizations>>,
    /// How a `PRIMARY_ENTRY_POINT` command is handled.
    pub handler: Option<EntryPointCommandHandlerType>,
    /// The installation contexts (global commands).
    pub integration_types: Option<Vec<ApplicationIntegrationType>>,
    /// Localized names.
    pub name_localizations: Option<Option<Localizations>>,
    /// Whether the command is age-restricted.
    pub nsfw: Option<bool>,
    /// The options.
    pub options: Option<Vec<ApplicationCommandOption>>,
}

/// One command of a bulk overwrite (`ApplicationCommandBulkEditOptions`).
pub type ApplicationCommandBulkEditOptions = ApplicationCommandCreateOptions;

/// A permission of a command in a guild (`ApplicationCommandPermissions`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplicationCommandPermissions {
    /// The role, user or channel (the guild id for `@everyone`, the guild id minus 1 for every
    /// channel).
    pub id: Snowflake,
    /// Whether the command is allowed.
    pub permission: bool,
    /// What `id` is.
    #[serde(rename = "type")]
    pub kind: ApplicationCommandPermissionType,
}

/// The permissions of a command (or of every command of the application) in a guild
/// (`GuildApplicationCommandPermissions`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildApplicationCommandPermissions {
    /// The application.
    pub application_id: ApplicationId,
    /// The guild.
    pub guild_id: GuildId,
    /// The command, or the application id for the permissions of every command.
    pub id: Snowflake,
    /// The permissions.
    #[serde(default)]
    pub permissions: Vec<ApplicationCommandPermissions>,
}
