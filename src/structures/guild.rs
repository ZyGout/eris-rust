//! `Guild`: a guild with its caches.

use serde_json::Value;

use crate::client::Client;
use crate::constants::{
    DefaultMessageNotificationLevel, ExplicitContentFilterLevel, GuildFeature, GuildNsfwLevel, MfaLevel, Permissions,
    PremiumTier, SystemChannelFlags, VerificationLevel,
};
use crate::error::Result;
use crate::id::{ApplicationId, ChannelId, GuildId, UserId};
use crate::rest::endpoints;
use crate::structures::auto_moderation_rule::AutoModerationRule;
use crate::structures::channel::{AnyChannel, AnyThreadChannel};
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::member::{Member, MemberCtx, MemberRoles};
use crate::structures::permission::Permission;
use crate::structures::role::Role;
use crate::structures::soundboard_sound::SoundboardSound;
use crate::structures::stage_instance::StageInstance;
use crate::structures::voice_state::VoiceState;
use crate::types::guild::{Emoji, GuildIncidentData, Sticker, WelcomeScreen};
use crate::util::collection::{Cached, Collection, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild and its caches (Eris's `Guild`).
    pub struct Guild {
        /// The id.
        pub id: GuildId,
        /// The shard of the guild (Eris keeps the shard object).
        pub shard_id: u32,
        /// Whether the guild is unavailable.
        pub unavailable: bool,
        /// When the bot joined (Unix milliseconds).
        pub joined_at: Option<u64>,
        /// Voice states of the connected members.
        pub voice_states: Collection<VoiceState>,
        /// Channels.
        pub channels: Collection<AnyChannel>,
        /// Active threads.
        pub threads: Collection<AnyThreadChannel>,
        /// Members.
        pub members: Collection<Member>,
        /// Scheduled events.
        pub events: Collection<GuildScheduledEvent>,
        /// Live stages.
        pub stage_instances: Collection<StageInstance>,
        /// Soundboard sounds.
        pub soundboard_sounds: Collection<SoundboardSound>,
        /// Number of members.
        pub member_count: Option<u64>,
        /// Roles.
        pub roles: Collection<Role>,
        /// Auto moderation rules.
        pub auto_moderation_rules: Collection<AutoModerationRule>,
        /// The application of a bot-created guild.
        pub application_id: Option<ApplicationId>,
        /// Whether the widget is enabled.
        pub widget_enabled: Option<bool>,
        /// Channel of the widget invite.
        pub widget_channel_id: Option<ChannelId>,
        /// Approximate number of members (REST).
        pub approximate_member_count: Option<u64>,
        /// Approximate number of online members (REST).
        pub approximate_presence_count: Option<u64>,
        /// Whether the guild was removed from discovery automatically.
        pub auto_removed: Option<bool>,
        /// Number of emojis (discovery).
        pub emoji_count: Option<u64>,
        /// Primary discovery category.
        pub primary_category_id: Option<u64>,
        /// Primary discovery category object.
        pub primary_category: Option<Value>,
        /// Discovery categories.
        pub categories: Option<Value>,
        /// Discovery keywords.
        pub keywords: Option<Vec<String>>,
        /// Name.
        pub name: String,
        /// Verification level.
        pub verification_level: Option<VerificationLevel>,
        /// Invite splash hash.
        pub splash: Option<String>,
        /// Discovery splash hash.
        pub discovery_splash: Option<String>,
        /// Banner hash.
        pub banner: Option<String>,
        /// The owner.
        pub owner_id: Option<UserId>,
        /// Icon hash (`icon` or `icon_hash`).
        pub icon: Option<String>,
        /// Enabled features.
        pub features: Vec<GuildFeature>,
        /// Custom emojis.
        pub emojis: Vec<Emoji>,
        /// Custom stickers.
        pub stickers: Vec<Sticker>,
        /// AFK channel.
        pub afk_channel_id: Option<ChannelId>,
        /// AFK timeout, in seconds.
        pub afk_timeout: Option<u64>,
        /// Default notification level.
        pub default_notifications: Option<DefaultMessageNotificationLevel>,
        /// Two-factor requirement for moderators.
        pub mfa_level: Option<MfaLevel>,
        /// Whether the guild is large.
        pub large: Option<bool>,
        /// Maximum number of presences.
        pub max_presences: Option<u64>,
        /// Explicit content filter.
        pub explicit_content_filter: Option<ExplicitContentFilterLevel>,
        /// System messages channel.
        pub system_channel_id: Option<ChannelId>,
        /// System channel flags.
        pub system_channel_flags: Option<SystemChannelFlags>,
        /// Whether the boost progress bar is shown.
        pub premium_progress_bar_enabled: Option<bool>,
        /// Boost tier.
        pub premium_tier: Option<PremiumTier>,
        /// Number of boosts.
        pub premium_subscription_count: Option<u64>,
        /// Vanity invite code.
        pub vanity_url: Option<String>,
        /// Home header hash.
        pub home_header: Option<String>,
        /// Preferred locale.
        pub preferred_locale: Option<String>,
        /// Description.
        pub description: Option<String>,
        /// Maximum number of members.
        pub max_members: Option<u64>,
        /// Community updates channel.
        pub public_updates_channel_id: Option<ChannelId>,
        /// Rules channel.
        pub rules_channel_id: Option<ChannelId>,
        /// Maximum users in a video channel.
        pub max_video_channel_users: Option<u64>,
        /// Maximum users in a stage video channel.
        pub max_stage_video_channel_users: Option<u64>,
        /// Welcome screen.
        pub welcome_screen: Option<WelcomeScreen>,
        /// Age restriction level.
        pub nsfw_level: Option<GuildNsfwLevel>,
        /// Safety alerts channel.
        pub safety_alerts_channel_id: Option<ChannelId>,
        /// Security incidents (`None` also when Discord sends `null`).
        pub incidents_data: Option<GuildIncidentData>,
    }
    client;
    seen;
}

display_id!(Guild);

fn with_field(data: &Value, key: &str, value: Value) -> Value {
    let mut d = data.clone();
    if let Some(o) = d.as_object_mut() {
        o.insert(key.to_string(), value);
    }
    d
}

impl Guild {
    /// A guild from a payload, with its roles, channels, threads, members, stage instances,
    /// sounds, presences, voice states and events. Channels and threads are mapped to the guild
    /// in the client.
    pub fn new(data: &Value, client: &Client) -> Self {
        let id: GuildId = json::id(data, "id").unwrap_or_default();
        let mut guild = Self {
            id,
            shard_id: client.shard_of_guild(id),
            unavailable: json::truthy(data, "unavailable").unwrap_or(false),
            joined_at: json::timestamp(data, "joined_at"),
            voice_states: Collection::new(None),
            channels: Collection::new(None),
            threads: Collection::new(None),
            members: Collection::new(None),
            events: Collection::new(None),
            stage_instances: Collection::new(None),
            soundboard_sounds: Collection::new(None),
            member_count: json::uint(data, "member_count"),
            roles: Collection::new(None),
            auto_moderation_rules: Collection::new(None),
            application_id: json::id(data, "application_id"),
            widget_enabled: data.get("widget_enabled").and_then(Value::as_bool),
            widget_channel_id: json::id(data, "widget_channel_id"),
            approximate_member_count: json::uint(data, "approximate_member_count"),
            approximate_presence_count: json::uint(data, "approximate_presence_count"),
            auto_removed: data.get("auto_removed").and_then(Value::as_bool),
            emoji_count: json::uint(data, "emoji_count"),
            primary_category_id: json::uint(data, "primary_category_id"),
            primary_category: data.get("primary_category").filter(|v| json::is_truthy(v)).cloned(),
            categories: data.get("categories").cloned(),
            keywords: json::typed(data, "keywords"),
            name: String::new(),
            verification_level: None,
            splash: None,
            discovery_splash: None,
            banner: None,
            owner_id: None,
            icon: None,
            features: Vec::new(),
            emojis: Vec::new(),
            stickers: Vec::new(),
            afk_channel_id: None,
            afk_timeout: None,
            default_notifications: None,
            mfa_level: None,
            large: None,
            max_presences: None,
            explicit_content_filter: None,
            system_channel_id: None,
            system_channel_flags: None,
            premium_progress_bar_enabled: None,
            premium_tier: None,
            premium_subscription_count: None,
            vanity_url: None,
            home_header: None,
            preferred_locale: None,
            description: None,
            max_members: None,
            public_updates_channel_id: None,
            rules_channel_id: None,
            max_video_channel_users: None,
            max_stage_video_channel_users: None,
            welcome_screen: None,
            nsfw_level: None,
            safety_alerts_channel_id: None,
            incidents_data: None,
            client: client.handle(),
            seen: json::Seen::default(),
        };
        guild.seen.note_table(data, SEEN, true);
        let list = |key: &str| data.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let id_value = Value::String(id.to_string());
        for role in list("roles") {
            let _ = guild.roles.add_raw(&role, (client, id), false);
        }
        for channel in list("channels") {
            let channel = AnyChannel::from_payload(&with_field(&channel, "guild_id", id_value.clone()), client);
            client.inner.channel_guild_map.insert(channel.id(), id);
            guild.channels.add(channel, false);
        }
        for thread in list("threads") {
            let thread =
                AnyThreadChannel::from_channel_payload(&with_field(&thread, "guild_id", id_value.clone()), client);
            client.inner.thread_guild_map.insert(thread.key(), id);
            guild.threads.add(thread, false);
        }
        let ctx = MemberCtx {
            client,
            guild: Some((id, &guild.voice_states)),
        };
        for member in list("members") {
            let uid = member
                .get("user")
                .and_then(|u| u.get("id"))
                .cloned()
                .unwrap_or(Value::Null);
            let _ = guild.members.add_raw(&with_field(&member, "id", uid), ctx, false);
        }
        for stage in list("stage_instances") {
            let _ = guild
                .stage_instances
                .add_raw(&with_field(&stage, "guild_id", id_value.clone()), client, false);
        }
        for sound in list("soundboard_sounds") {
            let _ = guild.soundboard_sounds.add_raw(&sound, client, false);
        }
        for presence in list("presences") {
            let user_id: Option<UserId> = presence.get("user").and_then(|u| json::id(u, "id"));
            match user_id.filter(|u| guild.members.has(u)) {
                Some(uid) => {
                    let p = with_field(&presence, "id", Value::String(uid.to_string()));
                    let _ = guild.members.update(&p, ctx);
                }
                None => {
                    let cached = user_id.and_then(|u| client.users().get(&u)).map(|u| {
                        format!(
                            "{{username: {}, id: {}, discriminator: {}}}",
                            u.username, u.id, u.discriminator
                        )
                    });
                    client.debug(
                        format!(
                            "Presence without member. {}. In global user cache: {}. {presence}",
                            user_id.map_or_else(|| "undefined".to_string(), |u| u.to_string()),
                            cached.unwrap_or_else(|| "undefined".to_string())
                        ),
                        Some(guild.shard_id),
                    );
                }
            }
        }
        for state in list("voice_states") {
            let Some(uid) = json::id::<UserId>(&state, "user_id").filter(|u| guild.members.has(u)) else {
                continue;
            };
            let state = with_field(&state, "id", Value::String(uid.to_string()));
            // Applying a voice state to a cached member cannot fail (Eris catches a throw here).
            let Ok(member) = guild.members.update(&state, ctx) else {
                continue;
            };
            if let Some(channel) = json::id::<ChannelId>(&state, "channel_id").and_then(|c| guild.channels.get(&c))
                && let Some(voice_members) = channel.voice_members()
            {
                voice_members.add((*member).clone(), false);
            }
        }
        for event in list("guild_scheduled_events") {
            let _ = guild.events.add_raw(&event, client, false);
        }
        guild.update(data);
        guild
    }

    /// Applies a partial payload (also used by `GUILD_UPDATE`).
    pub fn update(&mut self, data: &Value) {
        self.seen.note_table(data, SEEN, false);
        if let Some(name) = json::string(data, "name") {
            self.name = name;
        }
        macro_rules! set {
            ($key:literal, $field:ident, $read:expr) => {
                if json::has(data, $key) {
                    self.$field = $read;
                }
            };
        }
        set!(
            "verification_level",
            verification_level,
            json::uint(data, "verification_level").map(Into::into)
        );
        set!("splash", splash, json::string(data, "splash"));
        set!(
            "discovery_splash",
            discovery_splash,
            json::string(data, "discovery_splash")
        );
        set!("banner", banner, json::string(data, "banner"));
        set!("owner_id", owner_id, json::id(data, "owner_id"));
        set!("icon", icon, json::string(data, "icon"));
        set!("icon_hash", icon, json::string(data, "icon_hash"));
        if let Some(features) = data.get("features").and_then(Value::as_array) {
            self.features = features
                .iter()
                .filter_map(Value::as_str)
                .map(GuildFeature::from)
                .collect();
        }
        if json::has(data, "emojis") {
            self.emojis = json::typed(data, "emojis").unwrap_or_default();
        }
        if json::has(data, "stickers") {
            self.stickers = json::typed(data, "stickers").unwrap_or_default();
        }
        set!("afk_channel_id", afk_channel_id, json::id(data, "afk_channel_id"));
        set!("afk_timeout", afk_timeout, json::uint(data, "afk_timeout"));
        set!(
            "default_message_notifications",
            default_notifications,
            json::uint(data, "default_message_notifications").map(Into::into)
        );
        set!("mfa_level", mfa_level, json::uint(data, "mfa_level").map(Into::into));
        set!("large", large, data.get("large").and_then(Value::as_bool));
        set!("max_presences", max_presences, json::uint(data, "max_presences"));
        set!(
            "explicit_content_filter",
            explicit_content_filter,
            json::uint(data, "explicit_content_filter").map(Into::into)
        );
        set!(
            "system_channel_id",
            system_channel_id,
            json::id(data, "system_channel_id")
        );
        set!(
            "system_channel_flags",
            system_channel_flags,
            json::uint(data, "system_channel_flags").map(SystemChannelFlags::from_bits_retain)
        );
        set!(
            "premium_progress_bar_enabled",
            premium_progress_bar_enabled,
            data.get("premium_progress_bar_enabled").and_then(Value::as_bool)
        );
        set!(
            "premium_tier",
            premium_tier,
            json::uint(data, "premium_tier").map(Into::into)
        );
        set!(
            "premium_subscription_count",
            premium_subscription_count,
            json::uint(data, "premium_subscription_count")
        );
        set!("vanity_url_code", vanity_url, json::string(data, "vanity_url_code"));
        set!("home_header", home_header, json::string(data, "home_header"));
        set!(
            "preferred_locale",
            preferred_locale,
            json::string(data, "preferred_locale")
        );
        set!("description", description, json::string(data, "description"));
        set!("max_members", max_members, json::uint(data, "max_members"));
        set!(
            "public_updates_channel_id",
            public_updates_channel_id,
            json::id(data, "public_updates_channel_id")
        );
        set!("rules_channel_id", rules_channel_id, json::id(data, "rules_channel_id"));
        set!(
            "max_video_channel_users",
            max_video_channel_users,
            json::uint(data, "max_video_channel_users")
        );
        set!(
            "max_stage_video_channel_users",
            max_stage_video_channel_users,
            json::uint(data, "max_stage_video_channel_users")
        );
        set!(
            "welcome_screen",
            welcome_screen,
            json::non_null(data, "welcome_screen").map(WelcomeScreen::from_payload)
        );
        set!("nsfw_level", nsfw_level, json::uint(data, "nsfw_level").map(Into::into));
        set!(
            "safety_alerts_channel_id",
            safety_alerts_channel_id,
            json::id(data, "safety_alerts_channel_id")
        );
        set!(
            "incidents_data",
            incidents_data,
            json::non_null(data, "incidents_data").map(GuildIncidentData::from_payload)
        );
    }

    fn image(&self, path: Option<String>, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        let Some(path) = path else { return Ok(None) };
        Ok(Some(self.client.require()?.format_image(&path, format, size)))
    }

    /// URL of the banner in the default format and size, `None` without banner.
    pub fn banner_url(&self) -> Result<Option<String>> {
        self.dynamic_banner_url(None, None)
    }

    /// URL of the icon in the default format and size, `None` without icon.
    pub fn icon_url(&self) -> Result<Option<String>> {
        self.dynamic_icon_url(None, None)
    }

    /// URL of the invite splash in the default format and size, `None` without splash.
    pub fn splash_url(&self) -> Result<Option<String>> {
        self.dynamic_splash_url(None, None)
    }

    /// URL of the discovery splash in the default format and size, `None` without splash.
    pub fn discovery_splash_url(&self) -> Result<Option<String>> {
        self.dynamic_discovery_splash_url(None, None)
    }

    /// URL of the banner with a format and size.
    pub fn dynamic_banner_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        self.image(
            self.banner.as_ref().map(|b| endpoints::banner(self.id, b)),
            format,
            size,
        )
    }

    /// URL of the discovery splash with a format and size.
    pub fn dynamic_discovery_splash_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        self.image(
            self.discovery_splash
                .as_ref()
                .map(|s| endpoints::guild_discovery_splash(self.id, s)),
            format,
            size,
        )
    }

    /// URL of the icon with a format and size.
    pub fn dynamic_icon_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        self.image(
            self.icon.as_ref().map(|i| endpoints::guild_icon(self.id, i)),
            format,
            size,
        )
    }

    /// URL of the invite splash with a format and size.
    pub fn dynamic_splash_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        self.image(
            self.splash.as_ref().map(|s| endpoints::guild_splash(self.id, s)),
            format,
            size,
        )
    }

    /// The guild-wide permissions of a cached member (Eris's `Guild.permissionsOf` with an id);
    /// an error when the member is not cached (Eris throws a `TypeError`).
    pub fn permissions_of(&self, member: UserId) -> Result<Permission> {
        let member = self
            .members
            .get(&member)
            .ok_or_else(|| crate::error::Error::Invalid(format!("Member {member} is not cached")))?;
        Ok(self.permissions_of_member(&member))
    }

    /// The guild-wide permissions of a member (Eris's `Guild.permissionsOf` with a member or a
    /// [`MemberRoles`]): everything for the owner or an administrator, otherwise `@everyone`
    /// combined with the member's roles.
    pub fn permissions_of_member(&self, member: impl Into<MemberRoles>) -> Permission {
        let member: MemberRoles = member.into();
        let all = Permission::new(Permissions::ALL, Permissions::empty());
        if Some(member.id) == self.owner_id {
            return all;
        }
        let mut permissions = self
            .roles
            .get(&self.id.cast())
            .map_or(Permissions::empty(), |r| r.permissions.allow);
        if permissions.contains(Permissions::ADMINISTRATOR) {
            return all;
        }
        for role in &member.roles {
            let Some(role) = self.roles.get(role) else { continue };
            if role.permissions.allow.contains(Permissions::ADMINISTRATOR) {
                permissions = Permissions::ALL;
                break;
            }
            permissions |= role.permissions.allow;
        }
        Permission::new(permissions, Permissions::empty())
    }
}

impl Guild {
    /// Refreshes the copy of a member kept in the members of its voice channel. Eris's voice
    /// channels hold the very `Member` object of `guild.members`, so every update of the member
    /// shows there; the channel here holds a copy, refreshed after each update of the member.
    pub(crate) fn sync_voice_member(&self, member: &std::sync::Arc<Member>) {
        let Some(channel_id) = self.voice_states.get(&member.id).and_then(|s| s.channel_id) else {
            return;
        };
        if let Some(channel) = self.channels.get(&channel_id)
            && let Some(voice_members) = channel.voice_members()
            && voice_members.has(&member.id)
        {
            voice_members.set((**member).clone());
        }
    }
}

/// The properties Eris assigns only when a payload has their key (`null` included), with the
/// keys read only by its constructor.
const SEEN: &[json::SeenKey] = &[
    ("afkChannelID", "afk_channel_id", false),
    ("afkTimeout", "afk_timeout", false),
    ("applicationID", "application_id", true),
    ("approximateMemberCount", "approximate_member_count", true),
    ("approximatePresenceCount", "approximate_presence_count", true),
    ("autoRemoved", "auto_removed", true),
    ("banner", "banner", false),
    ("categories", "categories", true),
    ("defaultNotifications", "default_message_notifications", false),
    ("description", "description", false),
    ("discoverySplash", "discovery_splash", false),
    ("emojiCount", "emoji_count", true),
    ("emojis", "emojis", false),
    ("explicitContentFilter", "explicit_content_filter", false),
    ("features", "features", false),
    ("icon", "icon", false),
    ("icon", "icon_hash", false),
    ("incidentsData", "incidents_data", false),
    ("keywords", "keywords", true),
    ("large", "large", false),
    ("maxMembers", "max_members", false),
    ("maxPresences", "max_presences", false),
    ("maxVideoChannelUsers", "max_video_channel_users", false),
    ("memberCount", "member_count", true),
    ("mfaLevel", "mfa_level", false),
    ("name", "name", false),
    ("ownerID", "owner_id", false),
    ("preferredLocale", "preferred_locale", false),
    ("premiumProgressBarEnabled", "premium_progress_bar_enabled", false),
    ("premiumSubscriptionCount", "premium_subscription_count", false),
    ("premiumTier", "premium_tier", false),
    // primaryCategory is set with primaryCategoryID, from the same key.
    ("primaryCategory", "primary_category_id", true),
    ("primaryCategoryID", "primary_category_id", true),
    ("publicUpdatesChannelID", "public_updates_channel_id", false),
    ("rulesChannelID", "rules_channel_id", false),
    ("splash", "splash", false),
    ("stickers", "stickers", false),
    ("systemChannelFlags", "system_channel_flags", false),
    ("systemChannelID", "system_channel_id", false),
    ("vanityURL", "vanity_url_code", false),
    ("verificationLevel", "verification_level", false),
    ("welcomeScreen", "welcome_screen", false),
    ("widgetChannelID", "widget_channel_id", true),
    ("widgetEnabled", "widget_enabled", true),
];

impl ToJson for Guild {
    /// Eris's form. Collections serialize as objects keyed by id. `unavailable` and `joinedAt`
    /// always exist (an unparseable date is `null`); the other properties once received, `null`
    /// included.
    fn to_json(&self) -> Value {
        let r = |key: &str| self.seen.has_json(SEEN, key);
        JsonOut::with_id(self.id.get())
            .seen("afkChannelID", self.afk_channel_id.as_ref(), r("afkChannelID"))
            .seen("afkTimeout", self.afk_timeout.as_ref(), r("afkTimeout"))
            .seen("applicationID", self.application_id.as_ref(), r("applicationID"))
            .seen(
                "approximateMemberCount",
                self.approximate_member_count.as_ref(),
                r("approximateMemberCount"),
            )
            .seen(
                "approximatePresenceCount",
                self.approximate_presence_count.as_ref(),
                r("approximatePresenceCount"),
            )
            .put_json("autoModerationRules", self.auto_moderation_rules.to_json())
            .seen("autoRemoved", self.auto_removed.as_ref(), r("autoRemoved"))
            .seen("banner", self.banner.as_ref(), r("banner"))
            .seen("categories", self.categories.as_ref(), r("categories"))
            .put_json("channels", self.channels.to_json())
            .seen(
                "defaultNotifications",
                self.default_notifications.as_ref(),
                r("defaultNotifications"),
            )
            .seen("description", self.description.as_ref(), r("description"))
            .seen("discoverySplash", self.discovery_splash.as_ref(), r("discoverySplash"))
            .seen("emojiCount", self.emoji_count.as_ref(), r("emojiCount"))
            .seen("emojis", r("emojis").then_some(&self.emojis), false)
            .seen(
                "explicitContentFilter",
                self.explicit_content_filter.as_ref(),
                r("explicitContentFilter"),
            )
            .seen("features", r("features").then_some(&self.features), false)
            .seen("icon", self.icon.as_ref(), r("icon"))
            .seen("incidentsData", self.incidents_data.as_ref(), r("incidentsData"))
            .or_null("joinedAt", self.joined_at.as_ref())
            .seen("keywords", self.keywords.as_ref(), r("keywords"))
            .seen("large", self.large.as_ref(), r("large"))
            .seen("maxMembers", self.max_members.as_ref(), r("maxMembers"))
            .seen("maxPresences", self.max_presences.as_ref(), r("maxPresences"))
            .seen(
                "maxVideoChannelUsers",
                self.max_video_channel_users.as_ref(),
                r("maxVideoChannelUsers"),
            )
            .seen("memberCount", self.member_count.as_ref(), r("memberCount"))
            .put_json("members", self.members.to_json())
            .seen("mfaLevel", self.mfa_level.as_ref(), r("mfaLevel"))
            .seen("name", r("name").then_some(&self.name), false)
            .seen("ownerID", self.owner_id.as_ref(), r("ownerID"))
            .seen("preferredLocale", self.preferred_locale.as_ref(), r("preferredLocale"))
            .seen(
                "premiumProgressBarEnabled",
                self.premium_progress_bar_enabled.as_ref(),
                r("premiumProgressBarEnabled"),
            )
            .seen(
                "premiumSubscriptionCount",
                self.premium_subscription_count.as_ref(),
                r("premiumSubscriptionCount"),
            )
            .seen("premiumTier", self.premium_tier.as_ref(), r("premiumTier"))
            .seen("primaryCategory", self.primary_category.as_ref(), r("primaryCategory"))
            .seen(
                "primaryCategoryID",
                self.primary_category_id.as_ref(),
                r("primaryCategoryID"),
            )
            .seen(
                "publicUpdatesChannelID",
                self.public_updates_channel_id.as_ref(),
                r("publicUpdatesChannelID"),
            )
            .put_json("roles", self.roles.to_json())
            .seen("rulesChannelID", self.rules_channel_id.as_ref(), r("rulesChannelID"))
            .seen("splash", self.splash.as_ref(), r("splash"))
            .seen("stickers", r("stickers").then_some(&self.stickers), false)
            .seen(
                "systemChannelFlags",
                self.system_channel_flags.as_ref(),
                r("systemChannelFlags"),
            )
            .seen("systemChannelID", self.system_channel_id.as_ref(), r("systemChannelID"))
            .put("unavailable", &self.unavailable)
            .seen("vanityURL", self.vanity_url.as_ref(), r("vanityURL"))
            .seen(
                "verificationLevel",
                self.verification_level.as_ref(),
                r("verificationLevel"),
            )
            .put_json("voiceStates", self.voice_states.to_json())
            .seen("welcomeScreen", self.welcome_screen.as_ref(), r("welcomeScreen"))
            .seen("widgetChannelID", self.widget_channel_id.as_ref(), r("widgetChannelID"))
            .seen("widgetEnabled", self.widget_enabled.as_ref(), r("widgetEnabled"))
            .build()
    }
}

impl Cached for Guild {
    type Key = GuildId;
    const NAME: &'static str = "Guild";
    fn key(&self) -> GuildId {
        self.id
    }
}

impl FromPayload for Guild {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<GuildId> {
        json::id(data, "id")
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, _: &Client) {
        self.update(data);
    }
}

impl Member {
    /// The guild-wide permissions of the member (Eris's `Member.permissions`); needs the
    /// guild in the cache.
    pub fn permissions(&self) -> Result<Permission> {
        let client = self.client.require()?;
        let guild = self
            .guild_id
            .and_then(|g| client.guilds().get(&g))
            .ok_or_else(|| crate::error::Error::Invalid(format!("The guild of member {} is not cached", self.id)))?;
        Ok(guild.permissions_of_member(self))
    }
}
