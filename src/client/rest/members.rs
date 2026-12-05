//! Guild members: adding, editing, roles, kicks, bans, prunes and voice states.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::id::{ChannelId, GuildId, RoleId, UserId};
use crate::rest::endpoints;
use crate::structures::member::{Member, MemberCtx};
use crate::structures::permission::Permission;
use crate::structures::user::User;
use crate::structures::voice_state::VoiceState;
use crate::util::json::JsonOut;

use super::items;

/// Options of [`Client::add_guild_member`] (`AddGuildMemberOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AddGuildMemberOptions {
    /// Whether the member is deafened.
    pub deaf: Option<bool>,
    /// Member flags.
    pub flags: Option<u64>,
    /// Whether the member is muted.
    pub mute: Option<bool>,
    /// Nickname.
    pub nick: Option<String>,
    /// Roles.
    pub roles: Option<Vec<RoleId>>,
}

/// Options of [`Client::ban_guild_member`] (`BanMemberOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BanMemberOptions {
    /// Seconds of messages to delete (0 to 604800).
    pub delete_message_seconds: Option<u64>,
    /// Audit log reason.
    pub reason: Option<String>,
}

/// Options of [`Client::bulk_ban_guild_members`] (`BulkBanMembersOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BulkBanMembersOptions {
    /// The users to ban (at most 200).
    pub user_ids: Vec<UserId>,
    /// Seconds of messages to delete (0 to 604800).
    pub delete_message_seconds: Option<u64>,
    /// Audit log reason.
    pub reason: Option<String>,
}

/// The answer of [`Client::bulk_ban_guild_members`] (`BulkBanMembersResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct BulkBanMembersResponse {
    /// Users banned.
    pub banned_users: Vec<UserId>,
    /// Users that could not be banned.
    pub failed_users: Vec<UserId>,
}

/// The member [`Client::edit_guild_member`] edits: a member by id, or the bot itself (`"@me"`
/// in Eris). Only the bot's own member, edited as `Me`, can change its guild `avatar`, `banner`
/// and `bio`, and it changes its nickname with the `CHANGE_NICKNAME` permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemberTarget {
    /// A member, by user id.
    Id(UserId),
    /// The bot's own member (`/members/@me`).
    Me,
}

impl From<UserId> for MemberTarget {
    fn from(id: UserId) -> Self {
        MemberTarget::Id(id)
    }
}

impl std::fmt::Display for MemberTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MemberTarget::Id(id) => id.fmt(f),
            MemberTarget::Me => f.write_str("@me"),
        }
    }
}

/// Options of [`Client::edit_guild_member`] (`MemberOptions`). `Some(None)` sends `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemberOptions {
    /// Guild avatar (data URI), or `null` to remove it.
    pub avatar: Option<Option<String>>,
    /// Guild banner (data URI), or `null` to remove it.
    pub banner: Option<Option<String>>,
    /// Guild bio, or `null` to remove it.
    pub bio: Option<Option<String>>,
    /// Voice channel to move the member to, or `null` to disconnect it.
    pub channel_id: Option<Option<ChannelId>>,
    /// When the timeout ends (ISO 8601), or `null` to end it.
    pub communication_disabled_until: Option<Option<String>>,
    /// Whether the member is deafened.
    pub deaf: Option<bool>,
    /// Member flags.
    pub flags: Option<u64>,
    /// Whether the member is muted.
    pub mute: Option<bool>,
    /// Nickname, or `null` to remove it.
    pub nick: Option<Option<String>>,
    /// Roles (duplicates are removed, keeping the first one).
    pub roles: Option<Vec<RoleId>>,
}

/// Options of [`Client::get_guild_bans`] (`GetGuildBansOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetGuildBansOptions {
    /// Bans of users after this id.
    pub after: Option<UserId>,
    /// Bans of users before this id.
    pub before: Option<UserId>,
    /// How many bans; above 1000, several pages are fetched.
    pub limit: Option<u64>,
}

/// A ban (`GuildBan`).
#[derive(Debug, Clone)]
pub struct GuildBan {
    /// The reason.
    pub reason: Option<String>,
    /// The banned user.
    pub user: Arc<User>,
}

/// Options of [`Client::get_prune_count`] (`GetPruneOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetPruneOptions {
    /// Days of inactivity.
    pub days: Option<u64>,
    /// Roles whose members may be pruned too.
    pub include_roles: Option<Vec<RoleId>>,
}

/// Options of [`Client::prune_members`] (`PruneMemberOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PruneMemberOptions {
    /// Days of inactivity.
    pub days: Option<u64>,
    /// Roles whose members may be pruned too.
    pub include_roles: Option<Vec<RoleId>>,
    /// Whether to count the pruned members (Discord recommends false for big guilds).
    pub compute_prune_count: Option<bool>,
    /// Audit log reason.
    pub reason: Option<String>,
}

/// Options of [`Client::get_rest_guild_members`] (`GetRESTGuildMembersOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GetRestGuildMembersOptions {
    /// Members after this user id.
    pub after: Option<UserId>,
    /// How many members (1-1000).
    pub limit: Option<u64>,
}

/// Options of [`Client::edit_guild_voice_state`] (`VoiceStateOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VoiceStateOptions {
    /// The stage channel the user is in.
    pub channel_id: ChannelId,
    /// When the user requested to speak (ISO 8601), or `null` to cancel.
    pub request_to_speak_timestamp: Option<Option<String>>,
    /// Whether the user is suppressed.
    pub suppress: Option<bool>,
}

impl Client {
    /// A member built from an answer, bound to the cached guild when there is one. It keeps the
    /// guild id even when the guild is not cached, so its guild avatar and banner URLs and its
    /// REST methods work (Eris leaves such a member without guild, and they throw).
    pub(crate) fn member_from(&self, guild_id: GuildId, data: &Value) -> Result<Member> {
        let guild = self.guilds().get(&guild_id);
        let mut member = Member::new(
            data,
            MemberCtx {
                client: self,
                guild: guild.as_ref().map(|g| (g.id, &g.voice_states)),
            },
        )?;
        member.guild_id = Some(guild_id);
        Ok(member)
    }

    /// Adds a user to a guild with their OAuth2 access token (Eris's `addGuildMember`).
    pub async fn add_guild_member(
        &self,
        guild_id: GuildId,
        user_id: UserId,
        access_token: &str,
        options: AddGuildMemberOptions,
    ) -> Result<()> {
        let body = JsonOut::new()
            .put("access_token", access_token)
            .opt("nick", options.nick.as_ref())
            .opt("roles", options.roles.as_ref())
            .opt("mute", options.mute.as_ref())
            .opt("deaf", options.deaf.as_ref())
            .opt("flags", options.flags.as_ref())
            .build();
        self.call("PUT", endpoints::guild_member(guild_id, user_id))
            .body(body)
            .done()
            .await
    }

    /// Adds a role to a member (Eris's `addGuildMemberRole`).
    pub async fn add_guild_member_role(
        &self,
        guild_id: GuildId,
        member_id: UserId,
        role_id: RoleId,
        reason: Option<&str>,
    ) -> Result<()> {
        self.call("PUT", endpoints::guild_member_role(guild_id, member_id, role_id))
            .reason(reason)
            .done()
            .await
    }

    /// Removes a role from a member (Eris's `removeGuildMemberRole`).
    pub async fn remove_guild_member_role(
        &self,
        guild_id: GuildId,
        member_id: UserId,
        role_id: RoleId,
        reason: Option<&str>,
    ) -> Result<()> {
        self.call("DELETE", endpoints::guild_member_role(guild_id, member_id, role_id))
            .reason(reason)
            .done()
            .await
    }

    /// Bans a user (Eris's `banGuildMember`).
    pub async fn ban_guild_member(&self, guild_id: GuildId, user_id: UserId, options: BanMemberOptions) -> Result<()> {
        let body = JsonOut::new()
            .put("delete_message_seconds", &options.delete_message_seconds.unwrap_or(0))
            .build();
        self.call("PUT", endpoints::guild_ban(guild_id, user_id))
            .body(body)
            .reason(options.reason.as_deref())
            .done()
            .await
    }

    /// Bans up to 200 users at once (Eris's `bulkBanGuildMembers`).
    pub async fn bulk_ban_guild_members(
        &self,
        guild_id: GuildId,
        options: BulkBanMembersOptions,
    ) -> Result<BulkBanMembersResponse> {
        let body = JsonOut::new()
            .put("user_ids", &options.user_ids)
            .put("delete_message_seconds", &options.delete_message_seconds.unwrap_or(0))
            .build();
        let answer = self
            .call("POST", endpoints::guild_bulk_ban(guild_id))
            .body(body)
            .reason(options.reason.as_deref())
            .send()
            .await?;
        super::read(answer)
    }

    /// Removes a ban (Eris's `unbanGuildMember`).
    pub async fn unban_guild_member(&self, guild_id: GuildId, user_id: UserId, reason: Option<&str>) -> Result<()> {
        self.call("DELETE", endpoints::guild_ban(guild_id, user_id))
            .reason(reason)
            .done()
            .await
    }

    /// Kicks a member (Eris's `kickGuildMember`).
    pub async fn kick_guild_member(&self, guild_id: GuildId, user_id: UserId, reason: Option<&str>) -> Result<()> {
        self.call("DELETE", endpoints::guild_member(guild_id, user_id))
            .reason(reason)
            .done()
            .await
    }

    /// Edits a member (Eris's `editGuildMember`).
    pub async fn edit_guild_member(
        &self,
        guild_id: GuildId,
        member_id: impl Into<MemberTarget>,
        options: MemberOptions,
        reason: Option<&str>,
    ) -> Result<Member> {
        let member_id = member_id.into();
        let roles = options.roles.map(|roles| {
            let mut unique: Vec<RoleId> = Vec::with_capacity(roles.len());
            for r in roles {
                if !unique.contains(&r) {
                    unique.push(r);
                }
            }
            unique
        });
        let body = JsonOut::new()
            .opt("roles", roles.as_ref())
            .nullable("avatar", &options.avatar)
            .nullable("banner", &options.banner)
            .nullable("bio", &options.bio)
            .nullable("nick", &options.nick)
            .opt("mute", options.mute.as_ref())
            .opt("deaf", options.deaf.as_ref())
            .nullable("channel_id", &options.channel_id)
            .nullable("communication_disabled_until", &options.communication_disabled_until)
            .opt("flags", options.flags.as_ref())
            .build();
        let answer = self
            .call("PATCH", endpoints::guild_member(guild_id, member_id))
            .body(body)
            .reason(reason)
            .send()
            .await?;
        self.member_from(guild_id, &answer)
    }

    /// Edits a voice state in a stage channel, the bot's own by default (Eris's
    /// `editGuildVoiceState`).
    pub async fn edit_guild_voice_state(
        &self,
        guild_id: GuildId,
        options: VoiceStateOptions,
        user_id: Option<UserId>,
    ) -> Result<()> {
        let user = user_id.map_or_else(|| "@me".to_string(), |u| u.to_string());
        let body = JsonOut::new()
            .put("channel_id", &options.channel_id)
            .nullable("request_to_speak_timestamp", &options.request_to_speak_timestamp)
            .opt("suppress", options.suppress.as_ref())
            .build();
        self.call("PATCH", endpoints::guild_voice_state(guild_id, user))
            .body(body)
            .done()
            .await
    }

    /// Fetches a voice state, the bot's own by default (Eris's `getGuildVoiceState`).
    pub async fn get_guild_voice_state(&self, guild_id: GuildId, user_id: Option<UserId>) -> Result<VoiceState> {
        let user = user_id.map_or_else(|| "@me".to_string(), |u| u.to_string());
        let answer = self
            .call("GET", endpoints::guild_voice_state(guild_id, user))
            .send()
            .await?;
        Ok(VoiceState::new(&answer))
    }

    /// Fetches a ban; the user is not cached (Eris's `getGuildBan`).
    pub async fn get_guild_ban(&self, guild_id: GuildId, user_id: UserId) -> Result<GuildBan> {
        let answer = self.call("GET", endpoints::guild_ban(guild_id, user_id)).send().await?;
        Ok(GuildBan {
            reason: crate::util::json::string(&answer, "reason"),
            user: Arc::new(User::new(answer.get("user").unwrap_or(&Value::Null), self)),
        })
    }

    /// Lists the bans of a guild, fetching several pages above 1000 (Eris's `getGuildBans`).
    pub async fn get_guild_bans(&self, guild_id: GuildId, options: GetGuildBansOptions) -> Result<Vec<GuildBan>> {
        let query = JsonOut::new()
            .opt("after", options.after.as_ref())
            .opt("before", options.before.as_ref())
            // `limit && Math.min(limit, 1000)`: 0 is sent as 0.
            .opt("limit", options.limit.map(|l| l.min(1000)).as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::guild_bans(guild_id))
            .body(query)
            .send()
            .await?;
        let mut bans = Vec::new();
        for ban in items(&answer) {
            let user = self.users().update(ban.get("user").unwrap_or(&Value::Null), self)?;
            bans.push(GuildBan {
                reason: crate::util::json::string(ban, "reason"),
                user,
            });
        }
        if let Some(limit) = options.limit
            && limit > 1000
            && bans.len() >= 1000
        {
            let page = Box::pin(self.get_guild_bans(
                guild_id,
                GetGuildBansOptions {
                    after: if options.before.is_some() {
                        None
                    } else {
                        bans.last().map(|b| b.user.id)
                    },
                    before: if options.before.is_some() {
                        bans.first().map(|b| b.user.id)
                    } else {
                        None
                    },
                    limit: Some(limit - bans.len() as u64),
                },
            ))
            .await?;
            if options.before.is_some() {
                bans.splice(0..0, page);
            } else {
                bans.extend(page);
            }
        }
        Ok(bans)
    }

    /// Fetches the guild permissions of a member as Discord computes them (Eris's
    /// `getGuildMemberPermissions`).
    pub async fn get_guild_member_permissions(&self, guild_id: GuildId, member_id: UserId) -> Result<Permission> {
        let answer = self
            .call("GET", endpoints::guild_permissions_member(guild_id, member_id))
            .send()
            .await?;
        Ok(Permission::from_json(answer.get("permissions").unwrap_or(&Value::Null)))
    }

    /// Counts the members a prune would remove (Eris's `getPruneCount`). The roles are sent as
    /// one comma-separated value, as Discord documents.
    pub async fn get_prune_count(&self, guild_id: GuildId, options: GetPruneOptions) -> Result<Option<u64>> {
        // Eris sends one pair per role, so none for an empty list: the key is left out then.
        let roles = options
            .include_roles
            .filter(|r| !r.is_empty())
            .map(|r| r.iter().map(ToString::to_string).collect::<Vec<_>>().join(","));
        let query = JsonOut::new()
            .opt("days", options.days.as_ref())
            .opt("include_roles", roles.as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::guild_prune(guild_id))
            .body(query)
            .send()
            .await?;
        Ok(crate::util::json::uint(&answer, "pruned"))
    }

    /// Prunes inactive members (Eris's `pruneMembers`); the count is `None` when not computed.
    pub async fn prune_members(&self, guild_id: GuildId, options: PruneMemberOptions) -> Result<Option<u64>> {
        let body = JsonOut::new()
            .opt("days", options.days.as_ref())
            .opt("compute_prune_count", options.compute_prune_count.as_ref())
            .opt("include_roles", options.include_roles.as_ref())
            .build();
        let answer = self
            .call("POST", endpoints::guild_prune(guild_id))
            .body(body)
            .reason(options.reason.as_deref())
            .send()
            .await?;
        Ok(crate::util::json::uint(&answer, "pruned"))
    }

    /// Fetches a member over REST, in REST mode only (Eris's `getRESTGuildMember`).
    pub async fn get_rest_guild_member(&self, guild_id: GuildId, member_id: UserId) -> Result<Member> {
        self.require_rest_mode()?;
        let answer = self
            .call("GET", endpoints::guild_member(guild_id, member_id))
            .send()
            .await?;
        self.member_from(guild_id, &answer)
    }

    /// Lists members over REST, in REST mode only (Eris's `getRESTGuildMembers`).
    pub async fn get_rest_guild_members(
        &self,
        guild_id: GuildId,
        options: GetRestGuildMembersOptions,
    ) -> Result<Vec<Member>> {
        self.require_rest_mode()?;
        let query = JsonOut::new()
            .opt("limit", options.limit.as_ref())
            .opt("after", options.after.as_ref())
            .build();
        let answer = self
            .call("GET", endpoints::guild_members(guild_id))
            .body(query)
            .send()
            .await?;
        items(&answer).map(|m| self.member_from(guild_id, m)).collect()
    }

    /// Fetches the bot's own member in a guild (Eris's `getSelfGuildMember`).
    pub async fn get_self_guild_member(&self, guild_id: GuildId) -> Result<Member> {
        let answer = self
            .call("GET", endpoints::user_guild_member("@me", guild_id))
            .send()
            .await?;
        self.member_from(guild_id, &answer)
    }

    /// Searches members by name or nickname prefix (Eris's `searchGuildMembers`).
    pub async fn search_guild_members(
        &self,
        guild_id: GuildId,
        query: &str,
        limit: Option<u64>,
    ) -> Result<Vec<Member>> {
        let query = JsonOut::new().put("query", query).opt("limit", limit.as_ref()).build();
        let answer = self
            .call("GET", endpoints::guild_members_search(guild_id))
            .body(query)
            .send()
            .await?;
        items(&answer).map(|m| self.member_from(guild_id, m)).collect()
    }
}

#[cfg(test)]
mod tests;
