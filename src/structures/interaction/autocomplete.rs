//! `AutocompleteInteraction`: a user typing an option that suggests its values.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::id::GuildId;
use crate::structures::interaction::{
    AutocompleteInteractionData, InteractionBase, InteractionChannel, interaction_kind,
};
use crate::structures::member::Member;
use crate::structures::user::User;
use crate::types::application_command::ApplicationCommandOptionChoice;
use crate::util::json;

/// An autocomplete request (Eris's `AutocompleteInteraction`), answered with
/// [`AutocompleteInteraction::result`]. Dereferences to [`InteractionBase`].
#[derive(Debug, Clone)]
pub struct AutocompleteInteraction {
    /// The common fields.
    pub base: InteractionBase,
    /// The channel.
    pub channel: InteractionChannel,
    /// The command and the options typed so far, as Discord sends them (`None` when they cannot
    /// be read).
    pub data: Option<AutocompleteInteractionData>,
    /// The guild, in a guild.
    pub guild_id: Option<GuildId>,
    /// The member who typed, in a guild.
    pub member: Option<Arc<Member>>,
    /// The user who typed, outside a guild.
    pub user: Option<Arc<User>>,
}

interaction_kind!(AutocompleteInteraction);

impl AutocompleteInteraction {
    /// An autocomplete interaction from its payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let base = InteractionBase::new(data, client);
        let channel = InteractionChannel::of(data, client);
        let member = data
            .get("member")
            .and_then(|m| base.resolve_member(m, Some(&channel), data, client));
        Self {
            data: json::typed(data, "data"),
            guild_id: json::id(data, "guild_id"),
            member,
            user: data.get("user").and_then(|u| client.users().update(u, client).ok()),
            channel,
            base,
        }
    }

    /// Answers with choices (Eris's `acknowledge`, see [`AutocompleteInteraction::result`]).
    pub async fn acknowledge(&self, choices: Vec<ApplicationCommandOptionChoice>) -> Result<()> {
        self.result(choices).await
    }

    /// Answers with the suggested choices (Eris's `result`).
    pub async fn result(&self, choices: Vec<ApplicationCommandOptionChoice>) -> Result<()> {
        self.base.choices(choices).await
    }
}
