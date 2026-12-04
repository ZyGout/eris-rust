//! Snowflake identifiers.
//!
//! Discord ids are 64-bit integers sent as JSON strings. Each kind of id has its own type so
//! that a guild id cannot be passed where a channel id is expected; [`Snowflake`] is the untyped
//! form used where Discord mixes kinds (permission overwrites, audit log targets). Every id type
//! serializes as a string and reads a string or a number.

use std::fmt;
use std::str::FromStr;

use crate::structures::base::Base;

macro_rules! snowflakes {
    ($($(#[$meta:meta])* $name:ident,)*) => {$(
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
        pub struct $name(u64);

        impl $name {
            /// The id with this numeric value.
            pub const fn new(id: u64) -> Self {
                Self(id)
            }

            /// The numeric value.
            pub const fn get(self) -> u64 {
                self.0
            }

            /// Whether the id is 0, the value of an id not set yet.
            pub const fn is_zero(&self) -> bool {
                self.0 == 0
            }

            /// Unix timestamp in milliseconds at which the id was created (`Base.getCreatedAt`).
            pub const fn created_at(self) -> u64 {
                Base::get_created_at(self.0)
            }

            /// The same value as another kind of id.
            pub fn cast<T: From<u64>>(self) -> T {
                T::from(self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl FromStr for $name {
            type Err = std::num::ParseIntError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                s.trim().parse().map(Self)
            }
        }

        impl From<u64> for $name {
            fn from(id: u64) -> Self {
                Self(id)
            }
        }

        impl From<$name> for u64 {
            fn from(id: $name) -> u64 {
                id.0
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(&self.0)
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                crate::util::serde::deserialize_u64(deserializer).map(Self)
            }
        }
    )*};
}

snowflakes! {
    /// An id of any kind.
    Snowflake,
    /// An application id.
    ApplicationId,
    /// An attachment id.
    AttachmentId,
    /// An audit log entry id.
    AuditLogEntryId,
    /// An auto moderation rule id.
    AutoModerationRuleId,
    /// A channel id (threads included).
    ChannelId,
    /// An application command id.
    CommandId,
    /// An emoji id.
    EmojiId,
    /// An entitlement id.
    EntitlementId,
    /// A guild id.
    GuildId,
    /// An integration id.
    IntegrationId,
    /// An interaction id.
    InteractionId,
    /// A lobby id.
    LobbyId,
    /// A message id.
    MessageId,
    /// A role id.
    RoleId,
    /// A guild scheduled event id.
    ScheduledEventId,
    /// A SKU id.
    SkuId,
    /// A soundboard sound id.
    SoundId,
    /// A stage instance id.
    StageInstanceId,
    /// A sticker id.
    StickerId,
    /// A sticker pack id.
    StickerPackId,
    /// A subscription id.
    SubscriptionId,
    /// A team id.
    TeamId,
    /// A user id.
    UserId,
    /// A webhook id.
    WebhookId,
}

macro_rules! into_snowflake {
    ($($name:ident,)*) => {$(
        impl From<$name> for Snowflake {
            fn from(id: $name) -> Snowflake {
                Snowflake(id.0)
            }
        }
    )*};
}

into_snowflake! {
    ApplicationId, AttachmentId, AuditLogEntryId, AutoModerationRuleId, ChannelId, CommandId, EmojiId,
    EntitlementId, GuildId, IntegrationId, InteractionId, LobbyId, MessageId, RoleId, ScheduledEventId,
    SkuId, SoundId, StageInstanceId, StickerId, StickerPackId, SubscriptionId, TeamId, UserId, WebhookId,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn serializes_as_string_and_reads_string_or_number() {
        let id = GuildId::new(81384788765712384);
        assert_eq!(serde_json::to_value(id).unwrap(), json!("81384788765712384"));
        assert_eq!(
            serde_json::from_value::<GuildId>(json!("81384788765712384")).unwrap(),
            id
        );
        assert_eq!(
            serde_json::from_value::<GuildId>(json!(81384788765712384u64)).unwrap(),
            id
        );
        assert!(serde_json::from_value::<GuildId>(json!("not an id")).is_err());
        assert!(serde_json::from_value::<GuildId>(json!(-1)).is_err());
    }

    #[test]
    fn displays_parses_and_converts() {
        let id: UserId = "80351110224678912".parse().unwrap();
        assert_eq!(id.to_string(), "80351110224678912");
        assert_eq!(format!("{id:?}"), "UserId(80351110224678912)");
        assert_eq!(u64::from(id), 80351110224678912);
        assert_eq!(Snowflake::from(id).get(), id.get());
        let channel: ChannelId = id.cast();
        assert_eq!(channel.get(), id.get());
    }

    #[test]
    fn created_at_uses_the_discord_epoch() {
        // 175928847299117063 is the example of Discord's documentation: 2016-04-30T11:18:25.796Z.
        assert_eq!(Snowflake::new(175928847299117063).created_at(), 1462015105796);
    }
}
