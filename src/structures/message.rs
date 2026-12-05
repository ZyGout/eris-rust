//! `Message`: a message, with its author, member, references and content.

use std::sync::Arc;

use indexmap::IndexMap;
use regex_lite::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::client::Client;
use crate::constants::{ApplicationIntegrationType, InteractionType, MessageFlags, MessageType};
use crate::error::Result;
use crate::id::{ApplicationId, ChannelId, GuildId, MessageId, RoleId, UserId, WebhookId};
use crate::rest::endpoints;
use crate::structures::channel::{AnyChannel, Channel};
use crate::structures::member::{Member, MemberCtx};
use crate::structures::role::Role;
use crate::structures::user::User;
use crate::types::component::Component;
use crate::types::message::{
    Attachment, AuthorizingIntegrationOwners, Embed, GuildProductPurchase, MessageActivity, MessageApplication,
    MessageCall, MessageMentionChannel, MessagePurchaseNotification, MessageReference, Poll, Reaction,
    RoleSubscriptionData, SharedClientTheme, StickerItems,
};
use crate::util::collection::{Cached, Collection, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

/// Metadata of the interaction a message answers (`MessageInteractionMetadata`), converted by
/// Eris's `parseInteractionMetadata`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct MessageInteractionMetadata {
    /// The installations that authorized the app.
    #[serde(rename = "authorizingIntegrationOwners")]
    pub authorizing_integration_owners: AuthorizingIntegrationOwners,
    /// The interaction.
    pub id: crate::id::InteractionId,
    /// Kind of interaction.
    #[serde(rename = "type")]
    pub kind: Option<InteractionType>,
    /// The user who triggered it.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "user_json")]
    pub user: Option<Arc<User>>,
    /// The original response, for followup messages.
    #[serde(rename = "originalResponseMessageID", skip_serializing_if = "Option::is_none")]
    pub original_response_message_id: Option<MessageId>,
    /// The user a user command was run on.
    #[serde(
        rename = "targetUser",
        skip_serializing_if = "Option::is_none",
        serialize_with = "user_json"
    )]
    pub target_user: Option<Arc<User>>,
    /// The message a message command was run on.
    #[serde(rename = "targetMessageID", skip_serializing_if = "Option::is_none")]
    pub target_message_id: Option<MessageId>,
    /// The message of the component, for component interactions.
    #[serde(rename = "interactedMessageID", skip_serializing_if = "Option::is_none")]
    pub interacted_message_id: Option<MessageId>,
    /// The interaction that opened the modal, for modal submits.
    #[serde(rename = "triggeringInteractionMetadata", skip_serializing_if = "Option::is_none")]
    pub triggering_interaction_metadata: Option<Box<MessageInteractionMetadata>>,
}

/// A user of the metadata in its JSON form (`User.toJSON`, as `JSON.stringify` writes it in Eris).
fn user_json<S: serde::Serializer>(user: &Option<Arc<User>>, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    match user {
        Some(user) => user.to_json().serialize(serializer),
        None => serializer.serialize_none(),
    }
}

/// Eris's `parseInteractionMetadata`.
pub(crate) fn parse_interaction_metadata(client: &Client, data: &Value) -> MessageInteractionMetadata {
    let owners = data
        .get("authorizing_integration_owners")
        .cloned()
        .unwrap_or(Value::Null);
    let owner = |kind: ApplicationIntegrationType| json::id(&owners, &kind.value().to_string());
    let kind = json::uint(data, "type").map(InteractionType::from_value);
    let mut m = MessageInteractionMetadata {
        authorizing_integration_owners: AuthorizingIntegrationOwners {
            guild_install: owner(ApplicationIntegrationType::GuildInstall),
            user_install: owner(ApplicationIntegrationType::UserInstall),
        },
        id: json::id(data, "id").unwrap_or_default(),
        kind,
        user: json::non_null(data, "user").and_then(|u| client.users().update(u, client).ok()),
        original_response_message_id: json::id(data, "original_response_message_id"),
        ..Default::default()
    };
    match kind {
        Some(InteractionType::ApplicationCommand) => {
            m.target_user = json::non_null(data, "target_user").and_then(|u| client.users().update(u, client).ok());
            m.target_message_id = json::id(data, "target_message_id");
        }
        Some(InteractionType::MessageComponent) => m.interacted_message_id = json::id(data, "interacted_message_id"),
        Some(InteractionType::ModalSubmit) => {
            m.triggering_interaction_metadata = json::non_null(data, "triggering_interaction_metadata")
                .map(|t| Box::new(parse_interaction_metadata(client, t)));
        }
        _ => {}
    }
    m
}

/// A forwarded message (`MessageSnapshot`): its guild and the message.
#[derive(Debug, Clone)]
pub struct MessageSnapshot {
    /// The guild of the original message.
    pub guild_id: Option<GuildId>,
    /// The message.
    pub message: Box<Message>,
}

/// Lobby data of the author of a lobby message.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct MessageLobbyMember {
    /// The author's additional name in the lobby.
    #[serde(rename = "additionalName")]
    pub additional_name: Option<String>,
}

/// The users, members, roles and channels selected in the auto-populated select menus of a
/// message.
#[derive(Debug, Clone, Default)]
pub struct MessageResolved {
    /// Users.
    pub users: Option<Collection<User>>,
    /// Members (only when the guild is known).
    pub members: Option<Collection<Member>>,
    /// Roles.
    pub roles: Option<Collection<Role>>,
    /// Channels.
    pub channels: Option<Vec<AnyChannel>>,
}

/// The nonce of a message: a string or an integer, as sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Nonce {
    /// A string nonce.
    String(String),
    /// An integer nonce.
    Number(i64),
}

/// Whether a referenced message was received, deleted or not received (Eris's `undefined`,
/// `null` and object).
#[derive(Debug, Clone, Default)]
pub enum ReferencedMessage {
    /// Discord did not send it.
    #[default]
    NotReceived,
    /// The message was deleted.
    Deleted,
    /// The message.
    Message(Arc<Message>),
}

structure! {
    /// A message (Eris's `Message`).
    pub struct Message {
        /// The id.
        pub id: MessageId,
        /// Kind.
        pub kind: MessageType,
        /// When the message was sent (Unix milliseconds).
        pub timestamp: u64,
        /// The channel (Eris keeps the cached channel object, or `{ id }`).
        pub channel_id: ChannelId,
        /// The guild (filled from the cached channel's guild when the payload has none).
        pub guild_id: Option<GuildId>,
        /// The webhook that sent the message.
        pub webhook_id: Option<WebhookId>,
        /// Content.
        pub content: String,
        /// Reactions, by emoji key (`name:id` for custom emojis, the name otherwise).
        pub reactions: IndexMap<String, Reaction>,
        /// The message this one replies to or forwards.
        pub message_reference: Option<MessageReference>,
        /// Forwarded messages.
        pub message_snapshots: Option<Vec<MessageSnapshot>>,
        /// Message flags.
        pub flags: MessageFlags,
        /// The author.
        pub author: Option<Arc<User>>,
        /// The message replied to.
        pub referenced_message: ReferencedMessage,
        /// Metadata of the interaction the message answers.
        pub interaction_metadata: Option<MessageInteractionMetadata>,
        /// The nonce.
        pub nonce: Option<Nonce>,
        /// The author as a guild member.
        pub member: Option<Arc<Member>>,
        /// Whether the message mentions everyone or here.
        pub mention_everyone: bool,
        /// Mentioned users.
        pub mentions: Vec<Arc<User>>,
        /// Mentioned roles.
        pub role_mentions: Vec<RoleId>,
        /// Channels mentioned in a crossposted message.
        pub mention_channels: Option<Vec<MessageMentionChannel>>,
        /// The user a system message is about.
        pub actor: Option<Arc<User>>,
        /// Lobby data of the author.
        pub lobby_member: Option<MessageLobbyMember>,
        /// The purchase of a purchase notification.
        pub purchase_notification: Option<MessagePurchaseNotification>,
        /// Poll.
        pub poll: Option<Poll>,
        /// Whether the message is pinned.
        pub pinned: Option<bool>,
        /// When the message was last edited (Unix milliseconds).
        pub edited_timestamp: Option<u64>,
        /// Whether the message is text-to-speech.
        pub tts: Option<bool>,
        /// Attachments.
        pub attachments: Vec<Attachment>,
        /// Embeds.
        pub embeds: Vec<Embed>,
        /// Rich Presence activity.
        pub activity: Option<MessageActivity>,
        /// Rich Presence application.
        pub application: Option<MessageApplication>,
        /// The application of an interaction or webhook.
        pub application_id: Option<ApplicationId>,
        /// Stickers.
        pub sticker_items: Option<Vec<StickerItems>>,
        /// Components.
        pub components: Option<Vec<Component>>,
        /// The call of a call message.
        pub call: Option<MessageCall>,
        /// Approximate position in a thread.
        pub position: Option<u64>,
        /// Entities of auto-populated select menus.
        pub resolved: Option<MessageResolved>,
        /// Role subscription purchase.
        pub role_subscription_data: Option<RoleSubscriptionData>,
        /// Shared client theme.
        pub shared_client_theme: Option<SharedClientTheme>,
        /// The thread started from this message.
        pub thread: Option<Box<AnyChannel>>,
    }
    client;
    seen;
}

/// The properties Eris assigns only when a payload has their key (`null` included). The
/// mentions come with `content`; the nonce is read by the constructor only.
const SEEN: &[json::SeenKey] = &[
    ("activity", "activity", false),
    ("application", "application", false),
    ("attachments", "attachments", false),
    ("content", "content", false),
    ("embeds", "embeds", false),
    ("nonce", "nonce", true),
    ("position", "position", false),
    ("sharedClientTheme", "shared_client_theme", false),
    ("tts", "tts", false),
];

display_id!(Message);

impl Message {
    /// A message from a payload. The author joins the user cache (webhook authors excepted),
    /// the member joins the guild cache, and a referenced message joins its channel's cache.
    pub fn new(data: &Value, client: &Client) -> Self {
        let channel_id: ChannelId = json::id(data, "channel_id").unwrap_or_default();
        let channel = client.get_channel(channel_id);
        let message_reference = json::non_null(data, "message_reference").map(MessageReference::from_payload);
        let message_snapshots = match (
            data.get("message_snapshots").and_then(Value::as_array),
            message_reference,
        ) {
            (Some(list), Some(r)) => Some(
                list.iter()
                    .map(|s| {
                        let mut m = s.get("message").cloned().unwrap_or(Value::Null);
                        if let Some(o) = m.as_object_mut() {
                            o.insert(
                                "id".into(),
                                r.message_id.map_or(Value::Null, |i| Value::String(i.to_string())),
                            );
                            o.insert(
                                "channel_id".into(),
                                r.channel_id.map_or(Value::Null, |i| Value::String(i.to_string())),
                            );
                        }
                        MessageSnapshot {
                            guild_id: r.guild_id,
                            message: Box::new(Message::new(&m, client)),
                        }
                    })
                    .collect(),
            ),
            _ => None,
        };
        let author = json::non_null(data, "author").map(|a| {
            if a.get("discriminator").and_then(Value::as_str) != Some("0000") {
                client
                    .users()
                    .update(a, client)
                    .unwrap_or_else(|_| Arc::new(User::new(a, client)))
            } else {
                Arc::new(User::new(a, client))
            }
        });
        let referenced_message = match data.get("referenced_message") {
            None => ReferencedMessage::NotReceived,
            Some(Value::Null) => ReferencedMessage::Deleted,
            Some(r) if !json::is_truthy(r) => ReferencedMessage::NotReceived,
            Some(r) => {
                let ch = json::id(r, "channel_id").and_then(|c| client.get_channel(c));
                ReferencedMessage::Message(match ch.as_ref().and_then(AnyChannel::messages) {
                    Some(cache) => cache
                        .update(r, client)
                        .unwrap_or_else(|_| Arc::new(Message::new(r, client))),
                    None => Arc::new(Message::new(r, client)),
                })
            }
        };
        let guild = channel
            .as_ref()
            .and_then(AnyChannel::guild_id)
            .and_then(|g| client.guilds().get(&g));
        let member = match &guild {
            Some(g) => match json::non_null(data, "member") {
                Some(m) => author.as_ref().and_then(|a| {
                    let mut m = m.clone();
                    if let Some(o) = m.as_object_mut() {
                        o.insert("id".into(), Value::String(a.id.to_string()));
                        if let Some(raw) = data.get("author") {
                            o.insert("user".into(), raw.clone());
                        }
                    }
                    let member = g
                        .members
                        .update(
                            &m,
                            MemberCtx {
                                client,
                                guild: Some((g.id, &g.voice_states)),
                            },
                        )
                        .ok()?;
                    g.sync_voice_member(&member);
                    Some(member)
                }),
                None => author.as_ref().and_then(|a| g.members.get(&a.id)),
            },
            None => None,
        };
        let mut message = Self {
            id: json::id(data, "id").unwrap_or_default(),
            kind: MessageType::from_value(json::uint(data, "type").unwrap_or(0)),
            timestamp: json::timestamp(data, "timestamp").unwrap_or(0),
            channel_id,
            guild_id: json::id(data, "guild_id").or_else(|| guild.as_ref().map(|g| g.id)),
            webhook_id: json::id(data, "webhook_id"),
            content: String::new(),
            reactions: IndexMap::new(),
            message_reference,
            message_snapshots,
            flags: MessageFlags::from_bits_retain(json::uint(data, "flags").unwrap_or(0)),
            author,
            referenced_message,
            interaction_metadata: json::non_null(data, "interaction_metadata")
                .map(|m| parse_interaction_metadata(client, m)),
            nonce: match data.get("nonce") {
                Some(Value::String(s)) => Some(Nonce::String(s.clone())),
                Some(Value::Number(n)) => n.as_i64().map(Nonce::Number),
                _ => None,
            },
            member,
            mention_everyone: false,
            mentions: Vec::new(),
            role_mentions: Vec::new(),
            mention_channels: None,
            actor: None,
            lobby_member: None,
            purchase_notification: None,
            poll: None,
            pinned: None,
            edited_timestamp: None,
            tts: None,
            attachments: Vec::new(),
            embeds: Vec::new(),
            activity: None,
            application: None,
            application_id: None,
            sticker_items: None,
            components: None,
            call: None,
            position: None,
            resolved: None,
            role_subscription_data: None,
            shared_client_theme: None,
            thread: None,
            client: client.handle(),
            seen: json::Seen::default(),
        };
        message.seen.note_table(data, SEEN, true);
        message.update(data, client);
        message
    }

    /// Applies a partial payload (also used by `MESSAGE_UPDATE`).
    pub fn update(&mut self, data: &Value, client: &Client) {
        self.seen.note_table(data, SEEN, false);
        let guild = self.guild_id.and_then(|g| client.guilds().get(&g));
        let channel_guild = client
            .get_channel(self.channel_id)
            .and_then(|c| c.guild_id())
            .and_then(|g| client.guilds().get(&g));
        if json::has(data, "content") {
            self.content = json::string(data, "content").unwrap_or_default();
            self.mention_everyone = json::truthy(data, "mention_everyone").unwrap_or(false);
            self.mentions = data
                .get("mentions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|m| {
                    let user = client.users().add_raw(m, client, false).ok()?;
                    if let (Some(member), Some(g)) = (json::non_null(m, "member"), &channel_guild) {
                        let mut member = member.clone();
                        if let Some(o) = member.as_object_mut() {
                            o.insert("id".into(), Value::String(user.id.to_string()));
                        }
                        if let Ok(member) = g.members.update(
                            &member,
                            MemberCtx {
                                client,
                                guild: Some((g.id, &g.voice_states)),
                            },
                        ) {
                            g.sync_voice_member(&member);
                        }
                    }
                    Some(user)
                })
                .collect();
            self.role_mentions = json::typed(data, "mention_roles").unwrap_or_default();
        }
        if let Some(list) = data.get("mention_channels").and_then(Value::as_array) {
            self.mention_channels = Some(
                list.iter()
                    .map(|c| MessageMentionChannel {
                        guild_id: json::id(c, "guild_id"),
                        id: json::id(c, "id").unwrap_or_default(),
                        name: json::string(c, "name").unwrap_or_default(),
                        kind: json::uint(c, "type").map(Into::into),
                    })
                    .collect(),
            );
        }
        if let Some(actor) = json::non_null(data, "actor") {
            self.actor = client.users().update(actor, client).ok();
        }
        if let Some(lm) = data.get("lobby_member") {
            self.lobby_member = Some(MessageLobbyMember {
                additional_name: json::string(lm, "additional_name"),
            });
        }
        if let Some(pn) = data.get("purchase_notification") {
            self.purchase_notification = Some(MessagePurchaseNotification {
                guild_product_purchase: json::non_null(pn, "guild_product_purchase").map(|p| GuildProductPurchase {
                    listing_id: json::id(p, "listing_id"),
                    product_name: json::string(p, "product_name"),
                }),
                kind: json::uint(pn, "type"),
            });
        }
        if json::has(data, "poll") {
            self.poll = json::non_null(data, "poll").map(Poll::from_payload);
        }
        if json::has(data, "pinned") {
            self.pinned = json::truthy(data, "pinned");
        }
        if json::non_null(data, "edited_timestamp").is_some() {
            self.edited_timestamp = json::timestamp(data, "edited_timestamp");
        }
        if json::has(data, "tts") {
            self.tts = data.get("tts").and_then(Value::as_bool);
        }
        if json::has(data, "attachments") {
            self.attachments = json::typed(data, "attachments").unwrap_or_default();
        }
        if json::has(data, "embeds") {
            self.embeds = json::typed(data, "embeds").unwrap_or_default();
        }
        if json::has(data, "flags") {
            self.flags = MessageFlags::from_bits_retain(json::uint(data, "flags").unwrap_or(0));
        }
        if json::has(data, "activity") {
            self.activity = json::typed(data, "activity");
        }
        if json::has(data, "application") {
            self.application = json::typed(data, "application");
        }
        if json::has(data, "application_id") {
            self.application_id = json::id(data, "application_id");
        }
        for r in data.get("reactions").and_then(Value::as_array).into_iter().flatten() {
            let emoji = r.get("emoji").cloned().unwrap_or(Value::Null);
            let key = reaction_key(&emoji);
            if let Ok(reaction) = serde_json::from_value::<Reaction>(r.clone()) {
                self.reactions.insert(key, Reaction { kind: None, ..reaction });
            }
        }
        if let Some(items) = data.get("sticker_items").and_then(Value::as_array) {
            self.sticker_items = Some(
                items
                    .iter()
                    .filter_map(|s| {
                        if let Some(u) = json::non_null(s, "user") {
                            let _ = client.users().update(u, client);
                        }
                        serde_json::from_value(s.clone()).ok()
                    })
                    .collect(),
            );
        }
        if json::has(data, "components") {
            self.components = json::typed(data, "components");
        }
        if let Some(call) = data.get("call") {
            self.call = Some(MessageCall {
                ended_timestamp: json::timestamp(call, "ended_timestamp"),
                participants: json::typed(call, "participants").unwrap_or_default(),
            });
        }
        if json::has(data, "position") {
            self.position = json::uint(data, "position");
        }
        if let Some(resolved) = data.get("resolved") {
            let guild = channel_guild.clone().or_else(|| guild.clone());
            let mut r = MessageResolved::default();
            if let Some(users) = resolved.get("users").and_then(Value::as_object) {
                let c = Collection::new(None);
                for u in users.values() {
                    if let Ok(user) = client.users().update(u, client) {
                        c.set((*user).clone());
                    }
                }
                r.users = Some(c);
            }
            if let (Some(members), Some(g)) = (resolved.get("members").and_then(Value::as_object), &guild) {
                let c = Collection::new(None);
                for (id, m) in members {
                    let mut m = m.clone();
                    if let Some(o) = m.as_object_mut() {
                        o.insert("id".into(), Value::String(id.clone()));
                        o.insert("user".into(), serde_json::json!({ "id": id }));
                    }
                    if let Ok(member) = g.members.update(
                        &m,
                        MemberCtx {
                            client,
                            guild: Some((g.id, &g.voice_states)),
                        },
                    ) {
                        g.sync_voice_member(&member);
                        c.set((*member).clone());
                    }
                }
                r.members = Some(c);
            }
            if let Some(roles) = resolved.get("roles").and_then(Value::as_object) {
                let c = Collection::new(None);
                let gid = guild.as_ref().map(|g| g.id).or(self.guild_id).unwrap_or_default();
                for role in roles.values() {
                    c.set(Role::new(role, gid, client));
                }
                r.roles = Some(c);
            }
            if let Some(channels) = resolved.get("channels").and_then(Value::as_object) {
                r.channels = Some(
                    channels
                        .iter()
                        .map(|(id, ch)| {
                            id.parse()
                                .ok()
                                .and_then(|id| client.get_channel(id))
                                .map(AnyChannel::without_messages)
                                .unwrap_or_else(|| AnyChannel::Unknown(Channel::new(ch, client)))
                        })
                        .collect(),
                );
            }
            self.resolved = Some(r);
        }
        if let Some(rs) = data.get("role_subscription_data") {
            self.role_subscription_data = Some(RoleSubscriptionData {
                is_renewal: rs.get("is_renewal").and_then(Value::as_bool).unwrap_or(false),
                role_subscription_listing_id: json::id(rs, "role_subscription_listing_id"),
                tier_name: json::string(rs, "tier_name").unwrap_or_default(),
                total_months_subscribed: json::uint(rs, "total_months_subscribed").unwrap_or(0),
            });
        }
        if json::has(data, "shared_client_theme") {
            self.shared_client_theme = json::non_null(data, "shared_client_theme").map(|t| SharedClientTheme {
                base_mix: json::uint(t, "base_mix").unwrap_or(0),
                base_theme: json::uint(t, "base_theme").map(Into::into),
                colors: json::typed(t, "colors").unwrap_or_default(),
                gradient_angle: json::uint(t, "gradient_angle").unwrap_or(0),
            });
        }
        if let Some(thread) = json::non_null(data, "thread") {
            let id: Option<ChannelId> = json::id(thread, "id");
            let cached = id
                .and_then(|i| client.thread_guild_id(i))
                .and_then(|g| client.guilds().get(&g));
            self.thread = Some(Box::new(match (cached, id) {
                // The thread can leave the cache between the lookup and the update (another shard
                // task handles THREAD_DELETE), so a failed update falls back to the payload.
                (Some(g), Some(i)) => match g.threads.modify(&i, |t| t.update(thread)) {
                    Some(t) => AnyChannel::from((*t).clone()).without_messages(),
                    None => AnyChannel::from_payload(thread, client),
                },
                _ => AnyChannel::from_payload(thread, client),
            }));
        }
    }

    /// The cached channel of the message (Eris keeps the channel object, or `{ id }` when it is
    /// not cached).
    pub fn channel(&self) -> Option<AnyChannel> {
        self.client.get()?.get_channel(self.channel_id)
    }

    /// Channel ids mentioned in the content (`<#id>`), in order, computed from the current
    /// content on each call.
    pub fn channel_mentions(&self) -> Vec<ChannelId> {
        let re = Regex::new(r"<#([0-9]+)>").expect("valid regex");
        re.captures_iter(&self.content)
            .filter_map(|c| c[1].parse().ok())
            .collect()
    }

    /// The content with custom emojis, user, role and channel mentions replaced by names.
    pub fn clean_content(&self) -> Result<String> {
        let client = self.client.require()?;
        let emoji = Regex::new(r"<a?(:\w+:)[0-9]+>").expect("valid regex");
        let mut clean = emoji.replace_all(&self.content, "$1").into_owned();
        let guild = client
            .get_channel(self.channel_id)
            .and_then(|c| c.guild_id())
            .and_then(|g| client.guilds().get(&g));
        let nick_of = |id: UserId| {
            guild
                .as_ref()
                .and_then(|g| g.members.get(&id))
                .and_then(|m| m.nick.clone())
        };
        if let Some(author) = &self.author {
            let name = nick_of(author.id).unwrap_or_else(|| author.username.clone());
            let re = Regex::new(&format!("<@!?{}>", author.id)).expect("valid regex");
            clean = re
                .replace_all(&clean, regex_lite::NoExpand(&format!("@{name}")))
                .into_owned();
        }
        for mention in &self.mentions {
            let re = Regex::new(&format!("<@!?{}>", mention.id)).expect("valid regex");
            if let Some(nick) = nick_of(mention.id) {
                clean = re
                    .replace_all(&clean, regex_lite::NoExpand(&format!("@{nick}")))
                    .into_owned();
            }
            clean = re
                .replace_all(&clean, regex_lite::NoExpand(&format!("@{}", mention.username)))
                .into_owned();
        }
        if let Some(g) = &guild {
            for role_id in &self.role_mentions {
                let name = g
                    .roles
                    .get(role_id)
                    .map_or_else(|| "deleted-role".to_string(), |r| r.name.clone());
                clean = clean.replace(&format!("<@&{role_id}>"), &format!("@{name}"));
            }
        }
        for id in self.channel_mentions() {
            if let Some(ch) = client.get_channel(id)
                && let Some(name) = ch.name()
            {
                clean = clean.replacen(&ch.mention(), &format!("#{name}"), 1);
            }
        }
        Ok(clean)
    }

    /// The link of the message in the Discord client (`@me` for DMs).
    pub fn jump_link(&self) -> String {
        let guild = self.guild_id.map_or_else(|| "@me".to_string(), |g| g.to_string());
        format!(
            "{}{}",
            endpoints::CLIENT_URL,
            endpoints::message_link(guild, self.channel_id, self.id)
        )
    }
}

impl ToJson for Message {
    fn to_json(&self) -> Value {
        let users = |list: &[Arc<User>]| Value::Array(list.iter().map(|u| u.to_json()).collect());
        let mut out = JsonOut::with_id(self.id.get());
        // In Eris's order: referencedMessage after reactions, thread after stickerItems.
        let referenced = match &self.referenced_message {
            ReferencedMessage::NotReceived => None,
            ReferencedMessage::Deleted => Some(Value::Null),
            ReferencedMessage::Message(m) => Some(m.to_json()),
        };
        let thread = self.thread.as_ref().map(|t| t.to_json());
        let r = |key| self.seen.has_json(SEEN, key);
        // The mentions are assigned with the content only.
        let mentions = r("content").then(|| users(&self.mentions));
        out.seen("activity", self.activity.as_ref(), r("activity"))
            .seen("application", self.application.as_ref(), r("application"))
            .seen("attachments", r("attachments").then_some(&self.attachments), false)
            // Assigned only from a truthy `author`.
            .opt("author", self.author.as_ref().map(|u| u.to_json()).as_ref())
            .opt("call", self.call.as_ref())
            .put("content", &self.content)
            .opt("editedTimestamp", self.edited_timestamp.as_ref())
            .seen("embeds", r("embeds").then_some(&self.embeds), false)
            .put("flags", &self.flags)
            .opt("guildID", self.guild_id.as_ref())
            .put("interactionMetadata", &self.interaction_metadata)
            .put_json("member", self.member.as_ref().map_or(Value::Null, |m| m.to_json()))
            .seen("mentionEveryone", r("content").then_some(&self.mention_everyone), false)
            .seen("mentions", mentions.as_ref(), false)
            .put("messageReference", &self.message_reference)
            .seen("nonce", self.nonce.as_ref(), r("nonce"))
            .opt("pinned", self.pinned.as_ref())
            .opt("poll", self.poll.as_ref())
            .seen("position", self.position.as_ref(), r("position"))
            .put("reactions", &self.reactions)
            .seen("referencedMessage", referenced.as_ref(), false)
            .seen("roleMentions", r("content").then_some(&self.role_mentions), false)
            .opt("roleSubscriptionData", self.role_subscription_data.as_ref())
            .seen(
                "sharedClientTheme",
                self.shared_client_theme.as_ref(),
                r("sharedClientTheme"),
            )
            .opt("stickerItems", self.sticker_items.as_ref())
            .opt("thread", thread.as_ref())
            .put("timestamp", &self.timestamp)
            .seen("tts", self.tts.as_ref(), r("tts"))
            .put("type", &self.kind)
            .opt("webhookID", self.webhook_id.as_ref())
            .build()
    }
}

impl Cached for Message {
    type Key = MessageId;
    const NAME: &'static str = "Message";
    fn key(&self) -> MessageId {
        self.id
    }
}

impl FromPayload for Message {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<MessageId> {
        json::id(data, "id")
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, client: &Client) {
        self.update(data, client);
    }
}

/// The key of a reaction in a message's reactions: `name:id` for a custom emoji, the name for a
/// unicode one. The name is written like a JavaScript template literal writes it, so a deleted
/// custom emoji (`name: null`) gives `null:<id>` as in Eris.
pub(crate) fn reaction_key(emoji: &Value) -> String {
    let name = match emoji.get("name") {
        Some(Value::String(name)) => name.as_str(),
        Some(Value::Null) => "null",
        Some(_) | None => "undefined",
    };
    match json::id::<crate::id::EmojiId>(emoji, "id") {
        Some(id) => format!("{name}:{id}"),
        None => name.to_string(),
    }
}
