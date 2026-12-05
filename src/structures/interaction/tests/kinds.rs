//! The payload of each interaction kind: its channel, data, member, user and message.

use serde_json::{Value, json};

use super::{cache_guild, payload, user, with};
use crate::client::{Client, ClientOptions};
use crate::constants::{ApplicationCommandOptionType, ApplicationCommandType, ComponentType};
use crate::id::{AttachmentId, ChannelId, GuildId, MessageId, RoleId, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::interaction::*;
use crate::types::application_command::OptionValue;

fn client() -> Client {
    let c = Client::new("Bot t", ClientOptions::default()).expect("valid options");
    cache_guild(&c);
    c
}

fn member(nick: &str) -> Value {
    json!({ "user": user(10, "alice"), "roles": [], "joined_at": "2024-01-01T00:00:00Z", "nick": nick })
}

/// The resolved data of a command, component or modal: user 12, member 11, role 110, channel
/// 250 and attachment 1400.
fn resolved() -> Value {
    json!({
        "users": { "12": user(12, "carol"), "11": user(11, "bob") },
        "members": { "11": { "roles": ["110"], "joined_at": "2024-01-01T00:00:00Z", "nick": "Bobby" } },
        "roles": { "110": { "id": "110", "name": "Mods", "permissions": "8", "position": 1 } },
        "channels": { "250": { "id": "250", "type": 0, "name": "other", "permissions": "1024" } },
        "attachments": { "1400": { "id": "1400", "filename": "a.png", "size": 1, "url": "u", "proxy_url": "p" } },
    })
}

fn check_resolved(c: &Client, r: &InteractionResolvedData) {
    assert_eq!(r.users.as_ref().unwrap()[&UserId::new(12)].username, "carol");
    assert!(c.users().has(&UserId::new(12)), "resolved users are cached");
    let bob = &r.members.as_ref().unwrap()[&UserId::new(11)];
    assert_eq!((bob.id, bob.nick.as_deref()), (UserId::new(11), Some("Bobby")));
    let guild = c.guilds().get(&GuildId::new(100)).unwrap();
    assert_eq!(
        guild.members.get(&UserId::new(11)).unwrap().nick.as_deref(),
        Some("Bobby")
    );
    let role = &r.roles.as_ref().unwrap()[&RoleId::new(110)];
    assert_eq!((role.name.as_str(), role.guild_id), ("Mods", GuildId::new(100)));
    let channel = &r.channels.as_ref().unwrap()[&ChannelId::new(250)];
    assert!(matches!(channel.channel, AnyChannel::Text(_)));
    assert_eq!(channel.permissions.as_ref().map(|p| p.allow.bits()), Some(1024));
    assert_eq!(
        r.attachments.as_ref().unwrap()[&AttachmentId::new(1400)].filename,
        "a.png"
    );
}

// parity: CommandInteraction.constructor:channel, CommandInteraction.constructor:data-copy, CommandInteraction.constructor:resolved-users, CommandInteraction.constructor:resolved-members, CommandInteraction.constructor:resolved-roles, CommandInteraction.constructor:resolved-channels, CommandInteraction.constructor:resolved-attachments-raw, CommandInteraction.constructor:resolved-messages, CommandInteraction.constructor:no-resolved, CommandInteraction.constructor:guild-id-partial, CommandInteraction.constructor:member, CommandInteraction.constructor:user
#[tokio::test]
async fn command_interaction() {
    let c = client();
    let mut resolved = resolved();
    resolved["messages"] = json!({ "900": { "id": "900", "channel_id": "200", "content": "target", "timestamp": "2024-01-01T00:00:00Z", "author": user(12, "carol") } });
    let data = with(
        payload(2),
        json!({
            "guild_id": "100", "channel_id": "200", "member": member("Ally"),
            "data": { "id": "5", "name": "inspect", "type": 3, "target_id": "900", "guild_id": "100", "resolved": resolved,
                      "options": [{ "name": "group", "type": 2, "options": [{ "name": "sub", "type": 1, "options": [
                          { "name": "n", "type": 10, "value": 1.5, "focused": true }] }] }] },
        }),
    );
    let i = CommandInteraction::new(&data, &c);
    assert!(matches!(&i.channel, InteractionChannel::Cached(AnyChannel::Text(t)) if t.id.get() == 200));
    assert_eq!(i.guild_id, Some(GuildId::new(100)));
    assert_eq!(i.member.as_ref().unwrap().nick.as_deref(), Some("Ally"));
    assert!(i.user.is_none());
    assert_eq!(
        (i.data.id.get(), i.data.name.as_str(), i.data.kind),
        (5, "inspect", ApplicationCommandType::Message)
    );
    assert_eq!(i.data.target_id.map(|t| t.get()), Some(900));
    assert_eq!(i.data.guild_id, Some(GuildId::new(100)));
    let group = &i.data.options.as_ref().unwrap()[0];
    assert_eq!(group.kind, ApplicationCommandOptionType::SubCommandGroup);
    let leaf = &group.options.as_ref().unwrap()[0].options.as_ref().unwrap()[0];
    assert_eq!(
        (leaf.value.clone(), leaf.focused),
        (Some(OptionValue::Number(1.5)), Some(true))
    );
    let r = i.data.resolved.as_ref().unwrap();
    check_resolved(&c, r);
    assert_eq!(r.messages.as_ref().unwrap()[&MessageId::new(900)].content, "target");
    // Outside a guild: an uncached channel, the user, no resolved data.
    let dm = CommandInteraction::new(
        &with(
            payload(2),
            json!({ "channel_id": "20", "user": user(14, "eve"), "data": { "id": "5", "name": "x", "type": 1 } }),
        ),
        &c,
    );
    assert!(matches!(dm.channel, InteractionChannel::Uncached { id } if id.get() == 20));
    assert_eq!(dm.user.as_ref().map(|u| u.username.as_str()), Some("eve"));
    assert!(c.users().has(&UserId::new(14)));
    assert!(dm.guild_id.is_none() && dm.member.is_none() && dm.data.resolved.is_none());
}

// parity: ComponentInteraction.constructor:channel, ComponentInteraction.constructor:data-copy, ComponentInteraction.constructor:resolved-users, ComponentInteraction.constructor:resolved-members, ComponentInteraction.constructor:resolved-roles, ComponentInteraction.constructor:resolved-channels, ComponentInteraction.constructor:resolved-attachments-raw, ComponentInteraction.constructor:no-resolved, ComponentInteraction.constructor:guild-id-partial, ComponentInteraction.constructor:member, ComponentInteraction.constructor:message, ComponentInteraction.constructor:user
#[tokio::test]
async fn component_interaction() {
    let c = client();
    let data = with(
        payload(3),
        json!({
            "guild_id": "100", "channel_id": "200", "member": member("Ally"),
            "message": { "id": "901", "channel_id": "200", "content": "pick", "timestamp": "2024-01-01T00:00:00Z", "author": user(1, "bot"),
                         "components": [{ "type": 1, "components": [{ "type": 5, "custom_id": "who" }] }] },
            "data": { "component_type": 5, "custom_id": "who", "values": ["12"], "resolved": resolved(), "id": 7 },
        }),
    );
    let i = ComponentInteraction::new(&data, &c);
    assert_eq!(i.channel.id().get(), 200);
    assert_eq!(i.guild_id, Some(GuildId::new(100)));
    assert_eq!(i.member.as_ref().unwrap().nick.as_deref(), Some("Ally"));
    assert_eq!(
        (i.data.component_type, i.data.custom_id.as_str()),
        (ComponentType::UserSelect, "who")
    );
    assert_eq!(i.data.values.as_deref(), Some(&["12".to_string()][..]));
    // The other keys are kept as received (Eris keeps the whole object).
    assert_eq!(i.data.extra.get("id"), Some(&json!(7)));
    check_resolved(&c, i.data.resolved.as_ref().unwrap());
    let message = i.message.as_ref().expect("the message");
    assert_eq!(
        (message.id.get(), message.components.as_ref().map(Vec::len)),
        (901, Some(1))
    );
    let button = ComponentInteraction::new(
        &with(
            payload(3),
            json!({ "channel_id": "20", "user": user(14, "eve"), "data": { "component_type": 2, "custom_id": "ok" } }),
        ),
        &c,
    );
    assert!(button.data.resolved.is_none() && button.data.values.is_none() && button.message.is_none());
    assert_eq!(button.user.as_ref().map(|u| u.id), Some(UserId::new(14)));
    assert!(button.guild_id.is_none() && button.member.is_none());
}

// parity: ModalSubmitInteraction.constructor:channel, ModalSubmitInteraction.constructor:data-copy, ModalSubmitInteraction.constructor:resolved-users, ModalSubmitInteraction.constructor:resolved-members, ModalSubmitInteraction.constructor:resolved-roles, ModalSubmitInteraction.constructor:resolved-channels, ModalSubmitInteraction.constructor:resolved-attachments-raw, ModalSubmitInteraction.constructor:no-resolved, ModalSubmitInteraction.constructor:guild-id-partial, ModalSubmitInteraction.constructor:member, ModalSubmitInteraction.constructor:message-not-read, ModalSubmitInteraction.constructor:user
#[tokio::test]
async fn modal_submit_interaction() {
    let c = client();
    let data = with(
        payload(5),
        json!({
            "guild_id": "100", "channel_id": "200", "member": member("Ally"),
            "message": { "id": "901", "channel_id": "200", "content": "x", "timestamp": "2024-01-01T00:00:00Z" },
            "data": { "custom_id": "form", "resolved": resolved(), "components": [
                { "type": 1, "id": 20, "components": [{ "type": 4, "custom_id": "legacy", "value": "old style" }] },
                { "type": 18, "id": 2, "component": { "type": 4, "id": 3, "custom_id": "name", "value": "Ann" } },
                { "type": 10, "id": 4 },
                { "type": 18, "id": 5, "component": { "type": 3, "id": 6, "custom_id": "pick", "values": ["a"] } },
                { "type": 18, "id": 7, "component": { "type": 19, "id": 8, "custom_id": "files", "values": ["1400"] } },
                { "type": 18, "id": 9, "component": { "type": 21, "id": 10, "custom_id": "radio", "value": null } },
                { "type": 18, "id": 11, "component": { "type": 22, "id": 12, "custom_id": "boxes", "values": ["x", "y"] } },
                { "type": 18, "id": 13, "component": { "type": 23, "id": 14, "custom_id": "agree", "value": true } },
                { "type": 77, "future": 1 },
            ] },
        }),
    );
    let i = ModalSubmitInteraction::new(&data, &c);
    assert_eq!(i.channel.id().get(), 200);
    assert_eq!(i.guild_id, Some(GuildId::new(100)));
    assert!(i.member.is_some() && i.user.is_none());
    assert_eq!(i.data.custom_id, "form");
    check_resolved(&c, i.data.resolved.as_ref().unwrap());
    let fields = i.data.fields();
    assert_eq!(fields.len(), 7);
    assert_eq!(
        i.data.field("name"),
        Some(&ModalSubmitComponent::TextInput {
            custom_id: "name".into(),
            id: Some(3),
            value: "Ann".into()
        })
    );
    assert!(
        matches!(i.data.field("legacy"), Some(ModalSubmitComponent::TextInput { value, .. }) if value == "old style")
    );
    assert!(matches!(
        i.data.components[0],
        ModalSubmitComponent::ActionRow { id: Some(20), .. }
    ));
    assert!(matches!(
        i.data.field("pick"),
        Some(ModalSubmitComponent::SelectMenu {
            kind: ComponentType::StringSelect,
            ..
        })
    ));
    assert!(matches!(
        i.data.field("radio"),
        Some(ModalSubmitComponent::RadioGroup { value: None, .. })
    ));
    assert!(matches!(
        i.data.field("agree"),
        Some(ModalSubmitComponent::Checkbox { value: true, .. })
    ));
    assert!(matches!(
        i.data.components.last(),
        Some(ModalSubmitComponent::Unknown(_))
    ));
    let dm = ModalSubmitInteraction::new(
        &with(
            payload(5),
            json!({ "channel_id": "20", "user": user(14, "eve"), "data": { "custom_id": "f", "components": [] } }),
        ),
        &c,
    );
    assert!(dm.data.resolved.is_none() && dm.member.is_none() && dm.guild_id.is_none());
    assert_eq!(dm.user.as_ref().map(|u| u.id), Some(UserId::new(14)));
}

// parity: AutocompleteInteraction.constructor:channel, AutocompleteInteraction.constructor:data-raw, AutocompleteInteraction.constructor:guild-id-partial, AutocompleteInteraction.constructor:member, AutocompleteInteraction.constructor:user
#[tokio::test]
async fn autocomplete_interaction() {
    let c = client();
    let data = with(
        payload(4),
        json!({
            "guild_id": "100", "channel_id": "200", "member": member("Ally"),
            "data": { "id": "5", "name": "search", "type": 1, "options": [{ "name": "q", "type": 3, "value": "ru", "focused": true }],
                      "resolved": { "users": {} } },
        }),
    );
    let i = AutocompleteInteraction::new(&data, &c);
    assert_eq!(
        i.data.as_ref().unwrap().extra["resolved"],
        json!({ "users": {} }),
        "kept as received"
    );
    assert_eq!(i.channel.id().get(), 200);
    assert_eq!(i.guild_id, Some(GuildId::new(100)));
    assert_eq!(i.member.as_ref().unwrap().nick.as_deref(), Some("Ally"));
    let d = i.data.as_ref().expect("data");
    assert_eq!(
        (d.name.as_str(), d.options[0].value.clone()),
        ("search", Some(OptionValue::String("ru".into())))
    );
    let dm = AutocompleteInteraction::new(
        &with(
            payload(4),
            json!({ "channel_id": "20", "user": user(14, "eve"), "data": { "id": "5", "name": "s", "type": 1, "options": [] } }),
        ),
        &c,
    );
    assert!(matches!(dm.channel, InteractionChannel::Uncached { .. }));
    assert!(dm.guild_id.is_none() && dm.member.is_none());
    assert_eq!(dm.user.as_ref().map(|u| u.id), Some(UserId::new(14)));
}

// parity: UnknownInteraction.constructor:channel, UnknownInteraction.constructor:data-raw, UnknownInteraction.constructor:guild-id-partial, UnknownInteraction.constructor:member, UnknownInteraction.constructor:message, UnknownInteraction.constructor:user
#[tokio::test]
async fn unknown_interaction() {
    let c = client();
    let data = with(
        payload(99),
        json!({
            "guild_id": "100", "channel_id": "200", "member": member("Ally"), "data": { "anything": [1, 2] },
            "message": { "id": "901", "channel_id": "200", "content": "x", "timestamp": "2024-01-01T00:00:00Z" },
        }),
    );
    let i = UnknownInteraction::new(&data, &c);
    assert_eq!(i.channel.as_ref().map(|ch| ch.id().get()), Some(200));
    assert_eq!(i.data, Some(json!({ "anything": [1, 2] })));
    assert_eq!(i.guild_id, Some(GuildId::new(100)));
    assert_eq!(i.member.as_ref().unwrap().nick.as_deref(), Some("Ally"));
    assert_eq!(i.message.as_ref().map(|m| m.id.get()), Some(901));
    let bare = UnknownInteraction::new(&with(payload(99), json!({ "user": user(14, "eve") })), &c);
    assert!(bare.channel.is_none() && bare.data.is_none() && bare.message.is_none() && bare.guild_id.is_none());
    assert_eq!(bare.user.as_ref().map(|u| u.id), Some(UserId::new(14)));
}
