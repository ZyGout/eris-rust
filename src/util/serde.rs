//! Serde helpers for Discord payloads.

use std::fmt;

use serde::Deserializer;
use serde::de::{self, Visitor};

struct U64Visitor;

impl Visitor<'_> for U64Visitor {
    type Value = u64;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a non-negative integer, as a number or a string")
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<u64, E> {
        Ok(v)
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<u64, E> {
        u64::try_from(v).map_err(|_| E::invalid_value(de::Unexpected::Signed(v), &self))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<u64, E> {
        // `u64::MAX as f64` rounds up to 2^64, which does not fit: strictly below it.
        if v >= 0.0 && v.fract() == 0.0 && v < u64::MAX as f64 {
            Ok(v as u64)
        } else {
            Err(E::invalid_value(de::Unexpected::Float(v), &self))
        }
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<u64, E> {
        v.trim()
            .parse()
            .map_err(|_| E::invalid_value(de::Unexpected::Str(v), &self))
    }
}

/// Reads a non-negative integer sent as a JSON number or as a decimal string.
pub fn deserialize_u64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    deserializer.deserialize_any(U64Visitor)
}

/// Reads a field whose `null` means the default value (an empty string for a `String`); use with
/// `#[serde(default)]` so an absent key gives the default too.
pub fn null_as_default<'de, T, D>(deserializer: D) -> Result<T, D::Error>
where
    T: serde::Deserialize<'de> + Default,
    D: Deserializer<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer).map(Option::unwrap_or_default)
}

/// Reads a field that can be absent (`None`), `null` (`Some(None)`) or set (`Some(Some(_))`);
/// use with `#[serde(default)]`.
pub fn double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: Deserializer<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(v: serde_json::Value) -> Result<u64, serde_json::Error> {
        deserialize_u64(v)
    }

    #[test]
    fn reads_numbers_and_strings() {
        assert_eq!(read(json!(42)).unwrap(), 42);
        assert_eq!(read(json!("1155597391626430")).unwrap(), 1_155_597_391_626_430);
        assert_eq!(read(json!(" 7 ")).unwrap(), 7);
        assert_eq!(read(json!(3.0)).unwrap(), 3);
        assert_eq!(read(json!(u64::MAX.to_string())).unwrap(), u64::MAX);
    }

    #[test]
    fn rejects_negative_fractional_and_other_values() {
        assert!(read(json!(-1)).is_err());
        assert!(read(json!(1.5)).is_err());
        assert!(read(json!("abc")).is_err());
        assert!(read(json!(null)).is_err());
        assert!(read(json!([1])).is_err());
        // 2^64 as a number does not fit: refused, not saturated to every bit.
        let two_64: serde_json::Value = serde_json::from_str("18446744073709551616").unwrap();
        assert!(read(two_64).is_err());
    }
}
