//! Guilds: editing them, fetching them over REST, their audit log, integrations, vanity URL,
//! widget, welcome screen and onboarding.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{
    AuditLogAction, DefaultMessageNotificationLevel, ExplicitContentFilterLevel, GuildFeature, GuildWidgetStyle,
    Locale, SystemChannelFlags, VerificationLevel,
};
use crate::error::Result;
use crate::id::{AuditLogEntryId, ChannelId, GuildId, IntegrationId, Snowflake, UserId};
use crate::rest::endpoints;
use crate::structures::application_command::ApplicationCommand;
use crate::structures::auto_moderation_rule::AutoModerationRule;
use crate::structures::channel::AnyThreadChannel;
use crate::structures::guild::Guild;
use crate::structures::guild_audit_log_entry::GuildAuditLogEntry;
use crate::structures::guild_integration::GuildIntegration;
use crate::structures::guild_preview::GuildPreview;
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::user::User;
use crate::types::guild::{WelcomeChannel, WelcomeScreen};
use crate::types::guild_settings::{
    GuildOnboarding, GuildOnboardingOptions, GuildVanity, Widget, WidgetData, WidgetOptions,
};
use crate::types::webhook::Webhook;
use crate::util::json::JsonOut;

use super::{items, read};

/// Options of [`Client::edit_guild`] (`GuildOptions`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildOptions {
    /// The AFK voice channel.
    pub afk_channel_id: Option<Option<ChannelId>>,
    /// Seconds before a member is moved to the AFK channel.
    pub afk_timeout: Option<u64>,
    /// Banner, as a base64 data URI.
    pub banner: Option<Option<String>>,
    /// Default notification level (Eris's `defaultNotifications`).
    pub default_notifications: Option<Option<DefaultMessageNotificationLevel>>,
    /// Description.
    pub description: Option<Option<String>>,
    /// Discovery splash, as a base64 data URI.
    pub discovery_splash: Option<Option<String>>,
    /// Explicit content filter level.
    pub explicit_content_filter: Option<Option<ExplicitContentFilterLevel>>,
    /// Enabled features (only some are editable).
    pub features: Option<Vec<GuildFeature>>,
    /// The header image of the Server Guide, as a base64 data URI.
    pub home_header: Option<Option<String>>,
    /// Icon, as a base64 data URI.
    pub icon: Option<Option<String>>,
    /// Name.
    pub name: Option<String>,
    /// Preferred locale.
    pub preferred_locale: Option<Option<Locale>>,
    /// Whether the boost progress bar is shown.
    pub premium_progress_bar_enabled: Option<Option<bool>>,
    /// The channel of community updates.
    pub public_updates_channel_id: Option<Option<ChannelId>>,
    /// The rules channel.
    pub rules_channel_id: Option<Option<ChannelId>>,
    /// The channel of safety alerts.
    pub safety_alerts_channel_id: Option<Option<ChannelId>>,
    /// Invite splash, as a base64 data URI.
    pub splash: Option<Option<String>>,
    /// Flags of the system channel.
    pub system_channel_flags: Option<SystemChannelFlags>,
    /// The system channel.
    pub system_channel_id: Option<Option<ChannelId>>,
    /// Verification level.
    pub verification_level: Option<Option<VerificationLevel>>,
}

/// Options of [`Client::get_guild_audit_log`] (`GetGuildAuditLogOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetGuildAuditLogOptions {
    /// Only entries of this action.
    pub action_type: Option<AuditLogAction>,
    /// Only entries after this one.
    pub after: Option<AuditLogEntryId>,
    /// Only entries before this one.
    pub before: Option<AuditLogEntryId>,
    /// Maximum number of entries (50 when absent, as Eris).
    pub limit: Option<u64>,
    /// Only entries about this entity.
    pub target_id: Option<Snowflake>,
    /// Only entries by this user.
    pub user_id: Option<UserId>,
}

/// The audit log of a guild (`GuildAuditLog`).
#[derive(Debug, Clone)]
pub struct GuildAuditLog {
    /// Application commands referenced by the entries.
    pub application_commands: Vec<ApplicationCommand>,
    /// Auto moderation rules referenced by the entries.
    pub auto_moderation_rules: Vec<AutoModerationRule>,
    /// The entries.
    pub entries: Vec<GuildAuditLogEntry>,
    /// Scheduled events referenced by the entries.
    pub guild_scheduled_events: Vec<GuildScheduledEvent>,
    /// Integrations referenced by the entries.
    pub integrations: Vec<GuildIntegration>,
    /// Threads referenced by the entries (merged into the cached guild when there is one).
    pub threads: Vec<Arc<AnyThreadChannel>>,
    /// Users referenced by the entries (added to the user cache).
    pub users: Vec<Arc<User>>,
    /// Webhooks referenced by the entries.
    pub webhooks: Vec<Webhook>,
}

/// Options of [`Client::get_rest_guilds`] (`GetRESTGuildsOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetRestGuildsOptions {
    /// Only guilds after this one.
    pub after: Option<GuildId>,
    /// Only guilds before this one.
    pub before: Option<GuildId>,
    /// Maximum number of guilds.
    pub limit: Option<u64>,
    /// With large bot sharding, from 0 to `max_concurrency - 1`.
    pub shard: Option<u64>,
    /// Whether to include approximate member counts.
    pub with_counts: Option<bool>,
}

/// Options of [`Client::edit_guild_welcome_screen`] (`WelcomeScreenOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WelcomeScreenOptions {
    /// Description (`Some(None)` sends `null`, which clears it).
    pub description: Option<Option<String>>,
    /// Whether the welcome screen is enabled.
    pub enabled: Option<bool>,
    /// Channels shown.
    pub welcome_channels: Option<Vec<WelcomeChannel>>,
}

impl Client {
    /// Edits a guild (Eris's `editGuild`); the answer is not cached.
    pub async fn edit_guild(&self, guild_id: GuildId, options: GuildOptions, reason: Option<&str>) -> Result<Guild> {
        let o = options;
        let body = JsonOut::new()
            .opt("name", o.name.as_ref())
            .nullable("icon", &o.icon)
            .nullable("verification_level", &o.verification_level)
            .nullable("default_message_notifications", &o.default_notifications)
            .nullable("explicit_content_filter", &o.explicit_content_filter)
            .nullable("system_channel_id", &o.system_channel_id)
            .opt("system_channel_flags", o.system_channel_flags.as_ref())
            .nullable("rules_channel_id", &o.rules_channel_id)
            .nullable("public_updates_channel_id", &o.public_updates_channel_id)
            .nullable("preferred_locale", &o.preferred_locale)
            .nullable("afk_channel_id", &o.afk_channel_id)
            .opt("afk_timeout", o.afk_timeout.as_ref())
            .nullable("splash", &o.splash)
            .nullable("banner", &o.banner)
            .nullable("description", &o.description)
            .nullable("discovery_splash", &o.discovery_splash)
            .opt("features", o.features.as_ref())
            .nullable("home_header", &o.home_header)
            .nullable("premium_progress_bar_enabled", &o.premium_progress_bar_enabled)
            .nullable("safety_alerts_channel_id", &o.safety_alerts_channel_id)
            .build();
        let answer = self
            .call("PATCH", endpoints::guild(guild_id))
            .body(body)
            .reason(reason)
            .send()
            .await?;
        Ok(Guild::new(&answer, self))
    }

    /// Fetches a guild over REST, in REST mode only (Eris's `getRESTGuild`); the answer is not
    /// cached.
    pub async fn get_rest_guild(&self, guild_id: GuildId, with_counts: bool) -> Result<Guild> {
        self.require_rest_mode()?;
        let answer = self
            .call("GET", endpoints::guild(guild_id))
            .body(json!({ "with_counts": with_counts }))
            .send()
            .await?;
        Ok(Guild::new(&answer, self))
    }

    /// Lists the guilds of the bot over REST, in REST mode only (Eris's `getRESTGuilds`); the
    /// answers are not cached.
    pub async fn get_rest_guilds(&self, options: GetRestGuildsOptions) -> Result<Vec<Guild>> {
        self.require_rest_mode()?;
        let query = JsonOut::new()
            .opt("after", options.after.as_ref())
            .opt("before", options.before.as_ref())
            .opt("limit", options.limit.as_ref())
            .opt("shard", options.shard.as_ref())
            .opt("with_counts", options.with_counts.as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::user_guilds("@me"))
            .body(query)
            .send()
            .await?;
        Ok(items(&answer).map(|g| Guild::new(g, self)).collect())
    }

    /// Fetches the preview of a guild (Eris's `getGuildPreview`).
    pub async fn get_guild_preview(&self, guild_id: GuildId) -> Result<GuildPreview> {
        let answer = self.call("GET", endpoints::guild_preview(guild_id)).send().await?;
        Ok(GuildPreview::new(&answer, self))
    }

    /// Fetches the audit log of a guild (Eris's `getGuildAuditLog`). Users are added to the
    /// user cache and threads merged into the cached guild.
    pub async fn get_guild_audit_log(
        &self,
        guild_id: GuildId,
        options: GetGuildAuditLogOptions,
    ) -> Result<GuildAuditLog> {
        let query = JsonOut::new()
            .put("limit", &options.limit.unwrap_or(50))
            .opt("before", options.before.as_ref())
            .opt("after", options.after.as_ref())
            .opt("action_type", options.action_type.as_ref())
            .opt("user_id", options.user_id.as_ref())
            .opt("target_id", options.target_id.as_ref())
            .build();
        let data = self
            .call("GET", endpoints::guild_audit_logs(guild_id))
            .body(query)
            .send()
            .await?;
        let guild = self.guilds().get(&guild_id);
        let list = |key: &str| data.get(key).map(items).into_iter().flatten();
        let users = list("users")
            .filter_map(|u| self.users().add_raw(u, self, false).ok())
            .collect();
        let threads = list("threads")
            .map(|t| self.merge_thread(guild.as_deref(), t))
            .collect();
        Ok(GuildAuditLog {
            application_commands: list("application_commands")
                .map(|c| ApplicationCommand::new(c, self))
                .collect(),
            auto_moderation_rules: list("auto_moderation_rules")
                .map(|r| AutoModerationRule::new(r, self))
                .collect(),
            entries: list("audit_log_entries")
                .map(|e| GuildAuditLogEntry::new(e, self))
                .collect(),
            guild_scheduled_events: list("guild_scheduled_events")
                .map(|e| GuildScheduledEvent::new(e, self))
                .collect(),
            integrations: list("integrations")
                .map(|i| GuildIntegration::new(i, guild_id, self))
                .collect(),
            threads,
            users,
            webhooks: list("webhooks")
                .filter_map(|w| serde_json::from_value(w.clone()).ok())
                .collect(),
        })
    }

    /// Updates a thread of a cached guild with a payload, adding it when absent (Eris's
    /// `guild.threads.update`); without a cached guild the thread is only built.
    fn merge_thread(&self, guild: Option<&Guild>, data: &Value) -> Arc<AnyThreadChannel> {
        let Some(guild) = guild else {
            return Arc::new(AnyThreadChannel::from_payload(data, self));
        };
        let id = crate::util::json::id(data, "id").unwrap_or_default();
        if let Some(thread) = guild.threads.modify(&id, |t| t.update(data)) {
            return thread;
        }
        // Eris adds the thread to `guild.threads` only; mapping it too keeps the cache
        // consistent, so `get_channel` finds every thread its guild holds (a deliberate
        // difference).
        self.inner.thread_guild_map.insert(id, guild.id);
        guild.threads.add(AnyThreadChannel::from_payload(data, self), false)
    }

    /// Lists the integrations of a guild (Eris's `getGuildIntegrations`).
    pub async fn get_guild_integrations(&self, guild_id: GuildId) -> Result<Vec<GuildIntegration>> {
        let answer = self.call("GET", endpoints::guild_integrations(guild_id)).send().await?;
        Ok(items(&answer)
            .map(|i| GuildIntegration::new(i, guild_id, self))
            .collect())
    }

    /// Deletes an integration of a guild (Eris's `deleteGuildIntegration`).
    pub async fn delete_guild_integration(&self, guild_id: GuildId, integration_id: IntegrationId) -> Result<()> {
        self.call("DELETE", endpoints::guild_integration(guild_id, integration_id))
            .done()
            .await
    }

    /// Syncs an integration of a guild (Eris's `syncGuildIntegration`).
    pub async fn sync_guild_integration(&self, guild_id: GuildId, integration_id: IntegrationId) -> Result<()> {
        self.call("POST", endpoints::guild_integration_sync(guild_id, integration_id))
            .done()
            .await
    }

    /// Fetches the vanity URL of a guild (Eris's `getGuildVanity`).
    pub async fn get_guild_vanity(&self, guild_id: GuildId) -> Result<GuildVanity> {
        read(self.call("GET", endpoints::guild_vanity_url(guild_id)).send().await?)
    }

    /// Changes the vanity URL code of a guild (`None` removes it) (Eris's `editGuildVanity`).
    pub async fn edit_guild_vanity(&self, guild_id: GuildId, code: Option<&str>) -> Result<GuildVanity> {
        read(
            self.call("PATCH", endpoints::guild_vanity_url(guild_id))
                .body(json!({ "code": code }))
                .send()
                .await?,
        )
    }

    /// Fetches the public widget of a guild (Eris's `getGuildWidget`).
    pub async fn get_guild_widget(&self, guild_id: GuildId) -> Result<WidgetData> {
        read(self.call("GET", endpoints::guild_widget(guild_id)).send().await?)
    }

    /// The URL of the widget image of a guild, without a request (Eris's
    /// `getGuildWidgetImageURL`).
    pub fn get_guild_widget_image_url(&self, guild_id: GuildId, style: Option<GuildWidgetStyle>) -> String {
        let style = style.map(|s| format!("?style={}", s.as_str())).unwrap_or_default();
        format!(
            "{}{}{}{style}",
            endpoints::CLIENT_URL,
            endpoints::BASE_URL,
            endpoints::guild_widget_image(guild_id)
        )
    }

    /// Fetches the widget settings of a guild (Eris's `getGuildWidgetSettings`).
    pub async fn get_guild_widget_settings(&self, guild_id: GuildId) -> Result<Widget> {
        read(
            self.call("GET", endpoints::guild_widget_settings(guild_id))
                .send()
                .await?,
        )
    }

    /// Edits the widget settings of a guild (Eris's `editGuildWidget`).
    pub async fn edit_guild_widget(&self, guild_id: GuildId, options: WidgetOptions) -> Result<Widget> {
        let body = JsonOut::new()
            .nullable("channel_id", &options.channel_id)
            .opt("enabled", options.enabled.as_ref())
            .build();
        read(
            self.call("PATCH", endpoints::guild_widget_settings(guild_id))
                .body(body)
                .reason(options.reason.as_deref())
                .send()
                .await?,
        )
    }

    /// Fetches the welcome screen of a guild (Eris's `getGuildWelcomeScreen`).
    pub async fn get_guild_welcome_screen(&self, guild_id: GuildId) -> Result<WelcomeScreen> {
        let answer = self
            .call("GET", endpoints::guild_welcome_screen(guild_id))
            .send()
            .await?;
        Ok(WelcomeScreen::from_payload(&answer))
    }

    /// Edits the welcome screen of a guild (Eris's `editGuildWelcomeScreen`).
    pub async fn edit_guild_welcome_screen(
        &self,
        guild_id: GuildId,
        options: WelcomeScreenOptions,
    ) -> Result<WelcomeScreen> {
        let channels = options.welcome_channels.map(|list| {
            list.iter()
                .map(|c| {
                    json!({
                        "channel_id": c.channel_id,
                        "description": c.description,
                        "emoji_id": c.emoji_id,
                        "emoji_name": c.emoji_name,
                    })
                })
                .collect::<Vec<_>>()
        });
        let body = JsonOut::new()
            .nullable("description", &options.description)
            .opt("enabled", options.enabled.as_ref())
            .opt("welcome_channels", channels.as_ref())
            .build();
        let answer = self
            .call("PATCH", endpoints::guild_welcome_screen(guild_id))
            .body(body)
            .send()
            .await?;
        Ok(WelcomeScreen::from_payload(&answer))
    }

    /// Fetches the onboarding of a guild (Eris's `getGuildOnboarding`).
    pub async fn get_guild_onboarding(&self, guild_id: GuildId) -> Result<GuildOnboarding> {
        read(self.call("GET", endpoints::guild_onboarding(guild_id)).send().await?)
    }

    /// Replaces the onboarding of a guild (Eris's `editGuildOnboarding`).
    pub async fn edit_guild_onboarding(
        &self,
        guild_id: GuildId,
        options: GuildOnboardingOptions,
        reason: Option<&str>,
    ) -> Result<GuildOnboarding> {
        read(
            self.call("PUT", endpoints::guild_onboarding(guild_id))
                .body(serde_json::to_value(&options)?)
                .reason(reason)
                .send()
                .await?,
        )
    }
}

#[cfg(test)]
mod tests;
