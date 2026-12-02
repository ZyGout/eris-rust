//! The REST methods of messages, members, roles, users, lobbies and the other structures: each
//! calls the matching [`Client`](crate::Client) method through the structure's handle on its
//! client.

use crate::client::rest::*;
use crate::constants::{EntitlementOwnerType, MessageFlags};
use crate::error::{Error, Result};
use crate::id::{ChannelId, GuildId, MessageId, RoleId, SkuId, Snowflake, SubscriptionId, UserId};
use crate::structures::auto_moderation_rule::AutoModerationRule;
use crate::structures::channel::AnyChannel;
use crate::structures::dm_channel::DmChannel;
use crate::structures::entitlement::Entitlement;
use crate::structures::guild_integration::GuildIntegration;
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::guild_template::GuildTemplate;
use crate::structures::invite::Invite;
use crate::structures::lobby::Lobby;
use crate::structures::lobby_member::LobbyMember;
use crate::structures::member::Member;
use crate::structures::message::Message;
use crate::structures::role::Role;
use crate::structures::sku::Sku;
use crate::structures::soundboard_sound::SoundboardSound;
use crate::structures::stage_instance::StageInstance;
use crate::structures::subscription::Subscription;
use crate::structures::thread_member::ThreadMember;
use crate::structures::user::User;
use crate::types::application::ApplicationIdentityProfile;

fn invalid(message: &str) -> Error {
    Error::Invalid(message.to_string())
}

impl Message {
    fn not_ephemeral(&self, message: &str) -> Result<()> {
        if self.flags.contains(MessageFlags::EPHEMERAL) {
            return Err(invalid(message));
        }
        Ok(())
    }

    /// Adds the bot's reaction (Eris's `addReaction`).
    pub async fn add_reaction(&self, reaction: &str) -> Result<()> {
        self.not_ephemeral("Ephemeral messages cannot have reactions")?;
        self.client
            .require()?
            .add_message_reaction(self.channel_id, self.id, reaction)
            .await
    }

    /// Creates a thread from the message (Eris's `createThreadWithMessage`).
    pub async fn create_thread_with_message(&self, options: CreateThreadOptions) -> Result<AnyChannel> {
        self.client
            .require()?
            .create_thread_with_message(self.channel_id, self.id, options)
            .await
    }

    /// Publishes the message to the followers (Eris's `crosspost`).
    pub async fn crosspost(&self) -> Result<Message> {
        self.not_ephemeral("Ephemeral messages cannot be crossposted")?;
        self.client.require()?.crosspost_message(self.channel_id, self.id).await
    }

    /// Deletes the message (Eris's `delete`).
    pub async fn delete(&self, reason: Option<&str>) -> Result<()> {
        self.not_ephemeral("Ephemeral messages cannot be deleted")?;
        self.client
            .require()?
            .delete_message(self.channel_id, self.id, reason)
            .await
    }

    /// Deletes the message with the token of its webhook (Eris's `deleteWebhook`).
    pub async fn delete_webhook(&self, token: &str) -> Result<()> {
        let webhook_id = self.webhook_id.ok_or_else(|| invalid("Message is not a webhook"))?;
        self.not_ephemeral("Ephemeral messages cannot be deleted")?;
        self.client
            .require()?
            .delete_webhook_message(webhook_id, token, self.id, None)
            .await
    }

    /// Edits the message (Eris's `edit`).
    pub async fn edit(&self, content: impl Into<MessageContentEdit>) -> Result<Message> {
        self.not_ephemeral("Ephemeral messages cannot be edited via this method")?;
        self.client
            .require()?
            .edit_message(self.channel_id, self.id, content)
            .await
    }

    /// Edits the message with the token of its webhook (Eris's `editWebhook`; ephemeral webhook
    /// messages can be edited).
    pub async fn edit_webhook(&self, token: &str, options: WebhookPayloadEdit) -> Result<Message> {
        let webhook_id = self.webhook_id.ok_or_else(|| invalid("Message is not a webhook"))?;
        self.client
            .require()?
            .edit_webhook_message(webhook_id, token, self.id, options)
            .await
    }

    /// Lists the users who reacted with an emoji (Eris's `getReaction`).
    pub async fn get_reaction(&self, reaction: &str, options: GetMessageReactionOptions) -> Result<Vec<User>> {
        self.not_ephemeral("Ephemeral messages cannot have reactions")?;
        self.client
            .require()?
            .get_message_reaction(self.channel_id, self.id, reaction, options)
            .await
    }

    /// Pins the message (Eris's `pin`).
    pub async fn pin(&self) -> Result<()> {
        self.not_ephemeral("Ephemeral messages cannot be pinned")?;
        self.client.require()?.pin_message(self.channel_id, self.id).await
    }

    /// Unpins the message (Eris's `unpin`).
    pub async fn unpin(&self) -> Result<()> {
        self.not_ephemeral("Ephemeral messages cannot be pinned")?;
        self.client.require()?.unpin_message(self.channel_id, self.id).await
    }

    /// Removes a reaction (Eris's `removeReaction`; the bot's when `user_id` is `None`).
    pub async fn remove_reaction(&self, reaction: &str, user_id: Option<UserId>) -> Result<()> {
        self.not_ephemeral("Ephemeral messages cannot have reactions")?;
        self.client
            .require()?
            .remove_message_reaction(self.channel_id, self.id, reaction, user_id)
            .await
    }

    /// Removes every reaction of an emoji (Eris's `removeReactionEmoji`).
    pub async fn remove_reaction_emoji(&self, reaction: &str) -> Result<()> {
        self.not_ephemeral("Ephemeral messages cannot have reactions")?;
        self.client
            .require()?
            .remove_message_reaction_emoji(self.channel_id, self.id, reaction)
            .await
    }

    /// Removes every reaction (Eris's `removeReactions`).
    pub async fn remove_reactions(&self) -> Result<()> {
        self.not_ephemeral("Ephemeral messages cannot have reactions")?;
        self.client
            .require()?
            .remove_message_reactions(self.channel_id, self.id)
            .await
    }
}

impl Member {
    fn guild(&self) -> Result<GuildId> {
        self.guild_id.ok_or_else(|| invalid("The member has no guild"))
    }

    /// Gives a role to the member (Eris's `addRole`).
    pub async fn add_role(&self, role_id: RoleId, reason: Option<&str>) -> Result<()> {
        self.require_client()?
            .add_guild_member_role(self.guild()?, self.id, role_id, reason)
            .await
    }

    /// Takes a role from the member (Eris's `removeRole`).
    pub async fn remove_role(&self, role_id: RoleId, reason: Option<&str>) -> Result<()> {
        self.require_client()?
            .remove_guild_member_role(self.guild()?, self.id, role_id, reason)
            .await
    }

    /// Bans the member (Eris's `ban`).
    pub async fn ban(&self, options: BanMemberOptions) -> Result<()> {
        self.require_client()?
            .ban_guild_member(self.guild()?, self.id, options)
            .await
    }

    /// Unbans the member (Eris's `unban`).
    pub async fn unban(&self, reason: Option<&str>) -> Result<()> {
        self.require_client()?
            .unban_guild_member(self.guild()?, self.id, reason)
            .await
    }

    /// Kicks the member (Eris's `kick`).
    pub async fn kick(&self, reason: Option<&str>) -> Result<()> {
        self.require_client()?
            .kick_guild_member(self.guild()?, self.id, reason)
            .await
    }

    /// Edits the member (Eris's `edit`).
    pub async fn edit(&self, options: MemberOptions, reason: Option<&str>) -> Result<Member> {
        self.require_client()?
            .edit_guild_member(self.guild()?, self.id, options, reason)
            .await
    }
}

impl Role {
    /// Deletes the role (Eris's `delete`).
    pub async fn delete(&self, reason: Option<&str>) -> Result<()> {
        self.client.require()?.delete_role(self.guild_id, self.id, reason).await
    }

    /// Edits the role (Eris's `edit`).
    pub async fn edit(&self, options: RoleOptions, reason: Option<&str>) -> Result<Role> {
        self.client
            .require()?
            .edit_role(self.guild_id, self.id, options, reason)
            .await
    }

    /// Moves the role (Eris's `editPosition`).
    pub async fn edit_position(&self, position: i64) -> Result<()> {
        self.client
            .require()?
            .edit_role_position(self.guild_id, self.id, position)
            .await
    }
}

impl User {
    /// Creates a test entitlement owned by the user (Eris's `createTestEntitlement`).
    pub async fn create_test_entitlement(&self, sku_id: SkuId) -> Result<Entitlement> {
        let options = CreateTestEntitlementOptions {
            owner_id: self.id.into(),
            owner_type: EntitlementOwnerType::from_value(2),
            sku_id,
        };
        self.require_client()?.create_test_entitlement(options).await
    }

    /// Lists the entitlements of the user (Eris's `getEntitlements`; the user id replaces any
    /// `user_id` option).
    pub async fn get_entitlements(&self, options: GetEntitlementsOptions) -> Result<Vec<Entitlement>> {
        let options = GetEntitlementsOptions {
            user_id: Some(self.id),
            ..options
        };
        self.require_client()?.get_entitlements(options).await
    }

    /// Deletes an identity of the user (Eris's `deleteApplicationIdentity`).
    pub async fn delete_application_identity(
        &self,
        provider_type: &str,
        provider_issued_user_id: &str,
        provider_id: Option<&str>,
    ) -> Result<()> {
        self.require_client()?
            .delete_application_identity(self.id, provider_type, provider_issued_user_id, provider_id)
            .await
    }

    /// Edits the profile of an identity of the user (Eris's `editApplicationIdentityProfile`).
    pub async fn edit_application_identity_profile(
        &self,
        provider_issued_user_id: &str,
        options: EditApplicationIdentityProfileOptions,
    ) -> Result<Option<ApplicationIdentityProfile>> {
        self.require_client()?
            .edit_application_identity_profile(self.id, provider_issued_user_id, options)
            .await
    }

    /// Lists the identities of the user in the application (Eris's `getApplicationIdentities`).
    pub async fn get_application_identities(&self) -> Result<Vec<ApplicationIdentity>> {
        self.require_client()?.get_user_application_identities(self.id).await
    }

    /// Fetches the profile of an identity of the user (Eris's `getApplicationIdentityProfile`).
    pub async fn get_application_identity_profile(
        &self,
        provider_issued_user_id: &str,
    ) -> Result<ApplicationIdentityProfile> {
        self.require_client()?
            .get_application_identity_profile(self.id, provider_issued_user_id)
            .await
    }

    /// The DM channel with the user (Eris's `getDMChannel`).
    pub async fn get_dm_channel(&self) -> Result<DmChannel> {
        self.require_client()?.get_dm_channel(self.id).await
    }
}

impl Lobby {
    /// Adds a member or updates one (Eris's `addMember`).
    pub async fn add_member(&self, user_id: UserId, options: LobbyMemberOptions) -> Result<LobbyMember> {
        self.client.require()?.add_lobby_member(self.id, user_id, options).await
    }

    /// Adds, updates and removes several members (Eris's `bulkEditMembers`).
    pub async fn bulk_edit_members(&self, members: Vec<BulkEditLobbyMemberOptions>) -> Result<Vec<LobbyMember>> {
        self.client.require()?.bulk_edit_lobby_members(self.id, members).await
    }

    /// Creates an invite to the linked channel for a member (Eris's `createChannelInvite`).
    pub async fn create_channel_invite(&self, user_id: UserId) -> Result<LobbyInvite> {
        self.client
            .require()?
            .create_lobby_channel_invite(self.id, user_id)
            .await
    }

    /// Sends a message (Eris's `createMessage`).
    pub async fn create_message(&self, content: impl Into<LobbyMessageContent>) -> Result<LobbyMessage> {
        self.client.require()?.create_lobby_message(self.id, content).await
    }

    /// Deletes the lobby (Eris's `delete`).
    pub async fn delete(&self) -> Result<()> {
        self.client.require()?.delete_lobby(self.id).await
    }

    /// Edits the lobby (Eris's `edit`).
    pub async fn edit(&self, options: LobbyOptions) -> Result<Lobby> {
        self.client.require()?.edit_lobby(self.id, options).await
    }

    /// Links or unlinks a channel (Eris's `editLinkedChannel`).
    pub async fn edit_linked_channel(&self, channel_id: Option<Option<ChannelId>>) -> Result<Lobby> {
        self.client
            .require()?
            .edit_lobby_linked_channel(self.id, channel_id)
            .await
    }

    /// Changes the moderation metadata of a message (Eris's `editMessageModerationMetadata`).
    pub async fn edit_message_moderation_metadata(&self, message_id: MessageId, metadata: Metadata) -> Result<()> {
        self.client
            .require()?
            .edit_lobby_message_moderation_metadata(self.id, message_id, metadata)
            .await
    }

    /// Lists the messages (Eris's `getMessages`).
    pub async fn get_messages(&self, limit: Option<u64>) -> Result<Vec<LobbyMessage>> {
        self.client.require()?.get_lobby_messages(self.id, limit).await
    }

    /// Leaves the lobby (Eris's `leave`).
    pub async fn leave(&self) -> Result<()> {
        self.client.require()?.leave_lobby(self.id).await
    }

    /// Removes a member (Eris's `removeMember`).
    pub async fn remove_member(&self, user_id: UserId) -> Result<()> {
        self.client.require()?.remove_lobby_member(self.id, user_id).await
    }
}

impl LobbyMember {
    /// Creates an invite to the linked channel for the member (Eris's `createChannelInvite`).
    pub async fn create_channel_invite(&self) -> Result<LobbyInvite> {
        self.client
            .require()?
            .create_lobby_channel_invite(self.lobby_id, self.id)
            .await
    }

    /// Updates the member (Eris's `edit`).
    pub async fn edit(&self, options: LobbyMemberOptions) -> Result<LobbyMember> {
        self.client
            .require()?
            .add_lobby_member(self.lobby_id, self.id, options)
            .await
    }

    /// Removes the member from the lobby (Eris's `remove`).
    pub async fn remove(&self) -> Result<()> {
        self.client.require()?.remove_lobby_member(self.lobby_id, self.id).await
    }
}

impl Sku {
    /// Creates a test entitlement to the SKU (Eris's `createTestEntitlement`).
    pub async fn create_test_entitlement(
        &self,
        owner_id: Snowflake,
        owner_type: EntitlementOwnerType,
    ) -> Result<Entitlement> {
        let options = CreateTestEntitlementOptions {
            owner_id,
            owner_type,
            sku_id: self.id,
        };
        self.client.require()?.create_test_entitlement(options).await
    }

    /// Lists the entitlements to the SKU (Eris's `getEntitlements`; the SKU replaces any
    /// `sku_ids` option).
    pub async fn get_entitlements(&self, options: GetEntitlementsOptions) -> Result<Vec<Entitlement>> {
        let options = GetEntitlementsOptions {
            sku_ids: Some(vec![self.id]),
            ..options
        };
        self.client.require()?.get_entitlements(options).await
    }

    /// Fetches a subscription to the SKU (Eris's `getSKUSubscription`).
    pub async fn get_sku_subscription(&self, subscription_id: SubscriptionId) -> Result<Subscription> {
        self.client
            .require()?
            .get_sku_subscription(self.id, subscription_id, None)
            .await
    }

    /// Lists the subscriptions to the SKU (Eris's `getSKUSubscriptions`).
    pub async fn get_sku_subscriptions(&self, options: GetSkuSubscriptionsOptions) -> Result<Vec<Subscription>> {
        self.client.require()?.get_sku_subscriptions(self.id, options).await
    }
}

impl SoundboardSound {
    fn guild(&self) -> Result<GuildId> {
        self.guild_id
            .ok_or_else(|| invalid("A default soundboard sound has no guild"))
    }

    /// Deletes the sound (Eris's `delete`); a default sound fails without request.
    pub async fn delete(&self, reason: Option<&str>) -> Result<()> {
        let guild_id = self.guild()?;
        self.client
            .require()?
            .delete_guild_soundboard_sound(guild_id, self.id, reason)
            .await
    }

    /// Edits the sound (Eris's `edit`); a default sound fails without request.
    pub async fn edit(&self, options: GuildSoundboardSoundEdit) -> Result<SoundboardSound> {
        let guild_id = self.guild()?;
        self.client
            .require()?
            .edit_guild_soundboard_sound(guild_id, self.id, options)
            .await
    }

    /// Plays the sound in a voice channel the bot is in (Eris's `send`); a default sound is sent
    /// without source guild.
    pub async fn send(&self, channel_id: ChannelId) -> Result<()> {
        let options = GuildSoundboardSoundSend {
            sound_id: self.id,
            source_guild_id: self.guild_id,
        };
        self.client.require()?.send_soundboard_sound(channel_id, options).await
    }
}

impl GuildScheduledEvent {
    /// Deletes the event (Eris's `delete`).
    pub async fn delete(&self) -> Result<()> {
        self.client
            .require()?
            .delete_guild_scheduled_event(self.guild_id, self.id)
            .await
    }

    /// Edits the event (Eris's `edit`).
    pub async fn edit(
        &self,
        event: GuildScheduledEventEditOptions,
        reason: Option<&str>,
    ) -> Result<GuildScheduledEvent> {
        self.client
            .require()?
            .edit_guild_scheduled_event(self.guild_id, self.id, event, reason)
            .await
    }

    /// Lists the users interested in the event (Eris's `getUsers`).
    pub async fn get_users(&self, options: GetGuildScheduledEventUsersOptions) -> Result<Vec<GuildScheduledEventUser>> {
        self.client
            .require()?
            .get_guild_scheduled_event_users(self.guild_id, self.id, options)
            .await
    }
}

impl GuildTemplate {
    fn guild(&self) -> Result<(GuildId, &str)> {
        let guild = self
            .source_guild_id
            .ok_or_else(|| invalid("The template has no source guild"))?;
        let code = self
            .code
            .as_deref()
            .ok_or_else(|| invalid("The template has no code"))?;
        Ok((guild, code))
    }

    /// Deletes the template (Eris's `delete`).
    pub async fn delete(&self) -> Result<GuildTemplate> {
        let (guild, code) = self.guild()?;
        self.client.require()?.delete_guild_template(guild, code).await
    }

    /// Edits the template (Eris's `edit`).
    pub async fn edit(&self, options: GuildTemplateOptions) -> Result<GuildTemplate> {
        let (guild, code) = self.guild()?;
        self.client.require()?.edit_guild_template(guild, code, options).await
    }

    /// Updates the template with the current state of its guild (Eris's `sync`).
    pub async fn sync(&self) -> Result<GuildTemplate> {
        let (guild, code) = self.guild()?;
        self.client.require()?.sync_guild_template(guild, code).await
    }
}

impl StageInstance {
    /// Ends the stage instance (Eris's `delete`).
    pub async fn delete(&self) -> Result<()> {
        self.client.require()?.delete_stage_instance(self.channel_id).await
    }

    /// Edits the stage instance (Eris's `edit`).
    pub async fn edit(&self, options: StageInstanceOptions) -> Result<StageInstance> {
        self.client
            .require()?
            .edit_stage_instance(self.channel_id, options)
            .await
    }
}

impl Entitlement {
    /// Marks the entitlement as consumed (Eris's `consume`).
    pub async fn consume(&self) -> Result<()> {
        self.client.require()?.consume_entitlement(self.id).await
    }

    /// Deletes the test entitlement (Eris's `delete`).
    pub async fn delete(&self) -> Result<()> {
        self.client.require()?.delete_test_entitlement(self.id).await
    }
}

impl AutoModerationRule {
    /// Deletes the rule (Eris's `delete`).
    pub async fn delete(&self, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_auto_moderation_rule(self.guild_id, self.id, reason)
            .await
    }

    /// Edits the rule (Eris's `edit`).
    pub async fn edit(&self, options: AutoModerationEditOptions) -> Result<AutoModerationRule> {
        self.client
            .require()?
            .edit_auto_moderation_rule(self.guild_id, self.id, options)
            .await
    }
}

impl ThreadMember {
    /// Removes the member from the thread (Eris's `leave`).
    pub async fn leave(&self) -> Result<()> {
        let thread = self
            .thread_id
            .ok_or_else(|| invalid("The thread member has no thread"))?;
        self.client.require()?.leave_thread(thread, Some(self.id)).await
    }
}

impl Invite {
    /// Deletes the invite (Eris's `delete`).
    pub async fn delete(&self, reason: Option<&str>) -> Result<()> {
        self.client.require()?.delete_invite(&self.code, reason).await
    }
}

impl GuildIntegration {
    /// Deletes the integration (Eris's `delete`).
    pub async fn delete(&self) -> Result<()> {
        self.client
            .require()?
            .delete_guild_integration(self.guild_id, self.id)
            .await
    }
}

#[cfg(test)]
mod tests;
