//! `User`: a Discord user.

use serde_json::Value;

use crate::client::Client;
use crate::constants::UserFlags;
use crate::error::Result;
use crate::id::UserId;
use crate::rest::endpoints;
use crate::structures::base::Base;
use crate::types::user::{AvatarDecorationData, PrimaryGuild, UserCollectibles};
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A Discord user (Eris's `User`).
    pub struct User {
        /// The id.
        pub id: UserId,
        /// Whether the user is a bot.
        pub bot: bool,
        /// Whether the user is an official Discord system user.
        pub system: bool,
        /// Avatar hash.
        pub avatar: Option<String>,
        /// Username.
        pub username: String,
        /// Display name.
        pub global_name: Option<String>,
        /// Discriminator (`"0"` for users without one).
        pub discriminator: String,
        /// Public flags.
        pub public_flags: Option<UserFlags>,
        /// Banner hash.
        pub banner: Option<String>,
        /// Banner color, as an integer.
        pub accent_color: Option<u64>,
        /// Avatar decoration.
        pub avatar_decoration_data: Option<AvatarDecorationData>,
        /// Collectibles.
        pub collectibles: Option<UserCollectibles>,
        /// The guild tag the user shows (`None` when Discord sends `null`).
        pub primary_guild: Option<PrimaryGuild>,
    }
    client;
    seen;
}

/// The bits of [`User`]'s received keys (`ExtendedUser` uses 10 and up).
pub(crate) mod seen {
    pub const AVATAR: u8 = 0;
    pub const USERNAME: u8 = 1;
    pub const GLOBAL_NAME: u8 = 2;
    pub const DISCRIMINATOR: u8 = 3;
    pub const PUBLIC_FLAGS: u8 = 4;
    pub const BANNER: u8 = 5;
    pub const ACCENT_COLOR: u8 = 6;
    pub const AVATAR_DECORATION_DATA: u8 = 7;
    pub const COLLECTIBLES: u8 = 8;
    pub const PRIMARY_GUILD: u8 = 9;
}

display_id!(User);

impl User {
    /// A user from a payload. The client is kept as a weak handle for the URL getters.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self::with_handle(data, client.handle())
    }

    pub(crate) fn with_handle(data: &Value, client: crate::client::ClientRef) -> Self {
        let mut user = Self {
            id: json::id(data, "id").unwrap_or_default(),
            bot: json::truthy(data, "bot").unwrap_or(false),
            system: json::truthy(data, "system").unwrap_or(false),
            avatar: None,
            username: String::new(),
            global_name: None,
            discriminator: String::new(),
            public_flags: None,
            banner: None,
            accent_color: None,
            avatar_decoration_data: None,
            collectibles: None,
            primary_guild: None,
            client,
            seen: json::Seen::default(),
        };
        user.update(data);
        user
    }

    /// Applies a partial payload: each field changes only when the payload has it.
    pub fn update(&mut self, data: &Value) {
        for (bit, key) in [
            (seen::AVATAR, "avatar"),
            (seen::USERNAME, "username"),
            (seen::GLOBAL_NAME, "global_name"),
            (seen::DISCRIMINATOR, "discriminator"),
            (seen::PUBLIC_FLAGS, "public_flags"),
            (seen::BANNER, "banner"),
            (seen::ACCENT_COLOR, "accent_color"),
            (seen::AVATAR_DECORATION_DATA, "avatar_decoration_data"),
            (seen::COLLECTIBLES, "collectibles"),
            (seen::PRIMARY_GUILD, "primary_guild"),
        ] {
            self.seen.note(bit, data, key);
        }
        if json::has(data, "avatar") {
            self.avatar = json::string(data, "avatar");
        }
        if let Some(name) = json::string(data, "username") {
            self.username = name;
        }
        if json::has(data, "global_name") {
            self.global_name = json::string(data, "global_name");
        }
        if let Some(d) = json::string(data, "discriminator") {
            self.discriminator = d;
        }
        if json::has(data, "public_flags") {
            self.public_flags = json::uint(data, "public_flags").map(UserFlags::from_bits_retain);
        }
        if json::has(data, "banner") {
            self.banner = json::string(data, "banner");
        }
        if json::has(data, "accent_color") {
            self.accent_color = json::uint(data, "accent_color");
        }
        if json::has(data, "avatar_decoration_data") {
            self.avatar_decoration_data = json::typed(data, "avatar_decoration_data");
        }
        if json::has(data, "collectibles") {
            self.collectibles = json::typed(data, "collectibles");
        }
        if json::has(data, "primary_guild") {
            self.primary_guild = json::non_null(data, "primary_guild").map(PrimaryGuild::from_payload);
        }
    }

    pub(crate) fn require_client(&self) -> Result<Client> {
        self.client.require()
    }

    /// URL of the animated nameplate (WEBM), `None` without a nameplate.
    pub fn animated_nameplate_url(&self) -> Option<String> {
        let plate = self.collectibles.as_ref()?.nameplate.as_ref()?;
        Some(format!(
            "{}{}",
            endpoints::CDN_URL,
            endpoints::user_nameplate(&plate.asset, "asset.webm")
        ))
    }

    /// URL of the avatar decoration (PNG, default size), `None` without decoration.
    pub fn avatar_decoration_url(&self) -> Result<Option<String>> {
        let Some(decoration) = &self.avatar_decoration_data else {
            return Ok(None);
        };
        Ok(Some(self.require_client()?.format_image(
            &endpoints::user_avatar_decoration(&decoration.asset),
            Some("png"),
            None,
        )))
    }

    /// URL of the avatar in the default format and size (`gif` for animated avatars), or the
    /// default avatar URL.
    pub fn avatar_url(&self) -> Result<String> {
        let client = self.require_client()?;
        Ok(match &self.avatar {
            Some(avatar) => client.format_image(&endpoints::user_avatar(self.id, avatar), None, None),
            None => self.default_avatar_url(),
        })
    }

    /// URL of the banner in the default format and size, `None` without banner.
    pub fn banner_url(&self) -> Result<Option<String>> {
        let Some(banner) = &self.banner else { return Ok(None) };
        Ok(Some(self.require_client()?.format_image(
            &endpoints::banner(self.id, banner),
            None,
            None,
        )))
    }

    /// Index of the default avatar: `(id >> 22) % 6` for users without discriminator, else
    /// `discriminator % 5`.
    pub fn default_avatar(&self) -> u64 {
        if self.discriminator == "0" {
            Base::get_discord_epoch(self.id.get()) % 6
        } else {
            self.discriminator.parse::<u64>().unwrap_or(0) % 5
        }
    }

    /// URL of the default avatar (always PNG, no size).
    pub fn default_avatar_url(&self) -> String {
        format!(
            "{}{}.png",
            endpoints::CDN_URL,
            endpoints::default_user_avatar(self.default_avatar())
        )
    }

    /// URL of the guild tag badge (PNG, default size), `None` without badge.
    pub fn guild_tag_badge_url(&self) -> Result<Option<String>> {
        self.dynamic_guild_tag_badge_url(Some("png"), None)
    }

    /// The mention, `<@id>`.
    pub fn mention(&self) -> String {
        format!("<@{}>", self.id)
    }

    /// URL of the avatar forced to JPG (never GIF), or the default avatar URL.
    pub fn static_avatar_url(&self) -> Result<String> {
        let client = self.require_client()?;
        Ok(match &self.avatar {
            Some(avatar) => client.format_image(&endpoints::user_avatar(self.id, avatar), Some("jpg"), None),
            None => self.default_avatar_url(),
        })
    }

    /// URL of the static nameplate (PNG), `None` without a nameplate.
    pub fn static_nameplate_url(&self) -> Option<String> {
        let plate = self.collectibles.as_ref()?.nameplate.as_ref()?;
        Some(format!(
            "{}{}",
            endpoints::CDN_URL,
            endpoints::user_nameplate(&plate.asset, "static.png")
        ))
    }

    /// URL of the avatar with a format and size, or the default avatar URL (format and size
    /// ignored) without avatar.
    pub fn dynamic_avatar_url(&self, format: Option<&str>, size: Option<u64>) -> Result<String> {
        let Some(avatar) = &self.avatar else {
            return Ok(self.default_avatar_url());
        };
        Ok(self
            .require_client()?
            .format_image(&endpoints::user_avatar(self.id, avatar), format, size))
    }

    /// URL of the banner with a format and size, `None` without banner.
    pub fn dynamic_banner_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        let Some(banner) = &self.banner else { return Ok(None) };
        Ok(Some(self.require_client()?.format_image(
            &endpoints::banner(self.id, banner),
            format,
            size,
        )))
    }

    /// URL of the guild tag badge with a format and size, `None` without primary guild, badge
    /// or guild.
    pub fn dynamic_guild_tag_badge_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        let Some(pg) = &self.primary_guild else { return Ok(None) };
        let (Some(badge), Some(guild)) = (&pg.badge, pg.identity_guild_id) else {
            return Ok(None);
        };
        Ok(Some(self.require_client()?.format_image(
            &endpoints::guild_tag_badge(guild, badge),
            format,
            size,
        )))
    }

    /// Eris assigns each property only when a payload has its key (keeping a `null`), so a key
    /// is written once received, `null` included, and left out before.
    pub(crate) fn json_fields(&self, out: &mut JsonOut) {
        let s = self.seen;
        out.seen("accentColor", self.accent_color.as_ref(), s.has(seen::ACCENT_COLOR))
            .seen("avatar", self.avatar.as_ref(), s.has(seen::AVATAR))
            .seen(
                "avatarDecorationData",
                self.avatar_decoration_data.as_ref(),
                s.has(seen::AVATAR_DECORATION_DATA),
            )
            .seen("banner", self.banner.as_ref(), s.has(seen::BANNER))
            .put("bot", &self.bot)
            .seen("collectibles", self.collectibles.as_ref(), s.has(seen::COLLECTIBLES))
            .seen(
                "discriminator",
                s.has(seen::DISCRIMINATOR).then_some(&self.discriminator),
                false,
            )
            .seen("globalName", self.global_name.as_ref(), s.has(seen::GLOBAL_NAME))
            .seen("primaryGuild", self.primary_guild.as_ref(), s.has(seen::PRIMARY_GUILD))
            .seen("publicFlags", self.public_flags.as_ref(), s.has(seen::PUBLIC_FLAGS))
            .put("system", &self.system)
            .seen("username", s.has(seen::USERNAME).then_some(&self.username), false);
    }
}

impl ToJson for User {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.json_fields(&mut out);
        out.build()
    }
}

impl Cached for User {
    type Key = UserId;
    const NAME: &'static str = "User";
    fn key(&self) -> UserId {
        self.id
    }
}

impl FromPayload for User {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<UserId> {
        json::id(data, "id")
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, _: &Client) {
        self.update(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ClientOptions;
    use crate::error::Error;
    use crate::test_util::client;
    use serde_json::json;

    fn full() -> Value {
        json!({
            "id": "80351110224678912",
            "username": "Nelly",
            "global_name": "Nelly G",
            "discriminator": "1337",
            "avatar": "8342729096ea3675442027381ff50dfe",
            "bot": false,
            "system": true,
            "public_flags": 131072,
            "banner": "06c16474723fe537c283b8efa61a30c8",
            "accent_color": 16711680,
            "avatar_decoration_data": { "asset": "a_fed43ab12698df65902ba06727e20c0e", "sku_id": "1144058844004233369", "expires_at": null },
            "collectibles": { "nameplate": { "asset": "nameplates/spell/", "label": "Spell", "palette": "violet", "sku_id": "2247558840304243311" } },
            "primary_guild": { "identity_guild_id": "1234647491267808778", "identity_enabled": true, "tag": "DISC", "badge": "7d1734ae5a615e82bc7a4033b98fade8" },
            "a_field_from_the_future": { "nested": [1, 2, 3] }
        })
    }

    // parity: User.constructor:bot-system-bool, User.update:avatar-partial, User.update:username-partial, User.update:global-name-partial, User.update:discriminator-partial, User.update:public-flags-partial, User.update:banner-partial, User.update:accent-color-partial, User.update:decoration-partial, User.update:collectibles-partial, User.update:primary-guild
    #[test]
    fn reads_every_field_and_updates_only_present_ones() {
        let c = client();
        let mut u = User::new(&full(), &c);
        assert_eq!(u.id, UserId::new(80351110224678912));
        assert!(!u.bot && u.system);
        assert_eq!(u.username, "Nelly");
        assert_eq!(u.global_name.as_deref(), Some("Nelly G"));
        assert_eq!(u.discriminator, "1337");
        assert_eq!(u.avatar.as_deref(), Some("8342729096ea3675442027381ff50dfe"));
        assert_eq!(u.public_flags.map(|f| f.bits()), Some(131072));
        assert_eq!(u.banner.as_deref(), Some("06c16474723fe537c283b8efa61a30c8"));
        assert_eq!(u.accent_color, Some(16711680));
        let deco = u.avatar_decoration_data.clone().unwrap();
        assert_eq!(deco.asset, "a_fed43ab12698df65902ba06727e20c0e");
        assert_eq!(deco.sku_id.map(|s| s.get()), Some(1144058844004233369));
        let plate = u.collectibles.clone().unwrap().nameplate.unwrap();
        assert_eq!(
            (plate.asset.as_str(), plate.label.as_str(), plate.palette.as_str()),
            ("nameplates/spell/", "Spell", "violet")
        );
        let pg = u.primary_guild.clone().unwrap();
        assert_eq!(pg.badge.as_deref(), Some("7d1734ae5a615e82bc7a4033b98fade8"));
        assert_eq!(pg.identity_enabled, Some(true));
        assert_eq!(pg.identity_guild_id.map(|g| g.get()), Some(1234647491267808778));
        assert_eq!(pg.tag.as_deref(), Some("DISC"));

        let bare = User::new(&json!({ "id": "1", "username": "x", "discriminator": "0" }), &c);
        assert!(!bare.bot && !bare.system);

        // An update without a field keeps it; null clears the nullable ones.
        u.update(&json!({ "username": "Nelly2" }));
        assert_eq!(u.username, "Nelly2");
        assert_eq!(u.avatar.as_deref(), Some("8342729096ea3675442027381ff50dfe"));
        assert_eq!(u.discriminator, "1337");
        u.update(&json!({
            "avatar": null, "global_name": null, "banner": null, "accent_color": null,
            "avatar_decoration_data": null, "collectibles": null, "primary_guild": null, "public_flags": 0,
            "discriminator": "0"
        }));
        assert_eq!(u.avatar, None);
        assert_eq!(u.global_name, None);
        assert_eq!(u.banner, None);
        assert_eq!(u.accent_color, None);
        assert_eq!(u.avatar_decoration_data, None);
        assert_eq!(u.collectibles, None);
        assert_eq!(u.primary_guild, None);
        assert_eq!(u.public_flags, Some(UserFlags::empty()));
        assert_eq!(u.discriminator, "0");
    }

    // parity: User.constructor:missing-client
    #[test]
    fn url_getters_need_the_client() {
        let c = client();
        let u = User::new(&full(), &c);
        drop(c);
        assert!(matches!(u.avatar_url(), Err(Error::ClientDropped)));
        assert!(matches!(u.static_avatar_url(), Err(Error::ClientDropped)));
        assert!(matches!(u.banner_url(), Err(Error::ClientDropped)));
        assert!(matches!(u.avatar_decoration_url(), Err(Error::ClientDropped)));
        assert!(matches!(u.guild_tag_badge_url(), Err(Error::ClientDropped)));
        // Getters that do not need the client still work.
        assert!(u.default_avatar_url().ends_with(".png"));
        assert!(u.static_nameplate_url().is_some());
        let no_avatar = User::with_handle(&json!({ "id": "1", "discriminator": "0" }), Default::default());
        assert!(matches!(no_avatar.avatar_url(), Err(Error::ClientDropped)));
        assert!(
            no_avatar
                .dynamic_avatar_url(Some("png"), None)
                .unwrap()
                .ends_with(".png")
        );
    }

    // parity: User.get:animatedNameplateURL:null-without-nameplate, User.get:animatedNameplateURL:url, User.get:staticNameplateURL:null-without-nameplate, User.get:staticNameplateURL:url
    #[test]
    fn nameplate_urls() {
        let c = client();
        let u = User::new(&full(), &c);
        assert_eq!(
            u.animated_nameplate_url().unwrap(),
            "https://cdn.discordapp.com/assets/collectibles/nameplates/spell/asset.webm"
        );
        assert_eq!(
            u.static_nameplate_url().unwrap(),
            "https://cdn.discordapp.com/assets/collectibles/nameplates/spell/static.png"
        );
        let bare = User::new(&json!({ "id": "1", "collectibles": {} }), &c);
        assert_eq!(bare.animated_nameplate_url(), None);
        assert_eq!(bare.static_nameplate_url(), None);
    }

    // parity: User.get:avatarDecorationURL:null-without-decoration, User.get:avatarDecorationURL:url, User.get:avatarURL:custom-avatar, User.get:avatarURL:default-avatar, User.get:bannerURL:null-without-banner, User.get:bannerURL:url, User.get:staticAvatarURL:jpg, User.get:staticAvatarURL:default-avatar
    #[test]
    fn avatar_banner_and_decoration_urls() {
        let c = client();
        let u = User::new(&full(), &c);
        assert_eq!(
            u.avatar_url().unwrap(),
            "https://cdn.discordapp.com/avatars/80351110224678912/8342729096ea3675442027381ff50dfe.jpg?size=128"
        );
        assert_eq!(
            u.avatar_decoration_url().unwrap().unwrap(),
            "https://cdn.discordapp.com/avatar-decoration-presets/a_fed43ab12698df65902ba06727e20c0e.png?size=128"
        );
        assert_eq!(
            u.banner_url().unwrap().unwrap(),
            "https://cdn.discordapp.com/banners/80351110224678912/06c16474723fe537c283b8efa61a30c8.jpg?size=128"
        );
        let animated = User::new(
            &json!({ "id": "80351110224678912", "avatar": "a_1234", "discriminator": "0" }),
            &c,
        );
        assert_eq!(
            animated.avatar_url().unwrap(),
            "https://cdn.discordapp.com/avatars/80351110224678912/a_1234.gif?size=128"
        );
        assert_eq!(
            animated.static_avatar_url().unwrap(),
            "https://cdn.discordapp.com/avatars/80351110224678912/a_1234.jpg?size=128"
        );
        assert_eq!(animated.banner_url().unwrap(), None);
        assert_eq!(animated.avatar_decoration_url().unwrap(), None);
        let none = User::new(&json!({ "id": "80351110224678912", "discriminator": "0" }), &c);
        assert_eq!(none.avatar_url().unwrap(), none.default_avatar_url());
        assert_eq!(none.static_avatar_url().unwrap(), none.default_avatar_url());
        let png = Client::new(
            "t",
            ClientOptions {
                default_image_format: "png".into(),
                default_image_size: 512,
                ..Default::default()
            },
        )
        .unwrap();
        let u2 = User::new(&full(), &png);
        assert!(u2.avatar_url().unwrap().ends_with(".png?size=512"));
    }

    // parity: User.get:defaultAvatar:new-username, User.get:defaultAvatar:legacy, User.get:defaultAvatarURL:url
    #[test]
    fn default_avatar() {
        let c = client();
        let new_name = User::new(&json!({ "id": "80351110224678912", "discriminator": "0" }), &c);
        assert_eq!(new_name.default_avatar(), (80351110224678912u64 >> 22) % 6);
        let legacy = User::new(&json!({ "id": "80351110224678912", "discriminator": "1337" }), &c);
        assert_eq!(legacy.default_avatar(), 1337 % 5);
        assert_eq!(
            legacy.default_avatar_url(),
            "https://cdn.discordapp.com/embed/avatars/2.png"
        );
    }

    // parity: User.get:guildTagBadgeURL:null-without-badge, User.get:guildTagBadgeURL:url, User.dynamicGuildTagBadgeURL:null-without-badge, User.dynamicGuildTagBadgeURL:formatted
    #[test]
    fn guild_tag_badge_urls() {
        let c = client();
        let u = User::new(&full(), &c);
        assert_eq!(
            u.guild_tag_badge_url().unwrap().unwrap(),
            "https://cdn.discordapp.com/guild-tag-badges/1234647491267808778/7d1734ae5a615e82bc7a4033b98fade8.png?size=128"
        );
        assert_eq!(
            u.dynamic_guild_tag_badge_url(Some("webp"), Some(64)).unwrap().unwrap(),
            "https://cdn.discordapp.com/guild-tag-badges/1234647491267808778/7d1734ae5a615e82bc7a4033b98fade8.webp?size=64"
        );
        for pg in [
            json!(null),
            json!({ "badge": "x" }),
            json!({ "identity_guild_id": "1" }),
        ] {
            let u = User::new(&json!({ "id": "1", "primary_guild": pg }), &c);
            assert_eq!(u.guild_tag_badge_url().unwrap(), None);
            assert_eq!(u.dynamic_guild_tag_badge_url(None, None).unwrap(), None);
        }
    }

    // parity: User.get:mention:format
    #[test]
    fn mention() {
        let u = User::new(&json!({ "id": "80351110224678912" }), &client());
        assert_eq!(u.mention(), "<@80351110224678912>");
        assert_eq!(u.to_string(), "[User 80351110224678912]");
    }

    // parity: User.dynamicAvatarURL:default-avatar, User.dynamicAvatarURL:formatted, User.dynamicBannerURL:null-without-banner, User.dynamicBannerURL:formatted
    #[test]
    fn dynamic_urls() {
        let c = client();
        let u = User::new(&full(), &c);
        assert_eq!(
            u.dynamic_avatar_url(Some("webp"), Some(1024)).unwrap(),
            "https://cdn.discordapp.com/avatars/80351110224678912/8342729096ea3675442027381ff50dfe.webp?size=1024"
        );
        // An unknown format or a size that is not a power of two falls back to the defaults.
        assert_eq!(
            u.dynamic_avatar_url(Some("bmp"), Some(100)).unwrap(),
            "https://cdn.discordapp.com/avatars/80351110224678912/8342729096ea3675442027381ff50dfe.jpg?size=128"
        );
        assert_eq!(
            u.dynamic_banner_url(Some("PNG"), Some(16)).unwrap().unwrap(),
            "https://cdn.discordapp.com/banners/80351110224678912/06c16474723fe537c283b8efa61a30c8.PNG?size=16"
        );
        let bare = User::new(&json!({ "id": "1", "discriminator": "3" }), &c);
        assert_eq!(
            bare.dynamic_avatar_url(Some("png"), Some(64)).unwrap(),
            bare.default_avatar_url()
        );
        assert_eq!(bare.dynamic_banner_url(Some("png"), Some(64)).unwrap(), None);
    }

    // parity: User.toJSON:props
    #[test]
    fn json_form() {
        let u = User::new(&full(), &client());
        assert_eq!(
            u.to_json(),
            json!({
                "id": "80351110224678912",
                "createdAt": Base::get_created_at(80351110224678912),
                "accentColor": 16711680,
                "avatar": "8342729096ea3675442027381ff50dfe",
                "avatarDecorationData": { "asset": "a_fed43ab12698df65902ba06727e20c0e", "sku_id": "1144058844004233369", "expires_at": null },
                "banner": "06c16474723fe537c283b8efa61a30c8",
                "bot": false,
                "collectibles": { "nameplate": { "asset": "nameplates/spell/", "label": "Spell", "palette": "violet", "sku_id": "2247558840304243311" } },
                "discriminator": "1337",
                "globalName": "Nelly G",
                "primaryGuild": { "badge": "7d1734ae5a615e82bc7a4033b98fade8", "identityEnabled": true, "identityGuildID": "1234647491267808778", "tag": "DISC" },
                "publicFlags": 131072,
                "system": true,
                "username": "Nelly"
            })
        );
    }

    #[test]
    fn debug_hides_absent_fields_and_the_client() {
        let u = User::new(&json!({ "id": "1", "username": "n", "discriminator": "0" }), &client());
        let s = format!("{u:?}");
        assert!(s.starts_with("User { id: UserId(1)"));
        assert!(!s.contains("avatar") && !s.contains("client") && s.ends_with(", .. }"));
    }
}
