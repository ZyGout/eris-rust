//! `GuildChannel`: what every guild channel has.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::constants::{ChannelFlags, Permissions};
use crate::error::{Error, Result};
use crate::id::{ChannelId, GuildId, UserId};
use crate::structures::channel::{AnyChannel, Channel};
use crate::structures::guild::Guild;
use crate::structures::member::{Member, MemberRoles};
use crate::structures::permission::Permission;
use crate::structures::permission_overwrite::PermissionOverwrite;
use crate::util::collection::{Collection, FromPayload};
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild channel (Eris's `GuildChannel`); also used for guild channel kinds without their
    /// own class (directory, server hub). Dereferences to [`Channel`].
    pub struct GuildChannel {
        /// The channel fields.
        pub base: Channel,
        /// The guild (Eris keeps the guild object).
        pub guild_id: GuildId,
        /// Name.
        pub name: String,
        /// The category, or the parent channel of a thread.
        pub parent_id: Option<ChannelId>,
        /// Channel flags.
        pub flags: Option<ChannelFlags>,
    }
}

inherits!(GuildChannel => Channel);
display_id!(GuildChannel);

/// Reads Discord's `permission_overwrites` array into a collection.
pub(crate) fn read_overwrites(data: &Value) -> Option<Collection<PermissionOverwrite>> {
    let list = data.get("permission_overwrites")?.as_array()?;
    let overwrites = Collection::new(None);
    for o in list {
        let _ = overwrites.add_raw(o, (), false);
    }
    Some(overwrites)
}

impl GuildChannel {
    /// A guild channel from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut channel = Self {
            base: Channel::new(data, client),
            guild_id: json::id(data, "guild_id").unwrap_or_default(),
            name: String::new(),
            parent_id: None,
            flags: None,
        };
        channel.update(data);
        channel
    }

    /// Applies a partial payload (`type`, `name`, `parent_id`, `flags`).
    pub fn update(&mut self, data: &Value) {
        self.base.note(data);
        if let Some(kind) = json::uint(data, "type") {
            self.base.kind = kind.into();
        }
        if let Some(name) = json::string(data, "name") {
            self.name = name;
        }
        if json::has(data, "parent_id") {
            self.parent_id = json::id(data, "parent_id");
        }
        if json::has(data, "flags") {
            self.flags = json::uint(data, "flags").map(ChannelFlags::from_bits_retain);
        }
    }

    /// The guild, when cached.
    pub fn guild(&self) -> Option<Arc<Guild>> {
        self.client.get()?.guilds().get(&self.guild_id)
    }

    pub(crate) fn json_fields(&self, out: &mut JsonOut) {
        out.opt("type", crate::structures::channel::type_json(self.kind).as_ref())
            .seen("flags", self.flags.as_ref(), self.received("flags"))
            .seen("name", self.received("name").then_some(&self.name), false)
            .seen("parentID", self.parent_id.as_ref(), self.received("parentID"));
    }
}

/// The permissions of a member in a channel of a guild, following Eris's
/// `GuildChannel.permissionsOf`: the guild permissions, then the `@everyone`, role and member
/// overwrites of the channel (of its parent for a thread).
pub(crate) fn permissions_of(
    guild: &Guild,
    member: &MemberRoles,
    overwrites: Option<&Collection<PermissionOverwrite>>,
) -> Permission {
    let mut permission = guild.permissions_of_member(member).allow;
    if permission.contains(Permissions::ADMINISTRATOR) {
        return Permission::new(Permissions::ALL, Permissions::empty());
    }
    // `difference`, not `& !`: bitflags' `!` keeps only the named bits, while Eris's BigInt keeps
    // every bit, including permissions Discord added after this crate.
    if let Some(o) = overwrites.and_then(|o| o.get(&guild.id.into())) {
        permission = permission.difference(o.deny) | o.allow;
    }
    let (mut deny, mut allow) = (Permissions::empty(), Permissions::empty());
    for role in &member.roles {
        if let Some(o) = overwrites.and_then(|o| o.get(&(*role).into())) {
            deny |= o.deny;
            allow |= o.allow;
        }
    }
    permission = permission.difference(deny) | allow;
    if let Some(o) = overwrites.and_then(|o| o.get(&member.id.into())) {
        permission = permission.difference(o.deny) | o.allow;
    }
    Permission::new(permission, Permissions::empty())
}

/// The member of a guild by id, or an error like Eris's `TypeError` on an unknown member.
pub(crate) fn member_of(guild: &Guild, member: UserId) -> Result<Arc<Member>> {
    guild
        .members
        .get(&member)
        .ok_or_else(|| Error::Invalid(format!("Member {member} is not cached in guild {}", guild.id)))
}

impl AnyChannel {
    /// The permissions of a member in this guild channel (Eris's `GuildChannel.permissionsOf`);
    /// a thread uses the overwrites of its parent channel. A channel of a kind the library does
    /// not type ([`AnyChannel::Guild`]: directory, server hub, a new kind) keeps no overwrites
    /// and gives an error, as Eris throws for one in its cache (one resolved in an interaction
    /// gets an empty overwrite set in Eris, and the guild's permissions).
    pub fn permissions_of(&self, member: UserId) -> Result<Permission> {
        let gc = self
            .as_guild_channel()
            .ok_or_else(|| Error::Invalid("Not a guild channel".to_string()))?;
        let client = gc.client.require()?;
        let guild = client
            .guilds()
            .get(&gc.guild_id)
            .ok_or_else(|| Error::Invalid(format!("Guild {} is not cached", gc.guild_id)))?;
        let member = member_of(&guild, member)?;
        self.permissions_of_member(&member)
    }

    /// The permissions of a given member in this guild channel (Eris's `permissionsOf` with a
    /// member object or a [`MemberRoles`]).
    pub fn permissions_of_member(&self, member: impl Into<MemberRoles>) -> Result<Permission> {
        let member: MemberRoles = member.into();
        let gc = self
            .as_guild_channel()
            .ok_or_else(|| Error::Invalid("Not a guild channel".to_string()))?;
        let client = gc.client.require()?;
        let guild = client
            .guilds()
            .get(&gc.guild_id)
            .ok_or_else(|| Error::Invalid(format!("Guild {} is not cached", gc.guild_id)))?;
        let parent = if self.is_thread() {
            gc.parent_id.and_then(|p| guild.channels.get(&p))
        } else {
            None
        };
        let source = if self.is_thread() {
            parent.as_deref()
        } else {
            Some(self)
        };
        // A channel of a kind the library does not type (directory, server hub, a new kind) keeps
        // no overwrites: Eris throws on it rather than answer without the ones Discord sent.
        if let Some(c @ AnyChannel::Guild(_)) = source {
            return Err(Error::Invalid(format!(
                "Channel {} has no permission overwrites to compute permissions from",
                c.id()
            )));
        }
        Ok(permissions_of(
            &guild,
            &member,
            source.and_then(AnyChannel::permission_overwrites),
        ))
    }
}

impl FromPayload for AnyChannel {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<ChannelId> {
        json::id(data, "id")
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(AnyChannel::from_payload(data, client))
    }
    fn apply(&mut self, data: &Value, client: &Client) {
        self.update(data, client);
    }
}
