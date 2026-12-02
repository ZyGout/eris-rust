//! Channels: creating, editing, deleting and ordering them, their permission overwrites, group
//! and DM channels, typing, following and voice statuses.

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{
    ChannelFlags, ChannelType, ForumLayoutType, PermissionOverwriteType, Permissions, SortOrderType,
    ThreadSearchTagSetting, VideoQualityMode,
};
use crate::error::{Error, Result};
use crate::id::{ChannelId, GuildId, RoleId, Snowflake, UserId, WebhookId};
use crate::rest::endpoints;
use crate::structures::channel::AnyChannel;
use crate::structures::dm_channel::DmChannel;
use crate::structures::group_channel::GroupChannel;
use crate::structures::permission::Permission;
use crate::types::channel::{AutoArchiveDuration, DefaultReactionEmoji, ForumTag, Overwrite};
use crate::util::json::JsonOut;

use super::items;

/// Options of [`Client::create_channel`] (`CreateChannelOptions`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreateChannelOptions {
    /// Tags of a forum or media channel.
    pub available_tags: Option<Vec<ForumTag>>,
    /// Bitrate of a voice channel.
    pub bitrate: Option<u64>,
    /// Default archive duration of new threads.
    pub default_auto_archive_duration: Option<AutoArchiveDuration>,
    /// Default layout of a forum channel.
    pub default_forum_layout: Option<ForumLayoutType>,
    /// Default reaction of forum and media posts.
    pub default_reaction_emoji: Option<DefaultReactionEmoji>,
    /// Default sort order of forum and media posts.
    pub default_sort_order: Option<SortOrderType>,
    /// Whether tag searches match all or some tags.
    pub default_tag_setting: Option<Option<ThreadSearchTagSetting>>,
    /// Slow mode of new threads.
    pub default_thread_rate_limit_per_user: Option<u64>,
    /// Whether the channel is age-restricted.
    pub nsfw: Option<bool>,
    /// Parent category.
    pub parent_id: Option<ChannelId>,
    /// Permission overwrites.
    pub permission_overwrites: Option<Vec<Overwrite>>,
    /// Sorting position.
    pub position: Option<i64>,
    /// Slow mode, in seconds.
    pub rate_limit_per_user: Option<u64>,
    /// Audit log reason.
    pub reason: Option<String>,
    /// Voice region (`null`: automatic).
    pub rtc_region: Option<Option<String>>,
    /// Topic.
    pub topic: Option<String>,
    /// User limit of a voice channel.
    pub user_limit: Option<u64>,
    /// Camera quality of a voice channel.
    pub video_quality_mode: Option<VideoQualityMode>,
}

/// Options of [`Client::edit_channel`]: every field of Eris's channel edit options, of which
/// each kind of channel takes its own (`EditGuildChannelOptions | EditGroupChannelOptions`).
/// `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditChannelOptions {
    /// Tags applied to a forum or media post.
    pub applied_tags: Option<Vec<Snowflake>>,
    /// Whether a thread is archived.
    pub archived: Option<bool>,
    /// Archive duration of a thread.
    pub auto_archive_duration: Option<AutoArchiveDuration>,
    /// Tags of a forum or media channel.
    pub available_tags: Option<Vec<ForumTag>>,
    /// Bitrate of a voice channel.
    pub bitrate: Option<Option<u64>>,
    /// Default archive duration of new threads.
    pub default_auto_archive_duration: Option<Option<AutoArchiveDuration>>,
    /// Default layout of a forum channel.
    pub default_forum_layout: Option<Option<ForumLayoutType>>,
    /// Default reaction of forum and media posts.
    pub default_reaction_emoji: Option<Option<DefaultReactionEmoji>>,
    /// Default sort order of forum and media posts.
    pub default_sort_order: Option<Option<SortOrderType>>,
    /// Whether tag searches match all or some tags.
    pub default_tag_setting: Option<Option<ThreadSearchTagSetting>>,
    /// Slow mode of new threads.
    pub default_thread_rate_limit_per_user: Option<Option<u64>>,
    /// Channel flags.
    pub flags: Option<ChannelFlags>,
    /// Icon of a group DM (data URI).
    pub icon: Option<Option<String>>,
    /// Whether non-moderators can add members to a private thread.
    pub invitable: Option<bool>,
    /// The new type, to turn a text channel into an announcement channel or back (sent as
    /// `type`, which index.d.ts declares and Eris leaves out).
    pub kind: Option<ChannelType>,
    /// Whether only moderators can unarchive a thread.
    pub locked: Option<bool>,
    /// Name.
    pub name: Option<String>,
    /// Whether the channel is age-restricted.
    pub nsfw: Option<Option<bool>>,
    /// Parent category.
    pub parent_id: Option<Option<ChannelId>>,
    /// Permission overwrites.
    pub permission_overwrites: Option<Vec<Overwrite>>,
    /// Sorting position.
    pub position: Option<i64>,
    /// Slow mode, in seconds.
    pub rate_limit_per_user: Option<Option<u64>>,
    /// Voice region (`null`: automatic).
    pub rtc_region: Option<Option<String>>,
    /// Topic.
    pub topic: Option<Option<String>>,
    /// User limit of a voice channel.
    pub user_limit: Option<Option<u64>>,
    /// Camera quality of a voice channel.
    pub video_quality_mode: Option<Option<VideoQualityMode>>,
}

/// `EditChannelOptionsBase`: name, position and overwrites of [`EditChannelOptions`].
pub type EditChannelOptionsBase = EditChannelOptions;
/// `EditForumChannelOptions`, part of [`EditChannelOptions`].
pub type EditForumChannelOptions = EditChannelOptions;
/// `EditMediaChannelOptions`, part of [`EditChannelOptions`].
pub type EditMediaChannelOptions = EditChannelOptions;
/// `EditNewsChannelOptions`, part of [`EditChannelOptions`].
pub type EditNewsChannelOptions = EditChannelOptions;
/// `EditTextChannelOptions`, part of [`EditChannelOptions`].
pub type EditTextChannelOptions = EditChannelOptions;
/// `EditThreadChannelOptions`, part of [`EditChannelOptions`].
pub type EditThreadChannelOptions = EditChannelOptions;
/// `EditVoiceChannelOptions`, part of [`EditChannelOptions`].
pub type EditVoiceChannelOptions = EditChannelOptions;
/// `EditGroupChannelOptions`, part of [`EditChannelOptions`].
pub type EditGroupChannelOptions = EditChannelOptions;

/// Where to move a channel (`EditChannelPositionOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditChannelPositionOptions {
    /// Whether to sync the permissions with the new parent.
    pub lock_permissions: Option<bool>,
    /// The new parent category.
    pub parent_id: Option<ChannelId>,
}

/// One channel of [`Client::edit_channel_positions`] (`ChannelPosition`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChannelPosition {
    /// The channel.
    pub id: ChannelId,
    /// Its new position.
    pub position: Option<i64>,
    /// Whether to sync the permissions with the new parent.
    pub lock_permissions: Option<bool>,
    /// The new parent category.
    pub parent_id: Option<ChannelId>,
}

/// Options of [`Client::add_group_recipient`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AddGroupRecipientOptions {
    /// The user's OAuth2 access token (with the `gdm.join` scope).
    pub access_token: String,
    /// The nickname to give the user.
    pub nick: Option<String>,
}

/// Options of [`Client::create_group_channel`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreateGroupChannelOptions {
    /// OAuth2 access tokens of the users (with the `gdm.join` scope).
    pub access_tokens: Vec<String>,
    /// Nicknames by user id.
    pub nicks: Option<std::collections::BTreeMap<String, String>>,
}

/// A followed announcement channel (`ChannelFollow`).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ChannelFollow {
    /// The followed channel.
    pub channel_id: ChannelId,
    /// The webhook created in the target channel.
    pub webhook_id: WebhookId,
}

impl Client {
    /// Creates a guild channel (Eris's `createChannel`).
    pub async fn create_channel(
        &self,
        guild_id: GuildId,
        name: &str,
        kind: Option<ChannelType>,
        options: CreateChannelOptions,
    ) -> Result<AnyChannel> {
        let body = JsonOut::new()
            .put("name", name)
            .opt("type", kind.as_ref())
            .opt("available_tags", options.available_tags.as_ref())
            .opt("bitrate", options.bitrate.as_ref())
            .opt(
                "default_auto_archive_duration",
                options.default_auto_archive_duration.as_ref(),
            )
            .opt("default_forum_layout", options.default_forum_layout.as_ref())
            .opt("default_reaction_emoji", options.default_reaction_emoji.as_ref())
            .opt("default_sort_order", options.default_sort_order.as_ref())
            .nullable("default_tag_setting", &options.default_tag_setting)
            .opt(
                "default_thread_rate_limit_per_user",
                options.default_thread_rate_limit_per_user.as_ref(),
            )
            .opt("nsfw", options.nsfw.as_ref())
            .opt("parent_id", options.parent_id.as_ref())
            .opt("permission_overwrites", options.permission_overwrites.as_ref())
            .opt("position", options.position.as_ref())
            .opt("rate_limit_per_user", options.rate_limit_per_user.as_ref())
            .nullable("rtc_region", &options.rtc_region)
            .opt("topic", options.topic.as_ref())
            .opt("user_limit", options.user_limit.as_ref())
            .opt("video_quality_mode", options.video_quality_mode.as_ref())
            .build();
        let answer = self
            .call("POST", endpoints::guild_channels(guild_id))
            .body(body)
            .reason(options.reason.as_deref())
            .send()
            .await?;
        Ok(AnyChannel::from_payload(&answer, self))
    }

    /// Edits a channel, a thread or a group DM (Eris's `editChannel`).
    pub async fn edit_channel(
        &self,
        channel_id: ChannelId,
        options: EditChannelOptions,
        reason: Option<&str>,
    ) -> Result<AnyChannel> {
        let o = &options;
        let body = JsonOut::new()
            .opt("applied_tags", o.applied_tags.as_ref())
            .opt("archived", o.archived.as_ref())
            .opt("auto_archive_duration", o.auto_archive_duration.as_ref())
            .opt("available_tags", o.available_tags.as_ref())
            .nullable("bitrate", &o.bitrate)
            .nullable("default_auto_archive_duration", &o.default_auto_archive_duration)
            .nullable("default_forum_layout", &o.default_forum_layout)
            .nullable("default_reaction_emoji", &o.default_reaction_emoji)
            .nullable("default_sort_order", &o.default_sort_order)
            .nullable("default_tag_setting", &o.default_tag_setting)
            .nullable(
                "default_thread_rate_limit_per_user",
                &o.default_thread_rate_limit_per_user,
            )
            .opt("flags", o.flags.as_ref())
            .nullable("icon", &o.icon)
            .opt("invitable", o.invitable.as_ref())
            .opt("type", o.kind.as_ref())
            .opt("locked", o.locked.as_ref())
            .opt("name", o.name.as_ref())
            .nullable("nsfw", &o.nsfw)
            .nullable("parent_id", &o.parent_id)
            .opt("position", o.position.as_ref())
            .nullable("rate_limit_per_user", &o.rate_limit_per_user)
            .nullable("rtc_region", &o.rtc_region)
            .nullable("topic", &o.topic)
            .nullable("user_limit", &o.user_limit)
            .nullable("video_quality_mode", &o.video_quality_mode)
            .opt("permission_overwrites", o.permission_overwrites.as_ref())
            .build();
        let answer = self
            .call("PATCH", endpoints::channel(channel_id))
            .body(body)
            .reason(reason)
            .send()
            .await?;
        Ok(AnyChannel::from_payload(&answer, self))
    }

    /// Deletes a channel or closes a DM, returning it (Eris's `deleteChannel`).
    pub async fn delete_channel(&self, channel_id: ChannelId, reason: Option<&str>) -> Result<AnyChannel> {
        let answer = self
            .call("DELETE", endpoints::channel(channel_id))
            .reason(reason)
            .send()
            .await?;
        Ok(AnyChannel::from_payload(&answer, self))
    }

    /// Creates or replaces a permission overwrite (Eris's `editChannelPermission`).
    pub async fn edit_channel_permission(
        &self,
        channel_id: ChannelId,
        overwrite_id: Snowflake,
        allow: Permissions,
        deny: Permissions,
        kind: PermissionOverwriteType,
        reason: Option<&str>,
    ) -> Result<()> {
        let body = JsonOut::new()
            .put("allow", &allow)
            .put("deny", &deny)
            .put("type", &kind)
            .build();
        self.call("PUT", endpoints::channel_permission(channel_id, overwrite_id))
            .body(body)
            .reason(reason)
            .done()
            .await
    }

    /// Deletes a permission overwrite (Eris's `deleteChannelPermission`).
    pub async fn delete_channel_permission(
        &self,
        channel_id: ChannelId,
        overwrite_id: Snowflake,
        reason: Option<&str>,
    ) -> Result<()> {
        self.call("DELETE", endpoints::channel_permission(channel_id, overwrite_id))
            .reason(reason)
            .done()
            .await
    }

    /// Moves a cached channel to a position, shifting the channels of the same kind in between
    /// (Eris's `editChannelPosition`).
    pub async fn edit_channel_position(
        &self,
        channel_id: ChannelId,
        position: i64,
        options: EditChannelPositionOptions,
    ) -> Result<()> {
        let guild_id = self
            .channel_guild_id(channel_id)
            .ok_or_else(|| Error::Invalid(format!("The guild of channel {channel_id} is not cached")))?;
        let guild = self
            .guilds()
            .get(&guild_id)
            .ok_or_else(|| Error::Invalid(format!("The guild of channel {channel_id} is not cached")))?;
        let channel = guild
            .channels
            .get(&channel_id)
            .ok_or_else(|| Error::Invalid(format!("Channel {channel_id} not found")))?;
        let current = channel.position().unwrap_or(0);
        if current == position {
            return Ok(());
        }
        let (min, max) = (position.min(current), position.max(current));
        let kind = channel.kind();
        let mut siblings: Vec<_> = guild
            .channels
            .values()
            .into_iter()
            .filter(|c| {
                let p = c.position().unwrap_or(0);
                c.kind() == kind && min <= p && p <= max && c.id() != channel_id
            })
            .collect();
        siblings.sort_by_key(|c| c.position().unwrap_or(0));
        if position > current {
            siblings.push(channel);
        } else {
            siblings.insert(0, channel);
        }
        let body = Value::Array(
            siblings
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    JsonOut::new()
                        .put("id", &c.id())
                        .put("position", &(i as i64 + min))
                        .opt("lock_permissions", options.lock_permissions.as_ref())
                        .opt("parent_id", options.parent_id.as_ref())
                        .build()
                })
                .collect(),
        );
        self.call("PATCH", endpoints::guild_channels(guild_id))
            .body(body)
            .done()
            .await
    }

    /// Edits the positions of several channels (Eris's `editChannelPositions`).
    pub async fn edit_channel_positions(&self, guild_id: GuildId, positions: Vec<ChannelPosition>) -> Result<()> {
        let body = Value::Array(
            positions
                .iter()
                .map(|p| {
                    JsonOut::new()
                        .put("id", &p.id)
                        .opt("position", p.position.as_ref())
                        .opt("lock_permissions", p.lock_permissions.as_ref())
                        .opt("parent_id", p.parent_id.as_ref())
                        .build()
                })
                .collect(),
        );
        self.call("PATCH", endpoints::guild_channels(guild_id))
            .body(body)
            .done()
            .await
    }

    /// Fetches a channel over REST, in REST mode only (Eris's `getRESTChannel`).
    pub async fn get_rest_channel(&self, channel_id: ChannelId) -> Result<AnyChannel> {
        self.require_rest_mode()?;
        let answer = self.call("GET", endpoints::channel(channel_id)).send().await?;
        Ok(AnyChannel::from_payload(&answer, self))
    }

    /// Lists the channels of a guild over REST, in REST mode only (Eris's
    /// `getRESTGuildChannels`).
    pub async fn get_rest_guild_channels(&self, guild_id: GuildId) -> Result<Vec<AnyChannel>> {
        self.require_rest_mode()?;
        let answer = self.call("GET", endpoints::guild_channels(guild_id)).send().await?;
        Ok(items(&answer).map(|c| AnyChannel::from_payload(c, self)).collect())
    }

    /// Follows an announcement channel into another channel (Eris's `followChannel`).
    pub async fn follow_channel(
        &self,
        channel_id: ChannelId,
        webhook_channel_id: ChannelId,
        reason: Option<&str>,
    ) -> Result<ChannelFollow> {
        let answer = self
            .call("POST", endpoints::channel_follow(channel_id))
            .body(json!({ "webhook_channel_id": webhook_channel_id }))
            .reason(reason)
            .send()
            .await?;
        super::read(answer)
    }

    /// Shows the typing indicator in a channel (Eris's `sendChannelTyping`).
    pub async fn send_channel_typing(&self, channel_id: ChannelId) -> Result<()> {
        self.call("POST", endpoints::channel_typing(channel_id)).done().await
    }

    /// Sets the status of a voice channel (Eris's `setVoiceChannelStatus`).
    pub async fn set_voice_channel_status(
        &self,
        channel_id: ChannelId,
        status: &str,
        reason: Option<&str>,
    ) -> Result<()> {
        self.call("PUT", endpoints::channel_voice_status(channel_id))
            .body(json!({ "status": status }))
            .reason(reason)
            .done()
            .await
    }

    /// The permissions of a member in a channel, as Discord computes them (Eris's
    /// `getChannelMemberPermissions`).
    pub async fn get_channel_member_permissions(
        &self,
        channel_id: ChannelId,
        member_id: UserId,
        implicit: Option<bool>,
    ) -> Result<Permission> {
        let answer = self
            .call("GET", endpoints::channel_permissions_member(channel_id, member_id))
            .body(JsonOut::new().opt("implicit", implicit.as_ref()).build())
            .send()
            .await?;
        Ok(Permission::from_json(answer.get("permissions").unwrap_or(&Value::Null)))
    }

    /// The permissions of a role in a channel, as Discord computes them (Eris's
    /// `getChannelRolePermissions`).
    pub async fn get_channel_role_permissions(
        &self,
        channel_id: ChannelId,
        role_id: RoleId,
        implicit: Option<bool>,
    ) -> Result<Permission> {
        let answer = self
            .call("GET", endpoints::channel_permissions_role(channel_id, role_id))
            .body(JsonOut::new().opt("implicit", implicit.as_ref()).build())
            .send()
            .await?;
        Ok(Permission::from_json(answer.get("permissions").unwrap_or(&Value::Null)))
    }

    /// Adds a user to a group DM with their OAuth2 access token (Eris's `addGroupRecipient`).
    pub async fn add_group_recipient(
        &self,
        group_id: ChannelId,
        user_id: UserId,
        options: AddGroupRecipientOptions,
    ) -> Result<()> {
        let body = JsonOut::new()
            .put("access_token", &options.access_token)
            .opt("nick", options.nick.as_ref())
            .build();
        self.call("PUT", endpoints::channel_recipient(group_id, user_id))
            .body(body)
            .done()
            .await
    }

    /// Removes a user from a group DM (Eris's `removeGroupRecipient`).
    pub async fn remove_group_recipient(&self, group_id: ChannelId, user_id: UserId) -> Result<()> {
        self.call("DELETE", endpoints::channel_recipient(group_id, user_id))
            .done()
            .await
    }

    /// Creates a group DM from OAuth2 access tokens (Eris's `createGroupChannel`).
    pub async fn create_group_channel(&self, options: CreateGroupChannelOptions) -> Result<GroupChannel> {
        let body = JsonOut::new()
            .put("access_tokens", &options.access_tokens)
            .opt("nicks", options.nicks.as_ref())
            .build();
        let answer = self
            .call("POST", endpoints::user_channels("@me"))
            .body(body)
            .send()
            .await?;
        Ok(GroupChannel::new(&answer, self))
    }

    /// The DM channel with a user: the cached one, or a new one opened over REST and not cached
    /// (Eris's `getDMChannel`).
    pub async fn get_dm_channel(&self, user_id: UserId) -> Result<DmChannel> {
        if let Some(channel) = self.dm_channel_id(user_id).and_then(|c| self.dm_channels().get(&c)) {
            return Ok((*channel).clone());
        }
        let answer = self
            .call("POST", endpoints::user_channels("@me"))
            .body(json!({ "recipient_id": user_id }))
            .send()
            .await?;
        Ok(DmChannel::new(&answer, self))
    }
}

#[cfg(test)]
mod tests;
