//! The common fields of the interactions, `Interaction.from`, and the resolution of channels,
//! guilds and members.

use std::sync::Arc;

use serde_json::json;

use super::{cache_guild, payload, user, with};
use crate::client::{Client, ClientOptions};
use crate::constants::{ChannelType, InteractionContextType, InteractionType};
use crate::id::{ChannelId, GuildId, RoleId, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::interaction::*;
use crate::util::collection::ToJson;

fn client() -> Client {
    Client::new("Bot t", ClientOptions::default()).expect("valid options")
}

// parity: Interaction.constructor:base-fields, Interaction.constructor:acknowledged-false, Interaction.constructor:app-permissions, Interaction.constructor:attachment-size-limit, Interaction.constructor:integration-owners, Interaction.constructor:context, Interaction.constructor:entitlements, Interaction.constructor:guild-locale-partial, Interaction.constructor:locale-partial, Interaction.update:acknowledged, PingInteraction.constructor:base
#[tokio::test]
async fn common_fields() {
    let c = client();
    let full = with(
        payload(1),
        json!({
            "app_permissions": "8", "attachment_size_limit": 1024,
            "authorizing_integration_owners": { "0": "100", "1": "10" }, "context": 1,
            "entitlements": [{ "id": "50", "sku_id": "51", "application_id": "7", "type": 8, "deleted": false }],
            "guild_locale": "de", "locale": "fr",
        }),
    );
    let ping = PingInteraction::new(&full, &c);
    assert_eq!(
        (ping.id.get(), ping.application_id.get(), ping.token.as_str()),
        (1, 7, "tok")
    );
    assert_eq!((ping.kind, ping.version), (InteractionType::Ping, 1));
    assert!(!ping.acknowledged());
    assert_eq!(ping.app_permissions.as_ref().map(|p| p.allow.bits()), Some(8));
    assert_eq!(ping.attachment_size_limit, Some(1024));
    let owners = ping.authorizing_integration_owners;
    assert_eq!(
        (
            owners.guild_install.map(|g| g.get()),
            owners.user_install.map(|u| u.get())
        ),
        (Some(100), Some(10))
    );
    assert_eq!(ping.context, Some(InteractionContextType::BotDm));
    assert_eq!(ping.entitlements.len(), 1);
    assert_eq!(ping.entitlements[0].id.get(), 50);
    assert_eq!(
        (ping.guild_locale.as_deref(), ping.locale.as_deref()),
        (Some("de"), Some("fr"))
    );
    let copy = ping.clone();
    ping.update();
    assert!(ping.acknowledged());
    assert!(copy.acknowledged(), "a clone shares the acknowledged flag");
    assert_eq!(ping.to_string(), "[PingInteraction 1]");

    let bare = PingInteraction::new(&payload(1), &c);
    assert!(bare.app_permissions.is_none() && bare.attachment_size_limit.is_none());
    assert_eq!(bare.authorizing_integration_owners, Default::default());
    assert_eq!(bare.context, None);
    assert!(bare.entitlements.is_empty());
    assert!(bare.guild_locale.is_none() && bare.locale.is_none());
}

// parity: Interaction.static:from:ping, Interaction.static:from:command, Interaction.static:from:component, Interaction.static:from:autocomplete, Interaction.static:from:modal-submit, Interaction.static:from:unknown
#[tokio::test]
async fn from_builds_the_kind_of_the_type() {
    let c = client();
    let mut warnings = c.subscribe();
    let kinds: Vec<_> = [1, 2, 3, 4, 5, 6]
        .into_iter()
        .map(|t| Interaction::from_payload(&with(payload(t), json!({ "channel_id": "20", "data": {} })), &c))
        .collect();
    assert!(matches!(kinds[0], Interaction::Ping(_)));
    assert!(matches!(kinds[1], Interaction::Command(_)));
    assert!(matches!(kinds[2], Interaction::Component(_)));
    assert!(matches!(kinds[3], Interaction::Autocomplete(_)));
    assert!(matches!(kinds[4], Interaction::ModalSubmit(_)));
    let Interaction::Unknown(unknown) = &kinds[5] else {
        panic!("an unknown interaction");
    };
    assert_eq!(unknown.kind, InteractionType::SocialLayerSkuPurchaseEligibility);
    assert_eq!(unknown.data, Some(json!({})));
    let warn = warnings.try_recv().expect("a warning");
    assert!(
        matches!(&*warn, crate::events::Event::Warn { message, .. } if message.starts_with("Unknown interaction type: 6\n{")
            && message.contains(r#""token":"[REDACTED]""#) && !message.contains("tok\"")),
        "{warn:?}"
    );
    assert_eq!(kinds[1].id.get(), 1);
    // Each kind prints its own class name, and its JSON form is Base's { id, createdAt }.
    assert_eq!(kinds[1].to_string(), "[CommandInteraction 1]");
    assert_eq!(kinds[4].to_string(), "[ModalSubmitInteraction 1]");
    for kind in &kinds {
        assert_eq!(kind.to_json(), json!({ "id": "1", "createdAt": 1420070400000u64 }));
    }
    let Interaction::Command(command) = &kinds[1] else {
        unreachable!()
    };
    assert_eq!(command.to_json(), kinds[1].to_json());
}

// parity: Interaction._resolveChannel:typed-channel, Interaction._resolveChannel:guild-id-filled, Interaction._resolveChannel:overwrites-copied, Interaction._resolveChannel:thread-no-overwrites, Interaction._resolveChannel:dm-without-recipients, Interaction._resolveChannel:permissions, Interaction._resolveChannel:app-permissions
#[tokio::test]
async fn resolved_channels() {
    let c = client();
    cache_guild(&c);
    let data = with(payload(2), json!({ "guild_id": "100" }));
    let base = InteractionBase::new(&data, &c);
    // A cached text channel: typed, in the interaction's guild, with a copy of its overwrites.
    let text = base.resolve_channel(
        &json!({ "id": "200", "type": 0, "name": "general", "permissions": "3072", "app_permissions": "8" }),
        &data,
        &c,
    );
    assert!(matches!(text.channel, AnyChannel::Text(_)));
    assert_eq!(text.channel.guild_id(), Some(GuildId::new(100)));
    let copy = text.channel.permission_overwrites().cloned().expect("overwrites");
    assert!(copy.has(&RoleId::new(110).into()));
    copy.remove(&RoleId::new(110).into());
    let cached = c.get_channel(ChannelId::new(200)).unwrap();
    assert!(
        cached.permission_overwrites().unwrap().has(&RoleId::new(110).into()),
        "the cache is untouched"
    );
    assert_eq!(text.permissions.as_ref().map(|p| p.allow.bits()), Some(3072));
    assert_eq!(text.app_permissions.as_ref().map(|p| p.allow.bits()), Some(8));
    // An uncached channel gets empty overwrites; a thread gets none.
    let voice = base.resolve_channel(&json!({ "id": "250", "type": 2, "name": "v" }), &data, &c);
    assert_eq!(voice.channel.kind(), ChannelType::GuildVoice);
    assert_eq!(voice.channel.permission_overwrites().map(|o| o.len()), Some(0));
    assert!(voice.permissions.is_none() && voice.app_permissions.is_none());
    let thread = base.resolve_channel(
        &json!({ "id": "300", "type": 11, "name": "t", "parent_id": "200",
                 "thread_metadata": { "archived": false, "auto_archive_duration": 60, "archive_timestamp": "2024-01-01T00:00:00Z", "locked": false } }),
        &data,
        &c,
    );
    assert!(matches!(thread.channel, AnyChannel::PublicThread(_)));
    assert!(thread.channel.permission_overwrites().is_none());
    // A DM without recipients is a bare channel; with recipients, a DM channel.
    let dm = base.resolve_channel(&json!({ "id": "400", "type": 1 }), &data, &c);
    assert!(matches!(&dm.channel, AnyChannel::Unknown(ch) if ch.kind == ChannelType::Dm));
    let group = base.resolve_channel(&json!({ "id": "401", "type": 3, "name": "g" }), &data, &c);
    assert!(matches!(group.channel, AnyChannel::Unknown(_)));
    let full_dm = base.resolve_channel(
        &json!({ "id": "402", "type": 1, "recipients": [user(12, "carol")] }),
        &data,
        &c,
    );
    assert!(matches!(full_dm.channel, AnyChannel::Dm(_)));
}

// parity: Interaction._resolveGuild:channel-guild, Interaction._resolveGuild:cached-guild, Interaction._resolveGuild:partial-guild
#[tokio::test]
async fn resolved_guilds() {
    let c = client();
    cache_guild(&c);
    let cached = c.guilds().get(&GuildId::new(100)).unwrap();
    // The guild of the cached channel, whatever guild_id says.
    let data = with(payload(2), json!({ "guild_id": "999", "channel_id": "200" }));
    let base = InteractionBase::new(&data, &c);
    let channel = InteractionChannel::of(&data, &c);
    assert!(Arc::ptr_eq(&base.resolve_guild(Some(&channel), &data, &c), &cached));
    // The cached guild of guild_id.
    let data = with(payload(2), json!({ "guild_id": "100", "channel_id": "20" }));
    let channel = InteractionChannel::of(&data, &c);
    assert!(matches!(channel, InteractionChannel::Uncached { id } if id.get() == 20));
    assert!(Arc::ptr_eq(&base.resolve_guild(Some(&channel), &data, &c), &cached));
    // Otherwise a partial guild, built once.
    let data = with(
        payload(2),
        json!({ "guild_id": "555", "guild": { "id": "555", "locale": "fr", "features": ["X"] } }),
    );
    let base = InteractionBase::new(&data, &c);
    let partial = base.resolve_guild(None, &data, &c);
    assert_eq!(partial.id, GuildId::new(555));
    assert_eq!(partial.features.len(), 1);
    assert!(Arc::ptr_eq(&partial, &base.resolve_guild(None, &data, &c)));
    assert!(
        c.guilds().get(&GuildId::new(555)).is_none(),
        "the partial guild is not cached"
    );
}

// parity: Interaction._resolveMember:id-from-user, Interaction._resolveMember:cached-update
#[tokio::test]
async fn resolved_members() {
    let c = client();
    cache_guild(&c);
    let data = with(payload(2), json!({ "guild_id": "100" }));
    let base = InteractionBase::new(&data, &c);
    let member = base
        .resolve_member(
            &json!({ "user": user(10, "alice"), "roles": [], "joined_at": "2024-01-01T00:00:00Z", "nick": "new" }),
            None,
            &data,
            &c,
        )
        .expect("a member");
    assert_eq!(member.id, UserId::new(10));
    let guild = c.guilds().get(&GuildId::new(100)).unwrap();
    assert_eq!(
        guild.members.get(&UserId::new(10)).unwrap().nick.as_deref(),
        Some("new")
    );
    // A new member is added to the cache of its guild.
    base.resolve_member(
        &json!({ "user": user(13, "dan"), "roles": [], "joined_at": "2024-01-01T00:00:00Z" }),
        None,
        &data,
        &c,
    )
    .expect("a member");
    assert!(guild.members.has(&UserId::new(13)));
}
