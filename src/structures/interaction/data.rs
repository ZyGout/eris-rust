//! The `data` of the interactions: command options, component values, modal values and the
//! resolved users, members, roles, channels, messages and attachments.

use std::sync::Arc;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constants::{ApplicationCommandOptionType, ApplicationCommandType, ComponentType};
use crate::id::{AttachmentId, ChannelId, CommandId, GuildId, MessageId, RoleId, Snowflake, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::member::Member;
use crate::structures::message::Message;
use crate::structures::permission::Permission;
use crate::structures::role::Role;
use crate::structures::user::User;
use crate::types::application_command::OptionValue;
use crate::types::message::Attachment;
use crate::util::json;

/// An option given to a command (`InteractionDataOptions`: a sub-command
/// (`InteractionDataOptionsSubCommand`), a group (`InteractionDataOptionsSubCommandGroup`) or
/// an option with a value (`InteractionDataOptionWithValue`)).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractionDataOption {
    /// The name.
    pub name: String,
    /// The type.
    #[serde(rename = "type")]
    pub kind: ApplicationCommandOptionType,
    /// The value (options with a value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<OptionValue>,
    /// The options of a sub-command, or the sub-command of a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<InteractionDataOption>>,
    /// Whether the user is typing this option (autocomplete).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<bool>,
}

/// A channel resolved in an interaction (`InteractionResolvedChannel`, with
/// `InteractionResolvedPrivateChannel` for a DM without recipients): the channel built from
/// Discord's partial channel, and the permissions Discord adds.
#[derive(Debug, Clone)]
pub struct InteractionResolvedChannel {
    /// The channel.
    pub channel: AnyChannel,
    /// The permissions of the user who triggered the interaction in the channel.
    pub permissions: Option<Permission>,
    /// The bot's permissions in the channel, when the bot is in the guild.
    pub app_permissions: Option<Permission>,
}

/// The users, members, roles, channels, messages and attachments an interaction refers to
/// (`InteractionResolvedData`, `CommandInteractionResolvedData` and
/// `ModalSubmitInteractionResolvedData`). Eris holds them in collections; the port in maps
/// keyed by id, in Discord's order.
#[derive(Debug, Clone, Default)]
pub struct InteractionResolvedData {
    /// Attachments, as Discord sends them (commands and modals).
    pub attachments: Option<IndexMap<AttachmentId, Attachment>>,
    /// Channels.
    pub channels: Option<IndexMap<ChannelId, InteractionResolvedChannel>>,
    /// Members, from the member cache of the guild.
    pub members: Option<IndexMap<UserId, Arc<Member>>>,
    /// Messages (message commands).
    pub messages: Option<IndexMap<MessageId, Message>>,
    /// Roles.
    pub roles: Option<IndexMap<RoleId, Role>>,
    /// Users, from the user cache.
    pub users: Option<IndexMap<UserId, Arc<User>>>,
}

/// The data of a command interaction (`CommandInteractionData`).
#[derive(Debug, Clone)]
pub struct CommandInteractionData {
    /// The guild of a guild command.
    pub guild_id: Option<GuildId>,
    /// The command.
    pub id: CommandId,
    /// The name of the command.
    pub name: String,
    /// The type of the command.
    pub kind: ApplicationCommandType,
    /// The user or message a user or message command targets.
    pub target_id: Option<Snowflake>,
    /// What the options refer to.
    pub resolved: Option<InteractionResolvedData>,
    /// The options given.
    pub options: Option<Vec<InteractionDataOption>>,
}

/// The data of a component interaction (`ComponentInteractionButtonData` or
/// `ComponentInteractionSelectMenuData`).
#[derive(Debug, Clone)]
pub struct ComponentInteractionData {
    /// The type of the component used.
    pub component_type: ComponentType,
    /// The custom id of the component.
    pub custom_id: String,
    /// The values chosen (select menus).
    pub values: Option<Vec<String>>,
    /// What the values refer to (user, role, mentionable and channel selects).
    pub resolved: Option<InteractionResolvedData>,
    /// The other keys Discord sends (such as the component's numeric `id`), kept as received
    /// (Eris keeps the whole object).
    pub extra: serde_json::Map<String, Value>,
}

/// The data of an autocomplete interaction (`AutocompleteInteractionData`), as Discord sends
/// it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutocompleteInteractionData {
    /// The command.
    pub id: CommandId,
    /// The name of the command.
    pub name: String,
    /// The type of the command.
    #[serde(rename = "type")]
    pub kind: ApplicationCommandType,
    /// The target of a user or message command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<Snowflake>,
    /// The options given so far, one of them focused.
    #[serde(default)]
    pub options: Vec<InteractionDataOption>,
    /// The guild of a guild command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_id: Option<GuildId>,
    /// The other keys Discord sends (such as `resolved`), kept as received like Eris keeps the
    /// whole object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A component of a submitted modal, with its value (`ModalSubmitInteractionData*Component`).
#[derive(Debug, Clone, PartialEq)]
pub enum ModalSubmitComponent {
    /// An action row of a legacy modal, holding text inputs
    /// (`ModalSubmitInteractionDataComponents`).
    ActionRow {
        /// The id of the row.
        id: Option<u32>,
        /// The text inputs.
        components: Vec<ModalSubmitComponent>,
    },
    /// A label and its field (`ModalSubmitInteractionDataLabelComponent`).
    Label {
        /// The id of the component.
        id: Option<u32>,
        /// The field.
        component: Box<ModalSubmitComponent>,
    },
    /// A text display (`ModalSubmitInteractionDataTextDisplayComponent`).
    TextDisplay {
        /// The id of the component.
        id: Option<u32>,
    },
    /// A text input and its text (`ModalSubmitInteractionDataTextInputComponent`).
    TextInput {
        /// The custom id.
        custom_id: String,
        /// The id of the component.
        id: Option<u32>,
        /// The text.
        value: String,
    },
    /// A select menu and the values chosen (`ModalSubmitInteractionDataSelectMenuComponent`).
    SelectMenu {
        /// The type of select.
        kind: ComponentType,
        /// The custom id.
        custom_id: String,
        /// The id of the component.
        id: Option<u32>,
        /// The values.
        values: Vec<String>,
    },
    /// A file upload and the attachment ids (`ModalSubmitInteractionDataFileUploadComponent`).
    FileUpload {
        /// The custom id.
        custom_id: String,
        /// The id of the component.
        id: Option<u32>,
        /// The ids of the attachments (see the resolved attachments).
        values: Vec<String>,
    },
    /// A radio group and the value chosen (`ModalSubmitInteractionDataRadioGroupComponent`).
    RadioGroup {
        /// The custom id.
        custom_id: String,
        /// The id of the component.
        id: Option<u32>,
        /// The value, `None` when nothing was chosen.
        value: Option<String>,
    },
    /// A checkbox group and the values chosen
    /// (`ModalSubmitInteractionDataCheckboxGroupComponent`).
    CheckboxGroup {
        /// The custom id.
        custom_id: String,
        /// The id of the component.
        id: Option<u32>,
        /// The values.
        values: Vec<String>,
    },
    /// A checkbox and whether it is checked (`ModalSubmitInteractionDataCheckboxComponent`).
    Checkbox {
        /// The custom id.
        custom_id: String,
        /// The id of the component.
        id: Option<u32>,
        /// Whether it is checked.
        value: bool,
    },
    /// A component of a type this version does not know, kept as received.
    Unknown(Value),
}

impl ModalSubmitComponent {
    /// A submitted component from Discord's JSON.
    pub fn from_value(v: &Value) -> Self {
        let custom_id = || json::string(v, "custom_id").unwrap_or_default();
        let id = json::uint(v, "id").and_then(|i| u32::try_from(i).ok());
        let values = || json::typed::<Vec<String>>(v, "values").unwrap_or_default();
        match json::uint(v, "type").map(ComponentType::from_value) {
            Some(ComponentType::ActionRow) => Self::ActionRow {
                id,
                components: v
                    .get("components")
                    .and_then(Value::as_array)
                    .map(|list| list.iter().map(Self::from_value).collect())
                    .unwrap_or_default(),
            },
            Some(ComponentType::Label) => Self::Label {
                id,
                component: Box::new(Self::from_value(v.get("component").unwrap_or(&Value::Null))),
            },
            Some(ComponentType::TextDisplay) => Self::TextDisplay { id },
            Some(ComponentType::TextInput) => Self::TextInput {
                custom_id: custom_id(),
                id,
                value: json::string(v, "value").unwrap_or_default(),
            },
            Some(
                kind @ (ComponentType::StringSelect
                | ComponentType::UserSelect
                | ComponentType::RoleSelect
                | ComponentType::MentionableSelect
                | ComponentType::ChannelSelect),
            ) => Self::SelectMenu {
                kind,
                custom_id: custom_id(),
                id,
                values: values(),
            },
            Some(ComponentType::FileUpload) => Self::FileUpload {
                custom_id: custom_id(),
                id,
                values: values(),
            },
            Some(ComponentType::RadioGroup) => Self::RadioGroup {
                custom_id: custom_id(),
                id,
                value: json::string(v, "value"),
            },
            Some(ComponentType::CheckboxGroup) => Self::CheckboxGroup {
                custom_id: custom_id(),
                id,
                values: values(),
            },
            Some(ComponentType::Checkbox) => Self::Checkbox {
                custom_id: custom_id(),
                id,
                value: v.get("value").and_then(Value::as_bool).unwrap_or(false),
            },
            _ => Self::Unknown(v.clone()),
        }
    }

    /// The custom id of a field.
    pub fn custom_id(&self) -> Option<&str> {
        match self {
            Self::TextInput { custom_id, .. }
            | Self::SelectMenu { custom_id, .. }
            | Self::FileUpload { custom_id, .. }
            | Self::RadioGroup { custom_id, .. }
            | Self::CheckboxGroup { custom_id, .. }
            | Self::Checkbox { custom_id, .. } => Some(custom_id),
            _ => None,
        }
    }
}

/// The data of a modal submission (`ModalSubmitInteractionData`).
#[derive(Debug, Clone)]
pub struct ModalSubmitInteractionData {
    /// The components and their values.
    pub components: Vec<ModalSubmitComponent>,
    /// The custom id of the modal.
    pub custom_id: String,
    /// What the values refer to (select menus and file uploads).
    pub resolved: Option<InteractionResolvedData>,
}

impl ModalSubmitInteractionData {
    /// The fields of the modal (inside rows and labels), in order.
    pub fn fields(&self) -> Vec<&ModalSubmitComponent> {
        fn walk<'a>(list: &'a [ModalSubmitComponent], out: &mut Vec<&'a ModalSubmitComponent>) {
            for c in list {
                match c {
                    ModalSubmitComponent::ActionRow { components, .. } => walk(components, out),
                    ModalSubmitComponent::Label { component, .. } => walk(std::slice::from_ref(component), out),
                    ModalSubmitComponent::TextDisplay { .. } | ModalSubmitComponent::Unknown(_) => {}
                    field => out.push(field),
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.components, &mut out);
        out
    }

    /// The field with a custom id.
    pub fn field(&self, custom_id: &str) -> Option<&ModalSubmitComponent> {
        self.fields().into_iter().find(|c| c.custom_id() == Some(custom_id))
    }
}
