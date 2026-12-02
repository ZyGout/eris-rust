//! Lobbies (Social SDK): lobbies, their members, their messages and their linked channel.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::id::{ApplicationId, ChannelId, LobbyId, MessageId, UserId};
use crate::rest::endpoints;
use crate::structures::lobby::Lobby;
use crate::structures::lobby_member::LobbyMember;
use crate::structures::message::MessageLobbyMember;
use crate::structures::user::User;
use crate::util::json::{self, JsonOut};

use super::items;

/// Key/value metadata of a lobby or a member.
pub type Metadata = BTreeMap<String, String>;

/// A lobby member to add or update (`LobbyMemberOptions`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LobbyMemberOptions {
    /// Extra display name (1-80 characters).
    pub additional_name: Option<Option<String>>,
    /// Lobby member flags.
    pub flags: Option<u64>,
    /// Metadata (1000 characters in total at most).
    pub metadata: Option<Option<Metadata>>,
}

/// A member in a bulk edit (`BulkEditLobbyMemberOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BulkEditLobbyMemberOptions {
    /// The user.
    pub id: UserId,
    /// Name, flags and metadata.
    pub member: LobbyMemberOptions,
    /// Whether to remove the member.
    pub remove_member: Option<bool>,
}

/// A lobby to create or edit (`LobbyOptions`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LobbyOptions {
    /// Lobby flags.
    pub flags: Option<Option<u64>>,
    /// Seconds before an idle lobby is deleted.
    pub idle_timeout_seconds: Option<u64>,
    /// Members.
    pub members: Option<Vec<BulkEditLobbyMemberOptions>>,
    /// Metadata.
    pub metadata: Option<Option<Metadata>>,
    /// Name.
    pub name: Option<Option<String>>,
    /// URL that receives the lobby's events instead of the application's.
    pub override_event_webhooks_url: Option<Option<String>>,
}

/// Options of [`Client::create_or_join_lobby`] (`CreateOrJoinLobbyOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreateOrJoinLobbyOptions {
    /// Lobby flags.
    pub flags: Option<Option<u64>>,
    /// Seconds before an idle lobby is deleted.
    pub idle_timeout_seconds: Option<Option<u64>>,
    /// Metadata of the lobby.
    pub lobby_metadata: Option<Option<Metadata>>,
    /// Metadata of the member.
    pub member_metadata: Option<Option<Metadata>>,
    /// Name.
    pub name: Option<Option<String>>,
    /// The secret that identifies the lobby.
    pub secret: String,
}

/// A lobby message to send (`LobbyMessageContent`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LobbyMessageContent {
    /// Text.
    pub content: String,
    /// Message flags.
    pub flags: Option<u64>,
    /// Metadata, or `null`.
    pub metadata: Option<Option<Metadata>>,
}

impl From<&str> for LobbyMessageContent {
    fn from(s: &str) -> Self {
        Self {
            content: s.to_string(),
            ..Self::default()
        }
    }
}

impl From<String> for LobbyMessageContent {
    fn from(s: String) -> Self {
        Self {
            content: s,
            ..Self::default()
        }
    }
}

/// An invite to a lobby's linked channel (`LobbyInvite`).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct LobbyInvite {
    /// The invite code.
    pub code: String,
}

/// A message of a lobby (`LobbyMessage`), converted by Eris.
#[derive(Debug, Clone)]
pub struct LobbyMessage {
    /// The application that sent it.
    pub application_id: Option<ApplicationId>,
    /// The author, merged into the user cache.
    pub author: Arc<User>,
    /// The channel.
    pub channel_id: Option<ChannelId>,
    /// Text.
    pub content: Option<String>,
    /// Message flags.
    pub flags: Option<u64>,
    /// Id.
    pub id: MessageId,
    /// The lobby.
    pub lobby_id: Option<LobbyId>,
    /// Lobby data of the author.
    pub lobby_member: Option<MessageLobbyMember>,
    /// Metadata.
    pub metadata: Option<Value>,
    /// Moderation metadata.
    pub moderation_metadata: Option<Value>,
    /// Kind.
    pub kind: Option<u64>,
}

/// Discord's form of a lobby member (Eris's `_formatLobbyMember`).
pub(crate) fn format_lobby_member(member: &LobbyMemberOptions, id: Option<UserId>, remove: Option<bool>) -> Value {
    JsonOut::new()
        .nullable("additional_name", &member.additional_name)
        .opt("flags", member.flags.as_ref())
        .opt("id", id.as_ref())
        .nullable("metadata", &member.metadata)
        .opt("remove_member", remove.as_ref())
        .build()
}

/// Discord's form of lobby options (Eris's `_formatLobby`).
pub(crate) fn format_lobby(options: &LobbyOptions) -> Value {
    let members = options.members.as_ref().map(|list| {
        Value::Array(
            list.iter()
                .map(|m| format_lobby_member(&m.member, Some(m.id), m.remove_member))
                .collect(),
        )
    });
    let mut out = JsonOut::new();
    out.nullable("flags", &options.flags)
        .opt("idle_timeout_seconds", options.idle_timeout_seconds.as_ref());
    if let Some(m) = members {
        out.put_json("members", m);
    }
    out.nullable("metadata", &options.metadata)
        .nullable("name", &options.name)
        .nullable("override_event_webhooks_url", &options.override_event_webhooks_url)
        .build()
}

impl Client {
    /// A lobby message from an answer (Eris's `_formatLobbyMessage`).
    pub(crate) fn lobby_message_from(&self, data: &Value) -> Result<LobbyMessage> {
        Ok(LobbyMessage {
            application_id: json::id(data, "application_id"),
            author: self.users().update(data.get("author").unwrap_or(&Value::Null), self)?,
            channel_id: json::id(data, "channel_id"),
            content: json::string(data, "content"),
            flags: json::uint(data, "flags"),
            id: json::id(data, "id").unwrap_or_default(),
            lobby_id: json::id(data, "lobby_id"),
            lobby_member: json::non_null(data, "lobby_member")
                .filter(|m| json::is_truthy(m))
                .map(|m| MessageLobbyMember {
                    additional_name: json::string(m, "additional_name"),
                }),
            metadata: data.get("metadata").cloned(),
            moderation_metadata: data.get("moderation_metadata").cloned(),
            kind: json::uint(data, "type"),
        })
    }

    /// Adds or updates a lobby member (Eris's `addLobbyMember`).
    pub async fn add_lobby_member(
        &self,
        lobby_id: LobbyId,
        user_id: UserId,
        options: LobbyMemberOptions,
    ) -> Result<LobbyMember> {
        let answer = self
            .call("PUT", endpoints::lobby_member(lobby_id, user_id))
            .body(format_lobby_member(&options, None, None))
            .send()
            .await?;
        Ok(LobbyMember::new(&answer, self, lobby_id))
    }

    /// Adds, updates or removes several lobby members (Eris's `bulkEditLobbyMembers`).
    pub async fn bulk_edit_lobby_members(
        &self,
        lobby_id: LobbyId,
        members: Vec<BulkEditLobbyMemberOptions>,
    ) -> Result<Vec<LobbyMember>> {
        let body = Value::Array(
            members
                .iter()
                .map(|m| format_lobby_member(&m.member, Some(m.id), m.remove_member))
                .collect(),
        );
        let answer = self
            .call("POST", endpoints::lobby_members_bulk(lobby_id))
            .body(body)
            .send()
            .await?;
        Ok(items(&answer).map(|m| LobbyMember::new(m, self, lobby_id)).collect())
    }

    /// Creates a lobby (Eris's `createLobby`).
    pub async fn create_lobby(&self, options: LobbyOptions) -> Result<Lobby> {
        let answer = self
            .call("POST", endpoints::LOBBIES.to_string())
            .body(format_lobby(&options))
            .send()
            .await?;
        Ok(Lobby::new(&answer, self))
    }

    /// Creates a lobby or joins the one with the same secret (Eris's `createOrJoinLobby`).
    pub async fn create_or_join_lobby(&self, options: CreateOrJoinLobbyOptions) -> Result<Lobby> {
        let body = JsonOut::new()
            .nullable("flags", &options.flags)
            .nullable("idle_timeout_seconds", &options.idle_timeout_seconds)
            .nullable("lobby_metadata", &options.lobby_metadata)
            .nullable("member_metadata", &options.member_metadata)
            .nullable("name", &options.name)
            .put("secret", &options.secret)
            .build();
        let answer = self
            .call("PUT", endpoints::LOBBIES.to_string())
            .body(body)
            .send()
            .await?;
        Ok(Lobby::new(&answer, self))
    }

    /// Creates an invite to the channel linked to a lobby, for one member (Eris's
    /// `createLobbyChannelInvite`).
    pub async fn create_lobby_channel_invite(&self, lobby_id: LobbyId, user_id: UserId) -> Result<LobbyInvite> {
        let answer = self
            .call("POST", endpoints::lobby_member_invites(lobby_id, user_id))
            .send()
            .await?;
        super::read(answer)
    }

    /// Sends a message to a lobby (Eris's `createLobbyMessage`).
    pub async fn create_lobby_message(
        &self,
        lobby_id: LobbyId,
        content: impl Into<LobbyMessageContent>,
    ) -> Result<LobbyMessage> {
        let content = content.into();
        let body = JsonOut::new()
            .put("content", &content.content)
            .opt("flags", content.flags.as_ref())
            .nullable("metadata", &content.metadata)
            .build();
        let answer = self
            .call("POST", endpoints::lobby_messages(lobby_id))
            .body(body)
            .send()
            .await?;
        self.lobby_message_from(&answer)
    }

    /// Deletes a lobby (Eris's `deleteLobby`).
    pub async fn delete_lobby(&self, lobby_id: LobbyId) -> Result<()> {
        self.call("DELETE", endpoints::lobby(lobby_id)).done().await
    }

    /// Edits a lobby (Eris's `editLobby`).
    pub async fn edit_lobby(&self, lobby_id: LobbyId, options: LobbyOptions) -> Result<Lobby> {
        let answer = self
            .call("PATCH", endpoints::lobby(lobby_id))
            .body(format_lobby(&options))
            .send()
            .await?;
        Ok(Lobby::new(&answer, self))
    }

    /// Links a lobby to a channel, or unlinks it with `None` (Eris's `editLobbyLinkedChannel`).
    /// `Some(None)` sends `null`.
    pub async fn edit_lobby_linked_channel(
        &self,
        lobby_id: LobbyId,
        channel_id: Option<Option<ChannelId>>,
    ) -> Result<Lobby> {
        let body = JsonOut::new().nullable("channel_id", &channel_id).build();
        let answer = self
            .call("PATCH", endpoints::lobby_channel_linking(lobby_id))
            .body(body)
            .send()
            .await?;
        Ok(Lobby::new(&answer, self))
    }

    /// Sets the moderation metadata of a lobby message (Eris's
    /// `editLobbyMessageModerationMetadata`); the metadata is the whole body, sent as is.
    pub async fn edit_lobby_message_moderation_metadata(
        &self,
        lobby_id: LobbyId,
        message_id: MessageId,
        metadata: Metadata,
    ) -> Result<()> {
        self.call(
            "PUT",
            endpoints::lobby_message_moderation_metadata(lobby_id, message_id),
        )
        .body(serde_json::to_value(metadata)?)
        .raw_body()
        .done()
        .await
    }

    /// Fetches a lobby (Eris's `getLobby`).
    pub async fn get_lobby(&self, lobby_id: LobbyId) -> Result<Lobby> {
        let answer = self.call("GET", endpoints::lobby(lobby_id)).send().await?;
        Ok(Lobby::new(&answer, self))
    }

    /// Lists the messages of a lobby (Eris's `getLobbyMessages`).
    pub async fn get_lobby_messages(&self, lobby_id: LobbyId, limit: Option<u64>) -> Result<Vec<LobbyMessage>> {
        let query = JsonOut::new().opt("limit", limit.as_ref()).build();
        let answer = self
            .call("GET", endpoints::lobby_messages(lobby_id))
            .body(query)
            .send()
            .await?;
        items(&answer).map(|m| self.lobby_message_from(m)).collect()
    }

    /// Leaves a lobby (Eris's `leaveLobby`).
    pub async fn leave_lobby(&self, lobby_id: LobbyId) -> Result<()> {
        self.call("DELETE", endpoints::lobby_member(lobby_id, "@me"))
            .done()
            .await
    }

    /// Removes a member from a lobby (Eris's `removeLobbyMember`).
    pub async fn remove_lobby_member(&self, lobby_id: LobbyId, user_id: UserId) -> Result<()> {
        self.call("DELETE", endpoints::lobby_member(lobby_id, user_id))
            .done()
            .await
    }
}

#[cfg(test)]
mod tests;
