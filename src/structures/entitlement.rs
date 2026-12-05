//! `Entitlement`: a premium offer a user or guild has.

use serde_json::Value;

use crate::client::Client;
use crate::constants::{EntitlementFulfillmentStatus, EntitlementType};
use crate::id::{ApplicationId, EntitlementId, GuildId, SkuId, UserId};
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

structure! {
    /// A premium offer a user or guild has (Eris's `Entitlement`).
    pub struct Entitlement {
        /// The id.
        pub id: EntitlementId,
        /// The application.
        pub application_id: Option<ApplicationId>,
        /// The guild that has it (`None` for a user entitlement).
        pub guild_id: Option<GuildId>,
        /// The SKU.
        pub sku_id: Option<SkuId>,
        /// Kind.
        pub kind: Option<EntitlementType>,
        /// The user that has it (`None` for a guild entitlement).
        pub user_id: Option<UserId>,
        /// Whether a consumable was consumed.
        pub consumed: Option<bool>,
        /// Whether it was deleted.
        pub deleted: Option<bool>,
        /// When it ends (Unix milliseconds).
        pub ends_at: Option<u64>,
        /// When it was fulfilled (Unix milliseconds).
        pub fulfilled_at: Option<u64>,
        /// Fulfillment status.
        pub fulfillment_status: Option<EntitlementFulfillmentStatus>,
        /// The user who gifted it.
        pub gifter_user_id: Option<UserId>,
        /// The parent entitlement.
        pub parent_id: Option<EntitlementId>,
        /// When it starts (Unix milliseconds).
        pub starts_at: Option<u64>,
    }
    client;
    seen;
}

/// The properties Eris assigns only when a payload has their key (`null` included).
const SEEN: &[json::SeenKey] = &[
    ("endsAt", "ends_at", false),
    ("fulfilledAt", "fulfilled_at", false),
    ("fulfillmentStatus", "fulfillment_status", false),
    ("gifterUserID", "gifter_user_id", false),
    ("parentID", "parent_id", false),
    ("startsAt", "starts_at", false),
];

display_id!(Entitlement);

impl Entitlement {
    /// An entitlement from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut e = Self {
            id: json::id(data, "id").unwrap_or_default(),
            application_id: json::id(data, "application_id"),
            guild_id: json::id(data, "guild_id"),
            sku_id: json::id(data, "sku_id"),
            kind: json::uint(data, "type").map(EntitlementType::from_value),
            user_id: json::id(data, "user_id"),
            consumed: None,
            deleted: None,
            ends_at: None,
            fulfilled_at: None,
            fulfillment_status: None,
            gifter_user_id: None,
            parent_id: None,
            starts_at: None,
            client: client.handle(),
            seen: json::Seen::default(),
        };
        e.update(data);
        e
    }

    /// Applies a partial payload.
    pub fn update(&mut self, data: &Value) {
        self.seen.note_table(data, SEEN, false);
        if json::has(data, "consumed") {
            self.consumed = data.get("consumed").and_then(Value::as_bool);
        }
        if json::has(data, "deleted") {
            self.deleted = data.get("deleted").and_then(Value::as_bool);
        }
        if json::has(data, "ends_at") {
            self.ends_at = json::timestamp(data, "ends_at");
        }
        if json::has(data, "fulfilled_at") {
            self.fulfilled_at = json::timestamp(data, "fulfilled_at");
        }
        if json::has(data, "fulfillment_status") {
            self.fulfillment_status =
                json::uint(data, "fulfillment_status").map(EntitlementFulfillmentStatus::from_value);
        }
        if json::has(data, "gifter_user_id") {
            self.gifter_user_id = json::id(data, "gifter_user_id");
        }
        if json::has(data, "parent_id") {
            self.parent_id = json::id(data, "parent_id");
        }
        if json::has(data, "starts_at") {
            self.starts_at = json::timestamp(data, "starts_at");
        }
    }
}

impl ToJson for Entitlement {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .opt("applicationID", self.application_id.as_ref())
            .opt("consumed", self.consumed.as_ref())
            .opt("deleted", self.deleted.as_ref())
            .seen("endsAt", self.ends_at.as_ref(), self.seen.has_json(SEEN, "endsAt"))
            .seen(
                "fulfilledAt",
                self.fulfilled_at.as_ref(),
                self.seen.has_json(SEEN, "fulfilledAt"),
            )
            .seen(
                "fulfillmentStatus",
                self.fulfillment_status.as_ref(),
                self.seen.has_json(SEEN, "fulfillmentStatus"),
            )
            .seen(
                "gifterUserID",
                self.gifter_user_id.as_ref(),
                self.seen.has_json(SEEN, "gifterUserID"),
            )
            .put("guildID", &self.guild_id)
            .seen(
                "parentID",
                self.parent_id.as_ref(),
                self.seen.has_json(SEEN, "parentID"),
            )
            .opt("skuID", self.sku_id.as_ref())
            .seen(
                "startsAt",
                self.starts_at.as_ref(),
                self.seen.has_json(SEEN, "startsAt"),
            )
            .opt("type", self.kind.as_ref())
            .put("userID", &self.user_id)
            .build()
    }
}
