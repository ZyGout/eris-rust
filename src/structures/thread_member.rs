//! `ThreadMember`: a member of a thread.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::constants::ThreadMemberFlags;
use crate::error::Result;
use crate::id::{ChannelId, UserId};
use crate::structures::member::{Member, MemberCtx};
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A member of a thread (Eris's `ThreadMember`).
    pub struct ThreadMember {
        /// The user (Discord's `user_id`).
        pub id: UserId,
        /// The thread (Discord's `thread_id`, or `id` in some payloads).
        pub thread_id: Option<ChannelId>,
        /// When the user joined the thread (Unix milliseconds).
        pub join_timestamp: Option<u64>,
        /// The guild member, when the payload carries it.
        pub guild_member: Option<Arc<Member>>,
        /// Thread member flags.
        pub flags: Option<ThreadMemberFlags>,
    }
    client;
    seen;
}

/// The properties Eris assigns only when a payload has their key (`null` included).
const SEEN: &[json::SeenKey] = &[("guildMember", "member", false)];

display_id!(ThreadMember);

impl ThreadMember {
    /// A thread member from a payload. A `member` object is cached in the thread's guild (when
    /// that guild is cached) and updated with a `presence` object.
    pub fn new(data: &Value, client: &Client) -> Self {
        let id: UserId = json::id(data, "user_id").unwrap_or_default();
        let thread_id = json::id(data, "thread_id").or_else(|| json::id(data, "id"));
        let mut guild_member = None;
        if let Some(member) = data.get("member")
            && let Some(guild) = thread_id
                .and_then(|t| client.thread_guild_id(t))
                .and_then(|g| client.guilds().get(&g))
        {
            let mut member: Value = member.clone();
            if json::has(data, "user_id")
                && let Some(obj) = member.as_object_mut()
            {
                obj.insert("id".to_string(), Value::String(id.to_string()));
            }
            let ctx = MemberCtx {
                client,
                guild: Some((guild.id, &guild.voice_states)),
            };
            if let Ok(m) = guild.members.update(&member, ctx) {
                let m = match data.get("presence") {
                    Some(presence) => guild.members.modify(&m.id, |m| m.update(presence, ctx)).unwrap_or(m),
                    None => m,
                };
                guild.sync_voice_member(&m);
                guild_member = Some(m);
            }
        }
        let mut member = Self {
            id,
            thread_id,
            join_timestamp: json::timestamp(data, "join_timestamp"),
            guild_member,
            flags: None,
            client: client.handle(),
            seen: json::Seen::default(),
        };
        member.seen.note_table(data, SEEN, false);
        member.update(data);
        member
    }

    /// Applies a partial payload (`flags`).
    pub fn update(&mut self, data: &Value) {
        if json::has(data, "flags") {
            self.flags = json::uint(data, "flags").map(ThreadMemberFlags::from_bits_retain);
        }
    }
}

impl ToJson for ThreadMember {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .opt("flags", self.flags.as_ref())
            .seen(
                "guildMember",
                self.guild_member.as_ref().map(|m| m.to_json()).as_ref(),
                self.seen.has_json(SEEN, "guildMember"),
            )
            .put("joinTimestamp", &self.join_timestamp)
            // `thread_id || id`: undefined, so left out, when the payload has neither.
            .opt("threadID", self.thread_id.as_ref())
            .build()
    }
}

impl Cached for ThreadMember {
    type Key = UserId;
    const NAME: &'static str = "ThreadMember";
    fn key(&self) -> UserId {
        self.id
    }
}

impl FromPayload for ThreadMember {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<UserId> {
        json::id(data, "user_id").or_else(|| json::id(data, "id"))
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, _: &Client) {
        self.update(data);
    }
}
