//! `Subscription`: a user's subscription to a premium offer.

use serde_json::Value;

use crate::client::Client;
use crate::constants::SubscriptionStatus;
use crate::id::{EntitlementId, SkuId, SubscriptionId, UserId};
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

structure! {
    /// A user's subscription to a premium offer (Eris's `Subscription`).
    pub struct Subscription {
        /// The id.
        pub id: SubscriptionId,
        /// The subscriber.
        pub user_id: Option<UserId>,
        /// When it was canceled (Unix milliseconds).
        pub canceled_at: Option<u64>,
        /// Country of the payment (ISO 3166-1 alpha-2).
        pub country: Option<String>,
        /// End of the current period (Unix milliseconds).
        pub current_period_end: Option<u64>,
        /// Start of the current period (Unix milliseconds).
        pub current_period_start: Option<u64>,
        /// Entitlements granted.
        pub entitlement_ids: Option<Vec<EntitlementId>>,
        /// SKUs the subscription renews into.
        pub renewal_sku_ids: Option<Vec<SkuId>>,
        /// SKUs subscribed to.
        pub sku_ids: Option<Vec<SkuId>>,
        /// Status.
        pub status: Option<SubscriptionStatus>,
    }
    client;
    seen;
}

/// The properties Eris assigns only when a payload has their key (`null` included).
const SEEN: &[json::SeenKey] = &[
    ("canceledAt", "canceled_at", false),
    ("country", "country", false),
    ("renewalSKUIDs", "renewal_sku_ids", false),
];

display_id!(Subscription);

impl Subscription {
    /// A subscription from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut s = Self {
            id: json::id(data, "id").unwrap_or_default(),
            user_id: json::id(data, "user_id"),
            canceled_at: None,
            country: None,
            current_period_end: None,
            current_period_start: None,
            entitlement_ids: None,
            renewal_sku_ids: None,
            sku_ids: None,
            status: None,
            client: client.handle(),
            seen: json::Seen::default(),
        };
        s.update(data);
        s
    }

    /// Applies a partial payload.
    pub fn update(&mut self, data: &Value) {
        self.seen.note_table(data, SEEN, false);
        if json::has(data, "canceled_at") {
            self.canceled_at = json::timestamp(data, "canceled_at");
        }
        if json::has(data, "country") {
            self.country = json::string(data, "country");
        }
        if json::has(data, "current_period_end") {
            self.current_period_end = json::timestamp(data, "current_period_end");
        }
        if json::has(data, "current_period_start") {
            self.current_period_start = json::timestamp(data, "current_period_start");
        }
        if json::has(data, "entitlement_ids") {
            self.entitlement_ids = json::typed(data, "entitlement_ids");
        }
        if json::has(data, "renewal_sku_ids") {
            self.renewal_sku_ids = json::typed(data, "renewal_sku_ids");
        }
        if json::has(data, "sku_ids") {
            self.sku_ids = json::typed(data, "sku_ids");
        }
        if json::has(data, "status") {
            self.status = json::uint(data, "status").map(SubscriptionStatus::from_value);
        }
    }
}

impl ToJson for Subscription {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .seen(
                "canceledAt",
                self.canceled_at.as_ref(),
                self.seen.has_json(SEEN, "canceledAt"),
            )
            .seen("country", self.country.as_ref(), self.seen.has_json(SEEN, "country"))
            .opt("currentPeriodEnd", self.current_period_end.as_ref())
            .opt("currentPeriodStart", self.current_period_start.as_ref())
            .opt("entitlementIDs", self.entitlement_ids.as_ref())
            .seen(
                "renewalSKUIDs",
                self.renewal_sku_ids.as_ref(),
                self.seen.has_json(SEEN, "renewalSKUIDs"),
            )
            .opt("skuIDs", self.sku_ids.as_ref())
            .opt("status", self.status.as_ref())
            .opt("userID", self.user_id.as_ref())
            .build()
    }
}
