//! Tests of the smaller guild structures: entitlements, subscriptions, SKUs, lobbies, stage
//! instances, sounds, auto moderation rules, integrations, previews, templates, thread members,
//! scheduled events, and the generic `Base` behaviors.

use serde_json::{Value, json};

use crate::client::Client;
use crate::constants::{
    AutoModerationActionType, AutoModerationEventType, AutoModerationTriggerType, EntitlementFulfillmentStatus,
    EntitlementType, GuildIntegrationExpireBehavior, GuildScheduledEventEntityType, GuildScheduledEventPrivacyLevel,
    GuildScheduledEventRecurrenceRuleFrequency, GuildScheduledEventStatus, GuildScheduledEventUserResponse,
    LobbyMemberFlags, SkuFlags, SkuType, StageInstancePrivacyLevel, SubscriptionStatus, ThreadMemberFlags,
};
use crate::id::{ChannelId, GuildId, LobbyId, UserId};
use crate::structures::auto_moderation_rule::AutoModerationRule;
use crate::structures::entitlement::Entitlement;
use crate::structures::guild_integration::GuildIntegration;
use crate::structures::guild_preview::GuildPreview;
use crate::structures::guild_scheduled_event::GuildScheduledEvent;
use crate::structures::guild_template::GuildTemplate;
use crate::structures::lobby::Lobby;
use crate::structures::lobby_member::LobbyMember;
use crate::structures::sku::Sku;
use crate::structures::soundboard_sound::SoundboardSound;
use crate::structures::stage_instance::StageInstance;
use crate::structures::subscription::Subscription;
use crate::structures::thread_member::ThreadMember;
use crate::structures::user::User;
use crate::test_util::client;
use crate::util::collection::ToJson;

fn has_all(j: &Value, keys: &[&str]) {
    for k in keys {
        assert!(j.get(*k).is_some(), "missing {k} in {j}");
    }
}

fn guild(c: &Client) {
    c.guilds()
        .add_raw(
            &json!({ "id": "100", "name": "G", "channels": [{ "id": "10", "type": 13, "name": "stage" }],
                     "threads": [{ "id": "20", "type": 11, "name": "t", "parent_id": "10" }] }),
            c,
            false,
        )
        .unwrap();
}

// parity: Entitlement.constructor:fields, Entitlement.constructor:guild-id-null, Entitlement.constructor:user-id-null, Entitlement.constructor:update-on-create, Entitlement.update:consumed-partial, Entitlement.update:deleted-partial, Entitlement.update:ends-at, Entitlement.update:fulfilled-at, Entitlement.update:fulfillment-status-partial, Entitlement.update:gifter-partial, Entitlement.update:parent-partial, Entitlement.update:starts-at, Entitlement.toJSON:props
#[test]
fn entitlement() {
    let c = client();
    let mut e = Entitlement::new(
        &json!({ "id": "1", "application_id": "2", "sku_id": "3", "type": 8, "user_id": "4", "consumed": false, "deleted": false,
                 "starts_at": "2021-01-01T00:00:00Z", "ends_at": "2022-01-01T00:00:00Z", "fulfilled_at": "2021-01-01T00:00:00Z",
                 "fulfillment_status": 1, "gifter_user_id": "5", "parent_id": "6" }),
        &c,
    );
    assert_eq!(
        (e.application_id.map(|a| a.get()), e.sku_id.map(|s| s.get()), e.kind),
        (Some(2), Some(3), Some(EntitlementType::ApplicationSubscription))
    );
    assert_eq!((e.guild_id, e.user_id.map(|u| u.get())), (None, Some(4)));
    assert_eq!(
        (e.consumed, e.deleted, e.starts_at, e.ends_at),
        (Some(false), Some(false), Some(1609459200000), Some(1640995200000))
    );
    assert_eq!(
        (e.fulfilled_at, e.fulfillment_status),
        (Some(1609459200000), Some(EntitlementFulfillmentStatus::from_value(1)))
    );
    assert_eq!(
        (e.gifter_user_id.map(|g| g.get()), e.parent_id.map(|p| p.get())),
        (Some(5), Some(6))
    );
    e.update(&json!({}));
    assert_eq!((e.ends_at, e.consumed), (Some(1640995200000), Some(false)));
    e.update(&json!({ "consumed": true, "deleted": true, "ends_at": null, "starts_at": null, "fulfilled_at": null, "fulfillment_status": 2, "gifter_user_id": null, "parent_id": null }));
    assert_eq!(
        (e.consumed, e.deleted, e.ends_at, e.starts_at, e.fulfilled_at),
        (Some(true), Some(true), None, None, None)
    );
    assert_eq!((e.gifter_user_id, e.parent_id), (None, None));
    let g = Entitlement::new(&json!({ "id": "1", "guild_id": "9" }), &c);
    assert_eq!((g.guild_id.map(|g| g.get()), g.user_id), (Some(9), None));
    let j = e.to_json();
    has_all(
        &j,
        &[
            "applicationID",
            "consumed",
            "deleted",
            "fulfillmentStatus",
            "guildID",
            "skuID",
            "type",
            "userID",
        ],
    );
    assert_eq!(j["guildID"], Value::Null);
}

// parity: Subscription.constructor:user-id, Subscription.constructor:update-on-create, Subscription.update:canceled-at, Subscription.update:country-partial, Subscription.update:period-end, Subscription.update:period-start, Subscription.update:entitlements-partial, Subscription.update:renewal-partial, Subscription.update:skus-partial, Subscription.update:status-partial, Subscription.toJSON:props
#[test]
fn subscription() {
    let c = client();
    let mut s = Subscription::new(
        &json!({ "id": "1", "user_id": "2", "sku_ids": ["3"], "entitlement_ids": ["4"], "renewal_sku_ids": null,
                 "current_period_start": "2021-01-01T00:00:00Z", "current_period_end": "2021-02-01T00:00:00Z", "status": 0,
                 "canceled_at": null, "country": "FR" }),
        &c,
    );
    assert_eq!(s.user_id, Some(UserId::new(2)));
    assert_eq!(
        (
            s.sku_ids.as_ref().map(Vec::len),
            s.entitlement_ids.as_ref().map(Vec::len),
            s.renewal_sku_ids.clone()
        ),
        (Some(1), Some(1), None)
    );
    assert_eq!(
        (s.current_period_start, s.current_period_end),
        (Some(1609459200000), Some(1612137600000))
    );
    assert_eq!(
        (s.status, s.canceled_at, s.country.as_deref()),
        (Some(SubscriptionStatus::Active), None, Some("FR"))
    );
    s.update(&json!({}));
    assert_eq!(s.country.as_deref(), Some("FR"));
    s.update(&json!({ "canceled_at": "2021-01-15T00:00:00Z", "status": 1, "country": "DE", "sku_ids": [], "entitlement_ids": [], "renewal_sku_ids": ["7"] }));
    assert_eq!(
        (s.canceled_at, s.status, s.country.as_deref()),
        (Some(1610668800000), Some(SubscriptionStatus::Inactive), Some("DE"))
    );
    assert_eq!(s.renewal_sku_ids.as_ref().map(Vec::len), Some(1));
    has_all(
        &s.to_json(),
        &[
            "canceledAt",
            "country",
            "currentPeriodEnd",
            "currentPeriodStart",
            "entitlementIDs",
            "renewalSKUIDs",
            "skuIDs",
            "status",
            "userID",
        ],
    );
}

// parity: SKU.constructor:fields, SKU.toJSON:props
#[test]
fn sku() {
    let s = Sku::new(
        &json!({ "id": "1", "application_id": "2", "flags": 4, "name": "Premium", "slug": "premium", "type": 5 }),
        &client(),
    );
    assert_eq!(
        (s.application_id.map(|a| a.get()), s.flags, s.name.as_deref()),
        (Some(2), Some(SkuFlags::AVAILABLE), Some("Premium"))
    );
    assert_eq!(
        (s.slug.as_deref(), s.kind),
        (Some("premium"), Some(SkuType::Subscription))
    );
    has_all(&s.to_json(), &["applicationID", "flags", "name", "slug", "type"]);
}

// parity: Lobby.constructor:application-id, Lobby.constructor:linked-channel, Lobby.constructor:members, Lobby.constructor:metadata, Lobby.constructor:flags-default, Lobby.constructor:webhooks-url, Lobby.toJSON:props, LobbyMember.constructor:lobby-id, LobbyMember.constructor:additional-name, LobbyMember.constructor:flags-default, LobbyMember.constructor:metadata, LobbyMember.toJSON:props
#[test]
fn lobby_and_members() {
    let c = client();
    guild(&c);
    let l = Lobby::new(
        &json!({ "id": "1", "application_id": "2", "metadata": { "k": "v" }, "flags": 1, "override_event_webhooks_url": "https://e.example",
                 "linked_channel": { "id": "10" },
                 "members": [{ "id": "5", "metadata": { "a": "b" }, "flags": 1, "additional_name": "Five" }, { "id": "6" }] }),
        &c,
    );
    assert_eq!(l.application_id.map(|a| a.get()), Some(2));
    assert!(matches!(
        l.linked_channel.as_deref(),
        Some(crate::structures::channel::AnyChannel::Stage(_))
    ));
    assert_eq!(
        (l.members.len(), l.flags, l.override_event_webhooks_url.as_deref()),
        (2, 1, Some("https://e.example"))
    );
    assert_eq!(l.metadata, Some(json!({ "k": "v" })));
    let five = l.members.get(&UserId::new(5)).unwrap();
    assert_eq!(
        (five.lobby_id, five.additional_name.as_deref(), five.flags),
        (LobbyId::new(1), Some("Five"), LobbyMemberFlags::CAN_LINK_LOBBY)
    );
    let six = l.members.get(&UserId::new(6)).unwrap();
    assert_eq!(
        (six.additional_name.clone(), six.flags, six.metadata.clone()),
        (None, LobbyMemberFlags::empty(), None)
    );
    let empty = Lobby::new(
        &json!({ "id": "1", "override_event_webhooks_url": "", "linked_channel": { "id": "77", "type": 0, "guild_id": "100" } }),
        &c,
    );
    assert!(empty.members.is_empty());
    assert_eq!(
        (
            empty.flags,
            empty.metadata.clone(),
            empty.override_event_webhooks_url.clone()
        ),
        (0, None, None)
    );
    assert!(matches!(
        empty.linked_channel.as_deref(),
        Some(crate::structures::channel::AnyChannel::Text(_))
    ));
    assert!(Lobby::new(&json!({ "id": "1" }), &c).linked_channel.is_none());
    has_all(
        &l.to_json(),
        &[
            "applicationID",
            "flags",
            "linkedChannel",
            "members",
            "metadata",
            "overrideEventWebhooksURL",
        ],
    );
    let m = LobbyMember::new(&json!({ "id": "9", "flags": 0 }), &c, LobbyId::new(3));
    has_all(&m.to_json(), &["additionalName", "flags", "lobbyID", "metadata"]);
}

// parity: StageInstance.constructor:channel-from-cache, StageInstance.constructor:guild-from-cache, StageInstance.constructor:update-on-create, StageInstance.update:discoverable-partial, StageInstance.update:scheduled-event-partial, StageInstance.update:privacy-partial, StageInstance.update:topic-partial
#[test]
fn stage_instance() {
    let c = client();
    guild(&c);
    let mut s = StageInstance::new(
        &json!({ "id": "1", "guild_id": "100", "channel_id": "10", "topic": "Talk", "privacy_level": 2, "discoverable_disabled": false, "guild_scheduled_event_id": "5" }),
        &c,
    );
    assert!(s.channel().is_some() && s.guild().is_some());
    assert_eq!(
        (s.topic.as_deref(), s.privacy_level, s.discoverable_disabled),
        (Some("Talk"), Some(StageInstancePrivacyLevel::GuildOnly), Some(false))
    );
    assert_eq!(s.guild_scheduled_event_id.map(|e| e.get()), Some(5));
    s.update(&json!({}));
    assert_eq!(s.topic.as_deref(), Some("Talk"));
    s.update(
        &json!({ "topic": "New", "privacy_level": 1, "discoverable_disabled": true, "guild_scheduled_event_id": null }),
    );
    assert_eq!(
        (
            s.topic.as_deref(),
            s.privacy_level,
            s.discoverable_disabled,
            s.guild_scheduled_event_id
        ),
        (Some("New"), Some(StageInstancePrivacyLevel::Public), Some(true), None)
    );
    let lone = StageInstance::new(&json!({ "id": "2", "guild_id": "8", "channel_id": "9" }), &c);
    assert!(lone.channel().is_none() && lone.guild().is_none());
    assert_eq!((lone.guild_id, lone.channel_id), (GuildId::new(8), ChannelId::new(9)));
}

// parity: SoundboardSound.constructor:guild, SoundboardSound.constructor:id-from-sound-id, SoundboardSound.constructor:fields-on-create, SoundboardSound.update:name-partial, SoundboardSound.update:volume-partial, SoundboardSound.update:emoji-id-partial, SoundboardSound.update:emoji-name-partial, SoundboardSound.update:available-partial, SoundboardSound.update:user-cached
#[test]
fn soundboard_sound() {
    let c = client();
    let mut s = SoundboardSound::new(
        &json!({ "sound_id": "1", "guild_id": "100", "name": "quack", "volume": 0.5, "emoji_id": null, "emoji_name": "🦆", "available": true,
                 "user": { "id": "4", "username": "u", "discriminator": "0" } }),
        &c,
    );
    assert_eq!((s.id.get(), s.guild_id.map(|g| g.get())), (1, Some(100)));
    assert_eq!(
        (s.name.as_deref(), s.volume, s.emoji_name.as_deref(), s.available),
        (Some("quack"), Some(0.5), Some("🦆"), Some(true))
    );
    assert!(c.users().has(&UserId::new(4)) && s.user.is_some());
    s.update(&json!({}), &c);
    assert_eq!(s.name.as_deref(), Some("quack"));
    s.update(
        &json!({ "name": "honk", "volume": 1.0, "emoji_id": "7", "emoji_name": null, "available": false }),
        &c,
    );
    assert_eq!(
        (
            s.name.as_deref(),
            s.volume,
            s.emoji_id.map(|e| e.get()),
            s.emoji_name.clone(),
            s.available
        ),
        (Some("honk"), Some(1.0), Some(7), None, Some(false))
    );
    assert_eq!(SoundboardSound::new(&json!({ "sound_id": "2" }), &c).guild_id, None);
}

// parity: AutoModerationRule.constructor:guild, AutoModerationRule.constructor:creator, AutoModerationRule.constructor:trigger-type, AutoModerationRule.constructor:update-on-create, AutoModerationRule.update:name-partial, AutoModerationRule.update:event-type-partial, AutoModerationRule.update:trigger-metadata, AutoModerationRule.update:trigger-metadata-mutates, AutoModerationRule.update:actions, AutoModerationRule.update:action-no-metadata, AutoModerationRule.update:enabled-partial, AutoModerationRule.update:exempt-roles-partial, AutoModerationRule.update:exempt-channels-partial, AutoModerationRule.toJSON:props
#[test]
fn auto_moderation_rule() {
    let c = client();
    c.users().add(
        User::new(&json!({ "id": "4", "username": "maker", "discriminator": "0" }), &c),
        false,
    );
    let data = json!({
        "id": "1", "guild_id": "100", "creator_id": "4", "trigger_type": 1, "name": "words", "event_type": 1, "enabled": true,
        "trigger_metadata": { "keyword_filter": ["bad"], "regex_patterns": ["b.d"], "allow_list": ["good"], "mention_total_limit": 5, "mention_raid_protection_enabled": true },
        "actions": [{ "type": 1, "metadata": { "custom_message": "no" } }, { "type": 2, "metadata": { "channel_id": "9" } }, { "type": 3, "metadata": { "duration_seconds": 60 } }, { "type": 4 }],
        "exempt_roles": ["7"], "exempt_channels": ["8"]
    });
    let mut r = AutoModerationRule::new(&data, &c);
    assert_eq!(
        (r.guild_id, r.creator().map(|u| u.id)),
        (GuildId::new(100), Some(UserId::new(4)))
    );
    // Eris's `guild`: the cached guild, when there is one.
    assert_eq!(
        r.guild().map(|g| g.id),
        c.guilds().get(&GuildId::new(100)).map(|g| g.id)
    );
    assert_eq!(
        (r.trigger_type, r.name.as_deref(), r.event_type, r.enabled),
        (
            AutoModerationTriggerType::Keyword,
            Some("words"),
            Some(AutoModerationEventType::MessageSend),
            Some(true)
        )
    );
    let m = r.trigger_metadata.clone().unwrap();
    assert_eq!(
        (
            m.keyword_filter.unwrap(),
            m.regex_patterns.unwrap(),
            m.allow_list.unwrap()
        ),
        (
            vec!["bad".to_string()],
            vec!["b.d".to_string()],
            vec!["good".to_string()]
        )
    );
    assert_eq!(
        (m.mention_total_limit, m.mention_raid_protection_enabled),
        (Some(5), Some(true))
    );
    // The payload is not modified (Eris renames keys inside it).
    assert!(data["trigger_metadata"].get("keyword_filter").is_some());
    let actions = r.actions.clone().unwrap();
    assert_eq!(
        actions[0].metadata.as_ref().unwrap().custom_message.as_deref(),
        Some("no")
    );
    assert_eq!(
        actions[1].metadata.as_ref().unwrap().channel_id.map(|c| c.get()),
        Some(9)
    );
    assert_eq!(actions[2].metadata.as_ref().unwrap().duration_seconds, Some(60));
    assert_eq!(
        (actions[3].kind, actions[3].metadata.clone()),
        (AutoModerationActionType::BlockMemberInteraction, None)
    );
    assert_eq!(
        (
            r.exempt_roles.as_ref().map(Vec::len),
            r.exempt_channels.as_ref().map(Vec::len)
        ),
        (Some(1), Some(1))
    );
    r.update(&json!({ "trigger_type": 3 }));
    assert_eq!(
        (r.trigger_type, r.name.as_deref()),
        (AutoModerationTriggerType::Keyword, Some("words"))
    );
    r.update(&json!({ "name": "w2", "event_type": 2, "enabled": false, "exempt_roles": [], "exempt_channels": [], "actions": [], "trigger_metadata": {} }));
    assert_eq!(
        (r.name.as_deref(), r.event_type, r.enabled),
        (Some("w2"), Some(AutoModerationEventType::MemberUpdate), Some(false))
    );
    assert!(r.actions.as_ref().unwrap().is_empty() && r.trigger_metadata.as_ref().unwrap().keyword_filter.is_none());
    let j = r.to_json();
    has_all(
        &j,
        &[
            "actions",
            "creator",
            "enabled",
            "eventType",
            "exemptChannels",
            "exemptRoles",
            "name",
            "triggerMetadata",
            "triggerType",
        ],
    );
    let lone = AutoModerationRule::new(
        &json!({ "id": "2", "guild_id": "9", "creator_id": "99", "trigger_type": 5 }),
        &c,
    );
    assert!(lone.creator().is_none());
    assert_eq!(lone.to_json()["creator"], json!({ "id": "99" }));
}

// parity: GuildIntegration.constructor:fields, GuildIntegration.constructor:role-id-partial, GuildIntegration.constructor:user-cached, GuildIntegration.constructor:update-on-create, GuildIntegration.update:enabled-always, GuildIntegration.update:syncing-partial, GuildIntegration.update:expire-behavior-partial, GuildIntegration.update:expire-grace-partial, GuildIntegration.update:enable-emoticons-truthy, GuildIntegration.update:subscriber-count-partial, GuildIntegration.update:synced-at-raw, GuildIntegration.update:revoked-partial, GuildIntegration.update:application-partial, GuildIntegration.update:scopes-partial, GuildIntegration.toJSON:props
#[test]
fn guild_integration() {
    let c = client();
    let mut i = GuildIntegration::new(
        &json!({ "id": "1", "name": "Twitch", "type": "twitch", "enabled": true, "syncing": false, "role_id": "5", "enable_emoticons": false,
                 "expire_behavior": 1, "expire_grace_period": 3, "user": { "id": "4", "username": "u", "discriminator": "0" },
                 "account": { "id": "acc", "name": "Acc" }, "synced_at": "2021-01-01T00:00:00Z", "subscriber_count": 9, "revoked": false,
                 "application": { "id": "2", "name": "Bot", "description": "d", "icon": null, "bot": { "id": "9", "username": "bot", "discriminator": "0" }, "cover_image": "c" }, "scopes": ["bot"] }),
        GuildId::new(100),
        &c,
    );
    assert_eq!(
        (i.name.as_deref(), i.kind.as_ref().map(|k| k.as_str().to_string())),
        (Some("Twitch"), Some("twitch".to_string()))
    );
    assert_eq!(
        i.account.clone().map(|a| (a.id, a.name)),
        Some(("acc".to_string(), "Acc".to_string()))
    );
    assert_eq!(i.role_id.map(|r| r.get()), Some(5));
    assert!(c.users().has(&UserId::new(4)) && i.user.is_some());
    assert_eq!(
        (i.enabled, i.syncing, i.enable_emoticons),
        (Some(true), Some(false), Some(false))
    );
    assert_eq!(
        (i.expire_behavior, i.expire_grace_period),
        (Some(GuildIntegrationExpireBehavior::Kick), Some(3))
    );
    assert_eq!(
        (i.subscriber_count, i.synced_at.as_deref(), i.revoked),
        (Some(9), Some("2021-01-01T00:00:00Z"), Some(false))
    );
    assert!(i.guild().is_none(), "guild 100 is not cached");
    c.guilds().add_raw(&json!({ "id": "100" }), &c, false).unwrap();
    assert!(i.guild().is_some_and(|g| g.id == i.guild_id), "the cached guild");
    let app = i.application.clone().unwrap();
    assert_eq!(app.extra["cover_image"], "c", "kept as received");
    assert_eq!(
        (
            app.id.get(),
            app.name.as_str(),
            app.description.as_str(),
            app.icon.clone()
        ),
        (2, "Bot", "d", None)
    );
    assert_eq!(app.bot.map(|b| b.username), Some("bot".to_string()));
    assert!(i.scopes.is_some());
    i.update(&json!({}));
    assert_eq!(
        (i.enabled, i.syncing, i.enable_emoticons),
        (Some(true), Some(false), Some(false))
    );
    i.update(&json!({ "enabled": false, "syncing": true, "enable_emoticons": true, "expire_behavior": 0, "expire_grace_period": 7,
                      "subscriber_count": 1, "synced_at": "2022-01-01T00:00:00Z", "revoked": true, "application": null, "scopes": [] }));
    assert_eq!(
        (i.enabled, i.syncing, i.enable_emoticons, i.revoked),
        (Some(false), Some(true), Some(true), Some(true))
    );
    assert_eq!(
        (i.expire_behavior, i.expire_grace_period, i.subscriber_count),
        (Some(GuildIntegrationExpireBehavior::RemoveRole), Some(7), Some(1))
    );
    assert_eq!(i.application, None);
    assert!(
        GuildIntegration::new(&json!({ "id": "2", "type": "discord" }), GuildId::new(1), &c)
            .role_id
            .is_none()
    );
    has_all(
        &i.to_json(),
        &[
            "account",
            "enabled",
            "enableEmoticons",
            "expireBehavior",
            "expireGracePeriod",
            "name",
            "revoked",
            "roleID",
            "subscriberCount",
            "syncedAt",
            "syncing",
            "type",
            "user",
        ],
    );
}

// parity: GuildPreview.constructor:fields, GuildPreview.constructor:home-header, GuildPreview.get:iconURL:null-without-icon, GuildPreview.get:iconURL:url, GuildPreview.get:splashURL:null-without-splash, GuildPreview.get:splashURL:url, GuildPreview.get:discoverySplashURL:null-without-splash, GuildPreview.get:discoverySplashURL:url, GuildPreview.dynamicDiscoverySplashURL:null-without-splash, GuildPreview.dynamicDiscoverySplashURL:formatted, GuildPreview.dynamicIconURL:null-without-icon, GuildPreview.dynamicIconURL:formatted, GuildPreview.dynamicSplashURL:null-without-splash, GuildPreview.dynamicSplashURL:formatted, GuildPreview.toJSON:props
#[test]
fn guild_preview() {
    let c = client();
    let p = GuildPreview::new(
        &json!({ "id": "1", "name": "P", "icon": "i", "splash": "s", "discovery_splash": "d", "description": "desc",
                 "features": ["COMMUNITY", "NEW_FEATURE"], "approximate_member_count": 10, "approximate_presence_count": 3,
                 "emojis": [{ "id": "5", "name": "e" }], "stickers": [], "home_header": "h" }),
        &c,
    );
    assert_eq!(
        (p.name.as_deref(), p.description.as_deref(), p.features.len()),
        (Some("P"), Some("desc"), 2)
    );
    assert_eq!(
        (
            p.approximate_member_count,
            p.approximate_presence_count,
            p.emojis.len(),
            p.home_header.as_deref()
        ),
        (Some(10), Some(3), 1, Some("h"))
    );
    assert_eq!(
        p.icon_url().unwrap().unwrap(),
        "https://cdn.discordapp.com/icons/1/i.jpg?size=128"
    );
    assert_eq!(
        p.splash_url().unwrap().unwrap(),
        "https://cdn.discordapp.com/splashes/1/s.jpg?size=128"
    );
    assert_eq!(
        p.discovery_splash_url().unwrap().unwrap(),
        "https://cdn.discordapp.com/discovery-splashes/1/d.jpg?size=128"
    );
    assert_eq!(
        p.dynamic_icon_url(Some("png"), Some(64)).unwrap().unwrap(),
        "https://cdn.discordapp.com/icons/1/i.png?size=64"
    );
    assert_eq!(
        p.dynamic_splash_url(Some("png"), Some(64)).unwrap().unwrap(),
        "https://cdn.discordapp.com/splashes/1/s.png?size=64"
    );
    assert_eq!(
        p.dynamic_discovery_splash_url(Some("png"), Some(64)).unwrap().unwrap(),
        "https://cdn.discordapp.com/discovery-splashes/1/d.png?size=64"
    );
    let bare = GuildPreview::new(&json!({ "id": "1" }), &c);
    assert_eq!(bare.home_header, None);
    assert!(
        bare.icon_url().unwrap().is_none()
            && bare.splash_url().unwrap().is_none()
            && bare.discovery_splash_url().unwrap().is_none()
    );
    assert!(
        bare.dynamic_icon_url(None, None).unwrap().is_none() && bare.dynamic_splash_url(None, None).unwrap().is_none()
    );
    assert!(bare.dynamic_discovery_splash_url(None, None).unwrap().is_none());
    has_all(
        &p.to_json(),
        &[
            "approximateMemberCount",
            "approximatePresenceCount",
            "description",
            "discoverySplash",
            "emojis",
            "features",
            "icon",
            "name",
            "splash",
        ],
    );
}

// parity: GuildTemplate.constructor:code, GuildTemplate.constructor:created-updated, GuildTemplate.constructor:creator-cached, GuildTemplate.constructor:description, GuildTemplate.constructor:is-dirty, GuildTemplate.constructor:serialized-guild, GuildTemplate.constructor:source-guild, GuildTemplate.constructor:usage-count, GuildTemplate.constructor:name, GuildTemplate.toJSON:props
#[test]
fn guild_template() {
    let c = client();
    guild(&c);
    let t = GuildTemplate::new(
        &json!({ "code": "hgM48av5Q69A", "name": "Friends", "description": null, "usage_count": 49605, "is_dirty": null,
                 "creator_id": "4", "creator": { "id": "4", "username": "u", "discriminator": "0" },
                 "created_at": "2020-04-02T21:10:38+00:00", "updated_at": "2020-05-01T17:57:38+00:00", "source_guild_id": "100",
                 "serialized_source_guild": { "id": "0", "name": "Friends & Family", "roles": [{ "id": "0", "name": "@everyone", "permissions": "104324161" }],
                                              "channels": [{ "id": "1", "type": 4, "name": "Text Channels" }] } }),
        &c,
    );
    assert_eq!(
        (
            t.code.as_deref(),
            t.name.as_deref(),
            t.description.clone(),
            t.is_dirty,
            t.usage_count
        ),
        (Some("hgM48av5Q69A"), Some("Friends"), None, None, Some(49605))
    );
    assert_eq!((t.created_at, t.updated_at), (Some(1585861838000), Some(1588355858000)));
    assert!(c.users().has(&UserId::new(4)) && t.creator.is_some());
    assert_eq!(t.serialized_source_guild.name, "Friends & Family");
    assert_eq!(t.serialized_source_guild.channels.len(), 1);
    assert!(!c.guilds().has(&GuildId::new(0)), "the template guild is not cached");
    assert_eq!(t.source_guild().map(|g| g.id), Some(GuildId::new(100)));
    let j = t.to_json();
    has_all(
        &j,
        &[
            "code",
            "createdAt",
            "creator",
            "description",
            "isDirty",
            "name",
            "serializedSourceGuild",
            "sourceGuild",
            "updatedAt",
            "usageCount",
        ],
    );
    assert!(j.get("id").is_none());
}

// parity: ThreadMember.constructor:id-from-user-id, ThreadMember.constructor:thread-id-fallback, ThreadMember.constructor:join-timestamp, ThreadMember.constructor:guild-member, ThreadMember.constructor:guild-member-presence, ThreadMember.constructor:uncached-guild, ThreadMember.update:flags-partial, ThreadMember.toJSON:props
#[test]
fn thread_member() {
    let c = client();
    guild(&c);
    let mut m = ThreadMember::new(
        &json!({ "id": "20", "user_id": "4", "join_timestamp": "2021-01-01T00:00:00Z", "flags": 1,
                 "member": { "user": { "id": "4", "username": "u", "discriminator": "0" }, "roles": [], "nick": "Four" },
                 "presence": { "status": "online" } }),
        &c,
    );
    assert_eq!(
        (m.id, m.thread_id, m.join_timestamp),
        (UserId::new(4), Some(ChannelId::new(20)), Some(1609459200000))
    );
    let gm = m.guild_member.clone().unwrap();
    assert_eq!((gm.id, gm.nick.as_deref()), (UserId::new(4), Some("Four")));
    assert_eq!(
        gm.status.as_ref().map(|s| s.as_str().to_string()),
        Some("online".to_string())
    );
    assert!(c.guilds().get(&GuildId::new(100)).unwrap().members.has(&UserId::new(4)));
    assert_eq!(m.flags, Some(ThreadMemberFlags::HAS_INTERACTED));
    m.update(&json!({}));
    assert_eq!(m.flags, Some(ThreadMemberFlags::HAS_INTERACTED));
    m.update(&json!({ "flags": 2 }));
    assert_eq!(m.flags, Some(ThreadMemberFlags::ALL_MESSAGES));
    let other = ThreadMember::new(
        &json!({ "thread_id": "21", "user_id": "5", "member": { "user": { "id": "5" } } }),
        &c,
    );
    assert_eq!(other.thread_id, Some(ChannelId::new(21)));
    assert!(other.guild_member.is_none(), "the thread's guild is not cached");
    has_all(&m.to_json(), &["flags", "guildMember", "joinTimestamp", "threadID"]);
}

// parity: GuildScheduledEvent.constructor:creator, GuildScheduledEvent.constructor:guild, GuildScheduledEvent.constructor:end-time-null, GuildScheduledEvent.constructor:update-on-create, GuildScheduledEvent.update:channel, GuildScheduledEvent.update:name-partial, GuildScheduledEvent.update:description-partial, GuildScheduledEvent.update:start-time, GuildScheduledEvent.update:end-time, GuildScheduledEvent.update:privacy-partial, GuildScheduledEvent.update:status-partial, GuildScheduledEvent.update:entity-type-partial, GuildScheduledEvent.update:entity-id-partial, GuildScheduledEvent.update:entity-metadata-partial, GuildScheduledEvent.update:user-count-partial, GuildScheduledEvent.update:image-partial, GuildScheduledEvent.update:exceptions, GuildScheduledEvent.update:user-rsvp, GuildScheduledEvent.update:recurrence-null, GuildScheduledEvent.update:recurrence-rule, GuildScheduledEvent.get:imageURL:null-without-image, GuildScheduledEvent.get:imageURL:url, GuildScheduledEvent.toJSON:props
#[test]
fn guild_scheduled_event() {
    let c = client();
    guild(&c);
    let mut e = GuildScheduledEvent::new(
        &json!({
            "id": "1", "guild_id": "100", "channel_id": "10", "creator": { "id": "4", "username": "u", "discriminator": "0" },
            "name": "Party", "description": "fun", "scheduled_start_time": "2021-01-01T00:00:00Z", "privacy_level": 2, "status": 1,
            "entity_type": 1, "entity_id": "10", "entity_metadata": null, "user_count": 3, "image": "img",
            "guild_scheduled_event_exceptions": [{ "event_exception_id": "7", "event_id": "1", "is_canceled": true, "scheduled_start_time": "2021-01-08T00:00:00Z", "scheduled_end_time": null }],
            "user_rsvp": { "user_id": "4", "response": 1 },
            "recurrence_rule": { "start": "2021-01-01T00:00:00Z", "end": null, "frequency": 2, "interval": 1, "by_weekday": [4],
                                 "by_n_weekday": null, "by_month": null, "by_month_day": null, "by_year_day": null, "count": null }
        }),
        &c,
    );
    assert_eq!(e.creator.as_ref().map(|u| u.id), Some(UserId::new(4)));
    assert!(c.users().has(&UserId::new(4)));
    assert_eq!(e.guild_id, GuildId::new(100));
    assert_eq!(e.scheduled_end_time, None);
    assert_eq!(
        (e.channel_id, e.name.as_deref(), e.description.as_deref()),
        (Some(ChannelId::new(10)), Some("Party"), Some("fun"))
    );
    assert_eq!(
        (e.scheduled_start_time, e.privacy_level, e.status),
        (
            Some(1609459200000),
            Some(GuildScheduledEventPrivacyLevel::GuildOnly),
            Some(GuildScheduledEventStatus::Scheduled)
        )
    );
    assert_eq!(
        (
            e.entity_type,
            e.entity_id.map(|i| i.get()),
            e.entity_metadata.clone(),
            e.user_count
        ),
        (
            Some(GuildScheduledEventEntityType::StageInstance),
            Some(10),
            None,
            Some(3)
        )
    );
    let ex = &e.exceptions.as_ref().unwrap()[0];
    assert_eq!(
        (
            ex.event_exception_id.get(),
            ex.is_canceled,
            ex.scheduled_start_time,
            ex.scheduled_end_time
        ),
        (7, true, Some(1610064000000), None)
    );
    let rsvp = e.user_rsvp.clone().unwrap();
    assert_eq!(
        (rsvp.guild_scheduled_event_exception_id, rsvp.response, rsvp.user_id),
        (
            None,
            Some(GuildScheduledEventUserResponse::Interested),
            Some(UserId::new(4))
        )
    );
    let rule = e.recurrence_rule.clone().unwrap();
    assert_eq!(
        (rule.start, rule.end, rule.frequency, rule.interval),
        (
            Some(1609459200000),
            None,
            Some(GuildScheduledEventRecurrenceRuleFrequency::Weekly),
            Some(1)
        )
    );
    assert_eq!(rule.by_weekday.unwrap().len(), 1);
    assert_eq!(
        e.image_url().unwrap().unwrap(),
        "https://cdn.discordapp.com/guild-events/1/img.jpg?size=128"
    );
    e.update(&json!({}));
    assert_eq!(
        (e.name.as_deref(), e.channel_id),
        (Some("Party"), Some(ChannelId::new(10)))
    );
    e.update(&json!({ "channel_id": null, "name": "P2", "description": null, "scheduled_end_time": null, "privacy_level": 2, "status": 2,
                      "entity_type": 3, "entity_id": null, "entity_metadata": { "location": "Paris" }, "user_count": 0, "image": null,
                      "user_rsvp": null, "recurrence_rule": null, "scheduled_start_time": "2021-02-01T00:00:00Z" }));
    assert_eq!(
        (
            e.channel_id,
            e.name.as_deref(),
            e.description.clone(),
            e.scheduled_end_time
        ),
        (None, Some("P2"), None, None)
    );
    assert_eq!(
        (e.status, e.entity_type, e.entity_id),
        (
            Some(GuildScheduledEventStatus::Active),
            Some(GuildScheduledEventEntityType::External),
            None
        )
    );
    assert_eq!(
        e.entity_metadata.as_ref().and_then(|m| m.location.as_deref()),
        Some("Paris")
    );
    assert_eq!(
        (
            e.user_count,
            e.user_rsvp.clone(),
            e.recurrence_rule.clone(),
            e.scheduled_start_time
        ),
        (Some(0), None, None, Some(1612137600000))
    );
    assert!(e.image_url().unwrap().is_none());
    let lone = GuildScheduledEvent::new(&json!({ "id": "2", "guild_id": "9", "channel_id": "8" }), &c);
    assert!(lone.creator.is_none());
    assert_eq!(lone.to_json()["guild"], json!({ "id": "9" }));
    assert_eq!(lone.to_json()["channel"], json!({ "id": "8" }));
    has_all(
        &e.to_json(),
        &[
            "channel",
            "creator",
            "description",
            "entityMetadata",
            "entityType",
            "guild",
            "name",
            "privacyLevel",
            "scheduledEndTime",
            "scheduledStartTime",
            "status",
            "userCount",
        ],
    );
}

// parity: Base.[util.inspect.custom]:hides-private, Base.[util.inspect.custom]:hides-undefined, Base.toString:format
#[test]
fn debug_and_string_forms() {
    let c = client();
    let s = Sku::new(&json!({ "id": "1", "name": "n" }), &c);
    let d = format!("{s:?}");
    assert!(
        d.contains("name: Some(\"n\")") && !d.contains("slug") && !d.contains("client"),
        "{d}"
    );
    assert_eq!(s.to_string(), "[SKU 1]");
}

// parity: Base.toJSON:scalars-and-null, Base.toJSON:nested-to-json, Base.toJSON:plain-objects, Base.toJSON:iterables-to-array
#[test]
fn generic_json_conversions() {
    let c = client();
    let m = crate::structures::member::Member::new(
        &json!({ "user": { "id": "4", "username": "u", "discriminator": "0" }, "nick": null, "roles": ["7", "8"], "pending": true,
                 "activities": [{ "name": "game", "type": 0 }] }),
        crate::structures::member::MemberCtx { client: &c, guild: None },
    )
    .unwrap();
    let j = m.to_json();
    assert_eq!(
        (j["nick"].clone(), j["pending"].clone()),
        (Value::Null, json!(true)),
        "scalars and null as is"
    );
    assert_eq!(
        j["user"],
        c.users().get(&UserId::new(4)).unwrap().to_json(),
        "nested structures through their own form"
    );
    assert_eq!(j["roles"], json!(["7", "8"]), "lists become arrays");
    assert_eq!(j["activities"][0]["name"], "game", "plain objects copied");
    let s = Sku::new(&json!({ "id": "1", "name": "n" }), &c);
    assert_eq!(s.to_json()["name"], "n");
}

#[test]
fn json_forms_write_received_keys_only() {
    let c = client();
    // Keys received as null are written as null...
    let role = crate::structures::role::Role::new(
        &json!({ "id": "1", "name": "r", "permissions": "0", "icon": null, "unicode_emoji": null,
                 "tags": { "premium_subscriber": null, "future_tag": 1 } }),
        GuildId::new(100),
        &c,
    );
    let j = role.to_json();
    assert_eq!(
        (j["icon"].clone(), j["unicodeEmoji"].clone()),
        (Value::Null, Value::Null)
    );
    assert_eq!(
        j["tags"],
        json!({ "premium_subscriber": true, "future_tag": 1 }),
        "only the tags sent"
    );
    // ...and a partial role (an invite's role of an uncached guild) leaves out what it lacks.
    let partial = crate::structures::role::Role::new(
        &json!({ "id": "1", "name": "r", "position": 2, "color": 5 }),
        GuildId::new(100),
        &c,
    );
    let j = partial.to_json();
    for key in ["hoist", "managed", "mentionable", "permissions"] {
        assert!(j.get(key).is_none(), "{key}");
    }
    assert_eq!(
        (j["name"].clone(), j["position"].clone(), j["color"].clone()),
        (json!("r"), json!(2), json!(5))
    );
    let event = GuildScheduledEvent::new(
        &json!({ "id": "2", "guild_id": "100", "channel_id": null, "description": null, "entity_id": null, "entity_metadata": null }),
        &c,
    );
    // Eris's `guild` and `channel`: the cached ones (no channel here).
    assert_eq!(
        event.guild().map(|g| g.id),
        c.guilds().get(&GuildId::new(100)).map(|g| g.id)
    );
    assert!(event.channel().is_none());
    let j = event.to_json();
    for key in ["channel", "description", "entityID", "entityMetadata"] {
        assert_eq!(j[key], Value::Null, "{key}");
    }
    let entitlement = Entitlement::new(
        &json!({ "id": "3", "sku_id": "4", "application_id": "5", "type": 8, "ends_at": null, "starts_at": null }),
        &c,
    );
    let j = entitlement.to_json();
    assert_eq!((j["endsAt"].clone(), j["startsAt"].clone()), (Value::Null, Value::Null));
    assert!(j.get("gifterUserID").is_none());
    let subscription = Subscription::new(&json!({ "id": "6", "user_id": "7", "canceled_at": null }), &c);
    assert_eq!(subscription.to_json()["canceledAt"], Value::Null);
    assert!(subscription.to_json().get("country").is_none());
    // ...and keys never received are left out.
    let event = GuildScheduledEvent::new(&json!({ "id": "8", "guild_id": "100" }), &c);
    assert!(event.to_json().get("channel").is_none() && event.to_json().get("description").is_none());
    let integration = GuildIntegration::new(&json!({ "id": "9", "type": "discord" }), GuildId::new(100), &c);
    assert!(integration.to_json().get("user").is_none());
    // An integration writes the keys received as null, and its application as received.
    let application = json!({ "id": "2", "name": "Bot", "description": "d", "icon": null,
                               "bot": { "id": "9", "username": "bot", "discriminator": "0", "banner": null,
                                        "primary_guild": { "identity_guild_id": "1", "identity_enabled": true, "tag": "T", "badge": "b" } } });
    let nulls = GuildIntegration::new(
        &json!({ "id": "9", "type": "discord", "role_id": null, "synced_at": null, "application": application }),
        GuildId::new(100),
        &c,
    );
    let j = nulls.to_json();
    assert_eq!(
        (j.get("roleID"), j.get("syncedAt")),
        (Some(&Value::Null), Some(&Value::Null))
    );
    assert!(j.get("syncing").is_none() && j.get("name").is_none(), "never received");
    assert_eq!(j["application"], application);
    let member = ThreadMember::new(
        &json!({ "user_id": "10", "join_timestamp": "2021-01-01T00:00:00Z" }),
        &c,
    );
    let j = member.to_json();
    assert!(j.get("guildMember").is_none() && j.get("threadID").is_none());
}
