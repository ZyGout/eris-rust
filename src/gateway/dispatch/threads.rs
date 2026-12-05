//! The dispatch events of threads and thread members.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::Value;

use super::misc::raw;
use super::{id_value, with};
use crate::error::Result;
use crate::events::{Event, OldThread, OldThreadMember, PossiblyUncached};
use crate::gateway::shard::Core;
use crate::id::{ChannelId, GuildId, UserId};
use crate::structures::channel::{AnyChannel, AnyThreadChannel};
use crate::util::collection::Cached;
use crate::util::json;

impl Core<'_> {
    /// The cached thread of `d.id`, as a thread.
    fn cached_thread(&self, id: ChannelId) -> Option<AnyThreadChannel> {
        self.client
            .get_channel(id)
            .and_then(|c| AnyThreadChannel::try_from(c).ok())
    }

    pub(super) fn thread_create(&mut self, d: &Value) {
        let thread = AnyThreadChannel::from_channel_payload(d, self.client);
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(
                format!(
                    "Received THREAD_CREATE for channel in missing guild {}",
                    raw(d, "guild_id")
                ),
                false,
            );
            return;
        };
        guild.threads.add(thread.clone(), false);
        self.client.inner.thread_guild_map.insert(thread.key(), guild.id);
        if let Some(parent) = thread.thread().parent_id
            && guild
                .channels
                .get(&parent)
                .is_some_and(|p| matches!(*p, AnyChannel::Forum(_)))
        {
            let id = thread.key();
            guild.channels.modify(&parent, |p| p.set_last_message_id(id.cast()));
        }
        self.emit(Event::ThreadCreate {
            channel: Arc::new(thread),
        });
    }

    pub(super) fn thread_update(&mut self, d: &Value) {
        let id: ChannelId = json::id(d, "id").unwrap_or_default();
        let Some(channel) = self.client.get_channel(id) else {
            let Some(guild) = self.guild_of(d, "guild_id") else {
                self.debug(format!("Missing guild {} in THREAD_UPDATE", raw(d, "guild_id")), false);
                return;
            };
            let thread = guild
                .threads
                .add(AnyThreadChannel::from_channel_payload(d, self.client), false);
            self.client.inner.thread_guild_map.insert(id, guild.id);
            self.emit(Event::ThreadUpdate {
                channel: thread,
                old_channel: None,
            });
            return;
        };
        let Ok(thread) = AnyThreadChannel::try_from(channel) else {
            self.warn(
                format!(
                    "Unexpected THREAD_UPDATE for channel {} with type {}",
                    raw(d, "id"),
                    self.client.get_channel(id).map_or(0, |c| c.kind().value())
                ),
                false,
            );
            return;
        };
        let old_channel = OldThread::of(&thread);
        let client = self.client;
        let updated = client
            .modify_channel(id, |c| c.update(d, client))
            .and_then(|c| AnyThreadChannel::try_from(c).ok())
            .unwrap_or(thread);
        self.emit(Event::ThreadUpdate {
            channel: Arc::new(updated),
            old_channel: Some(old_channel),
        });
    }

    pub(super) fn thread_delete(&mut self, d: &Value) {
        let id: ChannelId = json::id(d, "id").unwrap_or_default();
        self.client.inner.thread_guild_map.remove(&id);
        let Some(guild) = self.guild_of(d, "guild_id") else {
            self.debug(format!("Missing guild {} in THREAD_DELETE", raw(d, "guild_id")), false);
            return;
        };
        let Some(thread) = guild.threads.remove(&id) else {
            return;
        };
        self.emit(Event::ThreadDelete { channel: thread });
    }

    pub(super) fn thread_list_sync(&mut self, d: &Value) -> Result<()> {
        let guild_id: GuildId = json::id(d, "guild_id").unwrap_or_default();
        let Some(guild) = self.client.guilds().get(&guild_id) else {
            self.debug(
                format!("Missing guild {} in THREAD_LIST_SYNC", raw(d, "guild_id")),
                false,
            );
            return Ok(());
        };
        let threads: Vec<Value> = d.get("threads").and_then(Value::as_array).cloned().unwrap_or_default();
        let synced: HashSet<ChannelId> = threads.iter().filter_map(|t| json::id(t, "id")).collect();
        let stale: Vec<ChannelId> = match d.get("channel_ids").and_then(Value::as_array) {
            // Only the threads of these parent channels are synced.
            Some(parents) => {
                let parents: HashSet<ChannelId> =
                    parents.iter().filter_map(json::value_u64).map(ChannelId::new).collect();
                guild
                    .threads
                    .filter(|t| t.thread().parent_id.is_some_and(|p| parents.contains(&p)))
                    .iter()
                    .map(|t| t.key())
                    .filter(|id| !synced.contains(id))
                    .collect()
            }
            None => guild
                .threads
                .keys()
                .into_iter()
                .filter(|id| !synced.contains(id))
                .collect(),
        };
        let deleted_threads = stale
            .into_iter()
            .map(|id| {
                self.client.inner.thread_guild_map.remove(&id);
                PossiblyUncached::from_cache(guild.threads.remove(&id), id)
            })
            .collect();
        let mut active_threads = Vec::new();
        for thread in &threads {
            let thread = with(thread, "guild_id", id_value(guild_id));
            let thread = guild.threads.update(&thread, self.client)?;
            self.client.inner.thread_guild_map.insert(thread.key(), guild_id);
            active_threads.push(thread);
        }
        let mut joined_threads_member = Vec::new();
        for member in d.get("members").and_then(Value::as_array).into_iter().flatten() {
            let thread_id: ChannelId = json::id(member, "id").unwrap_or_default();
            if let Some(thread) = guild.threads.get(&thread_id) {
                joined_threads_member.push(thread.thread().members.update(member, self.client)?);
            }
        }
        self.emit(Event::ThreadListSync {
            guild,
            deleted_threads,
            active_threads,
            joined_threads_member,
        });
        Ok(())
    }

    pub(super) fn thread_member_update(&mut self, d: &Value) -> Result<()> {
        let id: ChannelId = json::id(d, "id").unwrap_or_default();
        let Some(thread) = self.cached_thread(id) else {
            self.debug(
                format!("Missing channel {} in THREAD_MEMBER_UPDATE", raw(d, "id")),
                false,
            );
            return Ok(());
        };
        let user_id: UserId = json::id(d, "user_id").unwrap_or_default();
        let data = with(d, "thread_id", id_value(id));
        let members = &thread.thread().members;
        let old_member = members.get(&user_id).map(|m| OldThreadMember::of(&m));
        let member = members.update(&data, self.client)?;
        self.emit(Event::ThreadMemberUpdate {
            channel: Arc::new(thread),
            member,
            old_member,
        });
        Ok(())
    }

    pub(super) fn thread_members_update(&mut self, d: &Value) -> Result<()> {
        let id: ChannelId = json::id(d, "id").unwrap_or_default();
        let Some(thread) = self.cached_thread(id) else {
            self.debug(
                format!("Missing channel {} in THREAD_MEMBERS_UPDATE", raw(d, "id")),
                false,
            );
            return Ok(());
        };
        let client = self.client;
        let thread = client
            .modify_channel(id, |c| c.update(d, client))
            .and_then(|c| AnyThreadChannel::try_from(c).ok())
            .unwrap_or(thread);
        let members = &thread.thread().members;
        let guild = self.guild_of(d, "guild_id");
        let mut added_members = Vec::new();
        for added in d.get("added_members").and_then(Value::as_array).into_iter().flatten() {
            let presence = json::non_null(added, "presence");
            if let Some(user) = presence.and_then(|p| json::non_null(p, "user")) {
                self.client.users().update(user, self.client)?;
            }
            let user_id = added.get("user_id").cloned().unwrap_or(Value::Null);
            // The member as updated here: Eris updates its one shared object, which a voice
            // channel and an existing thread member hold too, so both copies are refreshed.
            let mut updated = None;
            if let Some(guild) = &guild {
                let ctx = self.member_ctx(guild);
                if let Some(presence) = presence {
                    let uid = presence
                        .get("user")
                        .and_then(|u| u.get("id"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    let member = guild.members.update(&with(presence, "id", uid), ctx)?;
                    guild.sync_voice_member(&member);
                    updated = Some(member);
                }
                if let Some(member) = json::non_null(added, "member") {
                    let uid = member
                        .get("user")
                        .and_then(|u| u.get("id"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    let member = guild.members.update(&with(member, "id", uid), ctx)?;
                    guild.sync_voice_member(&member);
                    updated = Some(member);
                }
            }
            let data = with(&with(added, "thread_id", id_value(id)), "id", user_id);
            let mut thread_member = members.update(&data, self.client)?;
            if let Some(member) = updated
                && thread_member.guild_member.as_ref().is_some_and(|m| m.id == member.id)
            {
                thread_member = members
                    .modify(&thread_member.id, |t| t.guild_member = Some(member))
                    .unwrap_or(thread_member);
            }
            added_members.push(thread_member);
        }
        let removed_members = json::typed::<Vec<UserId>>(d, "removed_member_ids")
            .unwrap_or_default()
            .into_iter()
            .map(|uid| PossiblyUncached::from_cache(members.remove(&uid), uid))
            .collect();
        self.emit(Event::ThreadMembersUpdate {
            channel: Arc::new(thread),
            added_members,
            removed_members,
        });
        Ok(())
    }
}
