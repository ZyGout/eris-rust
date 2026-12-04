//! Reading raw Discord payloads the way Eris reads them (`data.x !== undefined`, `data.x || 0`)
//! and building the JSON forms of the structures.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::structures::base::Base;

/// Whether the field is present (even `null`).
pub(crate) fn has(data: &Value, key: &str) -> bool {
    data.get(key).is_some()
}

/// The field when present and not `null`.
pub(crate) fn non_null<'a>(data: &'a Value, key: &str) -> Option<&'a Value> {
    data.get(key).filter(|v| !v.is_null())
}

/// A string field (`None` when absent, `null` or not a string).
pub(crate) fn string(data: &Value, key: &str) -> Option<String> {
    data.get(key).and_then(Value::as_str).map(str::to_string)
}

/// A boolean field converted like JavaScript's `!!value` (`None` when absent).
pub(crate) fn truthy(data: &Value, key: &str) -> Option<bool> {
    data.get(key).map(is_truthy)
}

/// JavaScript truthiness of a JSON value.
pub(crate) fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// A non-negative integer field sent as a number or a string.
pub(crate) fn uint(data: &Value, key: &str) -> Option<u64> {
    data.get(key).and_then(value_u64)
}

/// A non-negative integer sent as a number or a string.
pub(crate) fn value_u64(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| *f >= 0.0 && f.fract() == 0.0).map(|f| f as u64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// An id field sent as a string or a number.
pub(crate) fn id<T: From<u64>>(data: &Value, key: &str) -> Option<T> {
    uint(data, key).map(T::from)
}

/// A timestamp field parsed like `Date.parse` (Unix milliseconds; `None` when absent, `null` or
/// unparseable).
pub(crate) fn timestamp(data: &Value, key: &str) -> Option<u64> {
    data.get(key)
        .and_then(Value::as_str)
        .and_then(crate::util::time::parse_iso8601)
        .and_then(|ms| u64::try_from(ms).ok())
}

/// A field read through serde, leniently: `None` when absent, `null` or not of the expected
/// shape.
pub(crate) fn typed<T: DeserializeOwned>(data: &Value, key: &str) -> Option<T> {
    data.get(key)
        .filter(|v| !v.is_null())
        .and_then(|v| T::deserialize(v).ok())
}

/// Which keys of its payloads a structure has received, one bit per property (numbered by the
/// structure). Eris assigns many properties only when the payload has the key
/// (`if (data.x !== undefined) this.x = data.x`), keeping a `null`; `toJSON` then writes the
/// property, `null` included, once it was received, and leaves it out before. An `Option` field
/// cannot tell a received `null` from a key never received: this can.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Seen(u64);

impl Seen {
    /// Records the key of `bit` as received when the payload has it (a property, once assigned,
    /// stays defined).
    pub(crate) fn note(&mut self, bit: u8, data: &Value, key: &str) {
        if has(data, key) {
            self.0 |= 1 << bit;
        }
    }

    /// Whether the key of `bit` was received.
    pub(crate) fn has(self, bit: u8) -> bool {
        self.0 & (1 << bit) != 0
    }

    /// Records the received keys of a table of `(JSON name, payload key, constructor only)`,
    /// where an entry's bit is its position. Out of the constructor, the keys Eris reads only
    /// in its constructor are skipped.
    pub(crate) fn note_table(&mut self, data: &Value, table: &[SeenKey], constructing: bool) {
        for (bit, (_, key, constructor_only)) in table.iter().enumerate() {
            if constructing || !constructor_only {
                self.note(bit as u8, data, key);
            }
        }
    }

    /// Whether the property with this JSON name in `table` was received (under any of its
    /// payload keys).
    pub(crate) fn has_json(self, table: &[SeenKey], json: &str) -> bool {
        table
            .iter()
            .enumerate()
            .any(|(bit, (name, _, _))| *name == json && self.has(bit as u8))
    }
}

/// An entry of a [`Seen`] table: the JSON name of the property, the payload key that assigns
/// it, and whether Eris reads it only in the constructor.
pub(crate) type SeenKey = (&'static str, &'static str, bool);

/// The JSON form of a structure, built like Eris's `Base.toJSON`: `id` and `createdAt` first
/// when the id is set, then the listed properties, skipping the absent ones.
pub(crate) struct JsonOut(Map<String, Value>);

impl JsonOut {
    /// Starts with `id` and `createdAt` when `id` is set (non-zero, as Eris skips a falsy id).
    pub(crate) fn with_id(id: u64) -> Self {
        let mut map = Map::new();
        if id != 0 {
            map.insert("id".to_string(), Value::String(id.to_string()));
            map.insert("createdAt".to_string(), Value::from(Base::get_created_at(id)));
        }
        Self(map)
    }

    /// Starts empty (structures without an id).
    pub(crate) fn new() -> Self {
        Self(Map::new())
    }

    /// Adds a property.
    pub(crate) fn put<T: Serialize + ?Sized>(&mut self, key: &str, value: &T) -> &mut Self {
        self.0
            .insert(key.to_string(), serde_json::to_value(value).unwrap_or(Value::Null));
        self
    }

    /// Adds a property already in JSON form.
    pub(crate) fn put_json(&mut self, key: &str, value: Value) -> &mut Self {
        self.0.insert(key.to_string(), value);
        self
    }

    /// Adds a property when present (an absent property is skipped, as `undefined` in Eris).
    pub(crate) fn opt<T: Serialize>(&mut self, key: &str, value: Option<&T>) -> &mut Self {
        if let Some(v) = value {
            self.put(key, v);
        }
        self
    }

    /// Adds a property that exists once received: the value, `null` when it was received as
    /// `null` (`None`), skipped when it was never received.
    pub(crate) fn seen<T: Serialize>(&mut self, key: &str, value: Option<&T>, received: bool) -> &mut Self {
        match value {
            Some(v) => self.put(key, v),
            None if received => self.put_json(key, Value::Null),
            None => self,
        }
    }

    /// Adds a property that always exists in Eris (assigned `null` when the payload lacks it):
    /// the value, or `null`.
    pub(crate) fn or_null<T: Serialize>(&mut self, key: &str, value: Option<&T>) -> &mut Self {
        match value {
            Some(v) => self.put(key, v),
            None => self.put_json(key, Value::Null),
        }
    }

    /// Adds a nullable property: skipped when absent, `null` for `Some(None)`.
    pub(crate) fn nullable<T: Serialize>(&mut self, key: &str, value: &Option<Option<T>>) -> &mut Self {
        match value {
            None => self,
            Some(None) => self.put_json(key, Value::Null),
            Some(Some(v)) => self.put(key, v),
        }
    }

    /// The finished object.
    pub(crate) fn build(&mut self) -> Value {
        Value::Object(std::mem::take(&mut self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_fields_like_eris() {
        let d = json!({ "a": null, "n": "12", "f": 0, "s": "", "t": "2016-04-30T11:18:25.796Z", "b": [1] });
        assert!(has(&d, "a") && !has(&d, "z"));
        assert!(d.get("a").is_some() && non_null(&d, "a").is_none());
        assert_eq!(uint(&d, "n"), Some(12));
        assert_eq!(truthy(&d, "f"), Some(false));
        assert_eq!(truthy(&d, "s"), Some(false));
        assert_eq!(truthy(&d, "b"), Some(true));
        assert_eq!(truthy(&d, "z"), None);
        assert_eq!(timestamp(&d, "t"), Some(1462015105796));
        assert_eq!(timestamp(&d, "s"), None);
        assert_eq!(typed::<Vec<u8>>(&d, "b"), Some(vec![1]));
        assert_eq!(typed::<Vec<u8>>(&d, "n"), None);
    }

    #[test]
    fn builds_json_like_base_to_json() {
        let v = JsonOut::with_id(175928847299117063)
            .put("name", "x")
            .opt::<u8>("missing", None)
            .build();
        assert_eq!(
            v,
            json!({ "id": "175928847299117063", "createdAt": 1462015105796u64, "name": "x" })
        );
        assert_eq!(JsonOut::with_id(0).put("a", &1).build(), json!({ "a": 1 }));
    }
}
