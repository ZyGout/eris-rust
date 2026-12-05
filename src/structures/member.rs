//! `Member`: a user in a guild.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::constants::MemberFlags;
use crate::error::{Error, Result};
use crate::id::{GuildId, RoleId, UserId};
use crate::rest::endpoints;
use crate::structures::user::User;
use crate::structures::voice_state::VoiceState;
use crate::types::presence::{Activity, ClientStatus, Status};
use crate::types::user::{AvatarDecorationData, UserCollectibles};
use crate::util::collection::{Cached, Collection, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

/// What a member is built with: the client and, for a member of a guild, the guild id and the
/// guild's voice states (Eris passes the guild object).
#[derive(Clone, Copy)]
pub struct MemberCtx<'a> {
    /// The client.
    pub client: &'a Client,
    /// The guild id and voice states, when the member belongs to a cached guild.
    pub guild: Option<(GuildId, &'a Collection<VoiceState>)>,
}

structure! {
    /// A user in a guild (Eris's `Member`). The user fields (`username`, `bot`...) are read
    /// through [`Member::user`].
    pub struct Member {
        /// The user id.
        pub id: UserId,
        /// The guild (Eris keeps the guild object).
        pub guild_id: Option<GuildId>,
        /// The user as last seen by this member (see [`Member::user`] for the cached one).
        pub user: Option<Arc<User>>,
        /// Nickname in the guild.
        pub nick: Option<String>,
        /// Ids of the member's roles.
        pub roles: Vec<RoleId>,
        /// Presence status.
        pub status: Option<Status>,
        /// When the member joined (Unix milliseconds).
        pub joined_at: Option<u64>,
        /// Status per client, the missing ones `offline`.
        pub client_status: Option<ClientStatus>,
        /// Activities.
        pub activities: Option<Vec<Activity>>,
        /// When the member started boosting (Unix milliseconds).
        pub premium_since: Option<u64>,
        /// Whether the member has not passed the membership screening yet.
        pub pending: Option<bool>,
        /// Guild avatar hash.
        pub avatar: Option<String>,
        /// Guild avatar decoration (Eris's `_avatarDecorationData`).
        pub guild_avatar_decoration_data: Option<AvatarDecorationData>,
        /// Guild banner hash (Eris's `_banner`).
        pub guild_banner: Option<String>,
        /// Guild collectibles (Eris's `_collectibles`).
        pub guild_collectibles: Option<UserCollectibles>,
        /// When the member's timeout ends (Unix milliseconds).
        pub communication_disabled_until: Option<u64>,
        /// Member flags.
        pub flags: Option<MemberFlags>,
    }
    client;
    seen;
}

/// The bits of [`Member`]'s received keys.
mod seen {
    pub const ACTIVITIES: u8 = 0;
    pub const AVATAR: u8 = 1;
    pub const COMMUNICATION_DISABLED_UNTIL: u8 = 2;
    pub const JOINED_AT: u8 = 3;
    pub const PENDING: u8 = 4;
    pub const PREMIUM_SINCE: u8 = 5;
    pub const STATUS: u8 = 6;
}

display_id!(Member);

/// The id and roles of a member: what the permission computations read (Eris's `MemberRoles`,
/// which `permissionsOf` accepts in place of a member). A [`Member`] converts into it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemberRoles {
    /// The member.
    pub id: UserId,
    /// Its roles.
    pub roles: Vec<RoleId>,
}

impl From<&Member> for MemberRoles {
    fn from(member: &Member) -> Self {
        Self {
            id: member.id,
            roles: member.roles.clone(),
        }
    }
}

impl From<&Arc<Member>> for MemberRoles {
    fn from(member: &Arc<Member>) -> Self {
        Self::from(&**member)
    }
}

impl From<&MemberRoles> for MemberRoles {
    fn from(member: &MemberRoles) -> Self {
        member.clone()
    }
}

impl Member {
    /// A member from a payload. With a guild, the user comes from the client's user cache (added
    /// from `data.user` when missing); without a guild, `data.user` is merged into the cache.
    pub fn new(data: &Value, ctx: MemberCtx<'_>) -> Result<Self> {
        let user_data = json::non_null(data, "user");
        let id: UserId = json::id(data, "id")
            .or_else(|| user_data.and_then(|u| json::id(u, "id")))
            .unwrap_or_default();
        let users = ctx.client.users();
        let user = if ctx.guild.is_some() {
            match users.get(&id) {
                Some(u) => Some(u),
                None => match user_data {
                    Some(u) => Some(users.add_raw(u, ctx.client, false)?),
                    None => return Err(Error::Invalid(format!("User associated with Member not found: {id}"))),
                },
            }
        } else {
            match user_data {
                Some(u) => Some(users.update(u, ctx.client)?),
                None => None,
            }
        };
        let mut member = Self {
            id,
            guild_id: ctx.guild.map(|(g, _)| g),
            user,
            nick: None,
            roles: Vec::new(),
            status: None,
            joined_at: None,
            client_status: None,
            activities: None,
            premium_since: None,
            pending: None,
            avatar: None,
            guild_avatar_decoration_data: None,
            guild_banner: None,
            guild_collectibles: None,
            communication_disabled_until: None,
            flags: None,
            client: ctx.client.handle(),
            seen: json::Seen::default(),
        };
        member.update(data, ctx);
        Ok(member)
    }

    /// Applies a partial payload. A voice state payload (with `channel_id`) first updates the
    /// guild's voice states, then its nested `member` object is read as the member payload.
    pub fn update(&mut self, data: &Value, ctx: MemberCtx<'_>) {
        let mut data = data;
        if json::has(data, "channel_id")
            && let Some((_, voice_states)) = ctx.guild
        {
            let truthy = |k: &str| json::truthy(data, k).unwrap_or(false);
            let channel_null = data.get("channel_id").is_some_and(Value::is_null);
            if channel_null && !truthy("mute") && !truthy("deaf") {
                voice_states.remove(&self.id);
            } else if voice_states.has(&self.id)
                || truthy("channel_id")
                || truthy("mute")
                || truthy("deaf")
                || truthy("suppress")
            {
                let mut state = data.clone();
                if let Some(obj) = state.as_object_mut() {
                    obj.insert("id".to_string(), Value::String(self.id.to_string()));
                }
                let _ = voice_states.update(&state, ());
            }
            if let Some(member) = data.get("member") {
                data = member;
            }
        }
        for (bit, key) in [
            (seen::ACTIVITIES, "activities"),
            (seen::AVATAR, "avatar"),
            (seen::COMMUNICATION_DISABLED_UNTIL, "communication_disabled_until"),
            (seen::JOINED_AT, "joined_at"),
            (seen::PENDING, "pending"),
            (seen::PREMIUM_SINCE, "premium_since"),
            (seen::STATUS, "status"),
        ] {
            self.seen.note(bit, data, key);
        }
        if json::has(data, "status") {
            self.status = data.get("status").and_then(Value::as_str).map(Status::from);
        }
        if json::has(data, "joined_at") {
            self.joined_at = json::timestamp(data, "joined_at");
        }
        if let Some(cs) = data.get("client_status") {
            let mut merged = serde_json::json!({ "web": "offline", "desktop": "offline", "mobile": "offline" });
            if let (Some(m), Some(given)) = (merged.as_object_mut(), cs.as_object()) {
                for (k, v) in given {
                    m.insert(k.clone(), v.clone());
                }
            }
            self.client_status = serde_json::from_value(merged).ok();
        }
        if json::has(data, "activities") {
            self.activities = data.get("activities").and_then(Activity::list_lenient);
        }
        if json::has(data, "premium_since") {
            self.premium_since = json::timestamp(data, "premium_since");
        }
        if json::has(data, "nick") {
            self.nick = json::string(data, "nick");
        }
        if let Some(roles) = json::typed::<Vec<RoleId>>(data, "roles") {
            self.roles = roles;
        }
        if json::has(data, "pending") {
            self.pending = data.get("pending").and_then(Value::as_bool);
        }
        if json::has(data, "avatar") {
            self.avatar = json::string(data, "avatar");
        }
        if json::has(data, "avatar_decoration_data") {
            self.guild_avatar_decoration_data = json::typed(data, "avatar_decoration_data");
        }
        if json::has(data, "banner") {
            self.guild_banner = json::string(data, "banner");
        }
        if json::has(data, "collectibles") {
            self.guild_collectibles = json::typed(data, "collectibles");
        }
        if json::has(data, "communication_disabled_until") {
            self.communication_disabled_until = json::timestamp(data, "communication_disabled_until");
        }
        if json::has(data, "flags") {
            self.flags = json::uint(data, "flags").map(MemberFlags::from_bits_retain);
        }
        if let Some(user) = json::non_null(data, "user") {
            // Eris updates the member's own User object, which the user cache shares while it
            // holds that user: the cache entry is updated and the member keeps the result. A user
            // the cache no longer holds (a cache limit) is updated in the member only: a partial
            // user (a presence's `{ id }`) changes nothing then, and the cache is left alone. A
            // member without user gets one (Eris throws).
            let id: Option<UserId> = json::id(user, "id");
            let cached = id.is_some_and(|id| ctx.client.users().has(&id));
            match &self.user {
                Some(own) if !cached => {
                    let mut own = (**own).clone();
                    own.update(user);
                    self.user = Some(Arc::new(own));
                }
                _ => {
                    if let Ok(updated) = ctx.client.users().update(user, ctx.client) {
                        self.user = Some(updated);
                    }
                }
            }
        }
    }

    /// The user of the member: the client's cached user when there is one (Eris shares the same
    /// object), otherwise the one this member last saw.
    pub fn user(&self) -> Option<Arc<User>> {
        self.client
            .get()
            .and_then(|c| c.users().get(&self.id))
            .or_else(|| self.user.clone())
    }

    pub(crate) fn require_client(&self) -> Result<Client> {
        self.client.require()
    }

    /// The user's banner color.
    pub fn accent_color(&self) -> Option<u64> {
        self.user().and_then(|u| u.accent_color)
    }

    /// The guild collectibles, or the user's.
    pub fn collectibles(&self) -> Option<UserCollectibles> {
        self.guild_collectibles
            .clone()
            .or_else(|| self.user().and_then(|u| u.collectibles.clone()))
    }

    /// URL of the animated nameplate of the effective collectibles, `None` without nameplate.
    pub fn animated_nameplate_url(&self) -> Option<String> {
        let plate = self.collectibles()?.nameplate?;
        Some(format!(
            "{}{}",
            endpoints::CDN_URL,
            endpoints::user_nameplate(&plate.asset, "asset.webm")
        ))
    }

    /// URL of the static nameplate of the effective collectibles, `None` without nameplate.
    pub fn static_nameplate_url(&self) -> Option<String> {
        let plate = self.collectibles()?.nameplate?;
        Some(format!(
            "{}{}",
            endpoints::CDN_URL,
            endpoints::user_nameplate(&plate.asset, "static.png")
        ))
    }

    /// The guild avatar decoration, or the user's.
    pub fn avatar_decoration_data(&self) -> Option<AvatarDecorationData> {
        self.guild_avatar_decoration_data
            .clone()
            .or_else(|| self.user().and_then(|u| u.avatar_decoration_data.clone()))
    }

    /// URL of the guild avatar decoration (PNG), or the user's.
    pub fn avatar_decoration_url(&self) -> Result<Option<String>> {
        match &self.guild_avatar_decoration_data {
            Some(d) => Ok(Some(self.require_client()?.format_image(
                &endpoints::user_avatar_decoration(&d.asset),
                Some("png"),
                None,
            ))),
            None => self.user().map_or(Ok(None), |u| u.avatar_decoration_url()),
        }
    }

    /// URL of the guild avatar in the default format and size, or the user's avatar URL.
    pub fn avatar_url(&self) -> Result<String> {
        self.dynamic_avatar_url(None, None)
    }

    /// The guild banner, or the user's.
    pub fn banner(&self) -> Option<String> {
        self.guild_banner
            .clone()
            .or_else(|| self.user().and_then(|u| u.banner.clone()))
    }

    /// URL of the guild banner in the default format and size, or the user's banner URL.
    pub fn banner_url(&self) -> Result<Option<String>> {
        self.dynamic_banner_url(None, None)
    }

    /// Whether the user is a bot.
    pub fn bot(&self) -> bool {
        self.user().is_some_and(|u| u.bot)
    }

    /// When the user was created (Unix milliseconds).
    pub fn created_at(&self) -> u64 {
        self.id.created_at()
    }

    /// The user's default avatar index.
    pub fn default_avatar(&self) -> Option<u64> {
        self.user().map(|u| u.default_avatar())
    }

    /// The user's default avatar URL.
    pub fn default_avatar_url(&self) -> Option<String> {
        self.user().map(|u| u.default_avatar_url())
    }

    /// The user's discriminator.
    pub fn discriminator(&self) -> Option<String> {
        self.user().map(|u| u.discriminator.clone())
    }

    /// The user's display name.
    pub fn global_name(&self) -> Option<String> {
        self.user().and_then(|u| u.global_name.clone())
    }

    /// The nickname mention, `<@!id>`.
    pub fn mention(&self) -> String {
        format!("<@!{}>", self.id)
    }

    /// The user's static avatar URL (the guild avatar is not considered).
    pub fn static_avatar_url(&self) -> Result<Option<String>> {
        self.user().map(|u| u.static_avatar_url()).transpose()
    }

    /// The user's name.
    pub fn username(&self) -> Option<String> {
        self.user().map(|u| u.username.clone())
    }

    /// The cached voice state of the member, or an empty one (not connected) carrying its id.
    pub fn voice_state(&self) -> VoiceState {
        let cached = self
            .guild_id
            .zip(self.client.get())
            .and_then(|(g, c)| c.guild_voice_state(g, self.id));
        cached.unwrap_or_else(|| VoiceState::new(&serde_json::json!({ "user_id": self.id.to_string() })))
    }

    /// The first activity (`None` without activities).
    pub fn game(&self) -> Option<&Activity> {
        self.activities.as_ref()?.first()
    }

    /// URL of the guild avatar with a format and size, or the user's avatar URL with them.
    pub fn dynamic_avatar_url(&self, format: Option<&str>, size: Option<u64>) -> Result<String> {
        match (&self.avatar, self.guild_id) {
            (Some(avatar), Some(guild)) => {
                Ok(self
                    .require_client()?
                    .format_image(&endpoints::guild_avatar(guild, self.id, avatar), format, size))
            }
            _ => self
                .user()
                .ok_or(Error::Invalid(format!("Member {} has no user", self.id)))?
                .dynamic_avatar_url(format, size),
        }
    }

    /// URL of the guild banner with a format and size, or the user's banner URL with them.
    pub fn dynamic_banner_url(&self, format: Option<&str>, size: Option<u64>) -> Result<Option<String>> {
        match (&self.guild_banner, self.guild_id) {
            (Some(banner), Some(guild)) => Ok(Some(self.require_client()?.format_image(
                &endpoints::guild_member_banner(guild, self.id, banner),
                format,
                size,
            ))),
            _ => self.user().map_or(Ok(None), |u| u.dynamic_banner_url(format, size)),
        }
    }
}

impl ToJson for Member {
    /// Eris assigns `nick` and `roles` in the constructor; the other properties exist once a
    /// payload had their key (`null` included). `banner` is the guild banner or the user's, which
    /// exists once the user received one.
    fn to_json(&self) -> Value {
        let s = self.seen;
        let user_banner = self
            .user()
            .is_some_and(|u| u.seen.has(crate::structures::user::seen::BANNER));
        JsonOut::with_id(self.id.get())
            .seen("activities", self.activities.as_ref(), s.has(seen::ACTIVITIES))
            .seen("avatar", self.avatar.as_ref(), s.has(seen::AVATAR))
            .seen("banner", self.banner().as_ref(), user_banner)
            .seen(
                "communicationDisabledUntil",
                self.communication_disabled_until.as_ref(),
                s.has(seen::COMMUNICATION_DISABLED_UNTIL),
            )
            .seen("joinedAt", self.joined_at.as_ref(), s.has(seen::JOINED_AT))
            .or_null("nick", self.nick.as_ref())
            .seen("pending", self.pending.as_ref(), s.has(seen::PENDING))
            .seen("premiumSince", self.premium_since.as_ref(), s.has(seen::PREMIUM_SINCE))
            .put("roles", &self.roles)
            .seen("status", self.status.as_ref(), s.has(seen::STATUS))
            .put_json("user", self.user().map_or(Value::Null, |u| u.to_json()))
            .put_json("voiceState", self.voice_state().to_json())
            .build()
    }
}

impl Cached for Member {
    type Key = UserId;
    const NAME: &'static str = "Member";
    fn key(&self) -> UserId {
        self.id
    }
}

impl FromPayload for Member {
    type Ctx<'a> = MemberCtx<'a>;
    fn key_of(data: &Value) -> Option<UserId> {
        json::id(data, "id").or_else(|| json::non_null(data, "user").and_then(|u| json::id(u, "id")))
    }
    fn build(data: &Value, ctx: MemberCtx<'_>) -> Result<Self> {
        Self::new(data, ctx)
    }
    fn apply(&mut self, data: &Value, ctx: MemberCtx<'_>) {
        self.update(data, ctx);
    }
}
