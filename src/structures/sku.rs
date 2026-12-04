//! `SKU`: a premium offer of an application.

use serde_json::Value;

use crate::client::Client;
use crate::constants::{SkuFlags, SkuType};
use crate::id::{ApplicationId, SkuId};
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

structure! {
    /// A premium offer of an application (Eris's `SKU`).
    pub struct Sku {
        /// The id.
        pub id: SkuId,
        /// The application.
        pub application_id: Option<ApplicationId>,
        /// SKU flags.
        pub flags: Option<SkuFlags>,
        /// Name.
        pub name: Option<String>,
        /// URL slug.
        pub slug: Option<String>,
        /// Kind.
        pub kind: Option<SkuType>,
    }
    client;
}

display_id!(Sku = "SKU");

impl Sku {
    /// A SKU from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self {
            id: json::id(data, "id").unwrap_or_default(),
            application_id: json::id(data, "application_id"),
            flags: json::uint(data, "flags").map(SkuFlags::from_bits_retain),
            name: json::string(data, "name"),
            slug: json::string(data, "slug"),
            kind: json::uint(data, "type").map(SkuType::from_value),
            client: client.handle(),
        }
    }
}

impl ToJson for Sku {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .opt("applicationID", self.application_id.as_ref())
            .opt("flags", self.flags.as_ref())
            .opt("name", self.name.as_ref())
            .opt("slug", self.slug.as_ref())
            .opt("type", self.kind.as_ref())
            .build()
    }
}
