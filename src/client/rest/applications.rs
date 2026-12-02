//! The application: its settings, OAuth2 information, attachments, Activity instances, and the
//! Social SDK endpoints (identities, provisional accounts, child tokens).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::client::Client;
use crate::constants::{
    ApplicationEventWebhookStatus, ApplicationExplicitContentFilterType, ApplicationIntegrationType,
};
use crate::error::Result;
use crate::id::{ApplicationId, ChannelId, GuildId, TeamId, UserId};
use crate::rest::{FileContent, RequestFiles, endpoints};
use crate::structures::user::User;
use crate::types::application::{
    ApplicationIdentityProfile, ApplicationIdentityProfileData, ApplicationInstallParams,
    ApplicationIntegrationTypeConfiguration, OAuthApplicationInfo, ProvisionalAccountAuthType,
};
use crate::types::message::Attachment;
use crate::util::json::{self, JsonOut};
use crate::util::uri::encode_uri_component;

use super::read;

/// Options of [`Client::edit_current_application`] (`EditApplicationOptions`). `Some(None)` sends
/// `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditApplicationOptions {
    /// Cover image, as a base64 data URI.
    pub cover_image: Option<Option<String>>,
    /// The default custom install URL.
    pub custom_install_url: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Whether event webhooks are enabled.
    pub event_webhooks_status: Option<ApplicationEventWebhookStatus>,
    /// The event webhook types to receive.
    pub event_webhooks_types: Option<Vec<String>>,
    /// The event webhook URL.
    pub event_webhooks_url: Option<String>,
    /// The explicit content filter of the application.
    pub explicit_content_filter: Option<Option<ApplicationExplicitContentFilterType>>,
    /// Application flags (only some can be set).
    pub flags: Option<u64>,
    /// Icon, as a base64 data URI.
    pub icon: Option<Option<String>>,
    /// The default install parameters.
    pub install_params: Option<ApplicationInstallParams>,
    /// The settings of each installation context.
    pub integration_types_config: Option<Vec<(ApplicationIntegrationType, ApplicationIntegrationTypeConfiguration)>>,
    /// The interactions endpoint URL.
    pub interactions_endpoint_url: Option<String>,
    /// The maximum number of participants of the application's Activity (`-1`: no limit).
    pub max_participants: Option<Option<i64>>,
    /// The role connection verification URL.
    pub role_connections_verification_url: Option<String>,
    /// Tags.
    pub tags: Option<Vec<String>>,
    /// The team that owns the application.
    pub team_id: Option<Option<TeamId>>,
}

/// Where an Activity instance runs (`ApplicationActivityInstanceLocation`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApplicationActivityInstanceLocation {
    /// The channel.
    #[serde(rename = "channelID")]
    pub channel_id: Option<ChannelId>,
    /// The guild.
    #[serde(rename = "guildID")]
    pub guild_id: Option<GuildId>,
    /// Id of the location.
    pub id: Option<String>,
    /// `gc` (guild channel) or `pc` (private channel).
    pub kind: Option<String>,
}

/// An Activity instance of the application (`ApplicationActivityInstance`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApplicationActivityInstance {
    /// The application.
    #[serde(rename = "applicationID")]
    pub application_id: Option<ApplicationId>,
    /// The instance.
    #[serde(rename = "instanceID")]
    pub instance_id: Option<String>,
    /// The launch.
    #[serde(rename = "launchID")]
    pub launch_id: Option<String>,
    /// Where it runs, when sent.
    pub location: Option<ApplicationActivityInstanceLocation>,
    /// The users in it.
    pub users: Vec<UserId>,
}

/// The current OAuth2 authorization (`OAuth2Authorization`).
#[derive(Debug, Clone)]
pub struct OAuth2Authorization {
    /// The application (partial).
    pub application: OAuthApplicationInfo,
    /// When the authorization expires (Unix milliseconds).
    pub expires: Option<u64>,
    /// The granted scopes.
    pub scopes: Vec<String>,
    /// The user who authorized (cached), with the `identify` scope.
    pub user: Option<Arc<User>>,
}

/// A public key of Discord's OAuth2 (`OAuth2Key`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuth2Key {
    /// Algorithm.
    pub alg: String,
    /// Exponent.
    pub e: String,
    /// Key id.
    pub kid: String,
    /// Key type.
    pub kty: String,
    /// Modulus.
    pub n: String,
    /// Use.
    #[serde(rename = "use")]
    pub usage: String,
}

/// An access token (`AccessToken`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccessToken {
    /// The token.
    #[serde(rename = "accessToken")]
    pub access_token: Option<String>,
    /// When it expires (Unix milliseconds), when Discord sends it.
    #[serde(rename = "expiresAt")]
    pub expires_at: Option<u64>,
    /// Seconds before it expires.
    #[serde(rename = "expiresIn")]
    pub expires_in: Option<u64>,
    /// OpenID token.
    #[serde(rename = "idToken")]
    pub id_token: Option<String>,
    /// Refresh token.
    #[serde(rename = "refreshToken")]
    pub refresh_token: Option<String>,
    /// Scopes, space-separated.
    pub scope: Option<String>,
    /// Scopes, as a list.
    pub scopes: Option<Vec<String>>,
    /// Token type (`Bearer`).
    #[serde(rename = "tokenType")]
    pub token_type: Option<String>,
}

/// Options of [`Client::create_child_application_token`] (`ChildApplicationTokenOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChildApplicationTokenOptions {
    /// The child application.
    pub child_application_id: ApplicationId,
    /// An access token of the parent application.
    pub parent_access_token: String,
    /// The client secret of the parent application.
    pub parent_client_secret: String,
}

/// Options of [`Client::create_provisional_account_token`] (`ProvisionalAccountTokenOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProvisionalAccountTokenOptions {
    /// The id of the user in the game.
    pub external_user_id: String,
    /// The name to show (`Some(None)` sends `null`).
    pub preferred_global_name: Option<Option<String>>,
    /// The provisional user to reuse (`Some(None)` sends `null`).
    pub provisional_user_id: Option<Option<UserId>>,
}

/// An external sign-in (`ExternalAuthOptions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalAuthOptions {
    /// The application.
    pub client_id: ApplicationId,
    /// Its client secret (`Some(None)` sends `null`).
    pub client_secret: Option<Option<String>>,
    /// The token of the identity provider.
    pub external_auth_token: String,
    /// The identity provider.
    pub external_auth_type: ProvisionalAccountAuthType,
}

/// An identity of a user in the application (`ApplicationIdentity`), converted by Eris.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApplicationIdentity {
    /// The identity provider (`None` for `null` or absent).
    #[serde(rename = "providerID")]
    pub provider_id: Option<String>,
    /// The user's id at the provider.
    #[serde(rename = "providerIssuedUserID")]
    pub provider_issued_user_id: Option<String>,
    /// The kind of provider.
    #[serde(rename = "providerType")]
    pub provider_type: Option<String>,
    /// The Discord user.
    #[serde(rename = "userID")]
    pub user_id: Option<UserId>,
}

/// Options of [`Client::edit_application_identity_profile`]
/// (`EditApplicationIdentityProfileOptions`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EditApplicationIdentityProfileOptions {
    /// The profile data.
    pub data: Option<ApplicationIdentityProfileData>,
    /// The user name on the platform.
    pub username: Option<String>,
}

/// An access token with Eris's keys (Eris's `_formatAccessToken`).
pub(crate) fn format_access_token(token: &Value) -> AccessToken {
    AccessToken {
        access_token: json::string(token, "access_token"),
        expires_at: token
            .get("expires_at_s")
            .filter(|v| json::is_truthy(v))
            .and_then(Value::as_f64)
            .map(|s| (s * 1000.0) as u64),
        expires_in: json::uint(token, "expires_in"),
        id_token: json::string(token, "id_token"),
        refresh_token: json::string(token, "refresh_token"),
        scope: json::string(token, "scope"),
        scopes: json::typed(token, "scopes"),
        token_type: json::string(token, "token_type"),
    }
}

/// An application identity with Eris's keys (Eris's `_formatApplicationIdentity`).
pub(crate) fn format_application_identity(identity: &Value) -> ApplicationIdentity {
    ApplicationIdentity {
        provider_id: json::string(identity, "provider_id"),
        provider_issued_user_id: json::string(identity, "provider_issued_user_id"),
        provider_type: json::string(identity, "provider_type"),
        user_id: json::id(identity, "user_id"),
    }
}

fn identities(answer: &Value) -> Vec<ApplicationIdentity> {
    answer
        .get("identities")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(format_application_identity)
        .collect()
}

fn external_auth_body(options: &ExternalAuthOptions) -> Value {
    JsonOut::new()
        .put("client_id", &options.client_id)
        .nullable("client_secret", &options.client_secret)
        .put("external_auth_token", &options.external_auth_token)
        .put("external_auth_type", &options.external_auth_type)
        .build()
}

impl Client {
    /// Fetches the current application (Eris's `getCurrentApplication`).
    pub async fn get_current_application(&self) -> Result<OAuthApplicationInfo> {
        read(self.call("GET", endpoints::application("@me")).send().await?)
    }

    /// Edits the current application (Eris's `editCurrentApplication`).
    pub async fn edit_current_application(&self, options: EditApplicationOptions) -> Result<OAuthApplicationInfo> {
        let o = options;
        let integration_types: Option<Map<String, Value>> = o.integration_types_config.as_ref().map(|config| {
            config
                .iter()
                .map(|(k, v)| (k.value().to_string(), serde_json::to_value(v).unwrap_or(Value::Null)))
                .collect()
        });
        let body = JsonOut::new()
            .nullable("cover_image", &o.cover_image)
            .opt("custom_install_url", o.custom_install_url.as_ref())
            .opt("description", o.description.as_ref())
            .opt("event_webhooks_status", o.event_webhooks_status.as_ref())
            .opt("event_webhooks_types", o.event_webhooks_types.as_ref())
            .opt("event_webhooks_url", o.event_webhooks_url.as_ref())
            .nullable("explicit_content_filter", &o.explicit_content_filter)
            .opt("flags", o.flags.as_ref())
            .nullable("icon", &o.icon)
            .opt("install_params", o.install_params.as_ref())
            .opt("integration_types_config", integration_types.as_ref())
            .opt("interactions_endpoint_url", o.interactions_endpoint_url.as_ref())
            .nullable("max_participants", &o.max_participants)
            .opt(
                "role_connections_verification_url",
                o.role_connections_verification_url.as_ref(),
            )
            .opt("tags", o.tags.as_ref())
            .nullable("team_id", &o.team_id)
            .build();
        read(
            self.call("PATCH", endpoints::application("@me"))
                .body(body)
                .send()
                .await?,
        )
    }

    /// Fetches the OAuth2 application of the bot (Eris's `getOAuthApplication`).
    pub async fn get_oauth_application(&self) -> Result<OAuthApplicationInfo> {
        read(
            self.call("GET", endpoints::OAUTH2_APPLICATION.to_string())
                .send()
                .await?,
        )
    }

    /// Fetches the current OAuth2 authorization (Eris's `getOAuth2Authorization`); the user is
    /// cached.
    pub async fn get_oauth2_authorization(&self) -> Result<OAuth2Authorization> {
        let data = self
            .call("GET", endpoints::OAUTH2_AUTHORIZATION.to_string())
            .send()
            .await?;
        Ok(OAuth2Authorization {
            application: json::typed(&data, "application").unwrap_or_default(),
            expires: json::timestamp(&data, "expires"),
            scopes: json::typed(&data, "scopes").unwrap_or_default(),
            user: data
                .get("user")
                .filter(|u| json::is_truthy(u))
                .and_then(|u| self.users().update(u, self).ok()),
        })
    }

    /// Fetches the public OAuth2 keys, without authorization (Eris's `getOAuth2Keys`).
    pub async fn get_oauth2_keys(&self) -> Result<Vec<OAuth2Key>> {
        let data = self
            .call("GET", endpoints::OAUTH2_KEYS.to_string())
            .no_auth()
            .send()
            .await?;
        read(data.get("keys").cloned().unwrap_or(Value::Null))
    }

    /// Uploads an attachment for the application, such as an Activity asset (Eris's
    /// `uploadApplicationAttachment`); the application of the bot by default.
    pub async fn upload_application_attachment(
        &self,
        file: FileContent,
        application_id: Option<ApplicationId>,
    ) -> Result<Attachment> {
        let application = match application_id {
            Some(id) => id,
            None => self.application_id()?,
        };
        let file = FileContent {
            field_name: Some("file".to_string()),
            ..file
        };
        let answer = self
            .call("POST", endpoints::application_attachment(application))
            .files(Some(RequestFiles::One(file)))
            .send()
            .await?;
        read(answer.get("attachment").cloned().unwrap_or(Value::Null))
    }

    /// Fetches an Activity instance of the application (Eris's
    /// `getApplicationActivityInstance`).
    pub async fn get_application_activity_instance(&self, instance_id: &str) -> Result<ApplicationActivityInstance> {
        let application = self.application_id()?;
        let i = self
            .call(
                "GET",
                endpoints::application_activity_instance(application, instance_id),
            )
            .send()
            .await?;
        Ok(ApplicationActivityInstance {
            application_id: json::id(&i, "application_id"),
            instance_id: json::string(&i, "instance_id"),
            launch_id: json::string(&i, "launch_id"),
            location: i
                .get("location")
                .filter(|l| json::is_truthy(l))
                .map(|l| ApplicationActivityInstanceLocation {
                    channel_id: json::id(l, "channel_id"),
                    guild_id: json::id(l, "guild_id"),
                    id: json::string(l, "id"),
                    kind: json::string(l, "kind"),
                }),
            users: json::typed(&i, "users").unwrap_or_default(),
        })
    }

    /// Creates a child application token, without bot authorization (Eris's
    /// `createChildApplicationToken`).
    pub async fn create_child_application_token(&self, options: ChildApplicationTokenOptions) -> Result<AccessToken> {
        let body = JsonOut::new()
            .put("child_application_id", &options.child_application_id)
            .put("parent_access_token", &options.parent_access_token)
            .put("parent_client_secret", &options.parent_client_secret)
            .build();
        let answer = self
            .call("POST", endpoints::PARTNER_SDK_CHILD_TOKEN.to_string())
            .no_auth()
            .body(body)
            .send()
            .await?;
        Ok(format_access_token(&answer))
    }

    /// Creates a provisional account token for a user of a game (Eris's
    /// `createProvisionalAccountToken`).
    pub async fn create_provisional_account_token(
        &self,
        options: ProvisionalAccountTokenOptions,
    ) -> Result<AccessToken> {
        let body = JsonOut::new()
            .put("external_user_id", &options.external_user_id)
            .nullable("preferred_global_name", &options.preferred_global_name)
            .nullable("provisional_user_id", &options.provisional_user_id)
            .build();
        let answer = self
            .call("POST", endpoints::PARTNER_SDK_TOKEN_BOT.to_string())
            .body(body)
            .send()
            .await?;
        Ok(format_access_token(&answer))
    }

    /// Exchanges an external sign-in for a provisional account token, without bot authorization
    /// (Eris's `exchangeProvisionalAccountToken`).
    pub async fn exchange_provisional_account_token(&self, options: ExternalAuthOptions) -> Result<AccessToken> {
        let answer = self
            .call("POST", endpoints::PARTNER_SDK_TOKEN.to_string())
            .no_auth()
            .body(external_auth_body(&options))
            .send()
            .await?;
        Ok(format_access_token(&answer))
    }

    /// Unmerges a provisional account with the bot token (Eris's `unmergeProvisionalAccount`).
    pub async fn unmerge_provisional_account(&self, external_user_id: &str) -> Result<()> {
        self.call("POST", endpoints::PARTNER_SDK_UNMERGE_BOT.to_string())
            .body(serde_json::json!({ "external_user_id": external_user_id }))
            .done()
            .await
    }

    /// Unmerges a provisional account with an external sign-in, without bot authorization
    /// (Eris's `unmergeProvisionalAccountWithExternalAuth`).
    pub async fn unmerge_provisional_account_with_external_auth(&self, options: ExternalAuthOptions) -> Result<()> {
        self.call("POST", endpoints::PARTNER_SDK_UNMERGE.to_string())
            .no_auth()
            .body(external_auth_body(&options))
            .done()
            .await
    }

    /// Lists the identities of a user in the application (Eris's
    /// `getUserApplicationIdentities`).
    pub async fn get_user_application_identities(&self, user_id: UserId) -> Result<Vec<ApplicationIdentity>> {
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::user_application_identities(user_id, application))
            .send()
            .await?;
        Ok(identities(&answer))
    }

    /// Lists the identities of a user known by a provider (Eris's
    /// `getExternalApplicationIdentities`).
    pub async fn get_external_application_identities(
        &self,
        provider_type: &str,
        provider_issued_user_id: &str,
        provider_id: Option<&str>,
    ) -> Result<Vec<ApplicationIdentity>> {
        let application = self.application_id()?;
        let url = endpoints::application_identities(
            application,
            encode_uri_component(provider_type),
            encode_uri_component(provider_issued_user_id),
        );
        let answer = self
            .call("GET", url)
            .body(JsonOut::new().opt("provider_id", provider_id.as_ref()).build())
            .route("/applications/:id/application-identities/:type/:id")
            .send()
            .await?;
        Ok(identities(&answer))
    }

    /// Deletes an identity of a user (Eris's `deleteApplicationIdentity`).
    pub async fn delete_application_identity(
        &self,
        user_id: UserId,
        provider_type: &str,
        provider_issued_user_id: &str,
        provider_id: Option<&str>,
    ) -> Result<()> {
        let application = self.application_id()?;
        let url = endpoints::user_application_identity_delete(
            user_id,
            application,
            encode_uri_component(provider_type),
            encode_uri_component(provider_issued_user_id),
        );
        self.call("POST", url)
            .body(JsonOut::new().opt("provider_id", provider_id.as_ref()).build())
            .route("/users/:id/application-identities/:id/:type/:id/delete")
            .done()
            .await
    }

    /// Fetches the profile of an identity (Eris's `getApplicationIdentityProfile`).
    pub async fn get_application_identity_profile(
        &self,
        user_id: UserId,
        provider_issued_user_id: &str,
    ) -> Result<ApplicationIdentityProfile> {
        let application = self.application_id()?;
        let url = endpoints::application_identity_profile(
            application,
            user_id,
            encode_uri_component(provider_issued_user_id),
        );
        read(
            self.call("GET", url)
                .route("/applications/:id/users/:id/identities/:id/profile")
                .send()
                .await?,
        )
    }

    /// Edits the profile of an identity (Eris's `editApplicationIdentityProfile`): the new
    /// profile, when Discord sends it.
    pub async fn edit_application_identity_profile(
        &self,
        user_id: UserId,
        provider_issued_user_id: &str,
        options: EditApplicationIdentityProfileOptions,
    ) -> Result<Option<ApplicationIdentityProfile>> {
        let application = self.application_id()?;
        let url = endpoints::application_identity_profile(
            application,
            user_id,
            encode_uri_component(provider_issued_user_id),
        );
        let body = JsonOut::new()
            .opt("data", options.data.as_ref())
            .opt("username", options.username.as_ref())
            .build();
        let answer = self
            .call("PATCH", url)
            .body(body)
            .route("/applications/:id/users/:id/identities/:id/profile")
            .send()
            .await?;
        if answer.is_null() {
            return Ok(None);
        }
        read(answer).map(Some)
    }
}

#[cfg(test)]
mod tests;
