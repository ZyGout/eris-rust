//! The dispatch events of messages, reactions and polls.

use std::sync::Arc;

use serde_json::Value;

use super::with;
use crate::error::Result;
use crate::events::{
    Event, MessageChannel, OldMessage, PossiblyUncached, PossiblyUncachedMessage, UncachedMessage, UpdatedMessage,
};
use crate::gateway::shard::Core;
use crate::id::{ChannelId, GuildId, MessageId, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::message::Message;
use crate::types::message::{PartialEmoji, PollAnswerCount, Reaction, ReactionCountDetails};
use crate::util::json;

/// The key of a reaction in a message's reactions: `name:id` for a custom emoji, the name for a
/// unicode one.
pub(crate) fn reaction_key(emoji: &Value) -> String {
    let name = emoji.get("name").and_then(Value::as_str).unwrap_or("");
    match json::id::<crate::id::EmojiId>(emoji, "id") {
        Some(id) => format!("{name}:{id}"),
        None => name.to_string(),
    }
}

impl Core<'_> {
    fn message_of(&self, d: &Value) -> (Option<AnyChannel>, Option<Arc<Message>>) {
        let channel_id: ChannelId = json::id(d, "channel_id").unwrap_or_default();
        let channel = self.client.get_channel(channel_id);
        let message_id: MessageId = json::id(d, "message_id").unwrap_or_default();
        let message = channel
            .as_ref()
            .and_then(AnyChannel::messages)
            .and_then(|m| m.get(&message_id));
        (channel, message)
    }

    /// Changes a cached message in place.
    fn modify_message(
        &self,
        channel: &AnyChannel,
        id: MessageId,
        f: impl FnOnce(&mut Message),
    ) -> Option<Arc<Message>> {
        channel.messages()?.modify(&id, f)
    }

    pub(super) fn message_create(&mut self, d: &Value) -> Result<()> {
        let channel_id: ChannelId = json::id(d, "channel_id").unwrap_or_default();
        let id: MessageId = json::id(d, "id").unwrap_or_default();
        let changed = self.client.modify_channel(channel_id, |c| {
            c.set_last_message_id(id);
            if let Some(t) = c.thread_mut() {
                t.message_count = t.message_count.map(|n| n + 1);
                t.total_message_sent = t.total_message_sent.map(|n| n + 1);
            }
        });
        let message = match changed.as_ref().and_then(AnyChannel::messages) {
            Some(cache) => cache.add_raw(d, self.client, false)?,
            None => Arc::new(Message::new(d, self.client)),
        };
        self.emit(Event::MessageCreate { message });
        Ok(())
    }

    pub(super) fn message_update(&mut self, d: &Value) -> Result<()> {
        let channel_id: ChannelId = json::id(d, "channel_id").unwrap_or_default();
        let Some(channel) = self.client.get_channel(channel_id) else {
            self.emit(Event::MessageUpdate {
                message: UpdatedMessage::Partial {
                    data: d.clone(),
                    channel: PossiblyUncached::Uncached { id: channel_id },
                },
                old_message: None,
            });
            return Ok(());
        };
        let id: MessageId = json::id(d, "id").unwrap_or_default();
        let cache = channel.messages().cloned();
        let old_message = cache
            .as_ref()
            .and_then(|c| c.get(&id))
            .map(|m| Box::new(OldMessage::of(&m)));
        let cache = match cache {
            Some(cache) if old_message.is_some() || d.get("timestamp").is_some_and(json::is_truthy) => cache,
            _ => {
                self.emit(Event::MessageUpdate {
                    message: UpdatedMessage::Partial {
                        data: d.clone(),
                        channel: PossiblyUncached::Cached(Arc::new(channel)),
                    },
                    old_message: None,
                });
                return Ok(());
            }
        };
        let message = cache.update(d, self.client)?;
        self.emit(Event::MessageUpdate {
            message: UpdatedMessage::Message(message),
            old_message,
        });
        Ok(())
    }

    pub(super) fn message_delete(&mut self, d: &Value) {
        let channel_id: ChannelId = json::id(d, "channel_id").unwrap_or_default();
        let guild_id: Option<GuildId> = json::id(d, "guild_id");
        let id: MessageId = json::id(d, "id").unwrap_or_default();
        let channel = self.client.get_channel(channel_id);
        if channel.as_ref().is_some_and(AnyChannel::is_thread) {
            self.client.modify_channel(channel_id, |c| {
                if let Some(t) = c.thread_mut() {
                    t.message_count = t.message_count.map(|n| n.saturating_sub(1));
                }
            });
        }
        let removed = channel
            .as_ref()
            .and_then(AnyChannel::messages)
            .and_then(|m| m.remove(&id));
        let message = match removed {
            Some(m) => PossiblyUncachedMessage::Cached(m),
            None => PossiblyUncachedMessage::Uncached(UncachedMessage {
                id,
                channel: match channel {
                    Some(c) => MessageChannel::Cached(Arc::new(c)),
                    None => MessageChannel::Uncached {
                        id: channel_id,
                        guild_id,
                    },
                },
                guild_id,
            }),
        };
        self.emit(Event::MessageDelete { message });
    }

    pub(super) fn message_delete_bulk(&mut self, d: &Value) {
        let channel_id: ChannelId = json::id(d, "channel_id").unwrap_or_default();
        let guild_id: Option<GuildId> = json::id(d, "guild_id");
        let ids: Vec<MessageId> = json::typed(d, "ids").unwrap_or_default();
        let channel = self.client.get_channel(channel_id);
        if channel.as_ref().is_some_and(AnyChannel::is_thread) {
            let n = ids.len() as u64;
            self.client.modify_channel(channel_id, |c| {
                if let Some(t) = c.thread_mut() {
                    t.message_count = t.message_count.map(|c| c.saturating_sub(n));
                }
            });
        }
        let cache = channel.as_ref().and_then(AnyChannel::messages);
        let messages = ids
            .into_iter()
            .map(|id| match cache.and_then(|m| m.remove(&id)) {
                Some(m) => PossiblyUncachedMessage::Cached(m),
                None => PossiblyUncachedMessage::Uncached(UncachedMessage {
                    id,
                    channel: MessageChannel::Uncached {
                        id: channel_id,
                        guild_id,
                    },
                    guild_id,
                }),
            })
            .collect();
        self.emit(Event::MessageDeleteBulk { messages });
    }

    pub(super) fn message_reaction_add(&mut self, d: &Value) -> Result<()> {
        let (channel, message) = self.message_of(d);
        let user_id: Option<UserId> = json::id(d, "user_id");
        let mut member = None;
        if let Some(guild) = channel
            .as_ref()
            .and_then(AnyChannel::guild_id)
            .and_then(|g| self.client.guilds().get(&g))
            && let Some(data) = json::non_null(d, "member")
        {
            let data = with(data, "id", d.get("user_id").cloned().unwrap_or(Value::Null));
            member = Some(guild.members.update(&data, self.member_ctx(&guild))?);
        }
        let emoji = d.get("emoji").cloned().unwrap_or(Value::Null);
        let burst = d.get("burst").is_some_and(json::is_truthy);
        let bot = self.is_bot(user_id);
        let message = match (message, &channel) {
            (Some(m), Some(c)) => {
                let key = reaction_key(&emoji);
                let colors: Vec<String> = json::typed(d, "burst_colors").unwrap_or_default();
                let kind = json::uint(d, "type").map(Into::into);
                let changed = self.modify_message(c, m.id, |m| match m.reactions.get_mut(&key) {
                    Some(reaction) => {
                        reaction.count += 1;
                        if burst {
                            reaction.count_details.burst += 1;
                        } else {
                            reaction.count_details.normal += 1;
                        }
                        if bot {
                            if burst {
                                reaction.me_burst = true;
                            } else {
                                reaction.me = true;
                            }
                        }
                        reaction.burst_colors = colors;
                    }
                    None => {
                        m.reactions.insert(
                            key,
                            Reaction {
                                burst_colors: colors,
                                count: 1,
                                count_details: ReactionCountDetails {
                                    burst: u64::from(burst),
                                    normal: u64::from(!burst),
                                },
                                me: bot && !burst,
                                me_burst: bot && burst,
                                kind,
                            },
                        );
                    }
                });
                PossiblyUncachedMessage::Cached(changed.unwrap_or(m))
            }
            _ => self.placeholder_message(d, channel),
        };
        let reactor = match member {
            Some(m) => PossiblyUncached::Cached(m),
            None => PossiblyUncached::Uncached {
                id: user_id.unwrap_or_default(),
            },
        };
        self.emit(Event::MessageReactionAdd {
            message,
            emoji: serde_json::from_value::<PartialEmoji>(emoji).unwrap_or_default(),
            reactor,
            burst,
        });
        Ok(())
    }

    pub(super) fn message_reaction_remove(&mut self, d: &Value) {
        let (channel, message) = self.message_of(d);
        let user_id: Option<UserId> = json::id(d, "user_id");
        let emoji = d.get("emoji").cloned().unwrap_or(Value::Null);
        let burst = d.get("burst").is_some_and(json::is_truthy);
        let bot = self.is_bot(user_id);
        let message = match (message, &channel) {
            (Some(m), Some(c)) => {
                let key = reaction_key(&emoji);
                let changed = self.modify_message(c, m.id, |m| {
                    let Some(reaction) = m.reactions.get_mut(&key) else {
                        return;
                    };
                    reaction.count = reaction.count.saturating_sub(1);
                    if burst {
                        reaction.count_details.burst = reaction.count_details.burst.saturating_sub(1);
                    } else {
                        reaction.count_details.normal = reaction.count_details.normal.saturating_sub(1);
                    }
                    if reaction.count == 0 {
                        m.reactions.shift_remove(&key);
                    } else if bot {
                        if burst {
                            reaction.me_burst = false;
                        } else {
                            reaction.me = false;
                        }
                    }
                });
                PossiblyUncachedMessage::Cached(changed.unwrap_or(m))
            }
            _ => self.placeholder_message(d, channel),
        };
        self.emit(Event::MessageReactionRemove {
            message,
            emoji: serde_json::from_value::<PartialEmoji>(emoji).unwrap_or_default(),
            user_id: user_id.unwrap_or_default(),
            burst,
        });
    }

    pub(super) fn message_reaction_remove_all(&mut self, d: &Value) {
        let (channel, message) = self.message_of(d);
        let message = match (message, &channel) {
            (Some(m), Some(c)) => {
                PossiblyUncachedMessage::Cached(self.modify_message(c, m.id, |m| m.reactions.clear()).unwrap_or(m))
            }
            _ => self.placeholder_message(d, channel),
        };
        self.emit(Event::MessageReactionRemoveAll { message });
    }

    pub(super) fn message_reaction_remove_emoji(&mut self, d: &Value) {
        let (channel, message) = self.message_of(d);
        let emoji = d.get("emoji").cloned().unwrap_or(Value::Null);
        let message = match (message, &channel) {
            (Some(m), Some(c)) => {
                let key = reaction_key(&emoji);
                PossiblyUncachedMessage::Cached(
                    self.modify_message(c, m.id, |m| {
                        m.reactions.shift_remove(&key);
                    })
                    .unwrap_or(m),
                )
            }
            _ => self.placeholder_message(d, channel),
        };
        self.emit(Event::MessageReactionRemoveEmoji {
            message,
            emoji: serde_json::from_value::<PartialEmoji>(emoji).unwrap_or_default(),
        });
    }

    pub(super) fn message_poll_vote(&mut self, d: &Value, add: bool) {
        let user = self.possibly_user(d, "user_id");
        let (channel, message) = self.message_of(d);
        let answer_id = json::uint(d, "answer_id").unwrap_or(0);
        let bot = self.is_bot(json::id(d, "user_id"));
        let message = match (message, &channel) {
            (Some(m), Some(c)) => {
                let changed = self.modify_message(c, m.id, |m| {
                    let Some(results) = m.poll.as_mut().and_then(|p| p.results.as_mut()) else {
                        return;
                    };
                    match results.answer_counts.iter_mut().find(|a| a.id == answer_id) {
                        Some(answer) if add => {
                            answer.count += 1;
                            if bot {
                                answer.me_voted = true;
                            }
                        }
                        Some(answer) => {
                            answer.count = answer.count.saturating_sub(1);
                            if bot {
                                answer.me_voted = false;
                            }
                        }
                        None if add => results.answer_counts.push(PollAnswerCount {
                            id: answer_id,
                            count: 1,
                            me_voted: bot,
                        }),
                        None => {}
                    }
                });
                PossiblyUncachedMessage::Cached(changed.unwrap_or(m))
            }
            _ => self.placeholder_message(d, channel),
        };
        self.emit(if add {
            Event::MessagePollVoteAdd {
                message,
                user,
                answer_id,
            }
        } else {
            Event::MessagePollVoteRemove {
                message,
                user,
                answer_id,
            }
        });
    }
}
