//! The REST methods of the channel structures: each calls the matching
//! [`Client`](crate::Client) method with the channel's id, through the channel's handle on its
//! client. Methods of a parent (such as [`GuildTextableChannel`]) are reached from its children
//! through `Deref`.

use std::future::Future;

use crate::client::rest::*;
use crate::constants::{PermissionOverwriteType, Permissions};
use crate::error::Result;
use crate::id::{ChannelId, MessageId, Snowflake, UserId};
use crate::rest::RequestFiles;
use crate::structures::category_channel::CategoryChannel;
use crate::structures::channel::AnyChannel;
use crate::structures::dm_channel::DmChannel;
use crate::structures::forum_channel::ForumChannel;
use crate::structures::group_channel::GroupChannel;
use crate::structures::guild_channel::GuildChannel;
use crate::structures::guild_textable_channel::GuildTextableChannel;
use crate::structures::invite::Invite;
use crate::structures::media_channel::MediaChannel;
use crate::structures::message::Message;
use crate::structures::news_channel::NewsChannel;
use crate::structures::news_thread_channel::NewsThreadChannel;
use crate::structures::private_thread_channel::PrivateThreadChannel;
use crate::structures::public_thread_channel::PublicThreadChannel;
use crate::structures::stage_channel::StageChannel;
use crate::structures::stage_instance::StageInstance;
use crate::structures::text_channel::TextChannel;
use crate::structures::thread_channel::ThreadChannel;
use crate::structures::thread_member::ThreadMember;
use crate::structures::user::User;
use crate::structures::voice_channel::VoiceChannel;
use crate::types::webhook::Webhook;

/// A channel that can have invites (`Invitable` of index.d.ts).
pub trait Invitable {
    /// Creates an invite.
    fn create_invite(
        &self,
        options: CreateChannelInviteOptions,
        reason: Option<&str>,
    ) -> impl Future<Output = Result<Invite>> + Send;

    /// Lists the invites.
    fn get_invites(&self) -> impl Future<Output = Result<Vec<Invite>>> + Send;
}

/// A channel that has permission overwrites (`Permissionable` of index.d.ts).
pub trait Permissionable {
    /// Creates or replaces a permission overwrite.
    fn edit_permission(
        &self,
        overwrite_id: Snowflake,
        allow: Permissions,
        deny: Permissions,
        kind: PermissionOverwriteType,
        reason: Option<&str>,
    ) -> impl Future<Output = Result<()>> + Send;

    /// Deletes a permission overwrite.
    fn delete_permission(
        &self,
        overwrite_id: Snowflake,
        reason: Option<&str>,
    ) -> impl Future<Output = Result<()>> + Send;
}

/// A channel that has pinned messages (`Pinnable` of index.d.ts).
pub trait Pinnable {
    /// Lists the pinned messages.
    fn get_pins(&self, options: GetPinsOptions) -> impl Future<Output = Result<GetPinsResponse>> + Send;

    /// Pins a message.
    fn pin_message(&self, message_id: MessageId) -> impl Future<Output = Result<()>> + Send;

    /// Unpins a message.
    fn unpin_message(&self, message_id: MessageId) -> impl Future<Output = Result<()>> + Send;
}

/// Implements the channel traits with the inherent methods of the same names, those of the
/// type itself or, `via` a parent, those its subclasses inherit through `Deref` (index.d.ts
/// classes inherit the interfaces of the class they extend).
macro_rules! channel_traits {
    (invitable $name:ident) => {
        channel_traits!(invitable $name via $name);
    };
    (invitable $name:ident via $parent:ident) => {
        impl Invitable for $name {
            async fn create_invite(&self, options: CreateChannelInviteOptions, reason: Option<&str>) -> Result<Invite> {
                $parent::create_invite(self, options, reason).await
            }
            async fn get_invites(&self) -> Result<Vec<Invite>> {
                $parent::get_invites(self).await
            }
        }
    };
    (permissionable $name:ident) => {
        channel_traits!(permissionable $name via $name);
    };
    (permissionable $name:ident via $parent:ident) => {
        impl Permissionable for $name {
            async fn edit_permission(
                &self,
                overwrite_id: Snowflake,
                allow: Permissions,
                deny: Permissions,
                kind: PermissionOverwriteType,
                reason: Option<&str>,
            ) -> Result<()> {
                $parent::edit_permission(self, overwrite_id, allow, deny, kind, reason).await
            }
            async fn delete_permission(&self, overwrite_id: Snowflake, reason: Option<&str>) -> Result<()> {
                $parent::delete_permission(self, overwrite_id, reason).await
            }
        }
    };
    (pinnable $name:ident) => {
        channel_traits!(pinnable $name via $name);
    };
    (pinnable $name:ident via $parent:ident) => {
        impl Pinnable for $name {
            async fn get_pins(&self, options: GetPinsOptions) -> Result<GetPinsResponse> {
                $parent::get_pins(self, options).await
            }
            async fn pin_message(&self, message_id: MessageId) -> Result<()> {
                $parent::pin_message(self, message_id).await
            }
            async fn unpin_message(&self, message_id: MessageId) -> Result<()> {
                $parent::unpin_message(self, message_id).await
            }
        }
    };
}

channel_traits!(invitable TextChannel);
channel_traits!(invitable VoiceChannel);
channel_traits!(invitable MediaChannel);
channel_traits!(permissionable TextChannel);
channel_traits!(permissionable VoiceChannel);
channel_traits!(permissionable MediaChannel);
channel_traits!(permissionable CategoryChannel);
channel_traits!(pinnable TextChannel);
channel_traits!(pinnable ThreadChannel);
channel_traits!(pinnable DmChannel);
channel_traits!(invitable NewsChannel via TextChannel);
channel_traits!(permissionable NewsChannel via TextChannel);
channel_traits!(pinnable NewsChannel via TextChannel);
channel_traits!(invitable StageChannel via VoiceChannel);
channel_traits!(permissionable StageChannel via VoiceChannel);
channel_traits!(invitable ForumChannel via MediaChannel);
channel_traits!(permissionable ForumChannel via MediaChannel);
channel_traits!(pinnable NewsThreadChannel via ThreadChannel);
channel_traits!(pinnable PublicThreadChannel via ThreadChannel);
channel_traits!(pinnable PrivateThreadChannel via ThreadChannel);

impl TextChannel {
    /// Creates or replaces a permission overwrite (Eris's `editPermission`).
    pub async fn edit_permission(
        &self,
        overwrite_id: Snowflake,
        allow: Permissions,
        deny: Permissions,
        kind: PermissionOverwriteType,
        reason: Option<&str>,
    ) -> Result<()> {
        self.client
            .require()?
            .edit_channel_permission(self.id, overwrite_id, allow, deny, kind, reason)
            .await
    }

    /// Deletes a permission overwrite (Eris's `deletePermission`).
    pub async fn delete_permission(&self, overwrite_id: Snowflake, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_channel_permission(self.id, overwrite_id, reason)
            .await
    }

    /// Creates an invite (Eris's `createInvite`).
    pub async fn create_invite(&self, options: CreateChannelInviteOptions, reason: Option<&str>) -> Result<Invite> {
        self.client
            .require()?
            .create_channel_invite(self.id, options, reason)
            .await
    }

    /// Lists the invites (Eris's `getInvites`).
    pub async fn get_invites(&self) -> Result<Vec<Invite>> {
        self.client.require()?.get_channel_invites(self.id).await
    }

    /// Creates a webhook (`createWebhook`).
    pub async fn create_webhook(&self, options: WebhookCreateOptions, reason: Option<&str>) -> Result<Webhook> {
        self.client
            .require()?
            .create_channel_webhook(self.id, options, reason)
            .await
    }

    /// Lists the webhooks (`getWebhooks`).
    pub async fn get_webhooks(&self) -> Result<Vec<Webhook>> {
        self.client.require()?.get_channel_webhooks(self.id).await
    }
}

impl VoiceChannel {
    /// Creates or replaces a permission overwrite (Eris's `editPermission`).
    pub async fn edit_permission(
        &self,
        overwrite_id: Snowflake,
        allow: Permissions,
        deny: Permissions,
        kind: PermissionOverwriteType,
        reason: Option<&str>,
    ) -> Result<()> {
        self.client
            .require()?
            .edit_channel_permission(self.id, overwrite_id, allow, deny, kind, reason)
            .await
    }

    /// Deletes a permission overwrite (Eris's `deletePermission`).
    pub async fn delete_permission(&self, overwrite_id: Snowflake, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_channel_permission(self.id, overwrite_id, reason)
            .await
    }

    /// Creates an invite (Eris's `createInvite`).
    pub async fn create_invite(&self, options: CreateChannelInviteOptions, reason: Option<&str>) -> Result<Invite> {
        self.client
            .require()?
            .create_channel_invite(self.id, options, reason)
            .await
    }

    /// Lists the invites (Eris's `getInvites`).
    pub async fn get_invites(&self) -> Result<Vec<Invite>> {
        self.client.require()?.get_channel_invites(self.id).await
    }

    /// Creates a webhook (`createWebhook`).
    pub async fn create_webhook(&self, options: WebhookCreateOptions, reason: Option<&str>) -> Result<Webhook> {
        self.client
            .require()?
            .create_channel_webhook(self.id, options, reason)
            .await
    }

    /// Lists the webhooks (`getWebhooks`).
    pub async fn get_webhooks(&self) -> Result<Vec<Webhook>> {
        self.client.require()?.get_channel_webhooks(self.id).await
    }
}

impl MediaChannel {
    /// Creates or replaces a permission overwrite (Eris's `editPermission`).
    pub async fn edit_permission(
        &self,
        overwrite_id: Snowflake,
        allow: Permissions,
        deny: Permissions,
        kind: PermissionOverwriteType,
        reason: Option<&str>,
    ) -> Result<()> {
        self.client
            .require()?
            .edit_channel_permission(self.id, overwrite_id, allow, deny, kind, reason)
            .await
    }

    /// Deletes a permission overwrite (Eris's `deletePermission`).
    pub async fn delete_permission(&self, overwrite_id: Snowflake, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_channel_permission(self.id, overwrite_id, reason)
            .await
    }

    /// Creates an invite (Eris's `createInvite`).
    pub async fn create_invite(&self, options: CreateChannelInviteOptions, reason: Option<&str>) -> Result<Invite> {
        self.client
            .require()?
            .create_channel_invite(self.id, options, reason)
            .await
    }

    /// Lists the invites (Eris's `getInvites`).
    pub async fn get_invites(&self) -> Result<Vec<Invite>> {
        self.client.require()?.get_channel_invites(self.id).await
    }

    /// Creates a webhook (`createWebhook`).
    pub async fn create_webhook(&self, options: WebhookCreateOptions, reason: Option<&str>) -> Result<Webhook> {
        self.client
            .require()?
            .create_channel_webhook(self.id, options, reason)
            .await
    }

    /// Lists the webhooks (`getWebhooks`).
    pub async fn get_webhooks(&self) -> Result<Vec<Webhook>> {
        self.client.require()?.get_channel_webhooks(self.id).await
    }
}

impl CategoryChannel {
    /// Creates or replaces a permission overwrite (Eris's `editPermission`).
    pub async fn edit_permission(
        &self,
        overwrite_id: Snowflake,
        allow: Permissions,
        deny: Permissions,
        kind: PermissionOverwriteType,
        reason: Option<&str>,
    ) -> Result<()> {
        self.client
            .require()?
            .edit_channel_permission(self.id, overwrite_id, allow, deny, kind, reason)
            .await
    }

    /// Deletes a permission overwrite (Eris's `deletePermission`).
    pub async fn delete_permission(&self, overwrite_id: Snowflake, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_channel_permission(self.id, overwrite_id, reason)
            .await
    }
}

impl GuildChannel {
    /// Edits the channel (Eris's `edit`).
    pub async fn edit(&self, options: EditChannelOptions, reason: Option<&str>) -> Result<AnyChannel> {
        self.client.require()?.edit_channel(self.id, options, reason).await
    }

    /// Deletes the channel (Eris's `delete`).
    pub async fn delete(&self, reason: Option<&str>) -> Result<AnyChannel> {
        self.client.require()?.delete_channel(self.id, reason).await
    }
}

impl GuildTextableChannel {
    /// Adds the bot's reaction to a message (Eris's `addMessageReaction`).
    pub async fn add_message_reaction(&self, message_id: MessageId, reaction: &str) -> Result<()> {
        self.client
            .require()?
            .add_message_reaction(self.id, message_id, reaction)
            .await
    }

    /// Sends a message (Eris's `createMessage`).
    pub async fn create_message(
        &self,
        content: impl Into<MessageContent>,
        file: Option<RequestFiles>,
    ) -> Result<Message> {
        self.client.require()?.create_message(self.id, content, file).await
    }

    /// Deletes a message (Eris's `deleteMessage`).
    pub async fn delete_message(&self, message_id: MessageId, reason: Option<&str>) -> Result<()> {
        self.client.require()?.delete_message(self.id, message_id, reason).await
    }

    /// Deletes several messages (Eris's `deleteMessages`).
    pub async fn delete_messages(&self, message_ids: Vec<MessageId>, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_messages(self.id, message_ids, reason)
            .await
    }

    /// Edits a message (Eris's `editMessage`).
    pub async fn edit_message(&self, message_id: MessageId, content: impl Into<MessageContentEdit>) -> Result<Message> {
        self.client.require()?.edit_message(self.id, message_id, content).await
    }

    /// Ends a poll (Eris's `endPoll`).
    pub async fn end_poll(&self, message_id: MessageId) -> Result<Message> {
        self.client.require()?.end_poll(self.id, message_id).await
    }

    /// Fetches a message (Eris's `getMessage`).
    pub async fn get_message(&self, message_id: MessageId) -> Result<Message> {
        self.client.require()?.get_message(self.id, message_id).await
    }

    /// Lists the users who reacted (Eris's `getMessageReaction`).
    pub async fn get_message_reaction(
        &self,
        message_id: MessageId,
        reaction: &str,
        options: GetMessageReactionOptions,
    ) -> Result<Vec<User>> {
        self.client
            .require()?
            .get_message_reaction(self.id, message_id, reaction, options)
            .await
    }

    /// Lists messages (Eris's `getMessages`).
    pub async fn get_messages(&self, options: GetMessagesOptions) -> Result<Vec<Message>> {
        self.client.require()?.get_messages(self.id, options).await
    }

    /// Lists the voters of a poll answer (Eris's `getPollAnswerVoters`).
    pub async fn get_poll_answer_voters(
        &self,
        message_id: MessageId,
        answer_id: u64,
        options: GetPollAnswerVotersOptions,
    ) -> Result<Vec<User>> {
        self.client
            .require()?
            .get_poll_answer_voters(self.id, message_id, answer_id, options)
            .await
    }

    /// Deletes messages in bulk (Eris's `purge`).
    pub async fn purge(&self, options: PurgeChannelOptions) -> Result<u64> {
        self.client.require()?.purge_channel(self.id, options).await
    }

    /// Removes a reaction (Eris's `removeMessageReaction`; the bot's when `user_id` is `None`).
    pub async fn remove_message_reaction(
        &self,
        message_id: MessageId,
        reaction: &str,
        user_id: Option<UserId>,
    ) -> Result<()> {
        self.client
            .require()?
            .remove_message_reaction(self.id, message_id, reaction, user_id)
            .await
    }

    /// Removes every reaction of an emoji (Eris's `removeMessageReactionEmoji`).
    pub async fn remove_message_reaction_emoji(&self, message_id: MessageId, reaction: &str) -> Result<()> {
        self.client
            .require()?
            .remove_message_reaction_emoji(self.id, message_id, reaction)
            .await
    }

    /// Removes every reaction (Eris's `removeMessageReactions`).
    pub async fn remove_message_reactions(&self, message_id: MessageId) -> Result<()> {
        self.client
            .require()?
            .remove_message_reactions(self.id, message_id)
            .await
    }

    /// Shows the bot as typing (Eris's `sendTyping`).
    pub async fn send_typing(&self) -> Result<()> {
        self.client.require()?.send_channel_typing(self.id).await
    }

    /// Deletes a message (Eris's `unsendMessage`, which throws in Eris because it calls the
    /// client through `this.client`; the port deletes the message as documented).
    pub async fn unsend_message(&self, message_id: MessageId) -> Result<()> {
        self.client.require()?.delete_message(self.id, message_id, None).await
    }
}

impl TextChannel {
    /// Creates a thread without a starter message (Eris's `createThread`, which throws in Eris
    /// because it calls the client through `this.client`).
    pub async fn create_thread(&self, options: CreateThreadWithoutMessageOptions) -> Result<AnyChannel> {
        self.client.require()?.create_thread(self.id, options, None).await
    }

    /// Creates a thread from a message (Eris's `createThreadWithMessage`).
    pub async fn create_thread_with_message(
        &self,
        message_id: MessageId,
        options: CreateThreadOptions,
    ) -> Result<AnyChannel> {
        self.client
            .require()?
            .create_thread_with_message(self.id, message_id, options)
            .await
    }

    /// Lists the archived threads (Eris's `getArchivedThreads`).
    pub async fn get_archived_threads(
        &self,
        kind: ArchivedThreadType,
        options: GetArchivedThreadsOptions,
    ) -> Result<ListedChannelThreads> {
        self.client
            .require()?
            .get_archived_threads(self.id, kind, options)
            .await
    }

    /// Lists the archived private threads the bot joined (Eris's
    /// `getJoinedPrivateArchivedThreads`).
    pub async fn get_joined_private_archived_threads(
        &self,
        options: GetArchivedThreadsOptions,
    ) -> Result<ListedChannelThreads> {
        self.client
            .require()?
            .get_joined_private_archived_threads(self.id, options)
            .await
    }

    /// Lists the pinned messages (Eris's `getPins`).
    pub async fn get_pins(&self, options: GetPinsOptions) -> Result<GetPinsResponse> {
        self.client.require()?.get_pins(self.id, options).await
    }

    /// Pins a message (Eris's `pinMessage`).
    pub async fn pin_message(&self, message_id: MessageId) -> Result<()> {
        self.client.require()?.pin_message(self.id, message_id).await
    }

    /// Unpins a message (Eris's `unpinMessage`).
    pub async fn unpin_message(&self, message_id: MessageId) -> Result<()> {
        self.client.require()?.unpin_message(self.id, message_id).await
    }
}

impl NewsChannel {
    /// Publishes a message to the followers (Eris's `crosspostMessage`).
    pub async fn crosspost_message(&self, message_id: MessageId) -> Result<Message> {
        self.client.require()?.crosspost_message(self.id, message_id).await
    }

    /// Follows this channel into another one (Eris's `follow`).
    pub async fn follow(&self, webhook_channel_id: ChannelId, reason: Option<&str>) -> Result<ChannelFollow> {
        self.client
            .require()?
            .follow_channel(self.id, webhook_channel_id, reason)
            .await
    }
}

impl ThreadChannel {
    /// Fetches a member of the thread (Eris's `getMember`).
    pub async fn get_member(&self, user_id: UserId, with_member: Option<bool>) -> Result<ThreadMember> {
        self.client
            .require()?
            .get_thread_member(self.id, user_id, with_member)
            .await
    }

    /// Lists the members of the thread (Eris's `getMembers`).
    pub async fn get_members(&self, options: GetThreadMembersOptions) -> Result<Vec<ThreadMember>> {
        self.client.require()?.get_thread_members(self.id, options).await
    }

    /// Lists the pinned messages (Eris's `getPins`).
    pub async fn get_pins(&self, options: GetPinsOptions) -> Result<GetPinsResponse> {
        self.client.require()?.get_pins(self.id, options).await
    }

    /// Joins the thread, or adds a member (Eris's `join`).
    pub async fn join(&self, user_id: Option<UserId>) -> Result<()> {
        self.client.require()?.join_thread(self.id, user_id).await
    }

    /// Leaves the thread, or removes a member (Eris's `leave`).
    pub async fn leave(&self, user_id: Option<UserId>) -> Result<()> {
        self.client.require()?.leave_thread(self.id, user_id).await
    }

    /// Pins a message (Eris's `pinMessage`).
    pub async fn pin_message(&self, message_id: MessageId) -> Result<()> {
        self.client.require()?.pin_message(self.id, message_id).await
    }

    /// Unpins a message (Eris's `unpinMessage`).
    pub async fn unpin_message(&self, message_id: MessageId) -> Result<()> {
        self.client.require()?.unpin_message(self.id, message_id).await
    }
}

#[cfg(feature = "voice")]
impl VoiceChannel {
    /// Joins the channel (Eris's `join`, through [`Client::join_voice_channel`](crate::Client::join_voice_channel)).
    pub async fn join(&self, options: crate::voice::JoinVoiceChannelOptions) -> Result<crate::voice::VoiceConnection> {
        self.client.require()?.join_voice_channel(self.id, options).await
    }

    /// Leaves the channel (Eris's `leave`, through [`Client::leave_voice_channel`](crate::Client::leave_voice_channel)).
    pub fn leave(&self) -> Result<()> {
        self.client.require()?.leave_voice_channel(self.id)
    }
}

impl VoiceChannel {
    /// Plays a soundboard sound in the channel (Eris's `sendSoundboardSound`).
    pub async fn send_soundboard_sound(&self, options: GuildSoundboardSoundSend) -> Result<()> {
        self.client.require()?.send_soundboard_sound(self.id, options).await
    }

    /// Sets the voice channel status (Eris's `setStatus`).
    pub async fn set_status(&self, status: &str, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .set_voice_channel_status(self.id, status, reason)
            .await
    }
}

impl StageChannel {
    /// Starts the stage instance (Eris's `createInstance`).
    pub async fn create_instance(&self, options: CreateStageInstanceOptions) -> Result<StageInstance> {
        self.client.require()?.create_stage_instance(self.id, options).await
    }

    /// Ends the stage instance (Eris's `deleteInstance`).
    pub async fn delete_instance(&self) -> Result<()> {
        self.client.require()?.delete_stage_instance(self.id).await
    }

    /// Edits the stage instance (Eris's `editInstance`).
    pub async fn edit_instance(&self, options: StageInstanceOptions) -> Result<StageInstance> {
        self.client.require()?.edit_stage_instance(self.id, options).await
    }

    /// Fetches the stage instance (Eris's `getInstance`).
    pub async fn get_instance(&self) -> Result<StageInstance> {
        self.client.require()?.get_stage_instance(self.id).await
    }
}

impl MediaChannel {
    /// Creates a post (Eris's `createThread`, which throws in Eris because it calls the client
    /// through `this.client`).
    pub async fn create_thread(
        &self,
        options: CreateForumThreadOptions,
        file: Option<RequestFiles>,
    ) -> Result<AnyChannel> {
        self.client.require()?.create_thread(self.id, options, file).await
    }

    /// Lists the archived posts, always public (Eris's `getArchivedThreads`).
    pub async fn get_archived_threads(&self, options: GetArchivedThreadsOptions) -> Result<ListedChannelThreads> {
        self.client
            .require()?
            .get_archived_threads(self.id, ArchivedThreadType::Public, options)
            .await
    }
}

impl DmChannel {
    /// Adds the bot's reaction to a message (Eris's `addMessageReaction`).
    pub async fn add_message_reaction(&self, message_id: MessageId, reaction: &str) -> Result<()> {
        self.client
            .require()?
            .add_message_reaction(self.id, message_id, reaction)
            .await
    }

    /// Sends a message (Eris's `createMessage`).
    pub async fn create_message(
        &self,
        content: impl Into<MessageContent>,
        file: Option<RequestFiles>,
    ) -> Result<Message> {
        self.client.require()?.create_message(self.id, content, file).await
    }

    /// Closes the DM (Eris's `delete`).
    pub async fn delete(&self) -> Result<AnyChannel> {
        self.client.require()?.delete_channel(self.id, None).await
    }

    /// Deletes a message (Eris's `deleteMessage`).
    pub async fn delete_message(&self, message_id: MessageId) -> Result<()> {
        self.client.require()?.delete_message(self.id, message_id, None).await
    }

    /// Edits a message (Eris's `editMessage`).
    pub async fn edit_message(&self, message_id: MessageId, content: impl Into<MessageContentEdit>) -> Result<Message> {
        self.client.require()?.edit_message(self.id, message_id, content).await
    }

    /// Fetches a message (Eris's `getMessage`).
    pub async fn get_message(&self, message_id: MessageId) -> Result<Message> {
        self.client.require()?.get_message(self.id, message_id).await
    }

    /// Lists the users who reacted (Eris's `getMessageReaction`).
    pub async fn get_message_reaction(
        &self,
        message_id: MessageId,
        reaction: &str,
        options: GetMessageReactionOptions,
    ) -> Result<Vec<User>> {
        self.client
            .require()?
            .get_message_reaction(self.id, message_id, reaction, options)
            .await
    }

    /// Lists messages (Eris's `getMessages`).
    pub async fn get_messages(&self, options: GetMessagesOptions) -> Result<Vec<Message>> {
        self.client.require()?.get_messages(self.id, options).await
    }

    /// Lists the pinned messages (Eris's `getPins`).
    pub async fn get_pins(&self, options: GetPinsOptions) -> Result<GetPinsResponse> {
        self.client.require()?.get_pins(self.id, options).await
    }

    /// Pins a message (Eris's `pinMessage`).
    pub async fn pin_message(&self, message_id: MessageId) -> Result<()> {
        self.client.require()?.pin_message(self.id, message_id).await
    }

    /// Removes the bot's reaction (Eris's `removeMessageReaction`).
    pub async fn remove_message_reaction(&self, message_id: MessageId, reaction: &str) -> Result<()> {
        self.client
            .require()?
            .remove_message_reaction(self.id, message_id, reaction, None)
            .await
    }

    /// Shows the bot as typing (Eris's `sendTyping`).
    pub async fn send_typing(&self) -> Result<()> {
        self.client.require()?.send_channel_typing(self.id).await
    }

    /// Unpins a message (Eris's `unpinMessage`).
    pub async fn unpin_message(&self, message_id: MessageId) -> Result<()> {
        self.client.require()?.unpin_message(self.id, message_id).await
    }

    /// Deletes a message (Eris's `unsendMessage`).
    pub async fn unsend_message(&self, message_id: MessageId) -> Result<()> {
        self.client.require()?.delete_message(self.id, message_id, None).await
    }
}

impl GroupChannel {
    /// Adds a user to the group (Eris's `addRecipient`).
    pub async fn add_recipient(&self, user_id: UserId, options: AddGroupRecipientOptions) -> Result<()> {
        self.client
            .require()?
            .add_group_recipient(self.id, user_id, options)
            .await
    }

    /// Leaves the group (Eris's `delete`).
    pub async fn delete(&self) -> Result<AnyChannel> {
        self.client.require()?.delete_channel(self.id, None).await
    }

    /// Edits the group (Eris's `edit`).
    pub async fn edit(&self, options: EditGroupChannelOptions) -> Result<AnyChannel> {
        self.client.require()?.edit_channel(self.id, options, None).await
    }

    /// Removes a user from the group (Eris's `removeRecipient`).
    pub async fn remove_recipient(&self, user_id: UserId) -> Result<()> {
        self.client.require()?.remove_group_recipient(self.id, user_id).await
    }
}

#[cfg(test)]
mod tests;
