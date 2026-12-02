//! `ApplicationCommand`: a global or guild application command.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::constants::{
    ApplicationCommandType, ApplicationIntegrationType, EntryPointCommandHandlerType, InteractionContextType,
};
use crate::id::{ApplicationId, CommandId, GuildId, Snowflake};
use crate::structures::guild::Guild;
use crate::structures::permission::Permission;
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

/// Localized names or descriptions, by locale.
pub type Localizations = BTreeMap<String, String>;

structure! {
    /// An application command (Eris's `ApplicationCommand`).
    pub struct ApplicationCommand {
        /// The id.
        pub id: CommandId,
        /// The application the command belongs to.
        pub application_id: Option<ApplicationId>,
        /// Name.
        pub name: Option<String>,
        /// Description (empty for user and message commands).
        pub description: Option<String>,
        /// The permissions needed by default to use the command (`None` for Discord's `null`).
        pub default_member_permissions: Option<Permission>,
        /// The id of the version of the command.
        pub version: Option<Snowflake>,
        /// Type, when Discord sends it.
        pub kind: Option<ApplicationCommandType>,
        /// The guild of a guild command (`None` for a global command; Eris keeps the cached guild
        /// or `{ id }`).
        pub guild_id: Option<GuildId>,
        /// Localized names, when sent (`Some(None)` for `null`).
        pub name_localizations: Option<Option<Localizations>>,
        /// Localized descriptions, when sent (`Some(None)` for `null`).
        pub description_localizations: Option<Option<Localizations>>,
        /// The name in the locale of the request, when sent.
        pub name_localized: Option<String>,
        /// The description in the locale of the request, when sent.
        pub description_localized: Option<String>,
        /// The options, as Discord sends them, when sent.
        pub options: Option<Vec<Value>>,
        /// Whether the command is age-restricted, when sent.
        pub nsfw: Option<bool>,
        /// Where the command can be used, when sent (`Some(None)` for `null`).
        pub contexts: Option<Option<Vec<InteractionContextType>>>,
        /// How a `PRIMARY_ENTRY_POINT` command is handled, when sent.
        pub handler: Option<EntryPointCommandHandlerType>,
        /// The installation contexts of the command, when sent.
        pub integration_types: Option<Vec<ApplicationIntegrationType>>,
    }
    client;
}

display_id!(ApplicationCommand);

fn present(data: &Value, key: &str) -> bool {
    data.get(key).is_some()
}

impl ApplicationCommand {
    /// A command from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self {
            id: json::id(data, "id").unwrap_or_default(),
            application_id: json::id(data, "application_id"),
            name: json::string(data, "name"),
            description: json::string(data, "description"),
            default_member_permissions: json::non_null(data, "default_member_permissions").map(Permission::from_json),
            version: json::id(data, "version"),
            kind: json::uint(data, "type").map(ApplicationCommandType::from_value),
            guild_id: json::id(data, "guild_id"),
            name_localizations: present(data, "name_localizations").then(|| json::typed(data, "name_localizations")),
            description_localizations: present(data, "description_localizations")
                .then(|| json::typed(data, "description_localizations")),
            name_localized: json::string(data, "name_localized"),
            description_localized: json::string(data, "description_localized"),
            options: json::typed(data, "options"),
            nsfw: data.get("nsfw").and_then(Value::as_bool),
            contexts: present(data, "contexts").then(|| json::typed(data, "contexts")),
            handler: json::uint(data, "handler").map(EntryPointCommandHandlerType::from_value),
            integration_types: json::typed(data, "integration_types"),
            client: client.handle(),
        }
    }

    /// The guild of a guild command, when cached.
    pub fn guild(&self) -> Option<Arc<Guild>> {
        self.client.get()?.guilds().get(&self.guild_id?)
    }
}

impl ToJson for ApplicationCommand {
    fn to_json(&self) -> Value {
        let guild = self.guild_id.map(|id| {
            self.guild()
                .map_or_else(|| serde_json::json!({ "id": id }), |g| g.to_json())
        });
        JsonOut::with_id(self.id.get())
            .opt("applicationID", self.application_id.as_ref())
            .opt("contexts", self.contexts.as_ref())
            .put_json(
                "defaultMemberPermissions",
                self.default_member_permissions
                    .as_ref()
                    .map_or(Value::Null, ToJson::to_json),
            )
            .opt("description", self.description.as_ref())
            .opt("descriptionLocalizations", self.description_localizations.as_ref())
            .opt("guild", guild.as_ref())
            .opt("handler", self.handler.as_ref())
            .opt("integrationTypes", self.integration_types.as_ref())
            .opt("name", self.name.as_ref())
            .opt("nameLocalizations", self.name_localizations.as_ref())
            .opt("nsfw", self.nsfw.as_ref())
            .opt("options", self.options.as_ref())
            .opt("type", self.kind.as_ref())
            .opt("version", self.version.as_ref())
            .build()
    }
}
