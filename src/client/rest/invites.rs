//! Invites: creating, fetching and deleting them, and their target users.

use bytes::Bytes;
use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{InviteTargetType, InviteTargetUsersJobStatus};
use crate::error::Result;
use crate::id::{ApplicationId, ChannelId, GuildId, MessageId, RoleId, ScheduledEventId, UserId};
use crate::rest::{FileContent, RequestFiles, endpoints};
use crate::structures::invite::Invite;
use crate::util::json::{self, JsonOut};

use super::items;

/// Options of [`Client::create_channel_invite`] (`CreateChannelInviteOptions`, which extends
/// `CreateInviteOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreateChannelInviteOptions {
    /// Seconds before the invite expires (0: never).
    pub max_age: Option<u64>,
    /// Maximum number of uses (0: unlimited).
    pub max_uses: Option<u64>,
    /// Whether members joined through it are temporary.
    pub temporary: Option<bool>,
    /// Whether to create a new invite rather than reuse a similar one.
    pub unique: Option<bool>,
    /// Roles given to the users who join.
    pub role_ids: Option<Vec<RoleId>>,
    /// The embedded application of an activity invite.
    pub target_application_id: Option<ApplicationId>,
    /// The kind of target.
    pub target_type: Option<InviteTargetType>,
    /// The user whose stream is the target.
    pub target_user_id: Option<UserId>,
    /// The only users who can use the invite.
    pub target_user_ids: Option<Vec<UserId>>,
    /// The only users who can use the invite, as a CSV file (sent as multipart).
    pub target_users_file: Option<TargetUsers>,
}

/// The target users of an invite: ids, or a CSV file as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetUsers {
    /// A list of user ids, written as a `user_id` CSV.
    Ids(Vec<UserId>),
    /// A CSV file, sent as is.
    Csv(Bytes),
}

/// Options of [`Client::get_invite`] (`GetInviteOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetInviteOptions {
    /// A scheduled event to include.
    pub guild_scheduled_event_id: Option<ScheduledEventId>,
    /// The channel the invite targets.
    pub target_channel_id: Option<ChannelId>,
    /// The message the invite targets.
    pub target_message_id: Option<MessageId>,
    /// Whether to include approximate member counts.
    pub with_counts: Option<bool>,
}

/// The status of the job that processes an invite's target users (`InviteTargetUsersJob`),
/// converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteTargetUsersJob {
    /// When the job finished (Unix milliseconds).
    pub completed_at: Option<u64>,
    /// When the job started (Unix milliseconds).
    pub created_at: Option<u64>,
    /// The error, when it failed.
    pub error_message: Option<String>,
    /// Users processed so far.
    pub processed_users: Option<u64>,
    /// Status.
    pub status: Option<InviteTargetUsersJobStatus>,
    /// Users in the file.
    pub total_users: Option<u64>,
}

/// The CSV file of target users (Eris's `_formatTargetUsersFile`).
pub(crate) fn format_target_users_file(users: &TargetUsers) -> FileContent {
    let file = match users {
        TargetUsers::Csv(bytes) => bytes.clone(),
        TargetUsers::Ids(ids) => {
            let list: Vec<String> = ids.iter().map(ToString::to_string).collect();
            Bytes::from(format!("user_id\n{}", list.join("\n")))
        }
    };
    FileContent {
        file,
        name: "target_users.csv".to_string(),
        field_name: Some("target_users_file".to_string()),
    }
}

impl Client {
    /// Creates an invite to a channel (Eris's `createChannelInvite`). With a target users file,
    /// the request is multipart with the options in `payload_json`.
    pub async fn create_channel_invite(
        &self,
        channel_id: ChannelId,
        options: CreateChannelInviteOptions,
        reason: Option<&str>,
    ) -> Result<Invite> {
        let payload = JsonOut::new()
            .opt("max_age", options.max_age.as_ref())
            .opt("max_uses", options.max_uses.as_ref())
            .opt("role_ids", options.role_ids.as_ref())
            .opt("target_application_id", options.target_application_id.as_ref())
            .opt("target_type", options.target_type.as_ref())
            .opt("target_user_id", options.target_user_id.as_ref())
            .opt("target_user_ids", options.target_user_ids.as_ref())
            .opt("temporary", options.temporary.as_ref())
            .opt("unique", options.unique.as_ref())
            .build();
        let call = self.call("POST", endpoints::channel_invites(channel_id));
        let call = match &options.target_users_file {
            Some(users) => call
                .body(json!({ "payload_json": payload }))
                .files(Some(RequestFiles::One(format_target_users_file(users)))),
            None => call.body(payload),
        };
        let answer = call.reason(reason).send().await?;
        Ok(Invite::new(&answer, self))
    }

    /// Fetches an invite by code (Eris's `getInvite`).
    pub async fn get_invite(&self, code: &str, options: GetInviteOptions) -> Result<Invite> {
        let query = JsonOut::new()
            .opt("guild_scheduled_event_id", options.guild_scheduled_event_id.as_ref())
            .opt("target_channel_id", options.target_channel_id.as_ref())
            .opt("target_message_id", options.target_message_id.as_ref())
            .opt("with_counts", options.with_counts.as_ref())
            .build();
        let answer = self.call("GET", endpoints::invite(code)).body(query).send().await?;
        Ok(Invite::new(&answer, self))
    }

    /// Deletes an invite (Eris's `deleteInvite`).
    pub async fn delete_invite(&self, code: &str, reason: Option<&str>) -> Result<()> {
        self.call("DELETE", endpoints::invite(code)).reason(reason).done().await
    }

    /// Lists the invites of a channel (Eris's `getChannelInvites`).
    pub async fn get_channel_invites(&self, channel_id: ChannelId) -> Result<Vec<Invite>> {
        let answer = self.call("GET", endpoints::channel_invites(channel_id)).send().await?;
        Ok(items(&answer).map(|i| Invite::new(i, self)).collect())
    }

    /// Lists the invites of a guild (Eris's `getGuildInvites`).
    pub async fn get_guild_invites(&self, guild_id: GuildId) -> Result<Vec<Invite>> {
        let answer = self.call("GET", endpoints::guild_invites(guild_id)).send().await?;
        Ok(items(&answer).map(|i| Invite::new(i, self)).collect())
    }

    /// Adds a target user to an invite (Eris's `addInviteTargetUser`).
    pub async fn add_invite_target_user(&self, code: &str, user_id: UserId) -> Result<()> {
        self.call("PUT", endpoints::invite_target_user(code, user_id))
            .done()
            .await
    }

    /// Removes a target user from an invite (Eris's `removeInviteTargetUser`).
    pub async fn remove_invite_target_user(&self, code: &str, user_id: UserId) -> Result<()> {
        self.call("DELETE", endpoints::invite_target_user(code, user_id))
            .done()
            .await
    }

    /// Adds several target users to an invite (Eris's `bulkAddInviteTargetUsers`).
    pub async fn bulk_add_invite_target_users(&self, code: &str, user_ids: Vec<UserId>) -> Result<()> {
        self.call("POST", endpoints::invite_target_users_bulk_add(code))
            .body(json!({ "user_ids": user_ids }))
            .done()
            .await
    }

    /// Removes several target users from an invite (Eris's `bulkRemoveInviteTargetUsers`).
    pub async fn bulk_remove_invite_target_users(&self, code: &str, user_ids: Vec<UserId>) -> Result<()> {
        self.call("POST", endpoints::invite_target_users_bulk_delete(code))
            .body(json!({ "user_ids": user_ids }))
            .done()
            .await
    }

    /// Replaces the target users of an invite with a CSV file (Eris's `editInviteTargetUsers`).
    pub async fn edit_invite_target_users(&self, code: &str, users: TargetUsers) -> Result<()> {
        self.call("PUT", endpoints::invite_target_users(code))
            .files(Some(RequestFiles::One(format_target_users_file(&users))))
            .done()
            .await
    }

    /// Fetches the target users of an invite as ids (Eris's `getInviteTargetUsers`): the CSV
    /// answer without empty lines and its `user_id` header.
    pub async fn get_invite_target_users(&self, code: &str) -> Result<Vec<String>> {
        let answer = self.call("GET", endpoints::invite_target_users(code)).send().await?;
        let Value::String(csv) = answer else {
            return Ok(Vec::new());
        };
        Ok(csv
            .split('\n')
            .map(|line| line.trim())
            .filter(|line| !line.is_empty() && *line != "user_id")
            .map(str::to_string)
            .collect())
    }

    /// Fetches the status of the target users job of an invite (Eris's
    /// `getInviteTargetUsersJobStatus`).
    pub async fn get_invite_target_users_job_status(&self, code: &str) -> Result<InviteTargetUsersJob> {
        let job = self
            .call("GET", endpoints::invite_target_users_job_status(code))
            .send()
            .await?;
        let time = |key: &str| {
            json::non_null(&job, key)
                .filter(|v| json::is_truthy(v))
                .and_then(|_| json::timestamp(&job, key))
        };
        Ok(InviteTargetUsersJob {
            completed_at: time("completed_at"),
            created_at: time("created_at"),
            error_message: json::string(&job, "error_message"),
            processed_users: json::uint(&job, "processed_users"),
            status: json::uint(&job, "status").map(InviteTargetUsersJobStatus::from_value),
            total_users: json::uint(&job, "total_users"),
        })
    }
}

#[cfg(test)]
mod tests;
