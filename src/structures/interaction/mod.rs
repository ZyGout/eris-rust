//! Interactions: [`Interaction`] (Eris's `Interaction.from`) and its kinds, ping, command,
//! component, autocomplete, modal submission and unknown, with their responses.

use std::fmt;
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::client::{Client, ClientRef};
use crate::constants::{ApplicationIntegrationType, ChannelType, InteractionContextType, InteractionType};
use crate::id::{ApplicationId, ChannelId, GuildId, InteractionId};
use crate::structures::channel::{AnyChannel, Channel};
use crate::structures::entitlement::Entitlement;
use crate::structures::guild::Guild;
use crate::structures::member::{Member, MemberCtx};
use crate::structures::message::Message;
use crate::structures::permission::Permission;
use crate::structures::permission_overwrite::PermissionOverwrite;
use crate::structures::role::Role;
use crate::structures::user::User;
use crate::types::message::AuthorizingIntegrationOwners;
use crate::util::collection::{Collection, ToJson};
use crate::util::json;

pub mod autocomplete;
pub mod command;
pub mod component;
pub mod data;
pub mod modal_submit;
pub mod ping;
mod responses;
pub mod unknown;

pub use autocomplete::AutocompleteInteraction;
pub use command::CommandInteraction;
pub use component::ComponentInteraction;
pub use data::*;
pub use modal_submit::ModalSubmitInteraction;
pub use ping::PingInteraction;
pub use unknown::UnknownInteraction;

/// The fields of every interaction (Eris's `Interaction`). The kinds dereference to it.
pub struct InteractionBase {
    /// The id.
    pub id: InteractionId,
    /// The application the interaction is for.
    pub application_id: ApplicationId,
    /// The token of the interaction, valid for 15 minutes.
    pub token: String,
    /// The type.
    pub kind: InteractionType,
    /// Always 1.
    pub version: u64,
    /// Shared by every clone: a copy of an interaction is the same interaction, so an answer
    /// through one copy counts for all of them (Eris has one object).
    acknowledged: Arc<AtomicBool>,
    /// The bot's permissions in the channel.
    pub app_permissions: Option<Permission>,
    /// The largest attachment the response may have, in bytes.
    pub attachment_size_limit: Option<u64>,
    /// The installations that authorized the interaction.
    pub authorizing_integration_owners: AuthorizingIntegrationOwners,
    /// Where the interaction was triggered (`None` for Discord's `null` or when absent).
    pub context: Option<InteractionContextType>,
    /// The entitlements of the user and guild for the application.
    pub entitlements: Vec<Entitlement>,
    /// The locale of the guild.
    pub guild_locale: Option<String>,
    /// The locale of the user.
    pub locale: Option<String>,
    partial_guild: OnceLock<Arc<Guild>>,
    pub(crate) client: ClientRef,
}

impl Clone for InteractionBase {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            application_id: self.application_id,
            token: self.token.clone(),
            kind: self.kind,
            version: self.version,
            acknowledged: Arc::clone(&self.acknowledged),
            app_permissions: self.app_permissions,
            attachment_size_limit: self.attachment_size_limit,
            authorizing_integration_owners: self.authorizing_integration_owners,
            context: self.context,
            entitlements: self.entitlements.clone(),
            guild_locale: self.guild_locale.clone(),
            locale: self.locale.clone(),
            partial_guild: self.partial_guild.clone(),
            client: self.client.clone(),
        }
    }
}

/// Every field but the token: the token answers the interaction for 15 minutes, so it stays out
/// of logs (`finish_non_exhaustive` marks it as hidden).
impl fmt::Debug for InteractionBase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InteractionBase")
            .field("id", &self.id)
            .field("application_id", &self.application_id)
            .field("kind", &self.kind)
            .field("version", &self.version)
            .field("acknowledged", &self.acknowledged())
            .field("app_permissions", &self.app_permissions)
            .field("attachment_size_limit", &self.attachment_size_limit)
            .field("authorizing_integration_owners", &self.authorizing_integration_owners)
            .field("context", &self.context)
            .field("entitlements", &self.entitlements)
            .field("guild_locale", &self.guild_locale)
            .field("locale", &self.locale)
            .finish_non_exhaustive()
    }
}

/// `{ id, createdAt }`: Eris's interactions inherit `Base.toJSON` with no property of their own.
impl ToJson for InteractionBase {
    fn to_json(&self) -> Value {
        json::JsonOut::with_id(self.id.get()).build()
    }
}

/// `{ id, createdAt }`, as every kind.
impl ToJson for Interaction {
    fn to_json(&self) -> Value {
        self.base().to_json()
    }
}

/// `[Interaction id]`.
impl fmt::Display for InteractionBase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[Interaction {}]", self.id)
    }
}

impl InteractionBase {
    /// The common fields of an interaction payload; `acknowledged` starts `false`.
    pub fn new(data: &Value, client: &Client) -> Self {
        let owners = data.get("authorizing_integration_owners").unwrap_or(&Value::Null);
        let owner = |kind: ApplicationIntegrationType| json::id(owners, &kind.value().to_string());
        Self {
            id: json::id(data, "id").unwrap_or_default(),
            application_id: json::id(data, "application_id").unwrap_or_default(),
            token: json::string(data, "token").unwrap_or_default(),
            kind: InteractionType::from_value(json::uint(data, "type").unwrap_or(0)),
            version: json::uint(data, "version").unwrap_or(0),
            acknowledged: Arc::new(AtomicBool::new(false)),
            app_permissions: data.get("app_permissions").map(Permission::from_json),
            attachment_size_limit: json::uint(data, "attachment_size_limit"),
            authorizing_integration_owners: AuthorizingIntegrationOwners {
                guild_install: owner(ApplicationIntegrationType::GuildInstall),
                user_install: owner(ApplicationIntegrationType::UserInstall),
            },
            context: json::uint(data, "context").map(InteractionContextType::from_value),
            entitlements: data
                .get("entitlements")
                .and_then(Value::as_array)
                .map(|list| list.iter().map(|e| Entitlement::new(e, client)).collect())
                .unwrap_or_default(),
            guild_locale: json::string(data, "guild_locale"),
            locale: json::string(data, "locale"),
            partial_guild: OnceLock::new(),
            client: client.handle(),
        }
    }

    /// The client that built the interaction, while it exists (Eris's `_client`).
    pub fn client(&self) -> Option<Client> {
        self.client.get()
    }

    /// Whether the interaction has been answered.
    pub fn acknowledged(&self) -> bool {
        self.acknowledged.load(Ordering::SeqCst)
    }

    /// Marks the interaction answered (Eris's `update`, called after the first response).
    pub fn update(&self) {
        self.acknowledged.store(true, Ordering::SeqCst);
    }

    /// A channel of the resolved data (Eris's `_resolveChannel`): a DM or group DM without
    /// recipients becomes a bare [`Channel`]; another channel without `guild_id` takes the
    /// interaction's; a guild channel (not a thread) without overwrites gets a copy of the
    /// cached channel's (empty when not cached), so nothing done through the interaction
    /// reaches the cache.
    pub(crate) fn resolve_channel(&self, channel: &Value, data: &Value, client: &Client) -> InteractionResolvedChannel {
        let kind = ChannelType::from_value(json::uint(channel, "type").unwrap_or(u64::MAX));
        let resolved = if channel.get("recipients").is_none() && matches!(kind, ChannelType::Dm | ChannelType::GroupDm)
        {
            AnyChannel::Unknown(Channel::new(channel, client))
        } else {
            let filled;
            let payload = match data.get("guild_id") {
                Some(guild_id) if channel.get("guild_id").is_none() => {
                    let mut copy = channel.clone();
                    if let Some(obj) = copy.as_object_mut() {
                        obj.insert("guild_id".to_string(), guild_id.clone());
                    }
                    filled = copy;
                    &filled
                }
                _ => channel,
            };
            let mut built = AnyChannel::from_payload(payload, client);
            if let Some(slot) = built.permission_overwrites_slot()
                && slot.is_none()
            {
                let copy = Collection::<PermissionOverwrite>::new(None);
                if let Some(cached) = client
                    .get_channel(json::id(channel, "id").unwrap_or_default())
                    .and_then(|c| c.permission_overwrites().cloned())
                {
                    for overwrite in cached.values() {
                        copy.add((*overwrite).clone(), false);
                    }
                }
                *slot = Some(copy);
            }
            built
        };
        InteractionResolvedChannel {
            channel: resolved,
            permissions: channel.get("permissions").map(Permission::from_json),
            app_permissions: channel.get("app_permissions").map(Permission::from_json),
        }
    }

    /// The guild of the interaction (Eris's `_resolveGuild`): the guild of the cached channel,
    /// else the cached guild, else a guild built once from the partial `guild` of the payload.
    pub(crate) fn resolve_guild(
        &self,
        channel: Option<&InteractionChannel>,
        data: &Value,
        client: &Client,
    ) -> Arc<Guild> {
        if let Some(guild) = channel
            .and_then(InteractionChannel::cached)
            .and_then(AnyChannel::guild_id)
            .and_then(|g| client.guilds().get(&g))
        {
            return guild;
        }
        let guild_id: Option<GuildId> = json::id(data, "guild_id");
        if let Some(guild) = guild_id.and_then(|g| client.guilds().get(&g)) {
            return guild;
        }
        Arc::clone(self.partial_guild.get_or_init(|| {
            let mut partial = data
                .get("guild")
                .cloned()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}));
            if let Some(obj) = partial.as_object_mut() {
                obj.insert("id".to_string(), data.get("guild_id").cloned().unwrap_or(Value::Null));
            }
            Arc::new(Guild::new(&partial, client))
        }))
    }

    /// The member of the interaction, merged into the member cache of its guild (Eris's
    /// `_resolveMember`).
    pub(crate) fn resolve_member(
        &self,
        member: &Value,
        channel: Option<&InteractionChannel>,
        data: &Value,
        client: &Client,
    ) -> Option<Arc<Member>> {
        let mut member = member.clone();
        if let Some(user_id) = member.get("user").and_then(|u| u.get("id")).cloned()
            && let Some(obj) = member.as_object_mut()
        {
            obj.insert("id".to_string(), user_id);
        }
        let guild = self.resolve_guild(channel, data, client);
        let ctx = MemberCtx {
            client,
            guild: Some((guild.id, &guild.voice_states)),
        };
        match guild.members.update(&member, ctx) {
            Ok(member) => {
                guild.sync_voice_member(&member);
                Some(member)
            }
            Err(e) => {
                client.warn(format!("Could not resolve the member of {self}: {e}"));
                None
            }
        }
    }

    /// The resolved data of a payload (`data.resolved`), each part converted as Eris does.
    pub(crate) fn resolve_data(
        &self,
        resolved: &Value,
        channel: Option<&InteractionChannel>,
        data: &Value,
        client: &Client,
    ) -> InteractionResolvedData {
        fn entries(v: &Value, key: &str) -> Option<Vec<(String, Value)>> {
            v.get(key)
                .and_then(Value::as_object)
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        }
        fn key<T: From<u64>>(k: &str) -> T {
            T::from(k.parse::<u64>().unwrap_or(0))
        }
        let users = entries(resolved, "users").map(|list| {
            list.into_iter()
                .filter_map(|(id, user)| client.users().update(&user, client).ok().map(|u| (key(&id), u)))
                .collect::<IndexMap<_, Arc<User>>>()
        });
        let members = entries(resolved, "members").map(|list| {
            list.into_iter()
                .filter_map(|(id, mut member)| {
                    if let Some(obj) = member.as_object_mut() {
                        obj.insert("id".to_string(), Value::String(id.clone()));
                        obj.insert("user".to_string(), json!({ "id": id }));
                    }
                    self.resolve_member(&member, channel, data, client)
                        .map(|m| (key(&id), m))
                })
                .collect::<IndexMap<_, _>>()
        });
        let roles = entries(resolved, "roles").map(|list| {
            let guild = self.resolve_guild(channel, data, client);
            list.into_iter()
                .map(|(id, role)| (key(&id), Role::new(&role, guild.id, client)))
                .collect::<IndexMap<_, _>>()
        });
        let channels = entries(resolved, "channels").map(|list| {
            list.into_iter()
                .map(|(id, c)| (key::<ChannelId>(&id), self.resolve_channel(&c, data, client)))
                .collect::<IndexMap<_, _>>()
        });
        let messages = entries(resolved, "messages").map(|list| {
            list.into_iter()
                .map(|(id, m)| (key(&id), Message::new(&m, client)))
                .collect::<IndexMap<_, _>>()
        });
        let attachments = entries(resolved, "attachments").map(|list| {
            list.into_iter()
                .filter_map(|(id, a)| serde_json::from_value(a).ok().map(|a| (key(&id), a)))
                .collect::<IndexMap<_, _>>()
        });
        InteractionResolvedData {
            attachments,
            channels,
            members,
            messages,
            roles,
            users,
        }
    }
}

/// The channel of an interaction (`channel` of the Eris classes): the cached channel, or only
/// its id (Eris's `{ id }`).
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum InteractionChannel {
    /// The cached channel, as it was when the interaction arrived.
    Cached(AnyChannel),
    /// The channel is not cached.
    Uncached {
        /// The channel.
        id: ChannelId,
    },
}

impl InteractionChannel {
    /// The cached channel of `channel_id`, or its id (Eris's
    /// `client.getChannel(data.channel_id) || { id: data.channel_id }`).
    pub(crate) fn of(data: &Value, client: &Client) -> Self {
        let id: ChannelId = json::id(data, "channel_id").unwrap_or_default();
        match client.get_channel(id) {
            Some(channel) => Self::Cached(channel),
            None => Self::Uncached { id },
        }
    }

    /// The channel id.
    pub fn id(&self) -> ChannelId {
        match self {
            Self::Cached(c) => c.id(),
            Self::Uncached { id } => *id,
        }
    }

    /// The cached channel.
    pub fn cached(&self) -> Option<&AnyChannel> {
        match self {
            Self::Cached(c) => Some(c),
            Self::Uncached { .. } => None,
        }
    }
}

/// An interaction of any kind (`AnyInteraction`, plus [`UnknownInteraction`]), as Eris's
/// `Interaction.from` builds it. Dereferences to the common fields.
///
/// Interactions are delivered behind an `Arc`, so the size of the variants does not matter.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum Interaction {
    /// `PING`.
    Ping(PingInteraction),
    /// `APPLICATION_COMMAND`.
    Command(CommandInteraction),
    /// `MESSAGE_COMPONENT`.
    Component(ComponentInteraction),
    /// `APPLICATION_COMMAND_AUTOCOMPLETE`.
    Autocomplete(AutocompleteInteraction),
    /// `MODAL_SUBMIT`.
    ModalSubmit(ModalSubmitInteraction),
    /// Any other type.
    Unknown(UnknownInteraction),
}

/// The string form of the interaction's class (`[CommandInteraction id]`...), as Eris's
/// `toString`.
impl fmt::Display for Interaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Interaction::Ping(i) => i.fmt(f),
            Interaction::Command(i) => i.fmt(f),
            Interaction::Component(i) => i.fmt(f),
            Interaction::Autocomplete(i) => i.fmt(f),
            Interaction::ModalSubmit(i) => i.fmt(f),
            Interaction::Unknown(i) => i.fmt(f),
        }
    }
}

impl Interaction {
    /// The interaction of a payload, by its type (Eris's `Interaction.from`); an unknown type
    /// emits a warning and gives an [`UnknownInteraction`].
    pub fn from_payload(data: &Value, client: &Client) -> Self {
        match InteractionType::from_value(json::uint(data, "type").unwrap_or(0)) {
            InteractionType::Ping => Self::Ping(PingInteraction::new(data, client)),
            InteractionType::ApplicationCommand => Self::Command(CommandInteraction::new(data, client)),
            InteractionType::MessageComponent => Self::Component(ComponentInteraction::new(data, client)),
            InteractionType::ApplicationCommandAutocomplete => {
                Self::Autocomplete(AutocompleteInteraction::new(data, client))
            }
            InteractionType::ModalSubmit => Self::ModalSubmit(ModalSubmitInteraction::new(data, client)),
            _ => {
                let kind = data
                    .get("type")
                    .map(Value::to_string)
                    .unwrap_or_else(|| "undefined".to_string());
                // Eris prints the whole payload; its token answers the interaction for 15
                // minutes, so it is replaced here, as the port keeps tokens out of logs.
                let mut shown = data.clone();
                if let Some(token) = shown.get_mut("token").filter(|t| t.is_string()) {
                    *token = Value::String("[REDACTED]".into());
                }
                client.warn(format!("Unknown interaction type: {kind}\n{shown}"));
                Self::Unknown(UnknownInteraction::new(data, client))
            }
        }
    }

    /// The common fields.
    pub fn base(&self) -> &InteractionBase {
        match self {
            Self::Ping(i) => &i.base,
            Self::Command(i) => &i.base,
            Self::Component(i) => &i.base,
            Self::Autocomplete(i) => &i.base,
            Self::ModalSubmit(i) => &i.base,
            Self::Unknown(i) => &i.base,
        }
    }
}

impl Deref for Interaction {
    type Target = InteractionBase;
    fn deref(&self) -> &InteractionBase {
        self.base()
    }
}

macro_rules! interaction_kind {
    ($name:ident) => {
        impl std::ops::Deref for $name {
            type Target = $crate::structures::interaction::InteractionBase;
            fn deref(&self) -> &Self::Target {
                &self.base
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "[{} {}]", stringify!($name), self.base.id)
            }
        }

        /// `{ id, createdAt }` (Eris's `Base.toJSON`).
        impl $crate::util::collection::ToJson for $name {
            fn to_json(&self) -> serde_json::Value {
                $crate::util::collection::ToJson::to_json(&self.base)
            }
        }
    };
}
pub(crate) use interaction_kind;

#[cfg(test)]
mod tests;
