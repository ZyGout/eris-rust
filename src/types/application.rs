//! Application data, as Discord sends it: the application object (`OAuthApplicationInfo`), its
//! team, install parameters and integration settings, the application of an integration, and the
//! auth types of provisional accounts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::constants::{
    ApplicationEventWebhookStatus, ApplicationExplicitContentFilterType, ApplicationFlags, MembershipState,
    OAuthTeamMemberRoleType,
};
use crate::id::{ApplicationId, GuildId, SkuId, TeamId, UserId};
use crate::types::user::PartialUser;

/// The default install parameters of an application (`ApplicationInstallParams`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ApplicationInstallParams {
    /// Permissions to request for the bot role, as a decimal string.
    pub permissions: String,
    /// OAuth2 scopes.
    pub scopes: Vec<String>,
}

/// The settings of one installation context of an application
/// (`ApplicationIntegrationTypeConfiguration`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ApplicationIntegrationTypeConfiguration {
    /// Install parameters of this context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth2_install_params: Option<ApplicationInstallParams>,
}

/// A member of an application's team (`OAuthTeamMember`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OAuthTeamMember {
    /// Whether the user accepted the invitation.
    pub membership_state: MembershipState,
    /// Permissions (always `["*"]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<String>>,
    /// Role in the team.
    pub role: OAuthTeamMemberRoleType,
    /// The team.
    pub team_id: TeamId,
    /// The user.
    pub user: PartialUser,
}

/// The team that owns an application (`OAuthTeamInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OAuthTeamInfo {
    /// Icon hash.
    pub icon: Option<String>,
    /// Id.
    pub id: TeamId,
    /// Members.
    pub members: Vec<OAuthTeamMember>,
    /// Name.
    pub name: String,
    /// The owner.
    pub owner_user_id: UserId,
}

/// An application (`OAuthApplicationInfo`), as the application endpoints and attachments give it.
/// Every field is optional because attachments carry a partial application.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OAuthApplicationInfo {
    /// Approximate number of guilds that added the application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approximate_guild_count: Option<u64>,
    /// Approximate number of users who authorized the application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approximate_user_authorization_count: Option<u64>,
    /// Approximate number of users who installed the application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approximate_user_install_count: Option<u64>,
    /// The bot user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<PartialUser>,
    /// Whether anyone can add the bot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_public: Option<bool>,
    /// Whether adding the bot needs the full OAuth2 code grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_require_code_grant: Option<bool>,
    /// Cover image hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_image: Option<String>,
    /// Custom install URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_install_url: Option<String>,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Status of the event webhooks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_webhooks_status: Option<ApplicationEventWebhookStatus>,
    /// Event types sent to the event webhooks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_webhooks_types: Option<Vec<String>>,
    /// URL of the event webhooks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_webhooks_url: Option<String>,
    /// Explicit content filter of the application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_content_filter: Option<ApplicationExplicitContentFilterType>,
    /// Application flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<ApplicationFlags>,
    /// Every application flag bit as a decimal string, including bits past 30.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags_new: Option<String>,
    /// The partial guild of the application (raw).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild: Option<Value>,
    /// The guild of the application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_id: Option<GuildId>,
    /// Icon hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Id.
    #[serde(default)]
    pub id: ApplicationId,
    /// Default install parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_params: Option<ApplicationInstallParams>,
    /// Settings per installation context, keyed by `ApplicationIntegrationTypes` value (`"0"`, `"1"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration_types_config: Option<BTreeMap<String, ApplicationIntegrationTypeConfiguration>>,
    /// Interactions endpoint URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interactions_endpoint_url: Option<String>,
    /// Maximum number of participants of an activity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_participants: Option<u64>,
    /// Name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<PartialUser>,
    /// SKU of the game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_sku_id: Option<SkuId>,
    /// Privacy policy URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy_policy_url: Option<String>,
    /// OAuth2 redirect URIs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect_uris: Option<Vec<String>>,
    /// Role connection verification URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_connections_verification_url: Option<String>,
    /// RPC origins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpc_origins: Option<Vec<String>>,
    /// Store slug of the game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// Tags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// The team that owns the application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<OAuthTeamInfo>,
    /// Terms of service URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_of_service_url: Option<String>,
    /// Kind of application.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<u64>,
    /// Hex key to verify interactions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify_key: Option<String>,
}

/// The application of a bot integration (`IntegrationApplication`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationApplication {
    /// The bot user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<PartialUser>,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Icon hash.
    #[serde(default)]
    pub icon: Option<String>,
    /// Id.
    pub id: ApplicationId,
    /// Name.
    #[serde(default)]
    pub name: String,
}

/// How a provisional account signs in (`ProvisionalAccountAuthTypes`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProvisionalAccountAuthType {
    /// `OIDC`.
    Oidc,
    /// `EPIC_ONLINE_SERVICES_ACCESS_TOKEN`.
    EpicOnlineServicesAccessToken,
    /// `EPIC_ONLINE_SERVICES_ID_TOKEN`.
    EpicOnlineServicesIdToken,
    /// `STEAM_SESSION_TICKET`.
    SteamSessionTicket,
    /// `UNITY_SERVICES_ID_TOKEN`.
    UnityServicesIdToken,
    /// `DISCORD_BOT_ISSUED_ACCESS_TOKEN`.
    DiscordBotIssuedAccessToken,
    /// `APPLE_ID_TOKEN`.
    AppleIdToken,
    /// `PLAYSTATION_NETWORK_ID_TOKEN`.
    PlaystationNetworkIdToken,
    /// A value this version does not know.
    Unknown(String),
}

impl_string_enum!(ProvisionalAccountAuthType = "ProvisionalAccountAuthTypes" {
    Oidc = "OIDC" => "OIDC",
    EpicOnlineServicesAccessToken = "EPIC_ONLINE_SERVICES_ACCESS_TOKEN" => "EPIC_ONLINE_SERVICES_ACCESS_TOKEN",
    EpicOnlineServicesIdToken = "EPIC_ONLINE_SERVICES_ID_TOKEN" => "EPIC_ONLINE_SERVICES_ID_TOKEN",
    SteamSessionTicket = "STEAM_SESSION_TICKET" => "STEAM_SESSION_TICKET",
    UnityServicesIdToken = "UNITY_SERVICES_ID_TOKEN" => "UNITY_SERVICES_ID_TOKEN",
    DiscordBotIssuedAccessToken = "DISCORD_BOT_ISSUED_ACCESS_TOKEN" => "DISCORD_BOT_ISSUED_ACCESS_TOKEN",
    AppleIdToken = "APPLE_ID_TOKEN" => "APPLE_ID_TOKEN",
    PlaystationNetworkIdToken = "PLAYSTATION_NETWORK_ID_TOKEN" => "PLAYSTATION_NETWORK_ID_TOKEN",
});
