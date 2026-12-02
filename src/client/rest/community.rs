//! Community features of guilds: discovery, join requests, incident actions, the new member
//! welcome and voice regions.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::constants::GuildJoinRequestStatus;
use crate::error::Result;
use crate::id::{GuildId, Snowflake, UserId};
use crate::rest::endpoints;
use crate::structures::user::User;
use crate::types::guild::GuildIncidentData;
use crate::types::guild_settings::{
    DiscoveryCategory, DiscoveryMetadata, DiscoveryOptions, DiscoverySubcategoryResponse, EditGuildIncidentDataOptions,
    EditGuildJoinRequestOptions, GetGuildJoinRequestsOptions, GuildJoinRequestFormResponse, GuildNewMemberWelcome,
    VoiceRegion,
};
use crate::util::json::{self, JsonOut};
use crate::util::time::to_iso8601;
use crate::util::uri::encode_uri_component;

use super::{items, read};

/// A request to join a guild (`GuildJoinRequest`), converted by Eris.
#[derive(Debug, Clone)]
pub struct GuildJoinRequest {
    /// The moderator who handled it (cached), when handled.
    pub actioned_by_user: Option<Arc<User>>,
    /// Status.
    pub application_status: Option<GuildJoinRequestStatus>,
    /// When it was sent (Unix milliseconds).
    pub created_at: Option<u64>,
    /// The answers of the verification form, when sent.
    pub form_responses: Option<Vec<GuildJoinRequestFormResponse>>,
    /// The guild.
    pub guild_id: Option<GuildId>,
    /// Id.
    pub id: Snowflake,
    /// Why it was rejected.
    pub rejection_reason: Option<String>,
    /// When it was handled (Unix milliseconds).
    pub reviewed_at: Option<u64>,
    /// The user who sent it (cached), when sent.
    pub user: Option<Arc<User>>,
    /// The user who sent it.
    pub user_id: Option<UserId>,
}

/// A page of join requests (`GuildJoinRequests`).
#[derive(Debug, Clone)]
pub struct GuildJoinRequests {
    /// The requests.
    pub guild_join_requests: Vec<GuildJoinRequest>,
    /// How many requests match, when Discord sends it.
    pub total: Option<u64>,
}

impl Client {
    /// A join request with Eris's keys, its users cached (Eris's `_formatGuildJoinRequest`).
    pub(crate) fn format_guild_join_request(&self, request: &Value) -> GuildJoinRequest {
        let user = |key: &str| {
            request
                .get(key)
                .filter(|u| json::is_truthy(u))
                .and_then(|u| self.users().update(u, self).ok())
        };
        GuildJoinRequest {
            actioned_by_user: user("actioned_by_user"),
            application_status: json::string(request, "application_status").map(GuildJoinRequestStatus::from),
            created_at: json::timestamp(request, "created_at"),
            form_responses: request
                .get("form_responses")
                .filter(|f| json::is_truthy(f))
                .map(|f| items(f).map(GuildJoinRequestFormResponse::from_payload).collect()),
            guild_id: json::id(request, "guild_id"),
            id: json::id(request, "id").unwrap_or_default(),
            rejection_reason: json::string(request, "rejection_reason"),
            reviewed_at: json::non_null(request, "reviewed_at")
                .filter(|v| json::is_truthy(v))
                .and_then(|_| json::timestamp(request, "reviewed_at")),
            user: user("user"),
            user_id: json::id(request, "user_id"),
        }
    }

    /// Adds a discovery subcategory to a guild (Eris's `addGuildDiscoverySubcategory`).
    pub async fn add_guild_discovery_subcategory(
        &self,
        guild_id: GuildId,
        category_id: u64,
        reason: Option<&str>,
    ) -> Result<DiscoverySubcategoryResponse> {
        read(
            self.call("POST", endpoints::guild_discovery_category(guild_id, category_id))
                .reason(reason)
                .send()
                .await?,
        )
    }

    /// Removes a discovery subcategory from a guild (Eris's `deleteGuildDiscoverySubcategory`).
    pub async fn delete_guild_discovery_subcategory(
        &self,
        guild_id: GuildId,
        category_id: u64,
        reason: Option<&str>,
    ) -> Result<()> {
        self.call("DELETE", endpoints::guild_discovery_category(guild_id, category_id))
            .reason(reason)
            .done()
            .await
    }

    /// Edits the discovery metadata of a guild (Eris's `editGuildDiscovery`).
    pub async fn edit_guild_discovery(
        &self,
        guild_id: GuildId,
        options: DiscoveryOptions,
    ) -> Result<DiscoveryMetadata> {
        let body = JsonOut::new()
            .opt("primary_category_id", options.primary_category_id.as_ref())
            .opt("keywords", options.keywords.as_ref())
            .opt(
                "emoji_discoverability_enabled",
                options.emoji_discoverability_enabled.as_ref(),
            )
            .build();
        read(
            self.call("PATCH", endpoints::guild_discovery(guild_id))
                .body(body)
                .reason(options.reason.as_deref())
                .send()
                .await?,
        )
    }

    /// Fetches the discovery metadata of a guild (Eris's `getGuildDiscovery`).
    pub async fn get_guild_discovery(&self, guild_id: GuildId) -> Result<DiscoveryMetadata> {
        read(self.call("GET", endpoints::guild_discovery(guild_id)).send().await?)
    }

    /// Lists the discovery categories (Eris's `getDiscoveryCategories`).
    pub async fn get_discovery_categories(&self) -> Result<Vec<DiscoveryCategory>> {
        read(
            self.call("GET", endpoints::DISCOVERY_CATEGORIES.to_string())
                .send()
                .await?,
        )
    }

    /// Checks whether a discovery search term is allowed (Eris's `validateDiscoverySearchTerm`):
    /// the `valid` field of the answer. The term is URI-component-encoded, so that it stays one
    /// query value.
    pub async fn validate_discovery_search_term(&self, term: &str) -> Result<bool> {
        let url = format!(
            "{}?term={}",
            endpoints::DISCOVERY_VALIDATION,
            encode_uri_component(term)
        );
        let answer = self.call("GET", url).send().await?;
        Ok(json::truthy(&answer, "valid").unwrap_or(false))
    }

    /// Changes the incident actions (DM and invite pauses) of a guild (Eris's
    /// `editGuildIncidentActions`).
    pub async fn edit_guild_incident_actions(
        &self,
        guild_id: GuildId,
        options: EditGuildIncidentDataOptions,
    ) -> Result<GuildIncidentData> {
        let iso = |t: Option<Option<u64>>| t.map(|t| t.map(|ms| to_iso8601(ms as i64)));
        let body = JsonOut::new()
            .nullable("dms_disabled_until", &iso(options.dms_disabled_until))
            .nullable("invites_disabled_until", &iso(options.invites_disabled_until))
            .build();
        let answer = self
            .call("PUT", endpoints::guild_incident_actions(guild_id))
            .body(body)
            .send()
            .await?;
        Ok(GuildIncidentData::from_payload(&answer))
    }

    /// Lists the join requests of a guild (Eris's `getGuildJoinRequests`).
    pub async fn get_guild_join_requests(
        &self,
        guild_id: GuildId,
        options: GetGuildJoinRequestsOptions,
    ) -> Result<GuildJoinRequests> {
        let query = JsonOut::new()
            .opt("after", options.after.as_ref())
            .opt("before", options.before.as_ref())
            .opt("limit", options.limit.as_ref())
            .opt("status", options.status.as_ref())
            .build();
        let data = self
            .call("GET", endpoints::guild_join_requests(guild_id))
            .body(query)
            .send()
            .await?;
        Ok(GuildJoinRequests {
            guild_join_requests: data
                .get("guild_join_requests")
                .map(items)
                .into_iter()
                .flatten()
                .map(|r| self.format_guild_join_request(r))
                .collect(),
            total: json::uint(&data, "total"),
        })
    }

    /// Approves or rejects a join request (Eris's `editGuildJoinRequest`).
    pub async fn edit_guild_join_request(
        &self,
        guild_id: GuildId,
        request_id: Snowflake,
        options: EditGuildJoinRequestOptions,
    ) -> Result<GuildJoinRequest> {
        let body = JsonOut::new()
            .opt("action", options.action.as_ref())
            .nullable("rejection_reason", &options.rejection_reason)
            .build();
        let answer = self
            .call("PATCH", endpoints::guild_join_request(guild_id, request_id))
            .body(body)
            .send()
            .await?;
        Ok(self.format_guild_join_request(&answer))
    }

    /// Fetches the new member welcome settings of a guild, `None` when Discord answers nothing
    /// (Eris's `getGuildNewMemberWelcome`).
    pub async fn get_guild_new_member_welcome(&self, guild_id: GuildId) -> Result<Option<GuildNewMemberWelcome>> {
        let answer = self
            .call("GET", endpoints::guild_new_member_welcome(guild_id))
            .send()
            .await?;
        Ok(json::is_truthy(&answer).then(|| GuildNewMemberWelcome::from_payload(&answer)))
    }

    /// Lists the voice regions, of a guild or all of them (Eris's `getVoiceRegions`).
    pub async fn get_voice_regions(&self, guild_id: Option<GuildId>) -> Result<Vec<VoiceRegion>> {
        let url = match guild_id {
            Some(guild_id) => endpoints::guild_voice_regions(guild_id),
            None => endpoints::VOICE_REGIONS.to_string(),
        };
        read(self.call("GET", url).send().await?)
    }
}

#[cfg(test)]
mod tests;
