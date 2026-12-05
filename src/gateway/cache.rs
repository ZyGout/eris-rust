//! What the dispatch handlers need from the cache: changing a cached channel in place (Eris
//! changes the object `getChannel` returns) and the fields only the gateway writes.

use crate::client::Client;
use crate::id::{ChannelId, MessageId};
use crate::structures::channel::{AnyChannel, AnyThreadChannel};
use crate::structures::guild_textable_channel::GuildTextableChannel;
use crate::structures::thread_channel::ThreadChannel;

impl TryFrom<AnyChannel> for AnyThreadChannel {
    type Error = AnyChannel;

    /// The thread of a channel, or the channel back when it is not a thread.
    fn try_from(channel: AnyChannel) -> Result<Self, AnyChannel> {
        match channel {
            AnyChannel::NewsThread(t) => Ok(AnyThreadChannel::News(t)),
            AnyChannel::PublicThread(t) => Ok(AnyThreadChannel::Public(t)),
            AnyChannel::PrivateThread(t) => Ok(AnyThreadChannel::Private(t)),
            other => Err(other),
        }
    }
}

impl AnyChannel {
    /// The textable guild channel fields (text, news, voice and stage channels, threads).
    pub(crate) fn textable_mut(&mut self) -> Option<&mut GuildTextableChannel> {
        Some(match self {
            AnyChannel::Text(c) => &mut c.base,
            AnyChannel::News(c) => &mut c.base.base,
            AnyChannel::Voice(c) => &mut c.base,
            AnyChannel::Stage(c) => &mut c.base.base,
            AnyChannel::NewsThread(c) => &mut c.base.base,
            AnyChannel::PublicThread(c) => &mut c.base.base,
            AnyChannel::PrivateThread(c) => &mut c.base.base,
            _ => return None,
        })
    }

    /// The channel with a message cache of its own, empty (same limit). A channel kept inside a
    /// message (resolved channels, a thread) must not share the cache that holds the message:
    /// the two would keep each other alive, an `Arc` cycle that is never freed. Eris keeps the
    /// cached channel there, which its garbage collector frees.
    pub(crate) fn without_messages(mut self) -> Self {
        match &mut self {
            AnyChannel::Dm(c) => c.messages = crate::util::collection::Collection::new(c.messages.limit()),
            other => {
                if let Some(t) = other.textable_mut() {
                    t.messages = crate::util::collection::Collection::new(t.messages.limit());
                }
            }
        }
        self
    }

    /// The thread fields, mutable.
    pub(crate) fn thread_mut(&mut self) -> Option<&mut ThreadChannel> {
        match self {
            AnyChannel::NewsThread(c) => Some(&mut c.base),
            AnyChannel::PublicThread(c) => Some(&mut c.base),
            AnyChannel::PrivateThread(c) => Some(&mut c.base),
            _ => None,
        }
    }

    /// Sets the last message (Eris's `lastMessageID`) of the kinds that have one.
    pub(crate) fn set_last_message_id(&mut self, id: MessageId) {
        match self {
            AnyChannel::Dm(c) => c.last_message_id = Some(id),
            AnyChannel::Forum(c) => c.last_message_id = Some(id.cast()),
            AnyChannel::Media(c) => c.last_message_id = Some(id.cast()),
            other => {
                if let Some(t) = other.textable_mut() {
                    t.last_message_id = Some(id);
                }
            }
        }
    }

    /// When the last message was pinned (Eris's `lastPinTimestamp`), for the kinds that track it.
    pub fn last_pin_timestamp(&self) -> Option<u64> {
        match self {
            AnyChannel::Text(c) => c.last_pin_timestamp,
            AnyChannel::News(c) => c.last_pin_timestamp,
            AnyChannel::Dm(c) => c.last_pin_timestamp,
            AnyChannel::Group(c) => c.last_pin_timestamp,
            AnyChannel::Voice(c) => c.last_pin_timestamp.flatten(),
            AnyChannel::Stage(c) => c.last_pin_timestamp.flatten(),
            other => other.as_thread().and_then(|t| t.last_pin_timestamp),
        }
    }

    pub(crate) fn set_last_pin_timestamp(&mut self, timestamp: Option<u64>) {
        match self {
            AnyChannel::Text(c) => c.last_pin_timestamp = timestamp,
            AnyChannel::News(c) => c.base.last_pin_timestamp = timestamp,
            AnyChannel::Dm(c) => c.last_pin_timestamp = timestamp,
            AnyChannel::Group(c) => c.last_pin_timestamp = timestamp,
            AnyChannel::Voice(c) => c.last_pin_timestamp = Some(timestamp),
            AnyChannel::Stage(c) => c.base.last_pin_timestamp = Some(timestamp),
            other => {
                if let Some(t) = other.thread_mut() {
                    t.last_pin_timestamp = timestamp;
                }
            }
        }
    }

    /// Whether the channel is a voice or a stage channel.
    pub(crate) fn is_voice(&self) -> bool {
        matches!(self, AnyChannel::Voice(_) | AnyChannel::Stage(_))
    }

    /// The voice channel status (voice and stage channels).
    pub fn voice_status(&self) -> Option<String> {
        match self {
            AnyChannel::Voice(c) => c.status.clone(),
            AnyChannel::Stage(c) => c.status.clone(),
            _ => None,
        }
    }

    /// When the voice session started (Unix milliseconds; voice and stage channels).
    pub fn voice_start_time(&self) -> Option<u64> {
        match self {
            AnyChannel::Voice(c) => c.voice_start_time,
            AnyChannel::Stage(c) => c.voice_start_time,
            _ => None,
        }
    }

    /// CHANNEL_INFO's status: assigned, `null` included, so the JSON form writes it.
    pub(crate) fn set_voice_status(&mut self, status: Option<String>) {
        let received = serde_json::json!({ "status": null });
        match self {
            AnyChannel::Voice(c) => {
                c.status = status;
                c.base.base.base.note(&received);
            }
            AnyChannel::Stage(c) => {
                c.base.status = status;
                c.base.base.base.base.note(&received);
            }
            _ => {}
        }
    }

    /// CHANNEL_INFO's start time: assigned, `null` included, so the JSON form writes it.
    pub(crate) fn set_voice_start_time(&mut self, time: Option<u64>) {
        let received = serde_json::json!({ "voice_start_time": null });
        match self {
            AnyChannel::Voice(c) => {
                c.voice_start_time = time;
                c.base.base.base.note(&received);
            }
            AnyChannel::Stage(c) => {
                c.base.voice_start_time = time;
                c.base.base.base.base.note(&received);
            }
            _ => {}
        }
    }
}

impl Client {
    /// Changes a cached channel in place, where [`Client::get_channel`] finds it (a guild
    /// channel, a thread or a DM channel), and returns the changed channel.
    pub(crate) fn modify_channel(&self, id: ChannelId, f: impl FnOnce(&mut AnyChannel)) -> Option<AnyChannel> {
        if id.get() == 0 {
            return None;
        }
        if let Some(guild) = self.channel_guild_id(id).and_then(|g| self.guilds().get(&g)) {
            return guild.channels.modify(&id, f).map(|c| (*c).clone());
        }
        if let Some(guild) = self.thread_guild_id(id).and_then(|g| self.guilds().get(&g)) {
            return guild
                .threads
                .modify(&id, |thread| {
                    let mut channel = AnyChannel::from(thread.clone());
                    f(&mut channel);
                    if let Ok(changed) = AnyThreadChannel::try_from(channel) {
                        *thread = changed;
                    }
                })
                .map(|t| AnyChannel::from((*t).clone()));
        }
        self.dm_channels()
            .modify(&id, |dm| {
                let mut channel = AnyChannel::Dm(dm.clone());
                f(&mut channel);
                if let AnyChannel::Dm(changed) = channel {
                    *dm = changed;
                }
            })
            .map(|d| AnyChannel::Dm((*d).clone()))
    }
}

impl crate::util::collection::FromPayload for AnyThreadChannel {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &serde_json::Value) -> Option<ChannelId> {
        crate::util::json::id(data, "id")
    }
    fn build(data: &serde_json::Value, client: &Client) -> crate::error::Result<Self> {
        Ok(Self::from_payload(data, client))
    }
    fn apply(&mut self, data: &serde_json::Value, _: &Client) {
        self.update(data);
    }
}
