//! `Role`: a guild role.

use indexmap::IndexMap;
use serde_json::Value;

use crate::client::Client;
use crate::constants::RoleFlags;
use crate::error::Result;
use crate::id::{GuildId, RoleId};
use crate::rest::endpoints;
use crate::structures::permission::Permission;
use crate::types::role::{RoleColors, RoleTags};
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild role (Eris's `Role`).
    pub struct Role {
        /// The id (the guild id for `@everyone`).
        pub id: RoleId,
        /// The guild of the role (Eris keeps the guild object).
        pub guild_id: GuildId,
        /// Name.
        pub name: String,
        /// Whether everyone can mention the role.
        pub mentionable: bool,
        /// Whether an integration manages the role.
        pub managed: bool,
        /// Whether members are shown apart in the member list.
        pub hoist: bool,
        /// Color, as an integer.
        pub color: u64,
        /// Gradient colors.
        pub colors: Option<RoleColors>,
        /// Position in the role list.
        pub position: i64,
        /// Permissions of the role (deny is always 0).
        pub permissions: Permission,
        /// Tags (bot, integration, booster, subscription...).
        pub tags: Option<RoleTags>,
        /// Icon hash.
        pub icon: Option<String>,
        /// Unicode emoji icon.
        pub unicode_emoji: Option<String>,
        /// Flags.
        pub flags: Option<RoleFlags>,
    }
    client;
    seen;
}

/// The properties Eris assigns only when a payload has their key (`null` included).
/// A partial role (an invite's role of an uncached guild) leaves the others undefined.
const SEEN: &[json::SeenKey] = &[
    ("icon", "icon", false),
    ("unicodeEmoji", "unicode_emoji", false),
    ("color", "color", false),
    ("hoist", "hoist", false),
    ("managed", "managed", false),
    ("mentionable", "mentionable", false),
    ("name", "name", false),
    ("permissions", "permissions", false),
    ("position", "position", false),
];

display_id!(Role);

impl Role {
    /// The guild, when cached (Eris's `guild` property).
    pub fn guild(&self) -> Option<std::sync::Arc<crate::structures::guild::Guild>> {
        self.client.get()?.guilds().get(&self.guild_id)
    }

    /// A role of a guild from a payload.
    pub fn new(data: &Value, guild_id: GuildId, client: &Client) -> Self {
        let mut role = Self {
            id: json::id(data, "id").unwrap_or_default(),
            guild_id,
            name: String::new(),
            mentionable: false,
            managed: false,
            hoist: false,
            color: 0,
            colors: None,
            position: 0,
            permissions: Permission::default(),
            tags: None,
            icon: None,
            unicode_emoji: None,
            flags: None,
            client: client.handle(),
            seen: json::Seen::default(),
        };
        role.update(data);
        role
    }

    /// Applies a partial payload: each field changes only when the payload has it.
    pub fn update(&mut self, data: &Value) {
        self.seen.note_table(data, SEEN, false);
        if let Some(name) = json::string(data, "name") {
            self.name = name;
        }
        let flag = |key: &str| data.get(key).and_then(Value::as_bool);
        if let Some(v) = flag("mentionable") {
            self.mentionable = v;
        }
        if let Some(v) = flag("managed") {
            self.managed = v;
        }
        if let Some(v) = flag("hoist") {
            self.hoist = v;
        }
        if let Some(color) = json::uint(data, "color") {
            self.color = color;
        }
        if let Some(colors) = data.get("colors") {
            self.colors = colors.is_object().then(|| RoleColors::from_payload(colors));
        }
        if let Some(position) = data.get("position").and_then(Value::as_i64) {
            self.position = position;
        }
        if let Some(permissions) = data.get("permissions") {
            self.permissions = Permission::from_json(permissions);
        }
        if let Some(tags) = data.get("tags") {
            self.tags = tags.is_object().then(|| RoleTags::from_payload(tags));
        }
        if json::has(data, "icon") {
            self.icon = json::string(data, "icon");
        }
        if json::has(data, "unicode_emoji") {
            self.unicode_emoji = json::string(data, "unicode_emoji");
        }
        if json::has(data, "flags") {
            self.flags = json::uint(data, "flags").map(RoleFlags::from_bits_retain);
        }
    }

    /// URL of the role icon in the default format and size, `None` without icon.
    pub fn icon_url(&self) -> Result<Option<String>> {
        let Some(icon) = &self.icon else { return Ok(None) };
        Ok(Some(self.client.require()?.format_image(
            &endpoints::role_icon(self.id, icon),
            None,
            None,
        )))
    }

    /// The permission map of the role ([`Permission::json`]).
    pub fn json(&self) -> IndexMap<&'static str, bool> {
        self.permissions.json()
    }

    /// The mention, `<@&id>`.
    pub fn mention(&self) -> String {
        format!("<@&{}>", self.id)
    }
}

impl ToJson for Role {
    fn to_json(&self) -> Value {
        let r = |key| self.seen.has_json(SEEN, key);
        let permissions = self.permissions.to_json();
        JsonOut::with_id(self.id.get())
            .seen("color", r("color").then_some(&self.color), false)
            .opt("colors", self.colors.as_ref())
            .seen("hoist", r("hoist").then_some(&self.hoist), false)
            .seen("icon", self.icon.as_ref(), r("icon"))
            .seen("managed", r("managed").then_some(&self.managed), false)
            .seen("mentionable", r("mentionable").then_some(&self.mentionable), false)
            .seen("name", r("name").then_some(&self.name), false)
            .seen("permissions", r("permissions").then_some(&permissions), false)
            .seen("position", r("position").then_some(&self.position), false)
            .opt("tags", self.tags.as_ref())
            .seen(
                "unicodeEmoji",
                self.unicode_emoji.as_ref(),
                self.seen.has_json(SEEN, "unicodeEmoji"),
            )
            .build()
    }
}

impl Cached for Role {
    type Key = RoleId;
    const NAME: &'static str = "Role";
    fn key(&self) -> RoleId {
        self.id
    }
}

impl FromPayload for Role {
    type Ctx<'a> = (&'a Client, GuildId);
    fn key_of(data: &Value) -> Option<RoleId> {
        json::id(data, "id")
    }
    fn build(data: &Value, (client, guild): Self::Ctx<'_>) -> Result<Self> {
        Ok(Self::new(data, guild, client))
    }
    fn apply(&mut self, data: &Value, _: Self::Ctx<'_>) {
        self.update(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::Permissions;
    use crate::test_util::client;
    use serde_json::json;

    fn data() -> Value {
        json!({
            "id": "41771983423143936", "name": "Moderators", "color": 3447003, "hoist": true, "icon": "cf3ced8600b777c9486c37fe82e5e2ab",
            "unicode_emoji": null, "position": 4, "permissions": "8240", "managed": false, "mentionable": true, "flags": 1,
            "colors": { "primary_color": 3447003, "secondary_color": 16711680, "tertiary_color": null },
            "tags": { "bot_id": "155149108183695360", "premium_subscriber": null, "available_for_purchase": null, "guild_connections": null },
            "version": 1712345678
        })
    }

    // parity: Role.constructor:update-on-create, Role.update:name-partial, Role.update:mentionable-partial, Role.update:managed-partial, Role.update:hoist-partial, Role.update:color-partial, Role.update:colors, Role.update:position-partial, Role.update:permissions, Role.update:tags-raw, Role.update:tags-null-true, Role.update:icon-partial, Role.update:unicode-emoji-partial, Role.update:flags-partial
    #[test]
    fn reads_every_field_and_updates_only_present_ones() {
        let c = client();
        let mut r = Role::new(&data(), GuildId::new(41771983423143937), &c);
        assert_eq!(r.id, RoleId::new(41771983423143936));
        assert_eq!(r.guild_id, GuildId::new(41771983423143937));
        assert!(r.guild().is_none(), "the guild is not cached");
        let guild = c
            .guilds()
            .add_raw(&serde_json::json!({ "id": "41771983423143937" }), &c, false)
            .unwrap();
        assert!(r.guild().is_some_and(|g| std::sync::Arc::ptr_eq(&g, &guild)));
        assert_eq!(r.name, "Moderators");
        assert!(r.mentionable && r.hoist && !r.managed);
        assert_eq!(r.color, 3447003);
        assert_eq!(
            r.colors,
            Some(RoleColors {
                primary_color: 3447003,
                secondary_color: Some(16711680),
                tertiary_color: None
            })
        );
        assert_eq!(r.position, 4);
        assert_eq!(r.permissions.allow.bits(), 8240);
        assert_eq!(r.permissions.deny, Permissions::empty());
        let tags = r.tags.clone().unwrap();
        assert_eq!(tags.bot_id.map(|b| b.get()), Some(155149108183695360));
        // Every boolean tag sent as null is true (Eris converts only the first one).
        assert!(tags.premium_subscriber && tags.available_for_purchase && tags.guild_connections);
        assert_eq!(r.icon.as_deref(), Some("cf3ced8600b777c9486c37fe82e5e2ab"));
        assert_eq!(r.unicode_emoji, None);
        assert_eq!(r.flags, Some(RoleFlags::IN_PROMPT));

        r.update(&json!({ "name": "Mods" }));
        assert_eq!(r.name, "Mods");
        assert_eq!(r.color, 3447003);
        assert!(r.hoist);
        assert_eq!(r.permissions.allow.bits(), 8240);
        r.update(&json!({
            "mentionable": false, "managed": true, "hoist": false, "color": 0, "position": 1, "permissions": 8,
            "tags": {}, "icon": null, "unicode_emoji": "🛡", "flags": 0
        }));
        assert!(!r.mentionable && r.managed && !r.hoist);
        assert_eq!((r.color, r.position), (0, 1));
        assert_eq!(r.permissions.allow, Permissions::ADMINISTRATOR);
        assert_eq!(r.tags, Some(RoleTags::default()));
        assert_eq!(r.icon, None);
        assert_eq!(r.unicode_emoji.as_deref(), Some("🛡"));
        assert_eq!(r.flags, Some(RoleFlags::empty()));
    }

    // parity: Role.get:iconURL:null-without-icon, Role.get:iconURL:url, Role.get:mention:format
    #[test]
    fn icon_url_and_mention() {
        let c = client();
        let r = Role::new(&data(), GuildId::new(1), &c);
        assert_eq!(
            r.icon_url().unwrap().unwrap(),
            "https://cdn.discordapp.com/role-icons/41771983423143936/cf3ced8600b777c9486c37fe82e5e2ab.jpg?size=128"
        );
        assert_eq!(r.mention(), "<@&41771983423143936>");
        let plain = Role::new(&json!({ "id": "5", "name": "x" }), GuildId::new(1), &c);
        assert_eq!(plain.icon_url().unwrap(), None);
        assert_eq!(plain.to_string(), "[Role 5]");
    }

    // parity: Role.get:json:delegates
    #[test]
    fn json_is_the_permission_map() {
        let r = Role::new(&data(), GuildId::new(1), &client());
        assert_eq!(r.json(), r.permissions.json());
        assert_eq!(r.json().get("manageMessages"), Some(&true));
    }

    // parity: Role.toJSON:props
    #[test]
    fn json_form() {
        let j = Role::new(&data(), GuildId::new(1), &client()).to_json();
        for key in [
            "id",
            "createdAt",
            "color",
            "colors",
            "hoist",
            "icon",
            "managed",
            "mentionable",
            "name",
            "permissions",
            "position",
            "tags",
        ] {
            assert!(j.get(key).is_some(), "{key}");
        }
        assert_eq!(j["permissions"], json!({ "allow": "8240", "deny": "0" }));
        assert_eq!(
            j["colors"],
            json!({ "primaryColor": 3447003, "secondaryColor": 16711680, "tertiaryColor": null })
        );
        assert_eq!(j["tags"]["bot_id"], "155149108183695360");
    }
}
