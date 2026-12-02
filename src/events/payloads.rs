//! The payload types of the events: the objects Eris builds for its events (old states,
//! placeholders for what is not cached, small records) with their Eris property names in
//! `snake_case`.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::constants::{
    AutoModerationEventType, AutoModerationTriggerType, ChannelFlags, ChannelType, DefaultMessageNotificationLevel,
    ExplicitContentFilterLevel, ForumLayoutType, GuildFeature, GuildNsfwLevel, GuildScheduledEventEntityType,
    GuildScheduledEventPrivacyLevel, GuildScheduledEventStatus, MemberFlags, MessageFlags, MfaLevel, PremiumTier,
    RoleFlags, SortOrderType, StageInstancePrivacyLevel, SystemChannelFlags, VerificationLevel, VideoQualityMode,
    VoiceChannelEffectAnimationType,
};
use crate::id::{
    ApplicationId, AutoModerationRuleId, ChannelId, EmojiId, GuildId, IntegrationId, MessageId, RoleId,
    ScheduledEventId, Snowflake, SoundId, UserId,
};
use crate::structures::auto_moderation_rule::AutoModerationRule;
use crate::structures::channel::AnyChannel;
use crate::structures::guild::Guild;
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::member::Member;
use crate::structures::message::Message;
use crate::structures::permission::Permission;
use crate::structures::permission_overwrite::PermissionOverwrite;
use crate::structures::role::Role;
use crate::structures::soundboard_sound::SoundboardSound;
use crate::structures::stage_instance::StageInstance;
use crate::structures::thread_member::ThreadMember;
use crate::structures::user::User;
use crate::structures::voice_state::VoiceState;
use crate::types::auto_moderation::{AutoModerationAction, AutoModerationTriggerMetadata};
use crate::types::channel::{AutoArchiveDuration, DefaultReactionEmoji, ForumTag, ThreadMetadata};
use crate::types::guild::{Emoji, GuildIncidentData, Sticker, WelcomeChannel};
use crate::types::guild_scheduled_event::GuildScheduledEventMetadata;
use crate::types::message::{Attachment, Embed, PartialEmoji, Poll};
use crate::types::role::{RoleColors, RoleTags};
use crate::types::user::{AvatarDecorationData, PrimaryGuild, UserCollectibles};
use crate::util::collection::{Cached, Collection};
use crate::util::json;

/// A cached object, or only its id when it is not cached (Eris's `PossiblyUncached...` types,
/// whose uncached form is `{ id }`, the `Uncached` interface).
#[derive(Debug)]
pub enum PossiblyUncached<T: Cached> {
    /// The cached object.
    Cached(Arc<T>),
    /// Only the id is known.
    Uncached {
        /// The id.
        id: T::Key,
    },
}

impl<T: Cached> Clone for PossiblyUncached<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Cached(item) => Self::Cached(Arc::clone(item)),
            Self::Uncached { id } => Self::Uncached { id: *id },
        }
    }
}

impl<T: Cached> PossiblyUncached<T> {
    /// The cached object, or the id when `cached` is `None`.
    pub fn from_cache(cached: Option<Arc<T>>, id: T::Key) -> Self {
        cached.map_or(Self::Uncached { id }, Self::Cached)
    }

    /// The id.
    pub fn id(&self) -> T::Key {
        match self {
            Self::Cached(item) => item.key(),
            Self::Uncached { id } => *id,
        }
    }

    /// The cached object, when there is one.
    pub fn cached(&self) -> Option<&Arc<T>> {
        match self {
            Self::Cached(item) => Some(item),
            Self::Uncached { .. } => None,
        }
    }
}

/// The channel of an uncached message: the cached channel, or its id and the guild id Discord
/// sent (Eris's `{ id, guild: { id } }`).
#[derive(Debug, Clone)]
pub enum MessageChannel {
    /// The cached channel.
    Cached(Arc<AnyChannel>),
    /// Only the ids are known.
    Uncached {
        /// The channel.
        id: ChannelId,
        /// The guild, for a guild channel.
        guild_id: Option<GuildId>,
    },
}

impl MessageChannel {
    /// The channel id.
    pub fn id(&self) -> ChannelId {
        match self {
            Self::Cached(channel) => channel.id(),
            Self::Uncached { id, .. } => *id,
        }
    }

    /// The guild id (Eris's `channel.guild.id`).
    pub fn guild_id(&self) -> Option<GuildId> {
        match self {
            Self::Cached(channel) => channel.guild_id(),
            Self::Uncached { guild_id, .. } => *guild_id,
        }
    }
}

/// A message that is not cached: what Discord sent about it (the uncached form of Eris's
/// `PossiblyUncachedMessage`).
#[derive(Debug, Clone)]
pub struct UncachedMessage {
    /// The message.
    pub id: MessageId,
    /// Its channel.
    pub channel: MessageChannel,
    /// Its guild, for a guild message (Eris's `guildID`).
    pub guild_id: Option<GuildId>,
}

/// A cached message, or what Discord sent about one that is not cached (Eris's
/// `PossiblyUncachedMessage`).
#[derive(Debug, Clone)]
pub enum PossiblyUncachedMessage {
    /// The cached message.
    Cached(Arc<Message>),
    /// The message is not cached.
    Uncached(UncachedMessage),
}

impl PossiblyUncachedMessage {
    /// The message id.
    pub fn id(&self) -> MessageId {
        match self {
            Self::Cached(m) => m.id,
            Self::Uncached(m) => m.id,
        }
    }
}

/// The message of a `messageUpdate` event: the updated message, or the raw update when the
/// message is not cached (Eris passes the payload with a `channel` key then).
#[derive(Debug, Clone)]
pub enum UpdatedMessage {
    /// The updated (and cached, or built) message.
    Message(Arc<Message>),
    /// The raw update of an uncached message.
    Partial {
        /// The payload Discord sent.
        data: Value,
        /// The channel: the cached one, or its id.
        channel: PossiblyUncached<AnyChannel>,
    },
}

/// The stage instance of a `stageInstanceUpdate` event: the cached instance, or the raw payload
/// when the guild is not cached (as Eris passes it).
#[derive(Debug, Clone)]
pub enum UpdatedStageInstance {
    /// The updated instance.
    Cached(Arc<StageInstance>),
    /// The payload Discord sent.
    Raw(Value),
}

/// A removed member that was not cached (Eris's `MemberPartial`).
#[derive(Debug, Clone)]
pub struct MemberPartial {
    /// The user id.
    pub id: UserId,
    /// The user, built from the payload (not cached).
    pub user: Arc<User>,
}

/// The member of a `guildMemberRemove` event.
#[derive(Debug, Clone)]
pub enum RemovedMember {
    /// The member that was cached.
    Cached(Arc<Member>),
    /// The member was not cached.
    Partial(MemberPartial),
}

/// A member that is not cached and that Discord sent without member object (Eris's
/// `UncachedMemberVoiceState`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UncachedMemberVoiceState {
    /// The user id.
    pub id: UserId,
    /// The voice state flags.
    pub voice_state: OldVoiceState,
}

/// The member of a `voiceStateUpdate` event.
#[derive(Debug, Clone)]
pub enum VoiceStateMember {
    /// The member.
    Member(Arc<Member>),
    /// The member is not cached.
    Uncached(UncachedMemberVoiceState),
}

/// A scheduled event, or its id and guild when it is not cached (Eris's
/// `PossiblyUncachedGuildScheduledEvent`, `{ id, guild }`).
#[derive(Debug, Clone)]
pub enum PossiblyUncachedGuildScheduledEvent {
    /// The cached event.
    Cached(Arc<GuildScheduledEvent>),
    /// The event is not cached.
    Uncached {
        /// The event.
        id: ScheduledEventId,
        /// Its guild.
        guild: PossiblyUncached<Guild>,
    },
}

/// A soundboard sound, or its id and guild when it is not cached (Eris's
/// `PossiblyUncachedGuildSoundboardSound`).
#[derive(Debug, Clone)]
pub enum PossiblyUncachedGuildSoundboardSound {
    /// The cached sound.
    Cached(Arc<SoundboardSound>),
    /// The sound is not cached.
    Uncached {
        /// The sound.
        id: SoundId,
        /// Its guild.
        guild: PossiblyUncached<Guild>,
    },
}

/// A packet of the gateway (Eris's `RawPacket`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawPacket {
    /// The opcode.
    pub op: u64,
    /// The data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<Value>,
    /// The sequence number of a dispatch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<u64>,
    /// The event name of a dispatch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<String>,
}

/// The meta data of a gateway rate limit.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GatewayRateLimitMeta {
    /// The guild of a members request (Eris's `guildID`).
    pub guild_id: Option<GuildId>,
    /// The nonce of a members request.
    pub nonce: Option<String>,
}

/// A gateway rate limit (Eris's `GatewayRateLimit`).
#[derive(Debug, Clone, PartialEq)]
pub struct GatewayRateLimit {
    /// What was rate limited.
    pub meta: GatewayRateLimitMeta,
    /// The opcode that was rate limited.
    pub opcode: u64,
    /// Seconds to wait (Eris's `retryAfter`).
    pub retry_after: Option<f64>,
}

/// The channel and guild of a `webhooksUpdate` event (Eris's `WebhookData`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebhookData {
    /// The channel (Eris's `channelID`).
    pub channel_id: Option<ChannelId>,
    /// The guild (Eris's `guildID`).
    pub guild_id: Option<GuildId>,
}

/// A deleted integration (Eris's `DeletedGuildIntegration`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeletedGuildIntegration {
    /// The bot or OAuth2 application of the integration (Eris's `applicationID`).
    pub application_id: Option<ApplicationId>,
    /// The integration.
    pub id: IntegrationId,
}

/// The ephemeral data of a channel (Eris's `ChannelInfo`). A field is `None` when it was not
/// requested, `Some(None)` when Discord sent `null`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelInfo {
    /// The channel.
    pub id: ChannelId,
    /// The voice channel status.
    pub status: Option<Option<String>>,
    /// When the voice session started (Unix milliseconds; Discord sends seconds, and `0` reads
    /// as `null`).
    pub voice_start_time: Option<Option<u64>>,
}

/// What an auto moderation rule did (Eris's `AutoModerationActionExecution`).
#[derive(Debug, Clone, PartialEq)]
pub struct AutoModerationActionExecution {
    /// The action.
    pub action: Option<AutoModerationAction>,
    /// The system message the alert action posted (Eris's `alertSystemMessageID`).
    pub alert_system_message_id: Option<MessageId>,
    /// The channel of the content (Eris's `channelID`).
    pub channel_id: Option<ChannelId>,
    /// The content (needs the message content intent).
    pub content: Option<String>,
    /// The guild (Eris's `guildID`).
    pub guild_id: Option<GuildId>,
    /// The part of the content that matched.
    pub matched_content: Option<String>,
    /// The keyword that matched.
    pub matched_keyword: Option<String>,
    /// The message (Eris's `messageID`).
    pub message_id: Option<MessageId>,
    /// The rule (Eris's `ruleID`).
    pub rule_id: Option<AutoModerationRuleId>,
    /// The trigger of the rule.
    pub rule_trigger_type: Option<AutoModerationTriggerType>,
    /// The user (Eris's `userID`).
    pub user_id: Option<UserId>,
}

impl AutoModerationActionExecution {
    /// The execution of a payload.
    pub(crate) fn from_payload(d: &Value) -> Self {
        Self {
            action: json::non_null(d, "action").map(AutoModerationAction::from_payload),
            alert_system_message_id: json::id(d, "alert_system_message_id"),
            channel_id: json::id(d, "channel_id"),
            content: json::string(d, "content"),
            guild_id: json::id(d, "guild_id"),
            matched_content: json::string(d, "matched_content"),
            matched_keyword: json::string(d, "matched_keyword"),
            message_id: json::id(d, "message_id"),
            rule_id: json::id(d, "rule_id"),
            rule_trigger_type: json::uint(d, "rule_trigger_type").map(AutoModerationTriggerType::from_value),
            user_id: json::id(d, "user_id"),
        }
    }
}

/// A voice channel effect (Eris's `VoiceChannelEffect`).
#[derive(Debug, Clone)]
pub struct VoiceChannelEffect {
    /// The voice channel.
    pub channel: PossiblyUncached<AnyChannel>,
    /// The guild.
    pub guild: PossiblyUncached<Guild>,
    /// The user who sent it.
    pub user: PossiblyUncached<User>,
    /// The emoji.
    pub emoji: Option<PartialEmoji>,
    /// The animation type.
    pub animation_type: Option<VoiceChannelEffectAnimationType>,
    /// The animation (Eris's `animationID`).
    pub animation_id: Option<u64>,
    /// The soundboard sound (Eris's `soundID`, a string or a number).
    pub sound_id: Option<Snowflake>,
    /// The volume of the sound, between 0 and 1.
    pub sound_volume: Option<f64>,
}

/// The status of a voice channel before a `voiceChannelStatusUpdate` (Eris's `VoiceStatus`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceStatus {
    /// The old status.
    pub status: Option<String>,
}

/// The voice session start time before a `voiceChannelStartTimeUpdate` (Eris's
/// `OldVoiceChannelStartTime`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OldVoiceChannelStartTime {
    /// When the previous session started (Unix milliseconds).
    pub voice_start_time: Option<u64>,
}

/// The voice state flags of a member (Eris's `OldVoiceState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OldVoiceState {
    /// Deafened by the guild.
    pub deaf: bool,
    /// Muted by the guild.
    pub mute: bool,
    /// Deafened by the member.
    pub self_deaf: bool,
    /// Muted by the member.
    pub self_mute: bool,
    /// Streaming.
    pub self_stream: bool,
    /// Camera on.
    pub self_video: bool,
}

impl OldVoiceState {
    /// The flags of a voice state.
    pub(crate) fn of(state: &VoiceState) -> Self {
        Self {
            deaf: state.deaf,
            mute: state.mute,
            self_deaf: state.self_deaf,
            self_mute: state.self_mute,
            self_stream: state.self_stream,
            self_video: state.self_video,
        }
    }

    /// The flags of a `VOICE_STATE_UPDATE` payload (absent ones `false`).
    pub(crate) fn from_payload(d: &Value) -> Self {
        let flag = |k: &str| d.get(k).and_then(Value::as_bool).unwrap_or(false);
        Self {
            deaf: flag("deaf"),
            mute: flag("mute"),
            self_deaf: flag("self_deaf"),
            self_mute: flag("self_mute"),
            self_stream: flag("self_stream"),
            self_video: flag("self_video"),
        }
    }
}

/// A user before a `userUpdate` (Eris's `getOldUserData`, typed `PartialUser`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldUser {
    /// Avatar hash.
    pub avatar: Option<String>,
    /// Avatar decoration.
    pub avatar_decoration_data: Option<AvatarDecorationData>,
    /// Collectibles.
    pub collectibles: Option<UserCollectibles>,
    /// Discriminator.
    pub discriminator: String,
    /// Display name.
    pub global_name: Option<String>,
    /// Guild tag.
    pub primary_guild: Option<PrimaryGuild>,
    /// Name.
    pub username: String,
}

impl OldUser {
    /// The fields of a user that `userUpdate` reports (Eris's `getOldUserData`).
    pub(crate) fn of(user: &User) -> Self {
        Self {
            avatar: user.avatar.clone(),
            avatar_decoration_data: user.avatar_decoration_data.clone(),
            collectibles: user.collectibles.clone(),
            discriminator: user.discriminator.clone(),
            global_name: user.global_name.clone(),
            primary_guild: user.primary_guild.clone(),
            username: user.username.clone(),
        }
    }
}

/// A member before a `guildMemberUpdate` (Eris's `OldMember`).
#[derive(Debug, Clone, PartialEq)]
pub struct OldMember {
    /// Guild avatar hash.
    pub avatar: Option<String>,
    /// Avatar decoration (the guild one, or the user's).
    pub avatar_decoration_data: Option<AvatarDecorationData>,
    /// Banner hash (the guild one, or the user's).
    pub banner: Option<String>,
    /// Collectibles (the guild ones, or the user's).
    pub collectibles: Option<UserCollectibles>,
    /// End of the timeout (Unix milliseconds).
    pub communication_disabled_until: Option<u64>,
    /// Member flags.
    pub flags: Option<MemberFlags>,
    /// Role ids.
    pub roles: Vec<RoleId>,
    /// Nickname.
    pub nick: Option<String>,
    /// When the member started boosting (Unix milliseconds).
    pub premium_since: Option<u64>,
    /// Whether the member has not passed the membership screening.
    pub pending: Option<bool>,
}

impl OldMember {
    /// The fields of a member that `guildMemberUpdate` reports.
    pub(crate) fn of(member: &Member) -> Self {
        Self {
            avatar: member.avatar.clone(),
            avatar_decoration_data: member.avatar_decoration_data(),
            banner: member.banner(),
            collectibles: member.collectibles(),
            communication_disabled_until: member.communication_disabled_until,
            flags: member.flags,
            roles: member.roles.clone(),
            nick: member.nick.clone(),
            premium_since: member.premium_since,
            pending: member.pending,
        }
    }
}

/// A role before a `guildRoleUpdate` (Eris's `OldRole`).
#[derive(Debug, Clone, PartialEq)]
pub struct OldRole {
    /// Color.
    pub color: u64,
    /// Colors.
    pub colors: Option<RoleColors>,
    /// Role flags.
    pub flags: Option<RoleFlags>,
    /// Whether the role is shown separately.
    pub hoist: bool,
    /// Icon hash.
    pub icon: Option<String>,
    /// Whether an integration manages the role.
    pub managed: bool,
    /// Whether the role can be mentioned.
    pub mentionable: bool,
    /// Name.
    pub name: String,
    /// Permissions.
    pub permissions: Permission,
    /// Position.
    pub position: i64,
    /// Tags.
    pub tags: Option<RoleTags>,
    /// Unicode emoji.
    pub unicode_emoji: Option<String>,
}

impl OldRole {
    /// The fields of a role that `guildRoleUpdate` reports.
    pub(crate) fn of(role: &Role) -> Self {
        Self {
            color: role.color,
            colors: role.colors,
            flags: role.flags,
            hoist: role.hoist,
            icon: role.icon.clone(),
            managed: role.managed,
            mentionable: role.mentionable,
            name: role.name.clone(),
            permissions: role.permissions,
            position: role.position,
            tags: role.tags.clone(),
            unicode_emoji: role.unicode_emoji.clone(),
        }
    }
}

/// An auto moderation rule before an update (Eris's `OldAutoModerationRule`).
#[derive(Debug, Clone, PartialEq)]
pub struct OldAutoModerationRule {
    /// Actions.
    pub actions: Option<Vec<AutoModerationAction>>,
    /// Whether the rule is enabled.
    pub enabled: Option<bool>,
    /// When the rule is checked.
    pub event_type: Option<AutoModerationEventType>,
    /// Channels not affected.
    pub exempt_channels: Option<Vec<ChannelId>>,
    /// Roles not affected.
    pub exempt_roles: Option<Vec<RoleId>>,
    /// Name.
    pub name: Option<String>,
    /// Trigger data.
    pub trigger_metadata: Option<AutoModerationTriggerMetadata>,
}

impl OldAutoModerationRule {
    /// The fields of a rule that `autoModerationRuleUpdate` reports.
    pub(crate) fn of(rule: &AutoModerationRule) -> Self {
        Self {
            actions: rule.actions.clone(),
            enabled: rule.enabled,
            event_type: rule.event_type,
            exempt_channels: rule.exempt_channels.clone(),
            exempt_roles: rule.exempt_roles.clone(),
            name: rule.name.clone(),
            trigger_metadata: rule.trigger_metadata.clone(),
        }
    }
}

/// The welcome screen in an [`OldGuild`]: its description and channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldWelcomeScreen {
    /// Description.
    pub description: Option<String>,
    /// Channels (Eris's `welcomeChannels`).
    pub welcome_channels: Option<Vec<WelcomeChannel>>,
}

/// A guild before a `guildUpdate` (Eris's `OldGuild`).
#[derive(Debug, Clone, PartialEq)]
pub struct OldGuild {
    /// AFK channel (Eris's `afkChannelID`).
    pub afk_channel_id: Option<ChannelId>,
    /// AFK timeout in seconds.
    pub afk_timeout: Option<u64>,
    /// Whether the guild was removed from discovery automatically.
    pub auto_removed: Option<bool>,
    /// Banner hash.
    pub banner: Option<String>,
    /// Default notification level.
    pub default_notifications: Option<DefaultMessageNotificationLevel>,
    /// Description.
    pub description: Option<String>,
    /// Discovery splash hash.
    pub discovery_splash: Option<String>,
    /// Number of emojis (discovery).
    pub emoji_count: Option<u64>,
    /// Emojis.
    pub emojis: Vec<Emoji>,
    /// Explicit content filter.
    pub explicit_content_filter: Option<ExplicitContentFilterLevel>,
    /// Features.
    pub features: Vec<GuildFeature>,
    /// Icon hash.
    pub icon: Option<String>,
    /// Security incidents.
    pub incidents_data: Option<GuildIncidentData>,
    /// Discovery keywords.
    pub keywords: Option<Vec<String>>,
    /// Whether the guild is large.
    pub large: Option<bool>,
    /// Maximum number of members.
    pub max_members: Option<u64>,
    /// Maximum number of users in a video channel.
    pub max_video_channel_users: Option<u64>,
    /// Two-factor requirement for moderators.
    pub mfa_level: Option<MfaLevel>,
    /// Name.
    pub name: String,
    /// Age restriction level.
    pub nsfw_level: Option<GuildNsfwLevel>,
    /// Owner (Eris's `ownerID`).
    pub owner_id: Option<UserId>,
    /// Preferred locale.
    pub preferred_locale: Option<String>,
    /// Whether the boost progress bar is shown.
    pub premium_progress_bar_enabled: Option<bool>,
    /// Number of boosts.
    pub premium_subscription_count: Option<u64>,
    /// Boost tier.
    pub premium_tier: Option<PremiumTier>,
    /// Primary discovery category.
    pub primary_category: Option<Value>,
    /// Primary discovery category id (Eris's `primaryCategoryID`).
    pub primary_category_id: Option<u64>,
    /// Community updates channel (Eris's `publicUpdatesChannelID`).
    pub public_updates_channel_id: Option<ChannelId>,
    /// Rules channel (Eris's `rulesChannelID`).
    pub rules_channel_id: Option<ChannelId>,
    /// Invite splash hash.
    pub splash: Option<String>,
    /// Stickers.
    pub stickers: Vec<Sticker>,
    /// System channel flags.
    pub system_channel_flags: Option<SystemChannelFlags>,
    /// System messages channel (Eris's `systemChannelID`).
    pub system_channel_id: Option<ChannelId>,
    /// Vanity invite code (Eris's `vanityURL`).
    pub vanity_url: Option<String>,
    /// Verification level.
    pub verification_level: Option<VerificationLevel>,
    /// Welcome screen.
    pub welcome_screen: Option<OldWelcomeScreen>,
}

impl OldGuild {
    /// The fields of a guild that `guildUpdate` reports.
    pub(crate) fn of(guild: &Guild) -> Self {
        Self {
            afk_channel_id: guild.afk_channel_id,
            afk_timeout: guild.afk_timeout,
            auto_removed: guild.auto_removed,
            banner: guild.banner.clone(),
            default_notifications: guild.default_notifications,
            description: guild.description.clone(),
            discovery_splash: guild.discovery_splash.clone(),
            emoji_count: guild.emoji_count,
            emojis: guild.emojis.clone(),
            explicit_content_filter: guild.explicit_content_filter,
            features: guild.features.clone(),
            icon: guild.icon.clone(),
            incidents_data: guild.incidents_data,
            keywords: guild.keywords.clone(),
            large: guild.large,
            max_members: guild.max_members,
            max_video_channel_users: guild.max_video_channel_users,
            mfa_level: guild.mfa_level,
            name: guild.name.clone(),
            nsfw_level: guild.nsfw_level,
            owner_id: guild.owner_id,
            preferred_locale: guild.preferred_locale.clone(),
            premium_progress_bar_enabled: guild.premium_progress_bar_enabled,
            premium_subscription_count: guild.premium_subscription_count,
            premium_tier: guild.premium_tier,
            primary_category: guild.primary_category.clone(),
            primary_category_id: guild.primary_category_id,
            public_updates_channel_id: guild.public_updates_channel_id,
            rules_channel_id: guild.rules_channel_id,
            splash: guild.splash.clone(),
            stickers: guild.stickers.clone(),
            system_channel_flags: guild.system_channel_flags,
            system_channel_id: guild.system_channel_id,
            vanity_url: guild.vanity_url.clone(),
            verification_level: guild.verification_level,
            welcome_screen: guild.welcome_screen.as_ref().map(|w| OldWelcomeScreen {
                description: w.description.clone(),
                welcome_channels: w.welcome_channels.clone(),
            }),
        }
    }
}

/// A guild channel before a `channelUpdate` (Eris's `OldGuildChannel`, with the fields of
/// `OldForumChannel`, `OldGuildTextChannel` and `OldVoiceChannel`). A field the channel kind does
/// not have is `None`, as in Eris.
#[derive(Debug, Clone)]
pub struct OldGuildChannel {
    /// Forum tags (forum and media channels).
    pub available_tags: Option<Vec<ForumTag>>,
    /// Bitrate (voice channels).
    pub bitrate: Option<u64>,
    /// Default thread archive duration.
    pub default_auto_archive_duration: Option<AutoArchiveDuration>,
    /// Default forum layout (forum channels).
    pub default_forum_layout: Option<ForumLayoutType>,
    /// Default reaction emoji (forum and media channels).
    pub default_reaction_emoji: Option<DefaultReactionEmoji>,
    /// Default sort order (forum and media channels).
    pub default_sort_order: Option<SortOrderType>,
    /// Default slowmode of new threads.
    pub default_thread_rate_limit_per_user: Option<u64>,
    /// Channel flags.
    pub flags: Option<ChannelFlags>,
    /// Name.
    pub name: String,
    /// Whether the channel is age-restricted.
    pub nsfw: Option<bool>,
    /// Category (Eris's `parentID`).
    pub parent_id: Option<ChannelId>,
    /// Permission overwrites.
    pub permission_overwrites: Option<Collection<PermissionOverwrite>>,
    /// Position.
    pub position: Option<i64>,
    /// Slowmode in seconds.
    pub rate_limit_per_user: Option<u64>,
    /// Voice region (voice channels).
    pub rtc_region: Option<String>,
    /// Topic.
    pub topic: Option<String>,
    /// Kind (Eris's `type`).
    pub kind: ChannelType,
    /// User limit (voice channels).
    pub user_limit: Option<u64>,
    /// Camera quality (voice channels).
    pub video_quality_mode: Option<VideoQualityMode>,
}

impl OldGuildChannel {
    /// The fields of a guild channel that `channelUpdate` reports; `None` for a channel that is
    /// not a guild channel.
    pub(crate) fn of(channel: &AnyChannel) -> Option<Self> {
        let base = channel.as_guild_channel()?;
        let mut old = Self {
            available_tags: None,
            bitrate: None,
            default_auto_archive_duration: None,
            default_forum_layout: None,
            default_reaction_emoji: None,
            default_sort_order: None,
            default_thread_rate_limit_per_user: None,
            flags: base.flags,
            name: base.name.clone(),
            nsfw: None,
            parent_id: base.parent_id,
            permission_overwrites: channel.permission_overwrites().cloned(),
            position: channel.position(),
            rate_limit_per_user: None,
            rtc_region: None,
            topic: None,
            kind: channel.kind(),
            user_limit: None,
            video_quality_mode: None,
        };
        match channel {
            AnyChannel::Text(c) => old.text(c),
            AnyChannel::News(c) => old.text(c),
            AnyChannel::Voice(c) => old.voice(c),
            AnyChannel::Stage(c) => old.voice(c),
            AnyChannel::Forum(c) => {
                old.media(c);
                old.default_forum_layout = c.default_forum_layout;
            }
            AnyChannel::Media(c) => old.media(c),
            AnyChannel::NewsThread(c) => old.rate_limit_per_user = c.rate_limit_per_user,
            AnyChannel::PublicThread(c) => old.rate_limit_per_user = c.rate_limit_per_user,
            AnyChannel::PrivateThread(c) => old.rate_limit_per_user = c.rate_limit_per_user,
            _ => {}
        }
        Some(old)
    }

    fn text(&mut self, c: &crate::structures::text_channel::TextChannel) {
        self.default_auto_archive_duration = c.default_auto_archive_duration;
        self.nsfw = c.nsfw;
        self.rate_limit_per_user = c.rate_limit_per_user;
        self.topic = c.topic.clone();
    }

    fn voice(&mut self, c: &crate::structures::voice_channel::VoiceChannel) {
        self.bitrate = c.bitrate;
        self.nsfw = c.nsfw;
        self.rate_limit_per_user = c.rate_limit_per_user;
        self.rtc_region = c.rtc_region.clone();
        self.user_limit = c.user_limit;
        self.video_quality_mode = c.video_quality_mode;
    }

    fn media(&mut self, c: &crate::structures::media_channel::MediaChannel) {
        self.available_tags = c.available_tags.clone();
        self.default_auto_archive_duration = c.default_auto_archive_duration;
        self.default_reaction_emoji = c.default_reaction_emoji.clone();
        self.default_sort_order = c.default_sort_order;
        self.default_thread_rate_limit_per_user = c.default_thread_rate_limit_per_user;
        self.nsfw = c.nsfw;
        self.rate_limit_per_user = c.rate_limit_per_user;
        self.topic = c.topic.clone();
    }
}

/// A group DM channel before an update (Eris's `OldGroupChannel`). `index.d.ts` declares it for
/// `channelUpdate`, but Eris's `GroupChannel` has no update and `CHANNEL_UPDATE` only reports
/// guild channels, so no event carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldGroupChannel {
    /// Icon hash.
    pub icon: Option<String>,
    /// Name.
    pub name: Option<String>,
    /// Owner (Eris's `ownerID`).
    pub owner_id: Option<UserId>,
    /// Kind (always `GROUP_DM`).
    pub kind: ChannelType,
}

/// A call before an update (Eris's `OldCall`). `index.d.ts` still declares it, but Eris no
/// longer has calls, so no event carries it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OldCall {
    /// When the call ended (Unix milliseconds).
    pub ended_timestamp: Option<u64>,
    /// Participants.
    pub participants: Vec<UserId>,
    /// Voice region.
    pub region: String,
    /// Users being rung.
    pub ringing: Vec<UserId>,
    /// Whether the call is unavailable.
    pub unavailable: bool,
}

/// A thread before a `threadUpdate` (Eris's `OldThread`).
#[derive(Debug, Clone, PartialEq)]
pub struct OldThread {
    /// Forum tags applied (public threads of forum and media channels).
    pub applied_tags: Option<Vec<Snowflake>>,
    /// Eris reads `channel.autoArchiveDuration`, which threads do not have (the duration is in
    /// `thread_metadata`), so it is always `None`.
    pub auto_archive_duration: Option<AutoArchiveDuration>,
    /// Channel flags.
    pub flags: Option<ChannelFlags>,
    /// Name.
    pub name: String,
    /// Slowmode in seconds.
    pub rate_limit_per_user: Option<u64>,
    /// Thread metadata.
    pub thread_metadata: Option<ThreadMetadata>,
}

impl OldThread {
    /// The fields of a thread that `threadUpdate` reports.
    pub(crate) fn of(thread: &crate::structures::channel::AnyThreadChannel) -> Self {
        use crate::structures::channel::AnyThreadChannel;
        let t = thread.thread();
        Self {
            applied_tags: match thread {
                AnyThreadChannel::Public(p) => p.applied_tags.clone(),
                _ => None,
            },
            auto_archive_duration: None,
            flags: t.flags,
            name: t.name.clone(),
            rate_limit_per_user: t.rate_limit_per_user,
            thread_metadata: t.thread_metadata,
        }
    }
}

/// A thread member before a `threadMemberUpdate` (Eris's `OldThreadMember`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OldThreadMember {
    /// The member's thread settings.
    pub flags: Option<crate::constants::ThreadMemberFlags>,
}

impl OldThreadMember {
    /// The fields of a thread member that `threadMemberUpdate` reports.
    pub(crate) fn of(member: &ThreadMember) -> Self {
        Self { flags: member.flags }
    }
}

/// A stage instance before a `stageInstanceUpdate` (Eris's `OldStageInstance`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldStageInstance {
    /// Whether stage discovery is disabled.
    pub discoverable_disabled: Option<bool>,
    /// Privacy level.
    pub privacy_level: Option<StageInstancePrivacyLevel>,
    /// Topic.
    pub topic: Option<String>,
}

impl OldStageInstance {
    /// The fields of a stage instance that `stageInstanceUpdate` reports.
    pub(crate) fn of(instance: &StageInstance) -> Self {
        Self {
            discoverable_disabled: instance.discoverable_disabled,
            privacy_level: instance.privacy_level,
            topic: instance.topic.clone(),
        }
    }
}

/// A scheduled event before a `guildScheduledEventUpdate` (Eris's `OldGuildScheduledEvent`).
#[derive(Debug, Clone, PartialEq)]
pub struct OldGuildScheduledEvent {
    /// The channel (Eris keeps the channel object or `{ id }`).
    pub channel_id: Option<ChannelId>,
    /// Description.
    pub description: Option<String>,
    /// The entity (Eris's `entityID`).
    pub entity_id: Option<Snowflake>,
    /// Entity metadata.
    pub entity_metadata: Option<GuildScheduledEventMetadata>,
    /// Entity type.
    pub entity_type: Option<GuildScheduledEventEntityType>,
    /// Cover image hash.
    pub image: Option<String>,
    /// Name.
    pub name: Option<String>,
    /// Privacy level.
    pub privacy_level: Option<GuildScheduledEventPrivacyLevel>,
    /// End time (Unix milliseconds).
    pub scheduled_end_time: Option<u64>,
    /// Start time (Unix milliseconds).
    pub scheduled_start_time: Option<u64>,
    /// Status.
    pub status: Option<GuildScheduledEventStatus>,
}

impl OldGuildScheduledEvent {
    /// The fields of an event that `guildScheduledEventUpdate` reports.
    pub(crate) fn of(event: &GuildScheduledEvent) -> Self {
        Self {
            channel_id: event.channel_id,
            description: event.description.clone(),
            entity_id: event.entity_id,
            entity_metadata: event.entity_metadata.clone(),
            entity_type: event.entity_type,
            image: event.image.clone(),
            name: event.name.clone(),
            privacy_level: event.privacy_level,
            scheduled_end_time: event.scheduled_end_time,
            scheduled_start_time: event.scheduled_start_time,
            status: event.status,
        }
    }
}

/// A soundboard sound before an update (Eris's `OldGuildSoundboardSound`).
#[derive(Debug, Clone, PartialEq)]
pub struct OldGuildSoundboardSound {
    /// Name.
    pub name: Option<String>,
    /// Volume, between 0 and 1.
    pub volume: Option<f64>,
    /// Custom emoji (Eris's `emojiID`).
    pub emoji_id: Option<EmojiId>,
    /// Unicode emoji.
    pub emoji_name: Option<String>,
    /// Whether the sound can be used.
    pub available: Option<bool>,
}

impl OldGuildSoundboardSound {
    /// The fields of a sound that the soundboard update events report.
    pub(crate) fn of(sound: &SoundboardSound) -> Self {
        Self {
            name: sound.name.clone(),
            volume: sound.volume,
            emoji_id: sound.emoji_id,
            emoji_name: sound.emoji_name.clone(),
            available: sound.available,
        }
    }
}

/// A message before a `messageUpdate` (Eris's `OldMessage`).
#[derive(Debug, Clone)]
pub struct OldMessage {
    /// Attachments.
    pub attachments: Vec<Attachment>,
    /// Channel mentions (Eris's `channelMentions`).
    pub channel_mentions: Vec<ChannelId>,
    /// Content.
    pub content: String,
    /// When the message was last edited (Unix milliseconds).
    pub edited_timestamp: Option<u64>,
    /// Embeds.
    pub embeds: Vec<Embed>,
    /// Message flags.
    pub flags: MessageFlags,
    /// Eris reads `message.mentionedBy`, which messages no longer have, so it is always `None`.
    pub mentioned_by: Option<Value>,
    /// Mentioned users.
    pub mentions: Vec<Arc<User>>,
    /// Whether the message was pinned.
    pub pinned: Option<bool>,
    /// The poll.
    pub poll: Option<Poll>,
    /// Mentioned roles (Eris's `roleMentions`).
    pub role_mentions: Vec<RoleId>,
    /// Whether the message was text-to-speech.
    pub tts: Option<bool>,
}

impl OldMessage {
    /// The fields of a message that `messageUpdate` reports.
    pub(crate) fn of(message: &Message) -> Self {
        Self {
            attachments: message.attachments.clone(),
            channel_mentions: message.channel_mentions(),
            content: message.content.clone(),
            edited_timestamp: message.edited_timestamp,
            embeds: message.embeds.clone(),
            flags: message.flags,
            mentioned_by: None,
            mentions: message.mentions.clone(),
            pinned: message.pinned,
            poll: message.poll.clone(),
            role_mentions: message.role_mentions.clone(),
            tts: message.tts,
        }
    }
}
