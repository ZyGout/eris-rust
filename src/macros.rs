//! Macros that implement the methods of the constant types of [`crate::constants`].
//!
//! The types themselves (enums and `bitflags!` structs) are written out in full so that they
//! appear as plain items; these macros only add the conversions and the serde impls.

/// Methods and serde impls of an enum of numeric Discord values with an `Unknown(u64)` variant.
macro_rules! impl_numeric_enum {
    ($name:ident = $eris:literal { $($variant:ident = $value:literal => $vname:literal,)* } aliases { $($aname:literal => $target:ident,)* }) => {
        impl $name {
            /// Name of the group in Eris's `Constants`.
            pub const ERIS_NAME: &'static str = $eris;

            /// Every known value, in Eris's order.
            pub const VARIANTS: &'static [Self] = &[$(Self::$variant),*];

            /// The numeric value sent by Discord.
            pub const fn value(self) -> u64 {
                match self {
                    $(Self::$variant => $value,)*
                    Self::Unknown(value) => value,
                }
            }

            /// The variant of a numeric value; `Unknown` when this version does not know it.
            pub const fn from_value(value: u64) -> Self {
                match value {
                    $($value => Self::$variant,)*
                    value => Self::Unknown(value),
                }
            }

            /// The Eris name of the value (`None` for `Unknown`).
            pub const fn eris_name(self) -> Option<&'static str> {
                match self {
                    $(Self::$variant => Some($vname),)*
                    Self::Unknown(_) => None,
                }
            }

            /// The value with this Eris name, aliases included.
            pub fn from_eris_name(name: &str) -> Option<Self> {
                match name {
                    $($vname => Some(Self::$variant),)*
                    $($aname => Some(Self::$target),)*
                    _ => None,
                }
            }
        }

        impl From<u64> for $name {
            fn from(value: u64) -> Self {
                Self::from_value(value)
            }
        }

        impl From<$name> for u64 {
            fn from(value: $name) -> u64 {
                value.value()
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_u64(self.value())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                $crate::util::serde::deserialize_u64(deserializer).map(Self::from_value)
            }
        }
    };
}

/// Methods and serde impls of an enum of string Discord values with an `Unknown(String)`
/// variant.
macro_rules! impl_string_enum {
    ($name:ident = $eris:literal { $($variant:ident = $value:literal => $vname:literal,)* }) => {
        impl $name {
            /// Name of the group in Eris's `Constants`.
            pub const ERIS_NAME: &'static str = $eris;

            /// Every known value, in Eris's order.
            pub const VARIANTS: &'static [Self] = &[$(Self::$variant),*];

            /// The string value sent by Discord.
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $value,)*
                    Self::Unknown(value) => value,
                }
            }

            /// The variant of a string value; `Unknown` when this version does not know it.
            pub fn from_value(value: &str) -> Self {
                match value {
                    $($value => Self::$variant,)*
                    other => Self::Unknown(other.to_string()),
                }
            }

            /// The Eris name of the value (`None` for `Unknown`).
            pub fn eris_name(&self) -> Option<&'static str> {
                match self {
                    $(Self::$variant => Some($vname),)*
                    Self::Unknown(_) => None,
                }
            }

            /// The value with this Eris name.
            pub fn from_eris_name(name: &str) -> Option<Self> {
                match name {
                    $($vname => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self::from_value(value)
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self::from_value(&value)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = <std::borrow::Cow<'de, str> as serde::Deserialize>::deserialize(deserializer)?;
                Ok(Self::from_value(&value))
            }
        }
    };
}

/// Eris names, conversions and serde impls of a `bitflags!` type.
macro_rules! impl_flags {
    ($name:ident = $eris:literal, $serde:ident { $($fname:literal => $flag:ident,)* }) => {
        impl $name {
            /// Name of the group in Eris's `Constants`.
            pub const ERIS_NAME: &'static str = $eris;

            /// Every flag with its Eris name, in Eris's order.
            pub const ERIS_NAMES: &'static [(&'static str, Self)] = &[$(($fname, Self::$flag)),*];

            /// The flag (or combination) with this Eris name.
            pub fn from_eris_name(name: &str) -> Option<Self> {
                Self::ERIS_NAMES.iter().find(|(n, _)| *n == name).map(|(_, flag)| *flag)
            }

            /// The Eris names of the single-bit flags set in `self`, in Eris's order.
            pub fn eris_names(self) -> Vec<&'static str> {
                Self::ERIS_NAMES
                    .iter()
                    .filter(|(_, flag)| flag.bits().count_ones() == 1 && self.contains(*flag))
                    .map(|(n, _)| *n)
                    .collect()
            }
        }

        impl From<u64> for $name {
            fn from(bits: u64) -> Self {
                Self::from_bits_retain(bits)
            }
        }

        impl From<$name> for u64 {
            fn from(flags: $name) -> u64 {
                flags.bits()
            }
        }

        impl_flags!(@serde $name $serde);

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                $crate::util::serde::deserialize_u64(deserializer).map(Self::from_bits_retain)
            }
        }
    };
    (@serde $name:ident number) => {
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_u64(self.bits())
            }
        }
    };
    (@serde $name:ident string) => {
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(&self.bits())
            }
        }
    };
}
