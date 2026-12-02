//! `Base`: what every Eris structure shares (snowflake time, string form, debug view).

/// Eris's `Base` class: the snowflake helpers shared by every structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Base;

impl Base {
    /// The Discord epoch (2015-01-01T00:00:00Z) in Unix milliseconds.
    pub const DISCORD_EPOCH: u64 = 1_420_070_400_000;

    /// Milliseconds since the Discord epoch encoded in a snowflake (its top 42 bits),
    /// `Base.getDiscordEpoch`.
    pub const fn get_discord_epoch(id: u64) -> u64 {
        id >> 22
    }

    /// Unix timestamp in milliseconds at which a snowflake was created, `Base.getCreatedAt`.
    pub const fn get_created_at(id: u64) -> u64 {
        Self::get_discord_epoch(id) + Self::DISCORD_EPOCH
    }
}

/// Picks the `Debug` output of a structure field: an absent `Option` is hidden, as Eris's debug
/// view hides `undefined` properties. This is autoref specialization: the `Option` impl applies
/// to `&Option<T>`, the fallback to `&&T`.
#[doc(hidden)]
pub trait DebugOptional {
    fn debug_present(&self) -> bool;
}

impl<T> DebugOptional for &Option<T> {
    fn debug_present(&self) -> bool {
        self.is_some()
    }
}

#[doc(hidden)]
pub trait DebugAlways {
    fn debug_present(&self) -> bool;
}

impl<T> DebugAlways for &&T {
    fn debug_present(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::json::JsonOut;
    use serde_json::json;

    // parity: Base.static:getCreatedAt:discord-epoch, Base.get:createdAt:from-id
    #[test]
    fn created_at_adds_the_discord_epoch() {
        assert_eq!(Base::get_created_at(175928847299117063), 1462015105796);
        assert_eq!(Base::get_created_at(0), Base::DISCORD_EPOCH);
        assert_eq!(crate::id::UserId::new(175928847299117063).created_at(), 1462015105796);
    }

    // parity: Base.static:getDiscordEpoch:shift-22, Base.static:getDiscordEpoch:precision
    #[test]
    fn discord_epoch_is_exact_on_64_bits() {
        assert_eq!(Base::get_discord_epoch(175928847299117063), 41944705796);
        assert_eq!(Base::get_discord_epoch(u64::MAX), u64::MAX >> 22);
        assert_eq!(Base::get_discord_epoch(4194303), 0);
        assert_eq!(Base::get_discord_epoch(4194304), 1);
    }

    // parity: Base.constructor:falsy-id-unset, Base.toJSON:id-and-created-at, Base.toJSON:skip-undefined
    #[test]
    fn json_form_starts_with_id_and_created_at() {
        assert_eq!(
            JsonOut::with_id(175928847299117063)
                .opt::<u8>("absent", None)
                .put("name", "n")
                .build(),
            json!({ "id": "175928847299117063", "createdAt": 1462015105796u64, "name": "n" })
        );
        assert_eq!(JsonOut::with_id(0).put("x", &true).build(), json!({ "x": true }));
    }
}
