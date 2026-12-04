//! Discord structures, built from payloads like Eris's classes.
//!
//! Each structure keeps Eris's properties as public fields (in `snake_case`, `type` becoming
//! `kind`), reads a payload in `new` and a partial payload in `update` exactly as Eris does
//! (a field is changed only when the payload has it), and gives Eris's JSON form with
//! [`ToJson`](crate::util::collection::ToJson). A structure that inherits from another in Eris
//! holds its parent as `base` and dereferences to it, so inherited fields read the same way.
//! Structures built by the client keep a weak handle to it, as Eris's `_client`.

/// Declares a structure: the struct, `Clone`, and a `Debug` that hides absent optional fields
/// and the client handle, as Eris's debug view hides `undefined` and `_private` properties.
macro_rules! structure {
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $( $(#[$fmeta:meta])* pub $field:ident : $ty:ty, )*
        }
        client;
        seen;
    ) => {
        structure!(@client
            $(#[$meta])* $name { $( $(#[$fmeta])* $field: $ty, )* }
            {
                /// Which payload keys the structure has received (see [`Seen`](crate::util::json::Seen)).
                pub(crate) seen: $crate::util::json::Seen,
            }
        );
    };
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $( $(#[$fmeta:meta])* pub $field:ident : $ty:ty, )*
        }
        client;
    ) => {
        structure!(@client $(#[$meta])* $name { $( $(#[$fmeta])* $field: $ty, )* } {});
    };
    (@client
        $(#[$meta:meta])* $name:ident { $( $(#[$fmeta:meta])* $field:ident : $ty:ty, )* }
        { $($extra:tt)* }
    ) => {
        $(#[$meta])*
        #[derive(Clone)]
        pub struct $name {
            $( $(#[$fmeta])* pub $field: $ty, )*
            pub(crate) client: $crate::client::ClientRef,
            $($extra)*
        }

        impl $name {
            /// The client that built this structure, while it exists (Eris's `_client`).
            pub fn client(&self) -> Option<$crate::client::Client> {
                self.client.get()
            }
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                #[allow(unused_imports)]
                use $crate::structures::base::{DebugAlways as _, DebugOptional as _};
                let mut d = f.debug_struct(stringify!($name));
                $( if (&&self.$field).debug_present() { d.field(stringify!($field), &self.$field); } )*
                d.finish_non_exhaustive()
            }
        }
    };
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $( $(#[$fmeta:meta])* pub $field:ident : $ty:ty, )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone)]
        pub struct $name {
            $( $(#[$fmeta])* pub $field: $ty, )*
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                #[allow(unused_imports)]
                use $crate::structures::base::{DebugAlways as _, DebugOptional as _};
                let mut d = f.debug_struct(stringify!($name));
                $( if (&&self.$field).debug_present() { d.field(stringify!($field), &self.$field); } )*
                d.finish()
            }
        }
    };
}

/// `Deref`/`DerefMut` from a structure to the parent it holds as `base` (Eris inheritance).
macro_rules! inherits {
    ($name:ident => $parent:ty) => {
        impl std::ops::Deref for $name {
            type Target = $parent;
            fn deref(&self) -> &$parent {
                &self.base
            }
        }

        impl std::ops::DerefMut for $name {
            fn deref_mut(&mut self) -> &mut $parent {
                &mut self.base
            }
        }
    };
}

/// `[Name id]`, the string form of Eris's `Base.toString`.
macro_rules! display_id {
    ($name:ident) => {
        display_id!($name = stringify!($name));
    };
    ($name:ident = $label:expr) => {
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "[{} {}]", $label, self.id)
            }
        }
    };
}

pub mod application_command;
pub mod auto_moderation_rule;
pub mod base;
pub mod category_channel;
pub mod channel;
pub mod channel_rest;
pub mod dm_channel;
pub mod entitlement;
pub mod extended_user;
pub mod forum_channel;
pub mod group_channel;
pub mod guild;
pub mod guild_audit_log_entry;
pub mod guild_channel;
pub mod guild_commands;
pub mod guild_gateway;
pub mod guild_integration;
pub mod guild_preview;
pub mod guild_rest;
pub mod guild_scheduled_event;
pub mod guild_template;
pub mod guild_textable_channel;
pub mod interaction;
pub mod invite;
pub mod lobby;
pub mod lobby_member;
pub mod media_channel;
pub mod member;
pub mod message;
pub mod news_channel;
pub mod news_thread_channel;
pub mod permission;
pub mod permission_overwrite;
pub mod private_thread_channel;
pub mod public_thread_channel;
pub mod rest_methods;
pub mod role;
pub mod sku;
pub mod soundboard_sound;
pub mod stage_channel;
pub mod stage_instance;
pub mod subscription;
pub mod text_channel;
pub mod thread_channel;
pub mod thread_member;
pub mod unavailable_guild;
pub mod user;
pub mod voice_channel;
pub mod voice_state;

#[cfg(test)]
mod channel_tests;

#[cfg(test)]
mod guild_parts_tests;
#[cfg(test)]
mod guild_tests;
#[cfg(test)]
mod invite_audit_tests;
#[cfg(test)]
mod member_tests;
#[cfg(test)]
mod message_tests;
