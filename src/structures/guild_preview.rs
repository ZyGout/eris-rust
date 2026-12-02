//! `GuildPreview`: the public preview of a discoverable guild.

use serde_json::Value;

use crate::client::Client;
use crate::constants::GuildFeature;
use crate::error::Result;
use crate::id::GuildId;
use crate::rest::endpoints;
use crate::types::guild::{Emoji, Sticker};
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

structure! {
    /// The public preview of a discoverable guild (Eris's `GuildPreview`).
    pub struct GuildPreview {
        /// The id.
        pub id: GuildId,
        /// Name.
        pub name: Option<String>,
        /// Icon hash.
        pub icon: Option<String>,
        /// Description.
        pub description: Option<String>,
        /// Invite splash hash.
        pub splash: Option<String>,
        /// Discovery splash hash.
        pub discovery_splash: Option<String>,
        /// Features.
        pub features: Vec<GuildFeature>,
        /// Approximate number of members.
        pub approximate_member_count: Option<u64>,
        /// Approximate number of online members.
        pub approximate_presence_count: Option<u64>,
        /// Custom emojis.
        pub emojis: Vec<Emoji>,
        /// Custom stickers.
        pub stickers: Vec<Sticker>,
        /// Home header hash (`None` when absent or null).
        pub home_header: Option<String>,
    }
    client;
}

display_id!(GuildPreview);

impl GuildPreview {
    /// A preview from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self {
            id: json::id(data, "id").unwrap_or_default(),
            name: json::string(data, "name"),
            icon: json::string(data, "icon"),
            description: json::string(data, "description"),
            splash: json::string(data, "splash"),
            discovery_splash: json::string(data, "discovery_splash"),
            features: data
                .get("features")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(GuildFeature::from)
                .collect(),
            approximate_member_count: json::uint(data, "approximate_member_count"),
            approximate_presence_count: json::uint(data, "approximate_presence_count"),
            emojis: json::typed(data, "emojis").unwrap_or_default(),
            stickers: json::typed(data, "stickers").unwrap_or_default(),
            home_header: json::string(data, "home_header"),
            client: client.handle(),
        }
    }

    fn image(&self, path: Option<String>, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        let Some(path) = path else { return Ok(None) };
        Ok(Some(self.client.require()?.format_image(&path, format, size)))
    }

    /// URL of the icon in the default format and size.
    pub fn icon_url(&self) -> Result<Option<String>> {
        self.dynamic_icon_url(None, None)
    }

    /// URL of the invite splash in the default format and size.
    pub fn splash_url(&self) -> Result<Option<String>> {
        self.dynamic_splash_url(None, None)
    }

    /// URL of the discovery splash in the default format and size.
    pub fn discovery_splash_url(&self) -> Result<Option<String>> {
        self.dynamic_discovery_splash_url(None, None)
    }

    /// URL of the discovery splash with a format and size.
    pub fn dynamic_discovery_splash_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        self.image(
            self.discovery_splash
                .as_ref()
                .map(|s| endpoints::guild_discovery_splash(self.id, s)),
            format,
            size,
        )
    }

    /// URL of the icon with a format and size.
    pub fn dynamic_icon_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        self.image(
            self.icon.as_ref().map(|i| endpoints::guild_icon(self.id, i)),
            format,
            size,
        )
    }

    /// URL of the invite splash with a format and size.
    pub fn dynamic_splash_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        self.image(
            self.splash.as_ref().map(|s| endpoints::guild_splash(self.id, s)),
            format,
            size,
        )
    }
}

impl ToJson for GuildPreview {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .opt("approximateMemberCount", self.approximate_member_count.as_ref())
            .opt("approximatePresenceCount", self.approximate_presence_count.as_ref())
            .put("description", &self.description)
            .put("discoverySplash", &self.discovery_splash)
            .put("emojis", &self.emojis)
            .put("features", &self.features)
            .put("icon", &self.icon)
            .put("name", &self.name)
            .put("splash", &self.splash)
            .build()
    }
}
