//! Monetization: entitlements, SKUs and subscriptions.

use crate::client::Client;
use crate::constants::EntitlementOwnerType;
use crate::error::Result;
use crate::id::{ApplicationId, EntitlementId, GuildId, SkuId, Snowflake, SubscriptionId, UserId};
use crate::rest::endpoints;
use crate::structures::entitlement::Entitlement;
use crate::structures::sku::Sku;
use crate::structures::subscription::Subscription;
use crate::util::json::JsonOut;

use super::items;

/// Options of [`Client::create_test_entitlement`] (`CreateTestEntitlementOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreateTestEntitlementOptions {
    /// The user or guild that gets the entitlement.
    pub owner_id: Snowflake,
    /// Whether the owner is a guild or a user.
    pub owner_type: EntitlementOwnerType,
    /// The SKU.
    pub sku_id: SkuId,
}

/// Options of [`Client::get_entitlements`] (`GetEntitlementsOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetEntitlementsOptions {
    /// Only entitlements after this one.
    pub after: Option<EntitlementId>,
    /// Only entitlements before this one.
    pub before: Option<EntitlementId>,
    /// Whether to leave out deleted entitlements.
    pub exclude_deleted: Option<bool>,
    /// Whether to leave out ended entitlements.
    pub exclude_ended: Option<bool>,
    /// Only the entitlements of this guild.
    pub guild_id: Option<GuildId>,
    /// Maximum number of entitlements.
    pub limit: Option<u64>,
    /// Only active entitlements.
    pub only_active: Option<bool>,
    /// Only the entitlements of these SKUs.
    pub sku_ids: Option<Vec<SkuId>>,
    /// Only the entitlements of this user.
    pub user_id: Option<UserId>,
}

/// Options of [`Client::get_self_entitlements`] (`GetSelfEntitlementsOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetSelfEntitlementsOptions {
    /// Whether to leave out consumed entitlements.
    pub exclude_consumed: Option<bool>,
    /// Only the entitlements of these SKUs.
    pub sku_ids: Option<Vec<SkuId>>,
}

/// Options of [`Client::get_sku_subscriptions`] (`GetSKUSubscriptionsOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GetSkuSubscriptionsOptions {
    /// Only subscriptions after this one.
    pub after: Option<SubscriptionId>,
    /// Only subscriptions before this one.
    pub before: Option<SubscriptionId>,
    /// Maximum number of subscriptions.
    pub limit: Option<u64>,
    /// The user whose subscriptions to list.
    pub user_id: Option<UserId>,
}

/// Comma-separated SKU ids.
fn joined(ids: &Option<Vec<SkuId>>) -> Option<String> {
    ids.as_ref()
        .map(|ids| ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(","))
}

impl Client {
    /// Marks a one-time purchase entitlement as consumed (Eris's `consumeEntitlement`).
    pub async fn consume_entitlement(&self, entitlement_id: EntitlementId) -> Result<()> {
        let application = self.application_id()?;
        self.call("POST", endpoints::entitlement_consume(application, entitlement_id))
            .done()
            .await
    }

    /// Creates a test entitlement for a user or a guild (Eris's `createTestEntitlement`).
    pub async fn create_test_entitlement(&self, options: CreateTestEntitlementOptions) -> Result<Entitlement> {
        let application = self.application_id()?;
        let body = JsonOut::new()
            .put("owner_id", &options.owner_id)
            .put("owner_type", &options.owner_type)
            .put("sku_id", &options.sku_id)
            .build();
        let answer = self
            .call("POST", endpoints::entitlements(application))
            .body(body)
            .send()
            .await?;
        Ok(Entitlement::new(&answer, self))
    }

    /// Deletes a test entitlement (Eris's `deleteTestEntitlement`).
    pub async fn delete_test_entitlement(&self, entitlement_id: EntitlementId) -> Result<()> {
        let application = self.application_id()?;
        self.call("DELETE", endpoints::entitlement(application, entitlement_id))
            .done()
            .await
    }

    /// Fetches an entitlement of the application (Eris's `getEntitlement`).
    pub async fn get_entitlement(&self, entitlement_id: EntitlementId) -> Result<Entitlement> {
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::entitlement(application, entitlement_id))
            .send()
            .await?;
        Ok(Entitlement::new(&answer, self))
    }

    /// Lists the entitlements of the application (Eris's `getEntitlements`).
    pub async fn get_entitlements(&self, options: GetEntitlementsOptions) -> Result<Vec<Entitlement>> {
        let application = self.application_id()?;
        let query = JsonOut::new()
            .opt("after", options.after.as_ref())
            .opt("before", options.before.as_ref())
            .opt("exclude_deleted", options.exclude_deleted.as_ref())
            .opt("exclude_ended", options.exclude_ended.as_ref())
            .opt("guild_id", options.guild_id.as_ref())
            .opt("limit", options.limit.as_ref())
            .opt("only_active", options.only_active.as_ref())
            .opt("sku_ids", joined(&options.sku_ids).as_ref())
            .opt("user_id", options.user_id.as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::entitlements(application))
            .body(query)
            .send()
            .await?;
        Ok(items(&answer).map(|e| Entitlement::new(e, self)).collect())
    }

    /// Lists the current user's entitlements for an application (Eris's `getSelfEntitlements`).
    pub async fn get_self_entitlements(
        &self,
        application_id: ApplicationId,
        options: GetSelfEntitlementsOptions,
    ) -> Result<Vec<Entitlement>> {
        let query = JsonOut::new()
            .opt("exclude_consumed", options.exclude_consumed.as_ref())
            .opt("sku_ids", joined(&options.sku_ids).as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::user_application_entitlements("@me", application_id))
            .body(query)
            .send()
            .await?;
        Ok(items(&answer).map(|e| Entitlement::new(e, self)).collect())
    }

    /// Lists the SKUs of the application (Eris's `getSKUs`).
    pub async fn get_skus(&self) -> Result<Vec<Sku>> {
        let application = self.application_id()?;
        let answer = self
            .call("GET", endpoints::application_skus(application))
            .send()
            .await?;
        Ok(items(&answer).map(|s| Sku::new(s, self)).collect())
    }

    /// Fetches a subscription of a SKU (Eris's `getSKUSubscription`).
    pub async fn get_sku_subscription(
        &self,
        sku_id: SkuId,
        subscription_id: SubscriptionId,
        user_id: Option<UserId>,
    ) -> Result<Subscription> {
        let answer = self
            .call("GET", endpoints::sku_subscription(sku_id, subscription_id))
            .body(JsonOut::new().opt("user_id", user_id.as_ref()).build())
            .send()
            .await?;
        Ok(Subscription::new(&answer, self))
    }

    /// Lists the subscriptions of a SKU (Eris's `getSKUSubscriptions`).
    pub async fn get_sku_subscriptions(
        &self,
        sku_id: SkuId,
        options: GetSkuSubscriptionsOptions,
    ) -> Result<Vec<Subscription>> {
        let query = JsonOut::new()
            .opt("after", options.after.as_ref())
            .opt("before", options.before.as_ref())
            .opt("limit", options.limit.as_ref())
            .opt("user_id", options.user_id.as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::sku_subscriptions(sku_id))
            .body(query)
            .send()
            .await?;
        Ok(items(&answer).map(|s| Subscription::new(s, self)).collect())
    }
}

#[cfg(test)]
mod tests;
