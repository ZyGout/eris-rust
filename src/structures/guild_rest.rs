//! The REST methods of [`Guild`]: each calls the matching [`Client`](crate::Client) method with the
//! guild's id, through the guild's handle on its client.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::client::rest::*;
use crate::constants::{EntitlementOwnerType, GuildWidgetStyle};
use crate::error::Result;
use crate::id::{
    AutoModerationRuleId, EmojiId, IntegrationId, RoleId, ScheduledEventId, SkuId, SoundId, StickerId, UserId,
};
use crate::structures::auto_moderation_rule::AutoModerationRule;
use crate::structures::channel::AnyChannel;
use crate::structures::entitlement::Entitlement;
use crate::structures::guild::Guild;
use crate::structures::guild_integration::GuildIntegration;
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::guild_template::GuildTemplate;
use crate::structures::invite::Invite;
use crate::structures::member::Member;
use crate::structures::permission::Permission;
use crate::structures::role::Role;
use crate::structures::soundboard_sound::SoundboardSound;
use crate::structures::voice_state::VoiceState;
use crate::types::guild::{Emoji, GuildIncidentData, Sticker, WelcomeScreen};
use crate::types::guild_settings::{
    DiscoveryMetadata, DiscoveryOptions, DiscoverySubcategoryResponse, EditGuildIncidentDataOptions, GuildOnboarding,
    GuildOnboardingOptions, GuildVanity, VoiceRegion, Widget, WidgetData, WidgetOptions,
};
use crate::types::webhook::Webhook;

impl Guild {
    /// Adds a discovery subcategory (Eris's `addDiscoverySubcategory`).
    pub async fn add_discovery_subcategory(
        &self,
        category_id: u64,
        reason: Option<&str>,
    ) -> Result<DiscoverySubcategoryResponse> {
        self.client
            .require()?
            .add_guild_discovery_subcategory(self.id, category_id, reason)
            .await
    }

    /// Removes a discovery subcategory (Eris's `deleteDiscoverySubcategory`, which calls the add
    /// endpoint by mistake; the port calls the delete endpoint).
    pub async fn delete_discovery_subcategory(&self, category_id: u64, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_guild_discovery_subcategory(self.id, category_id, reason)
            .await
    }

    /// Adds a user with their OAuth2 access token (Eris's `addMember`).
    pub async fn add_member(&self, user_id: UserId, access_token: &str, options: AddGuildMemberOptions) -> Result<()> {
        self.client
            .require()?
            .add_guild_member(self.id, user_id, access_token, options)
            .await
    }

    /// Gives a role to a member (Eris's `addMemberRole`).
    pub async fn add_member_role(&self, member_id: UserId, role_id: RoleId, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .add_guild_member_role(self.id, member_id, role_id, reason)
            .await
    }

    /// Takes a role from a member (Eris's `removeMemberRole`).
    pub async fn remove_member_role(&self, member_id: UserId, role_id: RoleId, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .remove_guild_member_role(self.id, member_id, role_id, reason)
            .await
    }

    /// Bans a user (Eris's `banMember`).
    pub async fn ban_member(&self, user_id: UserId, options: BanMemberOptions) -> Result<()> {
        self.client.require()?.ban_guild_member(self.id, user_id, options).await
    }

    /// Bans several users (Eris's `bulkBanMembers`).
    pub async fn bulk_ban_members(&self, options: BulkBanMembersOptions) -> Result<BulkBanMembersResponse> {
        self.client.require()?.bulk_ban_guild_members(self.id, options).await
    }

    /// Unbans a user (Eris's `unbanMember`).
    pub async fn unban_member(&self, user_id: UserId, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .unban_guild_member(self.id, user_id, reason)
            .await
    }

    /// Kicks a member (Eris's `kickMember`).
    pub async fn kick_member(&self, user_id: UserId, reason: Option<&str>) -> Result<()> {
        self.client.require()?.kick_guild_member(self.id, user_id, reason).await
    }

    /// Edits a member (Eris's `editMember`).
    pub async fn edit_member(
        &self,
        member_id: impl Into<crate::client::rest::members::MemberTarget>,
        options: MemberOptions,
        reason: Option<&str>,
    ) -> Result<Member> {
        self.client
            .require()?
            .edit_guild_member(self.id, member_id, options, reason)
            .await
    }

    /// Changes a voice state in a stage (Eris's `editVoiceState`; the bot when `user_id` is
    /// `None`).
    pub async fn edit_voice_state(&self, options: VoiceStateOptions, user_id: Option<UserId>) -> Result<()> {
        self.client
            .require()?
            .edit_guild_voice_state(self.id, options, user_id)
            .await
    }

    /// Leaves the voice channel of the guild and closes its voice connection (Eris's
    /// `leaveVoiceChannel`, through [`Client::close_voice_connection`](crate::Client::close_voice_connection)).
    #[cfg(feature = "voice")]
    pub fn leave_voice_channel(&self) -> Result<()> {
        self.client.require()?.close_voice_connection(self.id)
    }

    /// Fetches a voice state (Eris's `getVoiceState`; the bot's when `user_id` is `None`).
    pub async fn get_voice_state(&self, user_id: Option<UserId>) -> Result<VoiceState> {
        self.client.require()?.get_guild_voice_state(self.id, user_id).await
    }

    /// Fetches a ban (Eris's `getBan`).
    pub async fn get_ban(&self, user_id: UserId) -> Result<GuildBan> {
        self.client.require()?.get_guild_ban(self.id, user_id).await
    }

    /// Lists the bans (Eris's `getBans`).
    pub async fn get_bans(&self, options: GetGuildBansOptions) -> Result<Vec<GuildBan>> {
        self.client.require()?.get_guild_bans(self.id, options).await
    }

    /// Fetches the permissions of a member (Eris's `getMemberPermissions`).
    pub async fn get_member_permissions(&self, member_id: UserId) -> Result<Permission> {
        self.client
            .require()?
            .get_guild_member_permissions(self.id, member_id)
            .await
    }

    /// Counts the members a prune would remove (Eris's `getPruneCount`).
    pub async fn get_prune_count(&self, options: GetPruneOptions) -> Result<Option<u64>> {
        self.client.require()?.get_prune_count(self.id, options).await
    }

    /// Removes the inactive members (Eris's `pruneMembers`).
    pub async fn prune_members(&self, options: PruneMemberOptions) -> Result<Option<u64>> {
        self.client.require()?.prune_members(self.id, options).await
    }

    /// Fetches a member over REST, in REST mode only (Eris's `getRESTMember`).
    pub async fn get_rest_member(&self, member_id: UserId) -> Result<Member> {
        self.client.require()?.get_rest_guild_member(self.id, member_id).await
    }

    /// Lists the members over REST, in REST mode only (Eris's `getRESTMembers`).
    pub async fn get_rest_members(&self, options: GetRestGuildMembersOptions) -> Result<Vec<Member>> {
        self.client.require()?.get_rest_guild_members(self.id, options).await
    }

    /// Searches the members by name (Eris's `searchMembers`).
    pub async fn search_members(&self, query: &str, limit: Option<u64>) -> Result<Vec<Member>> {
        self.client.require()?.search_guild_members(self.id, query, limit).await
    }

    /// Searches the messages (Eris's `searchMessages`).
    pub async fn search_messages(&self, options: SearchGuildMessagesOptions) -> Result<SearchGuildMessagesResult> {
        self.client.require()?.search_guild_messages(self.id, options).await
    }

    /// Creates an auto moderation rule (Eris's `createAutoModerationRule`).
    pub async fn create_auto_moderation_rule(&self, rule: AutoModerationCreateOptions) -> Result<AutoModerationRule> {
        self.client.require()?.create_auto_moderation_rule(self.id, rule).await
    }

    /// Edits an auto moderation rule (Eris's `editAutoModerationRule`).
    pub async fn edit_auto_moderation_rule(
        &self,
        rule_id: AutoModerationRuleId,
        options: AutoModerationEditOptions,
    ) -> Result<AutoModerationRule> {
        self.client
            .require()?
            .edit_auto_moderation_rule(self.id, rule_id, options)
            .await
    }

    /// Deletes an auto moderation rule (Eris's `deleteAutoModerationRule`).
    pub async fn delete_auto_moderation_rule(&self, rule_id: AutoModerationRuleId, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_auto_moderation_rule(self.id, rule_id, reason)
            .await
    }

    /// Fetches an auto moderation rule (Eris's `getAutoModerationRule`).
    pub async fn get_auto_moderation_rule(&self, rule_id: AutoModerationRuleId) -> Result<AutoModerationRule> {
        self.client.require()?.get_auto_moderation_rule(self.id, rule_id).await
    }

    /// Lists the auto moderation rules (Eris's `getAutoModerationRules`).
    pub async fn get_auto_moderation_rules(&self) -> Result<Vec<AutoModerationRule>> {
        self.client.require()?.get_auto_moderation_rules(self.id).await
    }

    /// Creates a channel (Eris's `createChannel`).
    pub async fn create_channel(
        &self,
        name: &str,
        kind: Option<crate::constants::ChannelType>,
        options: CreateChannelOptions,
    ) -> Result<AnyChannel> {
        self.client
            .require()?
            .create_channel(self.id, name, kind, options)
            .await
    }

    /// Moves several channels (Eris's `editChannelPositions`).
    pub async fn edit_channel_positions(&self, positions: Vec<ChannelPosition>) -> Result<()> {
        self.client.require()?.edit_channel_positions(self.id, positions).await
    }

    /// Lists the channels over REST, in REST mode only (Eris's `getRESTChannels`).
    pub async fn get_rest_channels(&self) -> Result<Vec<AnyChannel>> {
        self.client.require()?.get_rest_guild_channels(self.id).await
    }

    /// Lists the active threads (Eris's `getActiveThreads`).
    pub async fn get_active_threads(&self) -> Result<ListedGuildThreads> {
        self.client.require()?.get_active_guild_threads(self.id).await
    }

    /// Creates an emoji (Eris's `createEmoji`).
    pub async fn create_emoji(&self, options: EmojiOptions, reason: Option<&str>) -> Result<Emoji> {
        self.client
            .require()?
            .create_guild_emoji(self.id, options, reason)
            .await
    }

    /// Edits an emoji (Eris's `editEmoji`).
    pub async fn edit_emoji(
        &self,
        emoji_id: EmojiId,
        options: EditGuildEmojiOptions,
        reason: Option<&str>,
    ) -> Result<Emoji> {
        self.client
            .require()?
            .edit_guild_emoji(self.id, emoji_id, options, reason)
            .await
    }

    /// Deletes an emoji (Eris's `deleteEmoji`).
    pub async fn delete_emoji(&self, emoji_id: EmojiId, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_guild_emoji(self.id, emoji_id, reason)
            .await
    }

    /// Fetches an emoji over REST, in REST mode only (Eris's `getRESTEmoji`).
    pub async fn get_rest_emoji(&self, emoji_id: EmojiId) -> Result<Emoji> {
        self.client.require()?.get_rest_guild_emoji(self.id, emoji_id).await
    }

    /// Lists the emojis over REST, in REST mode only (Eris's `getRESTEmojis`).
    pub async fn get_rest_emojis(&self) -> Result<Vec<Emoji>> {
        self.client.require()?.get_rest_guild_emojis(self.id).await
    }

    /// Creates a sticker (Eris's `createSticker`).
    pub async fn create_sticker(&self, options: CreateStickerOptions, reason: Option<&str>) -> Result<Sticker> {
        self.client
            .require()?
            .create_guild_sticker(self.id, options, reason)
            .await
    }

    /// Edits a sticker (Eris's `editSticker`).
    pub async fn edit_sticker(
        &self,
        sticker_id: StickerId,
        options: EditStickerOptions,
        reason: Option<&str>,
    ) -> Result<Sticker> {
        self.client
            .require()?
            .edit_guild_sticker(self.id, sticker_id, options, reason)
            .await
    }

    /// Deletes a sticker (Eris's `deleteSticker`).
    pub async fn delete_sticker(&self, sticker_id: StickerId, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_guild_sticker(self.id, sticker_id, reason)
            .await
    }

    /// Fetches a sticker over REST, in REST mode only (Eris's `getRESTSticker`).
    pub async fn get_rest_sticker(&self, sticker_id: StickerId) -> Result<Sticker> {
        self.client.require()?.get_rest_guild_sticker(self.id, sticker_id).await
    }

    /// Lists the stickers over REST, in REST mode only (Eris's `getRESTStickers`).
    pub async fn get_rest_stickers(&self) -> Result<Vec<Sticker>> {
        self.client.require()?.get_rest_guild_stickers(self.id).await
    }

    /// Creates a role (Eris's `createRole`).
    pub async fn create_role(&self, options: RoleOptions, reason: Option<&str>) -> Result<Arc<Role>> {
        self.client.require()?.create_role(self.id, options, reason).await
    }

    /// Edits a role (Eris's `editRole`).
    pub async fn edit_role(&self, role_id: RoleId, options: RoleOptions, reason: Option<&str>) -> Result<Role> {
        self.client
            .require()?
            .edit_role(self.id, role_id, options, reason)
            .await
    }

    /// Deletes a role (Eris's `deleteRole`).
    pub async fn delete_role(&self, role_id: RoleId, reason: Option<&str>) -> Result<()> {
        self.client.require()?.delete_role(self.id, role_id, reason).await
    }

    /// Fetches a role over REST, in REST mode only (Eris's `getRESTRole`).
    pub async fn get_rest_role(&self, role_id: RoleId) -> Result<Role> {
        self.client.require()?.get_rest_guild_role(self.id, role_id).await
    }

    /// Lists the roles over REST, in REST mode only (Eris's `getRESTRoles`).
    pub async fn get_rest_roles(&self) -> Result<Vec<Role>> {
        self.client.require()?.get_rest_guild_roles(self.id).await
    }

    /// Fetches the member count of every role (Eris's `getRoleMemberCounts`).
    pub async fn get_role_member_counts(&self) -> Result<BTreeMap<RoleId, u64>> {
        self.client.require()?.get_guild_role_member_counts(self.id).await
    }

    /// Fetches the permissions of a role (Eris's `getRolePermissions`).
    pub async fn get_role_permissions(&self, role_id: RoleId) -> Result<Permission> {
        self.client
            .require()?
            .get_guild_role_permissions(self.id, role_id)
            .await
    }

    /// Creates a scheduled event (Eris's `createScheduledEvent`).
    pub async fn create_scheduled_event(
        &self,
        event: GuildScheduledEventOptions,
        reason: Option<&str>,
    ) -> Result<GuildScheduledEvent> {
        self.client
            .require()?
            .create_guild_scheduled_event(self.id, event, reason)
            .await
    }

    /// Edits a scheduled event (Eris's `editScheduledEvent`).
    pub async fn edit_scheduled_event(
        &self,
        event_id: ScheduledEventId,
        event: GuildScheduledEventEditOptions,
        reason: Option<&str>,
    ) -> Result<GuildScheduledEvent> {
        self.client
            .require()?
            .edit_guild_scheduled_event(self.id, event_id, event, reason)
            .await
    }

    /// Deletes a scheduled event (Eris's `deleteScheduledEvent`).
    pub async fn delete_scheduled_event(&self, event_id: ScheduledEventId) -> Result<()> {
        self.client
            .require()?
            .delete_guild_scheduled_event(self.id, event_id)
            .await
    }

    /// Lists the scheduled events (Eris's `getScheduledEvents`).
    pub async fn get_scheduled_events(
        &self,
        options: GetGuildScheduledEventOptions,
    ) -> Result<Vec<GuildScheduledEvent>> {
        self.client
            .require()?
            .get_guild_scheduled_events(self.id, options)
            .await
    }

    /// Fetches a scheduled event over REST, in REST mode only (Eris's `getRESTScheduledEvent`).
    pub async fn get_rest_scheduled_event(
        &self,
        event_id: ScheduledEventId,
        options: GetGuildScheduledEventOptions,
    ) -> Result<GuildScheduledEvent> {
        self.client
            .require()?
            .get_rest_guild_scheduled_event(self.id, event_id, options)
            .await
    }

    /// Lists the users interested in a scheduled event (Eris's `getScheduledEventUsers`).
    pub async fn get_scheduled_event_users(
        &self,
        event_id: ScheduledEventId,
        options: GetGuildScheduledEventUsersOptions,
    ) -> Result<Vec<GuildScheduledEventUser>> {
        self.client
            .require()?
            .get_guild_scheduled_event_users(self.id, event_id, options)
            .await
    }

    /// Creates a soundboard sound (Eris's `createSoundboardSound`).
    pub async fn create_soundboard_sound(
        &self,
        sound: GuildSoundboardSoundCreate,
        reason: Option<&str>,
    ) -> Result<SoundboardSound> {
        self.client
            .require()?
            .create_guild_soundboard_sound(self.id, sound, reason)
            .await
    }

    /// Deletes a soundboard sound (Eris's `deleteSoundboardSound`).
    pub async fn delete_soundboard_sound(&self, sound_id: SoundId, reason: Option<&str>) -> Result<()> {
        self.client
            .require()?
            .delete_guild_soundboard_sound(self.id, sound_id, reason)
            .await
    }

    /// Fetches a soundboard sound (Eris's `getSoundboardSound`).
    pub async fn get_soundboard_sound(&self, sound_id: SoundId) -> Result<SoundboardSound> {
        self.client
            .require()?
            .get_guild_soundboard_sound(self.id, sound_id)
            .await
    }

    /// Lists the soundboard sounds (Eris's `getSoundboardSounds`).
    pub async fn get_soundboard_sounds(&self) -> Result<Vec<SoundboardSound>> {
        self.client.require()?.get_guild_soundboard_sounds(self.id).await
    }

    /// Creates a template (Eris's `createTemplate`).
    pub async fn create_template(&self, name: &str, description: Option<Option<&str>>) -> Result<GuildTemplate> {
        self.client
            .require()?
            .create_guild_template(self.id, name, description)
            .await
    }

    /// Edits a template (Eris's `editTemplate`).
    pub async fn edit_template(&self, code: &str, options: GuildTemplateOptions) -> Result<GuildTemplate> {
        self.client.require()?.edit_guild_template(self.id, code, options).await
    }

    /// Deletes a template (Eris's `deleteTemplate`).
    pub async fn delete_template(&self, code: &str) -> Result<GuildTemplate> {
        self.client.require()?.delete_guild_template(self.id, code).await
    }

    /// Lists the templates (Eris's `getTemplates`).
    pub async fn get_templates(&self) -> Result<Vec<GuildTemplate>> {
        self.client.require()?.get_guild_templates(self.id).await
    }

    /// Updates a template with the current state of the guild (Eris's `syncTemplate`).
    pub async fn sync_template(&self, code: &str) -> Result<GuildTemplate> {
        self.client.require()?.sync_guild_template(self.id, code).await
    }

    /// Creates a test entitlement owned by the guild (Eris's `createTestEntitlement`).
    pub async fn create_test_entitlement(&self, sku_id: SkuId) -> Result<Entitlement> {
        let options = CreateTestEntitlementOptions {
            owner_id: self.id.into(),
            owner_type: EntitlementOwnerType::from_value(1),
            sku_id,
        };
        self.client.require()?.create_test_entitlement(options).await
    }

    /// Lists the entitlements of the guild (Eris's `getEntitlements`; the guild id replaces any
    /// `guild_id` option).
    pub async fn get_entitlements(&self, options: GetEntitlementsOptions) -> Result<Vec<Entitlement>> {
        let options = GetEntitlementsOptions {
            guild_id: Some(self.id),
            ..options
        };
        self.client.require()?.get_entitlements(options).await
    }

    /// Edits the guild (Eris's `edit`).
    pub async fn edit(&self, options: GuildOptions, reason: Option<&str>) -> Result<Guild> {
        self.client.require()?.edit_guild(self.id, options, reason).await
    }

    /// Fetches the audit log (Eris's `getAuditLog`).
    pub async fn get_audit_log(&self, options: GetGuildAuditLogOptions) -> Result<GuildAuditLog> {
        self.client.require()?.get_guild_audit_log(self.id, options).await
    }

    /// Edits the discovery metadata (Eris's `editDiscovery`).
    pub async fn edit_discovery(&self, options: DiscoveryOptions) -> Result<DiscoveryMetadata> {
        self.client.require()?.edit_guild_discovery(self.id, options).await
    }

    /// Fetches the discovery metadata (Eris's `getDiscovery`).
    pub async fn get_discovery(&self) -> Result<DiscoveryMetadata> {
        self.client.require()?.get_guild_discovery(self.id).await
    }

    /// Changes the incident actions (Eris's `editIncidentActions`).
    pub async fn edit_incident_actions(&self, options: EditGuildIncidentDataOptions) -> Result<GuildIncidentData> {
        self.client
            .require()?
            .edit_guild_incident_actions(self.id, options)
            .await
    }

    /// Replaces the onboarding (Eris's `editOnboarding`).
    pub async fn edit_onboarding(
        &self,
        options: GuildOnboardingOptions,
        reason: Option<&str>,
    ) -> Result<GuildOnboarding> {
        self.client
            .require()?
            .edit_guild_onboarding(self.id, options, reason)
            .await
    }

    /// Fetches the onboarding (Eris's `getOnboarding`).
    pub async fn get_onboarding(&self) -> Result<GuildOnboarding> {
        self.client.require()?.get_guild_onboarding(self.id).await
    }

    /// Changes the vanity URL code (Eris's `editVanity`).
    pub async fn edit_vanity(&self, code: Option<&str>) -> Result<GuildVanity> {
        self.client.require()?.edit_guild_vanity(self.id, code).await
    }

    /// Fetches the vanity URL (Eris's `getVanity`).
    pub async fn get_vanity(&self) -> Result<GuildVanity> {
        self.client.require()?.get_guild_vanity(self.id).await
    }

    /// Edits the welcome screen (Eris's `editWelcomeScreen`).
    pub async fn edit_welcome_screen(&self, options: WelcomeScreenOptions) -> Result<WelcomeScreen> {
        self.client.require()?.edit_guild_welcome_screen(self.id, options).await
    }

    /// Fetches the welcome screen (Eris's `getWelcomeScreen`).
    pub async fn get_welcome_screen(&self) -> Result<WelcomeScreen> {
        self.client.require()?.get_guild_welcome_screen(self.id).await
    }

    /// Edits the widget settings (Eris's `editWidget`).
    pub async fn edit_widget(&self, options: WidgetOptions) -> Result<Widget> {
        self.client.require()?.edit_guild_widget(self.id, options).await
    }

    /// Fetches the public widget (Eris's `getWidget`).
    pub async fn get_widget(&self) -> Result<WidgetData> {
        self.client.require()?.get_guild_widget(self.id).await
    }

    /// The URL of the widget image (Eris's `getWidgetImageURL`).
    pub fn get_widget_image_url(&self, style: Option<GuildWidgetStyle>) -> Result<String> {
        Ok(self.client.require()?.get_guild_widget_image_url(self.id, style))
    }

    /// Fetches the widget settings (Eris's `getWidgetSettings`).
    pub async fn get_widget_settings(&self) -> Result<Widget> {
        self.client.require()?.get_guild_widget_settings(self.id).await
    }

    /// Lists the integrations (Eris's `getIntegrations`).
    pub async fn get_integrations(&self) -> Result<Vec<GuildIntegration>> {
        self.client.require()?.get_guild_integrations(self.id).await
    }

    /// Deletes an integration (Eris's `deleteIntegration`).
    pub async fn delete_integration(&self, integration_id: IntegrationId) -> Result<()> {
        self.client
            .require()?
            .delete_guild_integration(self.id, integration_id)
            .await
    }

    /// Lists the invites (Eris's `getInvites`).
    pub async fn get_invites(&self) -> Result<Vec<Invite>> {
        self.client.require()?.get_guild_invites(self.id).await
    }

    /// Lists the voice regions of the guild (Eris's `getVoiceRegions`).
    pub async fn get_voice_regions(&self) -> Result<Vec<VoiceRegion>> {
        self.client.require()?.get_voice_regions(Some(self.id)).await
    }

    /// Lists the webhooks (Eris's `getWebhooks`).
    pub async fn get_webhooks(&self) -> Result<Vec<Webhook>> {
        self.client.require()?.get_guild_webhooks(self.id).await
    }

    /// Leaves the guild (Eris's `leave`).
    pub async fn leave(&self) -> Result<()> {
        self.client.require()?.leave_guild(self.id).await
    }
}

#[cfg(test)]
mod tests;
