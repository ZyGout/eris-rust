//! `PermissionOverwrite`: a channel permission overwrite for a role or a member.

use serde_json::Value;

use crate::constants::PermissionOverwriteType;
use crate::error::Result;
use crate::id::Snowflake;
use crate::structures::permission::Permission;
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A permission overwrite of a channel (Eris's `PermissionOverwrite`, which extends
    /// `Permission`). Dereferences to [`Permission`].
    pub struct PermissionOverwrite {
        /// The role or member.
        pub id: Snowflake,
        /// Whether `id` is a role (0) or a member (1).
        pub kind: PermissionOverwriteType,
        /// The allowed and denied bits.
        pub base: Permission,
    }
}

inherits!(PermissionOverwrite => Permission);

/// `[PermissionOverwrite +allow -deny]`: Eris's overwrite inherits `Permission.toString`, which
/// writes the class name and the bits.
impl std::fmt::Display for PermissionOverwrite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[PermissionOverwrite +{} -{}]", self.allow.bits(), self.deny.bits())
    }
}

impl PermissionOverwrite {
    /// An overwrite from a payload (`id`, `type`, `allow`, `deny`).
    pub fn new(data: &Value) -> Self {
        Self {
            id: json::id(data, "id").unwrap_or_default(),
            kind: PermissionOverwriteType::from_value(json::uint(data, "type").unwrap_or(0)),
            base: Permission::from_json(&serde_json::json!({ "allow": data.get("allow"), "deny": data.get("deny") })),
        }
    }

    /// Reads `allow` and `deny` (deny defaults to 0).
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
    }
}

impl ToJson for PermissionOverwrite {
    /// `{ id, createdAt, allow, deny, type }`.
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .put("allow", &self.allow)
            .put("deny", &self.deny)
            .put("type", &self.kind)
            .build()
    }
}

impl Cached for PermissionOverwrite {
    type Key = Snowflake;
    const NAME: &'static str = "PermissionOverwrite";
    fn key(&self) -> Snowflake {
        self.id
    }
}

impl FromPayload for PermissionOverwrite {
    type Ctx<'a> = ();
    fn key_of(data: &Value) -> Option<Snowflake> {
        json::id(data, "id")
    }
    fn build(data: &Value, _: ()) -> Result<Self> {
        Ok(Self::new(data))
    }
    fn apply(&mut self, data: &Value, _: ()) {
        self.update(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // parity: PermissionOverwrite.constructor:fields, PermissionOverwrite.toJSON:props
    #[test]
    fn reads_fields_and_serializes_type() {
        let mut o =
            PermissionOverwrite::new(&json!({ "id": "80351110224678912", "type": 1, "allow": "1024", "deny": "2048" }));
        assert_eq!(o.id.get(), 80351110224678912);
        assert_eq!(o.kind, PermissionOverwriteType::User);
        assert_eq!((o.allow.bits(), o.deny.bits()), (1024, 2048));
        assert!(o.has("viewChannel"));
        let j = o.to_json();
        assert_eq!(j["type"], 1);
        assert_eq!(j["allow"], "1024");
        assert_eq!(j["deny"], "2048");
        assert_eq!(j["id"], "80351110224678912");
        o.update(&json!({ "allow": "1" }));
        assert_eq!((o.allow.bits(), o.deny.bits()), (1, 0));
        assert_eq!(
            o.to_string(),
            format!("[PermissionOverwrite +{} -{}]", o.allow.bits(), o.deny.bits())
        );
    }
}
