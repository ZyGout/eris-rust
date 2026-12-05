//! `Permission`: an allow/deny pair of permission bits.

use std::fmt;

use indexmap::IndexMap;
use serde_json::Value;

use crate::constants::Permissions;
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

/// A computed permission number: the allowed and the denied bits (Eris's `Permission`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Permission {
    /// Allowed permissions.
    pub allow: Permissions,
    /// Denied permissions.
    pub deny: Permissions,
}

/// What [`Permission::has`] accepts: an Eris permission name (`"sendMessages"`) or a mask.
pub trait PermissionQuery {
    /// Whether the allowed bits satisfy the query.
    fn allowed_by(&self, allow: Permissions) -> bool;
}

impl PermissionQuery for &str {
    /// A name checks its bit; an unknown name is false.
    fn allowed_by(&self, allow: Permissions) -> bool {
        Permissions::from_eris_name(self).is_some_and(|p| allow.intersects(p))
    }
}

impl PermissionQuery for Permissions {
    /// A mask needs every one of its bits.
    fn allowed_by(&self, allow: Permissions) -> bool {
        allow.contains(*self)
    }
}

fn bits(v: Option<&Value>) -> Permissions {
    Permissions::from_bits_retain(v.map_or(0, low_bits))
}

/// The low 64 bits of `BigInt(value)`, which Eris's `Permission` stores: a decimal (or `0x`, `0o`,
/// `0b`) string, a boolean or an integer number of any size, negative values in two's complement. Bits from 64 up have no
/// place in a `u64` and are dropped; the low bits are kept exactly (a number too large for a
/// `u64` gives neither 0 nor every permission). Anything else gives 0.
fn low_bits(value: &Value) -> u64 {
    match value {
        Value::Number(n) => {
            if let Some(v) = n.as_u64() {
                v
            } else if let Some(v) = n.as_i64() {
                v as u64
            } else {
                match n.as_f64() {
                    // An integer float below 2^128 converts exactly; from 2^128 up, the value is
                    // a multiple of 2^76, so its low 64 bits are 0.
                    Some(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 2f64.powi(128) => {
                        if f < 0.0 {
                            (f as i128) as u64
                        } else {
                            (f as u128) as u64
                        }
                    }
                    _ => 0,
                }
            }
        }
        Value::String(s) => {
            let s = s.trim();
            // BigInt reads `0x`, `0o` and `0b` (without sign) as well as signed decimals.
            let prefixed = [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)]
                .into_iter()
                .find_map(|(prefix, radix)| s.strip_prefix(prefix).map(|rest| (rest, radix)));
            let (negative, digits, radix) = match prefixed {
                Some((rest, radix)) if !rest.is_empty() => (false, rest, radix),
                Some(_) => return 0,
                None => match s.strip_prefix('-') {
                    Some(rest) => (true, rest, 10),
                    None => (false, s.strip_prefix('+').unwrap_or(s), 10),
                },
            };
            // Arithmetic modulo 2^64 gives the exact low bits of any number.
            let mut v = 0u64;
            for c in digits.chars() {
                let Some(d) = c.to_digit(radix) else { return 0 };
                v = v.wrapping_mul(u64::from(radix)).wrapping_add(u64::from(d));
            }
            if negative { v.wrapping_neg() } else { v }
        }
        // BigInt(true) is 1n.
        Value::Bool(b) => u64::from(*b),
        _ => 0,
    }
}

impl Permission {
    /// A permission from its allowed and denied bits.
    pub const fn new(allow: Permissions, deny: Permissions) -> Self {
        Self { allow, deny }
    }

    /// A permission from a payload: an `{ allow, deny }` object, or a lone allow value (number
    /// or string) with nothing denied, as Eris's constructor.
    pub fn from_json(data: &Value) -> Self {
        let mut p = Self::default();
        if data.is_object() {
            p.update(data);
        } else {
            p.allow = bits(Some(data));
        }
        p
    }

    /// Reads `allow` and `deny` (deny defaults to 0) from an object.
    pub fn update(&mut self, data: &Value) {
        self.allow = bits(data.get("allow"));
        self.deny = bits(data.get("deny").filter(|d| json::is_truthy(d)));
    }

    /// Eris permission names mapped to `true` (allowed) or `false` (denied and not allowed);
    /// names set in neither are absent, and the aggregate names (`all...`) are skipped.
    /// Computed from the current bits on every call.
    pub fn json(&self) -> IndexMap<&'static str, bool> {
        let mut out = IndexMap::new();
        for (name, flag) in Permissions::ERIS_NAMES {
            if name.starts_with("all") {
                continue;
            }
            if self.allow.intersects(*flag) {
                out.insert(*name, true);
            } else if self.deny.intersects(*flag) {
                out.insert(*name, false);
            }
        }
        out
    }

    /// Whether the allowed bits contain a permission name or every bit of a mask.
    pub fn has(&self, permission: impl PermissionQuery) -> bool {
        permission.allowed_by(self.allow)
    }
}

/// `[Permission +allow -deny]`.
impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[Permission +{} -{}]", self.allow.bits(), self.deny.bits())
    }
}

impl ToJson for Permission {
    /// `{ allow, deny }`, the bits as strings.
    fn to_json(&self) -> Value {
        JsonOut::new().put("allow", &self.allow).put("deny", &self.deny).build()
    }
}

#[cfg(test)]
mod low_bits_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_the_low_bits_of_any_value() {
        assert_eq!(low_bits(&json!("8")), 8);
        assert_eq!(low_bits(&json!(" 8 ")), 8);
        assert_eq!(low_bits(&json!("")), 0);
        // 2^64 + 8: Eris keeps bit 64 and administrator; the u64 keeps administrator.
        assert_eq!(low_bits(&json!("18446744073709551624")), 8);
        assert_eq!(low_bits(&json!("340282366920938463463374607431768211464")), 8);
        // A number above u64::MAX (an f64 here) is 2^64: no low bit, not every permission.
        let big: Value = serde_json::from_str("18446744073709551616").unwrap();
        assert_eq!(low_bits(&big), 0);
        assert_eq!(low_bits(&json!(-1)), u64::MAX);
        assert_eq!(low_bits(&json!("-1")), u64::MAX);
        assert_eq!(low_bits(&json!("1e3")), 0);
        assert_eq!(low_bits(&json!(1.5)), 0);
        // BigInt's other forms: radix prefixes (unsigned) and booleans.
        assert_eq!(low_bits(&json!("0x10")), 16);
        assert_eq!(low_bits(&json!(" 0o17 ")), 15);
        assert_eq!(low_bits(&json!("0B101")), 5);
        assert_eq!(low_bits(&json!("0x1_0")), 0, "not a BigInt string");
        assert_eq!(low_bits(&json!("-0x10")), 0, "no sign with a prefix");
        assert_eq!(low_bits(&json!("0x")), 0);
        assert_eq!(low_bits(&json!("0x10000000000000008")), 8, "low bits of a large hex");
        assert_eq!((low_bits(&json!(true)), low_bits(&json!(false))), (1, 0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // parity: Permission.constructor:from-object, Permission.constructor:from-values, Permission.constructor:string-input
    #[test]
    fn builds_from_objects_numbers_and_strings() {
        let p = Permission::from_json(&json!({ "allow": "2048", "deny": "8192" }));
        assert_eq!((p.allow.bits(), p.deny.bits()), (2048, 8192));
        let p = Permission::from_json(&json!(1024));
        assert_eq!((p.allow.bits(), p.deny.bits()), (1024, 0));
        let p = Permission::from_json(&json!("1155597391626430"));
        assert_eq!(p.allow, Permissions::ALL_GUILD);
        assert_eq!(
            Permission::new(Permissions::ADMINISTRATOR, Permissions::empty()).allow,
            Permissions::ADMINISTRATOR
        );
    }

    // parity: Permission.update:deny-default, PermissionOverwrite.update:delegates
    #[test]
    fn deny_defaults_to_zero() {
        let mut p = Permission::from_json(&json!({ "allow": "1", "deny": "4" }));
        p.update(&json!({ "allow": "2" }));
        assert_eq!((p.allow.bits(), p.deny.bits()), (2, 0));
        p.update(&json!({ "allow": 8, "deny": null }));
        assert_eq!((p.allow.bits(), p.deny.bits()), (8, 0));
        p.update(&json!({ "allow": 8, "deny": "0" }));
        assert_eq!(p.deny.bits(), 0);
    }

    // parity: Permission.get:json:allowed-true, Permission.get:json:denied-false, Permission.get:json:unset-absent, Permission.get:json:skip-aggregates, Permission.get:json:cached
    #[test]
    fn json_maps_names_to_booleans() {
        let mut p = Permission::new(
            Permissions::SEND_MESSAGES | Permissions::VIEW_CHANNEL,
            Permissions::MANAGE_MESSAGES | Permissions::SEND_MESSAGES,
        );
        let j = p.json();
        assert_eq!(j.get("sendMessages"), Some(&true));
        assert_eq!(j.get("viewChannel"), Some(&true));
        assert_eq!(j.get("manageMessages"), Some(&false));
        assert_eq!(j.get("kickMembers"), None);
        assert!(j.keys().all(|k| !k.starts_with("all")));
        // Eris has two names for this bit, and lists both.
        assert_eq!(j.get("readMessages"), Some(&true));
        assert_eq!(j.len(), 4);
        // Eris caches the first result; the port recomputes from the current bits.
        p.allow = Permissions::KICK_MEMBERS;
        assert_eq!(p.json().get("kickMembers"), Some(&true));
        assert_eq!(p.json().get("sendMessages"), Some(&false));
    }

    // parity: Permission.has:by-name, Permission.has:by-mask, Permission.has:unknown-name
    #[test]
    fn has_names_and_masks() {
        let p = Permission::new(
            Permissions::SEND_MESSAGES | Permissions::VIEW_CHANNEL,
            Permissions::empty(),
        );
        assert!(p.has("sendMessages"));
        assert!(!p.has("manageMessages"));
        assert!(!p.has("notAPermission"));
        assert!(p.has(Permissions::SEND_MESSAGES | Permissions::VIEW_CHANNEL));
        assert!(!p.has(Permissions::SEND_MESSAGES | Permissions::KICK_MEMBERS));
        assert!(p.has(Permissions::empty()));
    }

    // parity: Permission.toString:format, Permission.toJSON:props, Base.toJSON:bigint-to-string
    #[test]
    fn string_and_json_forms() {
        let p = Permission::new(Permissions::from_bits_retain(2048), Permissions::from_bits_retain(8192));
        assert_eq!(p.to_string(), "[Permission +2048 -8192]");
        assert_eq!(p.to_json(), json!({ "allow": "2048", "deny": "8192" }));
    }
}
