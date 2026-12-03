//! Client and shard events. Each Eris event becomes a variant of [`Event`] (Eris's event name in
//! UpperCamelCase: `messageCreate` → [`Event::MessageCreate`]); the arguments Eris passes become
//! the fields of the variant, named after Eris's documented parameters.
//!
//! The events of one shard are also delivered to the shard's own subscribers as
//! [`ShardEvent::Client`], next to the three events only a shard emits (`ready`, `resume` and
//! `disconnect`, see [`ShardEvent`]).

mod payloads;

use std::sync::Arc;

use serde_json::Value;

use crate::error::Error;
use crate::rest::request_handler::RequestFiles;
use crate::structures::auto_moderation_rule::AutoModerationRule;
use crate::structures::channel::{AnyChannel, AnyThreadChannel};
use crate::structures::entitlement::Entitlement;
use crate::structures::guild::Guild;
use crate::structures::guild_audit_log_entry::GuildAuditLogEntry;
use crate::structures::guild_integration::GuildIntegration;
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::interaction::Interaction;
use crate::structures::invite::Invite;
use crate::structures::member::Member;
use crate::structures::message::Message;
use crate::structures::role::Role;
use crate::structures::soundboard_sound::SoundboardSound;
use crate::structures::stage_instance::StageInstance;
use crate::structures::subscription::Subscription;
use crate::structures::thread_member::ThreadMember;
use crate::structures::unavailable_guild::UnavailableGuild;
use crate::structures::user::User;
use crate::types::guild::{Emoji, Sticker};
use crate::types::message::PartialEmoji;
use crate::types::presence::Presence;

pub use payloads::*;

/// An event of the client (Eris's `Client` events).
///
/// Events are delivered behind an `Arc`, so the size of the large variants does not matter.
#[derive(Debug)]
#[non_exhaustive]
#[allow(clippy::large_enum_variant)]
pub enum Event {
    /// The permissions of an application command changed (Eris's
    /// `applicationCommandPermissionsUpdate`); the payload as Discord sends it.
    ApplicationCommandPermissionsUpdate {
        /// The updated permissions (Eris's `guildApplicationCommandPermissions`).
        guild_application_command_permissions: Value,
    },
    /// An auto moderation rule acted (Eris's `autoModerationActionExecution`).
    AutoModerationActionExecution {
        /// The guild.
        guild: Arc<Guild>,
        /// What happened.
        action: AutoModerationActionExecution,
    },
    /// An auto moderation rule was created (Eris's `autoModerationRuleCreate`).
    AutoModerationRuleCreate {
        /// The guild.
        guild: Arc<Guild>,
        /// The rule.
        rule: Arc<AutoModerationRule>,
    },
    /// An auto moderation rule was deleted (Eris's `autoModerationRuleDelete`).
    AutoModerationRuleDelete {
        /// The guild.
        guild: Arc<Guild>,
        /// The rule, built from the payload when it was not cached.
        rule: Arc<AutoModerationRule>,
    },
    /// An auto moderation rule was updated (Eris's `autoModerationRuleUpdate`).
    AutoModerationRuleUpdate {
        /// The guild.
        guild: Arc<Guild>,
        /// The updated rule.
        rule: Arc<AutoModerationRule>,
        /// The rule before the update, `None` when it was not cached.
        old_rule: Option<OldAutoModerationRule>,
    },
    /// A guild channel was created (Eris's `channelCreate`).
    ChannelCreate {
        /// The channel.
        channel: Arc<AnyChannel>,
    },
    /// A channel was deleted (Eris's `channelDelete`).
    ChannelDelete {
        /// The channel.
        channel: Arc<AnyChannel>,
    },
    /// Discord sent the ephemeral data of a guild's channels (Eris's `channelInfo`), in answer to
    /// a channel info request.
    ChannelInfo {
        /// The guild.
        guild: PossiblyUncached<Guild>,
        /// The data of each channel.
        channels: Vec<ChannelInfo>,
    },
    /// The last pin of a channel changed (Eris's `channelPinUpdate`).
    ChannelPinUpdate {
        /// The channel.
        channel: Arc<AnyChannel>,
        /// When the last message was pinned (Unix milliseconds); `None` once no message is
        /// pinned (Eris gives `NaN`).
        timestamp: Option<u64>,
        /// The previous value.
        old_timestamp: Option<u64>,
    },
    /// A channel was updated (Eris's `channelUpdate`).
    ChannelUpdate {
        /// The updated channel.
        channel: Arc<AnyChannel>,
        /// The channel before the update (`None` for a channel that is not a guild channel).
        old_channel: Option<Box<OldGuildChannel>>,
    },
    /// A shard opened its connection (Eris's `connect`).
    Connect {
        /// The shard.
        shard_id: u32,
    },
    /// Debug information (Eris's `debug`).
    Debug {
        /// The message.
        message: String,
        /// The shard it comes from.
        shard_id: Option<u32>,
    },
    /// Every shard disconnected (Eris's `disconnect`).
    Disconnect,
    /// An entitlement was created (Eris's `entitlementCreate`).
    EntitlementCreate {
        /// The entitlement.
        entitlement: Arc<Entitlement>,
    },
    /// An entitlement was deleted (Eris's `entitlementDelete`).
    EntitlementDelete {
        /// The entitlement.
        entitlement: Arc<Entitlement>,
    },
    /// An entitlement was updated or renewed (Eris's `entitlementUpdate`).
    EntitlementUpdate {
        /// The entitlement.
        entitlement: Arc<Entitlement>,
    },
    /// An error that did not stop the client (Eris's `error`).
    Error {
        /// The error (shared with the `shardDisconnect` event that may follow).
        error: Arc<Error>,
        /// The shard it comes from.
        shard_id: Option<u32>,
    },
    /// A guild audit log entry was created (Eris's `guildAuditLogEntryCreate`).
    GuildAuditLogEntryCreate {
        /// The entry.
        guild_audit_log_entry: Arc<GuildAuditLogEntry>,
    },
    /// A guild became available (Eris's `guildAvailable`).
    GuildAvailable {
        /// The guild.
        guild: Arc<Guild>,
    },
    /// A user was banned (Eris's `guildBanAdd`).
    GuildBanAdd {
        /// The guild (Eris passes `undefined` when it is not cached).
        guild: PossiblyUncached<Guild>,
        /// The banned user.
        user: Arc<User>,
    },
    /// A user was unbanned (Eris's `guildBanRemove`).
    GuildBanRemove {
        /// The guild (Eris passes `undefined` when it is not cached).
        guild: PossiblyUncached<Guild>,
        /// The unbanned user.
        user: Arc<User>,
    },
    /// The bot joined or created a guild (Eris's `guildCreate`).
    GuildCreate {
        /// The guild.
        guild: Arc<Guild>,
    },
    /// The bot left a guild, or the guild was deleted (Eris's `guildDelete`).
    GuildDelete {
        /// The guild.
        guild: PossiblyUncached<Guild>,
    },
    /// A guild's emojis changed (Eris's `guildEmojisUpdate`).
    GuildEmojisUpdate {
        /// The guild.
        guild: PossiblyUncached<Guild>,
        /// The emojis.
        emojis: Vec<Emoji>,
        /// The emojis before, `None` when the guild is not cached.
        old_emojis: Option<Vec<Emoji>>,
    },
    /// A guild's integrations changed (Eris's `guildIntegrationsUpdate`).
    GuildIntegrationsUpdate {
        /// The guild.
        guild: PossiblyUncached<Guild>,
    },
    /// A member joined a guild (Eris's `guildMemberAdd`).
    GuildMemberAdd {
        /// The guild.
        guild: Arc<Guild>,
        /// The member.
        member: Arc<Member>,
    },
    /// Discord sent a chunk of guild members (Eris's `guildMemberChunk`).
    GuildMemberChunk {
        /// The guild.
        guild: Arc<Guild>,
        /// The members of the chunk.
        members: Vec<Arc<Member>>,
    },
    /// A member left a guild (Eris's `guildMemberRemove`).
    GuildMemberRemove {
        /// The guild.
        guild: Arc<Guild>,
        /// The member, or its id and user when it was not cached.
        member: RemovedMember,
    },
    /// A member was updated (Eris's `guildMemberUpdate`).
    GuildMemberUpdate {
        /// The guild.
        guild: Arc<Guild>,
        /// The updated member.
        member: Arc<Member>,
        /// The member before the update, `None` when it was not cached.
        old_member: Option<OldMember>,
    },
    /// A role was created (Eris's `guildRoleCreate`).
    GuildRoleCreate {
        /// The guild.
        guild: Arc<Guild>,
        /// The role.
        role: Arc<Role>,
    },
    /// A role was deleted (Eris's `guildRoleDelete`).
    GuildRoleDelete {
        /// The guild.
        guild: Arc<Guild>,
        /// The role.
        role: Arc<Role>,
    },
    /// A role was updated (Eris's `guildRoleUpdate`).
    GuildRoleUpdate {
        /// The guild.
        guild: Arc<Guild>,
        /// The updated role.
        role: Arc<Role>,
        /// The role before the update, `None` when it was not cached.
        old_role: Option<OldRole>,
    },
    /// A scheduled event was created (Eris's `guildScheduledEventCreate`).
    GuildScheduledEventCreate {
        /// The event.
        event: Arc<GuildScheduledEvent>,
    },
    /// A scheduled event was deleted (Eris's `guildScheduledEventDelete`).
    GuildScheduledEventDelete {
        /// The event.
        event: Arc<GuildScheduledEvent>,
    },
    /// A scheduled event was updated (Eris's `guildScheduledEventUpdate`).
    GuildScheduledEventUpdate {
        /// The updated event.
        event: Arc<GuildScheduledEvent>,
        /// The event before the update, `None` when it was not cached.
        old_event: Option<OldGuildScheduledEvent>,
    },
    /// A user subscribed to a scheduled event (Eris's `guildScheduledEventUserAdd`).
    GuildScheduledEventUserAdd {
        /// The event.
        event: PossiblyUncachedGuildScheduledEvent,
        /// The user.
        user: PossiblyUncached<User>,
    },
    /// A user unsubscribed from a scheduled event (Eris's `guildScheduledEventUserRemove`).
    GuildScheduledEventUserRemove {
        /// The event.
        event: PossiblyUncachedGuildScheduledEvent,
        /// The user.
        user: PossiblyUncached<User>,
    },
    /// A soundboard sound was created (Eris's `guildSoundboardSoundCreate`).
    GuildSoundboardSoundCreate {
        /// The sound.
        sound: Arc<SoundboardSound>,
    },
    /// A soundboard sound was deleted (Eris's `guildSoundboardSoundDelete`).
    GuildSoundboardSoundDelete {
        /// The sound.
        sound: PossiblyUncachedGuildSoundboardSound,
    },
    /// A soundboard sound was updated (Eris's `guildSoundboardSoundUpdate`).
    GuildSoundboardSoundUpdate {
        /// The updated sound.
        sound: Arc<SoundboardSound>,
        /// The sound before the update, `None` when it was not cached.
        old_sound: Option<OldGuildSoundboardSound>,
    },
    /// Several soundboard sounds were updated (Eris's `guildSoundboardSoundsUpdate`).
    GuildSoundboardSoundsUpdate {
        /// The guild.
        guild: PossiblyUncached<Guild>,
        /// The updated sounds.
        sounds: Vec<Arc<SoundboardSound>>,
        /// Each sound before the update, in the same order (`None` for one that was not
        /// cached); `None` as a whole when the guild is not cached.
        old_sounds: Option<Vec<Option<OldGuildSoundboardSound>>>,
    },
    /// A guild's stickers changed (Eris's `guildStickersUpdate`).
    GuildStickersUpdate {
        /// The guild.
        guild: PossiblyUncached<Guild>,
        /// The stickers.
        stickers: Vec<Sticker>,
        /// The stickers before, `None` when the guild is not cached.
        old_stickers: Option<Vec<Sticker>>,
    },
    /// A guild became unavailable (Eris's `guildUnavailable`).
    GuildUnavailable {
        /// The guild.
        guild: Arc<UnavailableGuild>,
    },
    /// A guild was updated (Eris's `guildUpdate`).
    GuildUpdate {
        /// The updated guild.
        guild: Arc<Guild>,
        /// The guild before the update.
        old_guild: Box<OldGuild>,
    },
    /// A shard received HELLO (Eris's `hello`).
    Hello {
        /// The Discord server trace (`_trace`), when sent.
        trace: Option<Value>,
        /// The shard.
        shard_id: u32,
    },
    /// An integration was created (Eris's `integrationCreate`).
    IntegrationCreate {
        /// The guild.
        guild: PossiblyUncached<Guild>,
        /// The integration.
        integration: Arc<GuildIntegration>,
    },
    /// An integration was deleted (Eris's `integrationDelete`).
    IntegrationDelete {
        /// The guild.
        guild: PossiblyUncached<Guild>,
        /// Its id and application.
        integration: DeletedGuildIntegration,
    },
    /// An integration was updated (Eris's `integrationUpdate`).
    IntegrationUpdate {
        /// The guild.
        guild: PossiblyUncached<Guild>,
        /// The integration.
        integration: Arc<GuildIntegration>,
    },
    /// An interaction was created (Eris's `interactionCreate`): a command, a component, an
    /// autocomplete request, a modal submission, a ping, or an interaction of an unknown type.
    InteractionCreate {
        /// The interaction.
        interaction: Arc<Interaction>,
    },
    /// An invite was created (Eris's `inviteCreate`).
    InviteCreate {
        /// The guild.
        guild: Arc<Guild>,
        /// The invite.
        invite: Arc<Invite>,
    },
    /// An invite was deleted (Eris's `inviteDelete`).
    InviteDelete {
        /// The guild.
        guild: Arc<Guild>,
        /// The invite (code, channel and guild).
        invite: Arc<Invite>,
    },
    /// A message was sent (Eris's `messageCreate`).
    MessageCreate {
        /// The message (not cached when its channel is not).
        message: Arc<Message>,
    },
    /// A message was deleted (Eris's `messageDelete`).
    MessageDelete {
        /// The message.
        message: PossiblyUncachedMessage,
    },
    /// Messages were deleted at once (Eris's `messageDeleteBulk`).
    MessageDeleteBulk {
        /// The messages.
        messages: Vec<PossiblyUncachedMessage>,
    },
    /// A user voted on a poll (Eris's `messagePollVoteAdd`).
    MessagePollVoteAdd {
        /// The message of the poll.
        message: PossiblyUncachedMessage,
        /// The voter.
        user: PossiblyUncached<User>,
        /// The answer.
        answer_id: u64,
    },
    /// A user removed a poll vote (Eris's `messagePollVoteRemove`).
    MessagePollVoteRemove {
        /// The message of the poll.
        message: PossiblyUncachedMessage,
        /// The voter.
        user: PossiblyUncached<User>,
        /// The answer.
        answer_id: u64,
    },
    /// Someone reacted to a message (Eris's `messageReactionAdd`).
    MessageReactionAdd {
        /// The message.
        message: PossiblyUncachedMessage,
        /// The emoji.
        emoji: PartialEmoji,
        /// The member who reacted in a guild, otherwise the user id.
        reactor: PossiblyUncached<Member>,
        /// Whether it is a super reaction.
        burst: bool,
    },
    /// Someone removed a reaction (Eris's `messageReactionRemove`).
    MessageReactionRemove {
        /// The message.
        message: PossiblyUncachedMessage,
        /// The emoji.
        emoji: PartialEmoji,
        /// The user who removed it.
        user_id: crate::id::UserId,
        /// Whether it was a super reaction.
        burst: bool,
    },
    /// Every reaction of a message was removed (Eris's `messageReactionRemoveAll`).
    MessageReactionRemoveAll {
        /// The message.
        message: PossiblyUncachedMessage,
    },
    /// Every reaction of one emoji was removed (Eris's `messageReactionRemoveEmoji`).
    MessageReactionRemoveEmoji {
        /// The message.
        message: PossiblyUncachedMessage,
        /// The emoji.
        emoji: PartialEmoji,
    },
    /// A message was edited (Eris's `messageUpdate`).
    MessageUpdate {
        /// The message, or the raw update when it was not cached.
        message: UpdatedMessage,
        /// The message before the update, `None` when it was not cached.
        old_message: Option<Box<OldMessage>>,
    },
    /// A member's presence changed (Eris's `presenceUpdate`).
    PresenceUpdate {
        /// The member (Eris's `other`).
        other: Arc<Member>,
        /// The presence before, `None` when the member was not cached.
        old_presence: Option<Presence>,
    },
    /// A shard was rate limited for a gateway command (Eris's `rateLimited`).
    RateLimited {
        /// The rate limit.
        rate_limit: GatewayRateLimit,
        /// The shard.
        shard_id: u32,
    },
    /// The REST handler received an answer (Eris's `rawREST`).
    RawRest(Box<RawRestEvent>),
    /// A shard received a packet (Eris's `rawWS`).
    RawWs {
        /// The packet as received.
        packet: RawPacket,
        /// The shard.
        shard_id: u32,
    },
    /// Every shard is ready (Eris's `ready`).
    Ready,
    /// A shard disconnected (Eris's `shardDisconnect`).
    ShardDisconnect {
        /// The error that caused it, if any.
        error: Option<Arc<Error>>,
        /// The shard.
        shard_id: u32,
    },
    /// A shard processed READY (Eris's `shardPreReady`).
    ShardPreReady {
        /// The shard.
        shard_id: u32,
    },
    /// A shard is ready (Eris's `shardReady`).
    ShardReady {
        /// The shard.
        shard_id: u32,
    },
    /// A shard resumed its session (Eris's `shardResume`).
    ShardResume {
        /// The shard.
        shard_id: u32,
    },
    /// Discord sent a guild's soundboard sounds (Eris's `soundboardSounds`).
    SoundboardSounds {
        /// The guild.
        guild: PossiblyUncached<Guild>,
        /// The sounds.
        sounds: Vec<Arc<SoundboardSound>>,
    },
    /// A stage instance was created (Eris's `stageInstanceCreate`).
    StageInstanceCreate {
        /// The stage instance.
        stage_instance: Arc<StageInstance>,
    },
    /// A stage instance was deleted (Eris's `stageInstanceDelete`).
    StageInstanceDelete {
        /// The stage instance.
        stage_instance: Arc<StageInstance>,
    },
    /// A stage instance was updated (Eris's `stageInstanceUpdate`).
    StageInstanceUpdate {
        /// The stage instance, or the raw payload when the guild is not cached.
        stage_instance: UpdatedStageInstance,
        /// The instance before the update, `None` when it was not cached.
        old_stage_instance: Option<OldStageInstance>,
    },
    /// A subscription was created (Eris's `subscriptionCreate`).
    SubscriptionCreate {
        /// The subscription.
        subscription: Arc<Subscription>,
    },
    /// A subscription was deleted (Eris's `subscriptionDelete`).
    SubscriptionDelete {
        /// The subscription.
        subscription: Arc<Subscription>,
    },
    /// A subscription was updated (Eris's `subscriptionUpdate`).
    SubscriptionUpdate {
        /// The subscription.
        subscription: Arc<Subscription>,
    },
    /// A thread was created, or the bot was added to a private thread (Eris's `threadCreate`).
    ThreadCreate {
        /// The thread.
        channel: Arc<AnyThreadChannel>,
    },
    /// A thread was deleted (Eris's `threadDelete`).
    ThreadDelete {
        /// The thread.
        channel: Arc<AnyThreadChannel>,
    },
    /// The bot gained access to threads (Eris's `threadListSync`).
    ThreadListSync {
        /// The guild.
        guild: Arc<Guild>,
        /// Threads the bot no longer sees.
        deleted_threads: Vec<PossiblyUncached<AnyThreadChannel>>,
        /// The active threads.
        active_threads: Vec<Arc<AnyThreadChannel>>,
        /// The bot's thread members in the synced threads.
        joined_threads_member: Vec<Arc<ThreadMember>>,
    },
    /// The bot's thread member was updated (Eris's `threadMemberUpdate`).
    ThreadMemberUpdate {
        /// The thread.
        channel: Arc<AnyThreadChannel>,
        /// The member.
        member: Arc<ThreadMember>,
        /// The member before the update, `None` when it was not cached.
        old_member: Option<OldThreadMember>,
    },
    /// Members were added to or removed from a thread (Eris's `threadMembersUpdate`).
    ThreadMembersUpdate {
        /// The thread.
        channel: Arc<AnyThreadChannel>,
        /// The added members.
        added_members: Vec<Arc<ThreadMember>>,
        /// The removed members.
        removed_members: Vec<PossiblyUncached<ThreadMember>>,
    },
    /// A thread was updated (Eris's `threadUpdate`).
    ThreadUpdate {
        /// The updated thread.
        channel: Arc<AnyThreadChannel>,
        /// The thread before the update, `None` when it was not cached.
        old_channel: Option<OldThread>,
    },
    /// A user started typing (Eris's `typingStart`).
    TypingStart {
        /// The channel.
        channel: PossiblyUncached<AnyChannel>,
        /// The user.
        user: PossiblyUncached<User>,
        /// The member, in a cached guild.
        member: Option<Arc<Member>>,
    },
    /// A guild is unavailable (Eris's `unavailableGuildCreate`).
    UnavailableGuildCreate {
        /// The guild.
        guild: Arc<UnavailableGuild>,
    },
    /// A shard received a packet it does not handle (Eris's `unknown`).
    Unknown {
        /// The packet.
        packet: RawPacket,
        /// The shard.
        shard_id: Option<u32>,
    },
    /// A user changed (Eris's `userUpdate`).
    UserUpdate {
        /// The updated user.
        user: Arc<User>,
        /// The user before the update, `None` when it was not cached.
        old_user: Option<OldUser>,
    },
    /// A user sent a voice channel effect (Eris's `voiceChannelEffectSend`).
    VoiceChannelEffectSend {
        /// The effect.
        effect: VoiceChannelEffect,
    },
    /// A member joined a voice channel (Eris's `voiceChannelJoin`).
    VoiceChannelJoin {
        /// The member.
        member: Arc<Member>,
        /// The channel (Eris's `newChannel`).
        new_channel: Arc<AnyChannel>,
    },
    /// A member left a voice channel (Eris's `voiceChannelLeave`).
    VoiceChannelLeave {
        /// The member.
        member: Arc<Member>,
        /// The channel (Eris's `oldChannel`).
        old_channel: Arc<AnyChannel>,
    },
    /// The voice session start time of a channel changed (Eris's
    /// `voiceChannelStartTimeUpdate`).
    VoiceChannelStartTimeUpdate {
        /// The channel.
        channel: Arc<AnyChannel>,
        /// The previous start time.
        old_channel: OldVoiceChannelStartTime,
    },
    /// The status of a voice channel changed (Eris's `voiceChannelStatusUpdate`).
    VoiceChannelStatusUpdate {
        /// The channel.
        channel: Arc<AnyChannel>,
        /// The previous status.
        old_channel: VoiceStatus,
    },
    /// A member moved between voice channels (Eris's `voiceChannelSwitch`).
    VoiceChannelSwitch {
        /// The member.
        member: Arc<Member>,
        /// The channel joined.
        new_channel: Arc<AnyChannel>,
        /// The channel left.
        old_channel: Arc<AnyChannel>,
    },
    /// A member's voice state changed (Eris's `voiceStateUpdate`).
    VoiceStateUpdate {
        /// The member, or its id and voice state when it is not cached.
        member: VoiceStateMember,
        /// The state before, `None` for an uncached member.
        old_state: Option<OldVoiceState>,
    },
    /// A warning (Eris's `warn`).
    Warn {
        /// The message.
        message: String,
        /// The shard it comes from.
        shard_id: Option<u32>,
    },
    /// A channel's webhooks changed (Eris's `webhooksUpdate`).
    WebhooksUpdate {
        /// The channel and guild.
        data: WebhookData,
    },
}

/// An event of a shard (Eris's `ShardEvents`): every event the shard emits for the client, plus
/// the three the shard emits for itself.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ShardEvent {
    /// The shard is ready (Eris's shard `ready`; the client relays it as `shardReady`).
    Ready,
    /// The shard resumed (Eris's shard `resume`; the client relays it as `shardResume`).
    Resume,
    /// The shard disconnected (Eris's shard `disconnect`; the client relays it as
    /// `shardDisconnect`).
    Disconnect {
        /// The error that caused it, if any.
        error: Option<Arc<Error>>,
    },
    /// An event the shard emitted on the client too.
    Client(Arc<Event>),
}

/// A REST answer (Eris's `rawREST` payload, `RawRESTRequest`).
#[derive(Debug, Clone)]
pub struct RawRestEvent {
    /// Uppercase HTTP method.
    pub method: String,
    /// URL of the endpoint.
    pub url: String,
    /// Whether the request carried the token.
    pub auth: bool,
    /// The payload.
    pub body: Option<Value>,
    /// The uploaded files.
    pub file: Option<RequestFiles>,
    /// The rate limit route.
    pub route: String,
    /// Whether the request was prioritized in its queue.
    pub short: bool,
    /// HTTP status of the answer (Eris passes the whole response object).
    pub status: u16,
    /// Headers of the answer.
    pub headers: Vec<(String, String)>,
    /// Time from sending to the answer's headers, in milliseconds.
    pub latency: i64,
}

#[cfg(test)]
mod tests;
