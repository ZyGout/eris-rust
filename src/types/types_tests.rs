//! One test per data type of `index.d.ts`: every field is read from a payload that sets it. Types
//! kept as Discord sends them are also written back unchanged.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::constants::{
    ActivityFlags, ActivityType, ApplicationEventWebhookStatus, ApplicationExplicitContentFilterType, ApplicationFlags,
    AttachmentFlags, AutoModerationActionType, AutoModerationKeywordPresetType, EmbedFlags, EmbedMediaFlags,
    GuildScheduledEventRecurrenceRuleFrequency, GuildScheduledEventRecurrenceRuleMonth,
    GuildScheduledEventRecurrenceRuleWeekday, GuildScheduledEventUserResponse, MembershipState, MessageActivityType,
    MessageReferenceType, OAuthTeamMemberRoleType, PermissionOverwriteType, Permissions, PollLayoutType, ReactionType,
    StatusDisplayType, StickerFormat, StickerType,
};
use crate::id::{ChannelId, EmojiId, GuildId, MessageId, RoleId, Snowflake, UserId};
use crate::structures::member::MemberRoles;
use crate::types::application::{
    ApplicationInstallParams, ApplicationIntegrationTypeConfiguration, IntegrationApplication, OAuthApplicationInfo,
    OAuthTeamInfo, OAuthTeamMember, ProvisionalAccountAuthType,
};
use crate::types::auto_moderation::{
    AutoModerationAction, AutoModerationActionMetadata, AutoModerationTriggerMetadata,
};
use crate::types::channel::{AutoArchiveDuration, DefaultReactionEmoji, ForumTag, Overwrite, ThreadMetadata};
use crate::types::guild::{Emoji, GuildIncidentData, Sticker, WelcomeChannel, WelcomeScreen};
use crate::types::guild_scheduled_event::{
    GuildScheduledEventException, GuildScheduledEventMetadata, GuildScheduledEventRecurrenceRule,
    GuildScheduledEventRecurrenceRuleNWeekday, GuildScheduledEventUserRsvp,
};
use crate::types::message::{
    Attachment, Embed, EmbedAudio, EmbedAuthor, EmbedField, EmbedFooter, EmbedImage, EmbedMediaInfo, EmbedProvider,
    EmbedType, EmbedVideo, MessageActivity, MessageApplication, MessageReference, PartialEmoji, Poll, PollAnswer,
    PollAnswerCount, PollEmbedFieldName, PollMedia, Reaction, ReactionCountDetails, SearchMessagesAuthorType,
    SearchMessagesHasType, StickerItems,
};
use crate::types::presence::{Activity, ActivityPartial, ClientStatus, Presence, Status};
use crate::types::role::{RoleColors, RoleTags};
use crate::types::user::{
    AvatarDecorationData, PartialUser, PrimaryGuild, UserCollectibles, UserCollectiblesNameplate,
};
use crate::util::collection::ToJson;

/// Reads `value` as `T` and checks that writing it back gives the same JSON.
fn round_trip<T: DeserializeOwned + Serialize>(value: Value) -> T {
    let read: T = serde_json::from_value(value.clone()).expect("the payload deserializes");
    assert_eq!(serde_json::to_value(&read).unwrap(), value, "written back unchanged");
    read
}

fn user(id: &str) -> Value {
    json!({ "id": id, "username": format!("user{id}"), "discriminator": "0", "avatar": "av" })
}

#[test]
fn activity() {
    let a: Activity = round_trip(json!({
        "name": "Game", "type": 0, "url": "https://twitch.tv/x", "created_at": 1, "application_id": "7", "buttons": ["Join"],
        "assets": { "large_image": "li", "large_text": "lt", "small_image": "si", "small_text": "st", "invite_cover_image": "c" },
        "details": "d", "details_url": "https://d", "emoji": { "animated": false, "id": "5", "name": "e" }, "flags": 1, "instance": true,
        "party": { "id": "p", "size": [1, 4] }, "secrets": { "join": "j", "spectate": "s", "match": "m" }, "state": "st",
        "state_url": "https://s", "status_display_type": 1, "timestamps": { "end": 2, "start": 1 }, "sync_id": "unknown key"
    }));
    assert_eq!(
        (a.name.as_str(), a.kind, a.url.as_deref(), a.created_at),
        ("Game", ActivityType::Playing, Some("https://twitch.tv/x"), 1)
    );
    assert_eq!(
        (a.application_id.map(|i| i.get()), a.buttons.clone()),
        (Some(7), Some(vec!["Join".to_string()]))
    );
    let assets = a.assets.clone().unwrap();
    assert_eq!(
        (assets.large_image.as_deref(), assets.large_text.as_deref()),
        (Some("li"), Some("lt"))
    );
    assert_eq!(
        (assets.small_image.as_deref(), assets.small_text.as_deref()),
        (Some("si"), Some("st"))
    );
    assert_eq!(assets.extra.get("invite_cover_image"), Some(&json!("c")));
    assert_eq!(
        (a.details.as_deref(), a.details_url.as_deref()),
        (Some("d"), Some("https://d"))
    );
    let emoji = a.emoji.clone().unwrap();
    assert_eq!(
        (emoji.animated, emoji.id.map(|i| i.get()), emoji.name.as_str()),
        (Some(false), Some(5), "e")
    );
    assert_eq!((a.flags, a.instance), (Some(ActivityFlags::INSTANCE), Some(true)));
    let party = a.party.clone().unwrap();
    assert_eq!((party.id.as_deref(), party.size), (Some("p"), Some([1, 4])));
    let secrets = a.secrets.clone().unwrap();
    assert_eq!(
        (
            secrets.join.as_deref(),
            secrets.spectate.as_deref(),
            secrets.match_.as_deref()
        ),
        (Some("j"), Some("s"), Some("m"))
    );
    assert_eq!(
        (a.state.as_deref(), a.state_url.as_deref()),
        (Some("st"), Some("https://s"))
    );
    assert_eq!(a.status_display_type, Some(StatusDisplayType::from_value(1)));
    let ts = a.timestamps.unwrap();
    assert_eq!((ts.end, ts.start), (Some(2), 1));
    assert_eq!(a.extra.get("sync_id"), Some(&json!("unknown key")));
}

#[test]
fn activity_partial() {
    let a: ActivityPartial = round_trip(json!({ "name": "Watching", "type": 3, "state": "s", "url": "https://u" }));
    assert_eq!(
        (a.name.as_str(), a.kind, a.state.as_deref(), a.url.as_deref()),
        ("Watching", Some(ActivityType::Watching), Some("s"), Some("https://u"))
    );
}

#[test]
fn client_status_and_presence() {
    let p: Presence = round_trip(json!({
        "activities": [{ "name": "x", "type": 4, "created_at": 0 }], "clientStatus": { "desktop": "dnd", "mobile": "idle", "web": "online" },
        "status": "dnd"
    }));
    let cs: ClientStatus = p.client_status.clone().unwrap();
    assert_eq!(
        (cs.desktop, cs.mobile, cs.web),
        (Status::Dnd, Status::Idle, Status::Online)
    );
    assert_eq!(
        (p.activities.as_ref().map(Vec::len), p.status.clone()),
        (Some(1), Some(Status::Dnd))
    );
}

#[test]
fn status_literals() {
    for (s, v) in [
        ("online", Status::Online),
        ("idle", Status::Idle),
        ("dnd", Status::Dnd),
        ("offline", Status::Offline),
        ("invisible", Status::Invisible),
    ] {
        assert_eq!(serde_json::from_value::<Status>(json!(s)).unwrap(), v);
        assert_eq!(serde_json::to_value(&v).unwrap(), json!(s));
    }
}

#[test]
fn application_install_params_and_configuration() {
    let p: ApplicationInstallParams = round_trip(json!({ "permissions": "8", "scopes": ["bot"] }));
    assert_eq!(
        (p.permissions.as_str(), p.scopes.clone()),
        ("8", vec!["bot".to_string()])
    );
    let c: ApplicationIntegrationTypeConfiguration =
        round_trip(json!({ "oauth2_install_params": { "permissions": "0", "scopes": ["applications.commands"] } }));
    assert_eq!(
        c.oauth2_install_params.map(|p| p.scopes),
        Some(vec!["applications.commands".to_string()])
    );
}

#[test]
fn oauth_application_info_team_and_members() {
    let mut payload = json!({
        "approximate_guild_count": 10, "approximate_user_authorization_count": 11, "approximate_user_install_count": 12,
        "bot": user("9"), "bot_public": true, "bot_require_code_grant": false, "cover_image": "ci", "custom_install_url": "https://i",
        "description": "desc", "event_webhooks_status": 2, "event_webhooks_types": ["ENTITLEMENT_CREATE"], "event_webhooks_url": "https://e",
        "explicit_content_filter": 1, "flags": 8388608, "flags_new": "8388608", "guild": { "id": "100", "name": "G" }, "guild_id": "100"
    });
    let more = json!({
        "icon": "ic", "id": "7", "install_params": { "permissions": "8", "scopes": ["bot"] },
        "integration_types_config": { "0": { "oauth2_install_params": { "permissions": "8", "scopes": ["bot"] } }, "1": {} },
        "interactions_endpoint_url": "https://x", "max_participants": 8, "name": "App", "owner": user("1"), "primary_sku_id": "3",
        "privacy_policy_url": "https://p", "redirect_uris": ["https://r"], "role_connections_verification_url": "https://v",
        "rpc_origins": ["https://o"], "slug": "app", "tags": ["t"], "terms_of_service_url": "https://tos", "type": 1, "verify_key": "key"
    });
    let team = json!({ "icon": null, "id": "4", "name": "Team", "owner_user_id": "1", "members": [
        { "membership_state": 2, "permissions": ["*"], "role": "admin", "team_id": "4", "user": user("1") }
    ] });
    for (k, v) in more.as_object().unwrap() {
        payload[k] = v.clone();
    }
    payload["team"] = team;
    let a: OAuthApplicationInfo = round_trip(payload);
    assert_eq!(
        (
            a.approximate_guild_count,
            a.approximate_user_authorization_count,
            a.approximate_user_install_count
        ),
        (Some(10), Some(11), Some(12))
    );
    assert_eq!(
        (a.bot.as_ref().map(|b| b.id), a.bot_public, a.bot_require_code_grant),
        (Some(UserId::new(9)), Some(true), Some(false))
    );
    assert_eq!(
        (
            a.cover_image.as_deref(),
            a.custom_install_url.as_deref(),
            a.description.as_deref()
        ),
        (Some("ci"), Some("https://i"), Some("desc"))
    );
    assert_eq!(
        a.event_webhooks_status,
        Some(ApplicationEventWebhookStatus::from_value(2))
    );
    assert_eq!(
        (
            a.event_webhooks_types.as_ref().map(Vec::len),
            a.event_webhooks_url.as_deref()
        ),
        (Some(1), Some("https://e"))
    );
    assert_eq!(
        a.explicit_content_filter,
        Some(ApplicationExplicitContentFilterType::from_value(1))
    );
    assert_eq!(
        (a.flags, a.flags_new.as_deref()),
        (Some(ApplicationFlags::from_bits_retain(8388608)), Some("8388608"))
    );
    assert_eq!(
        (
            a.guild.clone().map(|g| g["name"].clone()),
            a.guild_id,
            a.icon.as_deref()
        ),
        (Some(json!("G")), Some(GuildId::new(100)), Some("ic"))
    );
    assert_eq!(
        (a.id.get(), a.install_params.as_ref().map(|p| p.permissions.as_str())),
        (7, Some("8"))
    );
    let config = a.integration_types_config.clone().unwrap();
    assert!(config["0"].oauth2_install_params.is_some() && config["1"].oauth2_install_params.is_none());
    assert_eq!(
        (
            a.interactions_endpoint_url.as_deref(),
            a.max_participants,
            a.name.as_deref()
        ),
        (Some("https://x"), Some(8), Some("App"))
    );
    assert_eq!(
        (a.owner.as_ref().map(|o| o.id), a.primary_sku_id.map(|s| s.get())),
        (Some(UserId::new(1)), Some(3))
    );
    assert_eq!(
        (a.privacy_policy_url.as_deref(), a.redirect_uris.as_ref().map(Vec::len)),
        (Some("https://p"), Some(1))
    );
    assert_eq!(
        (
            a.role_connections_verification_url.as_deref(),
            a.rpc_origins.as_ref().map(Vec::len)
        ),
        (Some("https://v"), Some(1))
    );
    assert_eq!(
        (
            a.slug.as_deref(),
            a.tags.as_ref().map(Vec::len),
            a.terms_of_service_url.as_deref()
        ),
        (Some("app"), Some(1), Some("https://tos"))
    );
    assert_eq!((a.kind, a.verify_key.as_deref()), (Some(1), Some("key")));
    let team: OAuthTeamInfo = a.team.clone().unwrap();
    assert_eq!(
        (team.icon.clone(), team.id.get(), team.name.as_str(), team.owner_user_id),
        (None, 4, "Team", UserId::new(1))
    );
    let member: &OAuthTeamMember = &team.members[0];
    assert_eq!(
        (
            member.membership_state,
            member.permissions.clone(),
            member.team_id.get()
        ),
        (MembershipState::from_value(2), Some(vec!["*".to_string()]), 4)
    );
    assert_eq!(
        (member.role.clone(), member.user.id),
        (OAuthTeamMemberRoleType::from_value("admin"), UserId::new(1))
    );
    let partial: OAuthApplicationInfo = serde_json::from_value(json!({ "id": "7" })).unwrap();
    assert_eq!(
        (partial.id.get(), partial.name.clone()),
        (7, None),
        "attachments carry a partial application"
    );
}

#[test]
fn integration_application() {
    let a: IntegrationApplication =
        round_trip(json!({ "bot": user("9"), "description": "d", "icon": "i", "id": "7", "name": "Bot" }));
    assert_eq!(
        (
            a.bot.map(|b| b.id),
            a.description.as_str(),
            a.icon.as_deref(),
            a.id.get(),
            a.name.as_str()
        ),
        (Some(UserId::new(9)), "d", Some("i"), 7, "Bot")
    );
}

#[test]
fn provisional_account_auth_types() {
    for (s, v) in [
        ("OIDC", ProvisionalAccountAuthType::Oidc),
        (
            "EPIC_ONLINE_SERVICES_ACCESS_TOKEN",
            ProvisionalAccountAuthType::EpicOnlineServicesAccessToken,
        ),
        (
            "EPIC_ONLINE_SERVICES_ID_TOKEN",
            ProvisionalAccountAuthType::EpicOnlineServicesIdToken,
        ),
        ("STEAM_SESSION_TICKET", ProvisionalAccountAuthType::SteamSessionTicket),
        (
            "UNITY_SERVICES_ID_TOKEN",
            ProvisionalAccountAuthType::UnityServicesIdToken,
        ),
        (
            "DISCORD_BOT_ISSUED_ACCESS_TOKEN",
            ProvisionalAccountAuthType::DiscordBotIssuedAccessToken,
        ),
        ("APPLE_ID_TOKEN", ProvisionalAccountAuthType::AppleIdToken),
        (
            "PLAYSTATION_NETWORK_ID_TOKEN",
            ProvisionalAccountAuthType::PlaystationNetworkIdToken,
        ),
    ] {
        assert_eq!(
            serde_json::from_value::<ProvisionalAccountAuthType>(json!(s)).unwrap(),
            v
        );
        assert_eq!(v.as_str(), s);
    }
    assert_eq!(ProvisionalAccountAuthType::VARIANTS.len(), 8);
    assert_eq!(
        ProvisionalAccountAuthType::from_value("NEW"),
        ProvisionalAccountAuthType::Unknown("NEW".into())
    );
}

#[test]
fn attachment() {
    let a: Attachment = round_trip(json!({
        "id": "1", "filename": "clip.mp4", "title": "Clip", "description": "alt", "content_type": "video/mp4", "size": 10, "url": "https://u",
        "proxy_url": "https://p", "height": 720, "width": 1280, "ephemeral": false, "duration_secs": 1.5, "waveform": "AAA=", "flags": 1,
        "placeholder": "ph", "placeholder_version": 1, "clip_participants": [user("2")], "clip_created_at": "2021-01-01T00:00:00Z",
        "application": { "id": "7", "name": "Game" }
    }));
    assert_eq!(
        (
            a.id.get(),
            a.filename.as_str(),
            a.title.as_deref(),
            a.description.as_deref()
        ),
        (1, "clip.mp4", Some("Clip"), Some("alt"))
    );
    assert_eq!(
        (a.content_type.as_deref(), a.size, a.url.as_str(), a.proxy_url.as_str()),
        (Some("video/mp4"), 10, "https://u", "https://p")
    );
    assert_eq!(
        (a.height, a.width, a.ephemeral, a.duration_secs),
        (Some(720), Some(1280), Some(false), Some(1.5))
    );
    assert_eq!(
        (
            a.waveform.as_deref(),
            a.flags,
            a.placeholder.as_deref(),
            a.placeholder_version
        ),
        (
            Some("AAA="),
            Some(AttachmentFlags::from_bits_retain(1)),
            Some("ph"),
            Some(1)
        )
    );
    assert_eq!(a.clip_participants.as_ref().map(|p| p[0].id), Some(UserId::new(2)));
    assert_eq!(
        (
            a.clip_created_at.as_deref(),
            a.application.as_ref().and_then(|x| x.name.as_deref())
        ),
        (Some("2021-01-01T00:00:00Z"), Some("Game"))
    );
}

#[test]
fn authorizing_integration_owners() {
    let c = crate::test_util::client();
    let m = crate::structures::message::parse_interaction_metadata(
        &c,
        &json!({ "id": "1", "type": 2, "authorizing_integration_owners": { "0": "100", "1": "5" } }),
    );
    let o = m.authorizing_integration_owners;
    assert_eq!(
        (o.guild_install, o.user_install),
        (Some(Snowflake::new(100)), Some(Snowflake::new(5)))
    );
    assert_eq!(
        serde_json::to_value(o).unwrap(),
        json!({ "guildInstall": "100", "userInstall": "5" })
    );
}

#[test]
fn auto_moderation_action_and_metadata() {
    let a = AutoModerationAction::from_payload(
        &json!({ "type": 2, "metadata": { "channel_id": "9", "duration_seconds": 60, "custom_message": "no" } }),
    );
    assert_eq!(a.kind, AutoModerationActionType::SendAlertMessage);
    let m: AutoModerationActionMetadata = a.metadata.clone().unwrap();
    assert_eq!(
        (m.channel_id, m.duration_seconds, m.custom_message.as_deref()),
        (Some(ChannelId::new(9)), Some(60), Some("no"))
    );
    assert_eq!(
        serde_json::to_value(&a).unwrap(),
        json!({ "type": 2, "metadata": { "channelID": "9", "durationSeconds": 60, "customMessage": "no" } })
    );
}

#[test]
fn auto_moderation_trigger_metadata() {
    let t = AutoModerationTriggerMetadata::from_payload(&json!({
        "keyword_filter": ["a"], "regex_patterns": ["b+"], "presets": [1, 2], "allow_list": ["c"], "mention_total_limit": 3,
        "mention_raid_protection_enabled": true
    }));
    assert_eq!(
        (t.keyword_filter.clone(), t.regex_patterns.clone(), t.allow_list.clone()),
        (Some(vec!["a".into()]), Some(vec!["b+".into()]), Some(vec!["c".into()]))
    );
    assert_eq!(
        t.presets.clone(),
        Some(vec![
            AutoModerationKeywordPresetType::from_value(1),
            AutoModerationKeywordPresetType::from_value(2)
        ])
    );
    assert_eq!(
        (t.mention_total_limit, t.mention_raid_protection_enabled),
        (Some(3), Some(true))
    );
    assert_eq!(
        serde_json::to_value(&t).unwrap()["mentionRaidProtectionEnabled"],
        json!(true)
    );
}

#[test]
fn avatar_decoration_and_collectibles() {
    let d: AvatarDecorationData = round_trip(json!({ "asset": "a", "sku_id": "1" }));
    assert_eq!((d.asset.as_str(), d.sku_id.map(|s| s.get())), ("a", Some(1)));
    let c: UserCollectibles =
        round_trip(json!({ "nameplate": { "asset": "n/", "label": "l", "palette": "p", "sku_id": "2" } }));
    let n: UserCollectiblesNameplate = c.nameplate.unwrap();
    assert_eq!(
        (
            n.asset.as_str(),
            n.label.as_str(),
            n.palette.as_str(),
            n.sku_id.map(|s| s.get())
        ),
        ("n/", "l", "p", Some(2))
    );
}

#[test]
fn partial_user_and_primary_guild() {
    let u: PartialUser = serde_json::from_value(json!({
        "accent_color": 255, "avatar": "av", "avatar_decoration_data": { "asset": "d", "sku_id": "1" }, "banner": "bn",
        "collectibles": { "nameplate": { "asset": "n/", "label": "", "palette": "p" } }, "discriminator": "0", "id": "5",
        "primary_guild": { "identity_guild_id": "100", "identity_enabled": true, "tag": "TAG", "badge": "b" }, "username": "five",
        "global_name": "Five"
    }))
    .unwrap();
    assert_eq!(
        (
            u.accent_color,
            u.avatar.as_deref(),
            u.banner.as_deref(),
            u.discriminator.as_str()
        ),
        (Some(255), Some("av"), Some("bn"), "0")
    );
    assert_eq!(
        (
            u.avatar_decoration_data.as_ref().map(|d| d.asset.as_str()),
            u.collectibles.is_some()
        ),
        (Some("d"), true)
    );
    assert_eq!(
        (u.id, u.username.as_str(), u.extra.get("global_name")),
        (UserId::new(5), "five", Some(&json!("Five")))
    );
    let g: PrimaryGuild = u.primary_guild.clone().unwrap();
    assert_eq!(
        (
            g.badge.as_deref(),
            g.identity_enabled,
            g.identity_guild_id,
            g.tag.as_deref()
        ),
        (Some("b"), Some(true), Some(GuildId::new(100)), Some("TAG"))
    );
    // Written back with Discord's keys (Eris keeps such objects as received), and read again.
    let written = serde_json::to_value(&u).unwrap();
    assert_eq!(
        written["primary_guild"],
        json!({ "identity_guild_id": "100", "identity_enabled": true, "tag": "TAG", "badge": "b" })
    );
    let again: PartialUser = serde_json::from_value(written).unwrap();
    assert_eq!(again.primary_guild, u.primary_guild);
    // Eris's camelCase form of the tag is read too.
    let camel: PartialUser = serde_json::from_value(
        json!({ "id": "5", "primaryGuild": { "identityGuildID": "100", "identityEnabled": false, "tag": "T", "badge": null } }),
    )
    .unwrap();
    let g = camel.primary_guild.unwrap();
    assert_eq!(
        (g.identity_guild_id, g.identity_enabled),
        (Some(GuildId::new(100)), Some(false))
    );
    let eris: PartialUser = serde_json::from_value(
        json!({ "id": "5", "accentColor": 1, "avatarDecorationData": { "asset": "x" }, "primaryGuild": null }),
    )
    .unwrap();
    assert_eq!(
        (
            eris.accent_color,
            eris.avatar_decoration_data.map(|d| d.asset),
            eris.primary_guild
        ),
        (Some(1), Some("x".to_string()), None)
    );
}

#[test]
fn default_reaction_emoji_and_forum_tag() {
    let d: DefaultReactionEmoji = round_trip(json!({ "emoji_id": "5", "emoji_name": null }));
    assert_eq!((d.emoji_id.map(|e| e.get()), d.emoji_name), (Some(5), None));
    let t: ForumTag =
        round_trip(json!({ "id": "1", "name": "help", "moderated": true, "emoji_id": null, "emoji_name": "❓" }));
    assert_eq!(
        (t.id.get(), t.name.as_str(), t.moderated, t.emoji_name.as_deref()),
        (1, "help", true, Some("❓"))
    );
}

#[test]
fn embed_and_parts() {
    let e: Embed = round_trip(json!({
        "type": "rich", "title": "T", "description": "D", "url": "https://u", "timestamp": "2021-01-01T00:00:00.000Z", "color": 255,
        "footer": { "text": "f", "icon_url": "https://fi", "proxy_icon_url": "https://pfi" },
        "image": { "url": "https://i", "proxy_url": "https://pi", "height": 1, "width": 2, "content_type": "image/png", "description": "alt",
                   "flags": 1, "is_animated": false, "placeholder": "ph", "placeholder_version": 1 },
        "thumbnail": { "url": "https://t", "proxy_url": "https://pt", "height": 3, "width": 4 },
        "video": { "url": "https://v", "proxy_url": "https://pv", "height": 5, "width": 6 },
        "audio": { "url": "https://a", "proxy_url": "https://pa", "content_type": "audio/ogg", "description": "song" },
        "provider": { "name": "P", "url": "https://p" },
        "author": { "name": "A", "url": "https://au", "icon_url": "https://ai", "proxy_icon_url": "https://pai" },
        "fields": [{ "name": "n", "value": "v", "inline": true }], "flags": 32, "components": [{ "type": 10, "content": "x" }]
    }));
    assert_eq!(
        (e.kind.clone(), e.title.as_deref(), e.color),
        (Some(EmbedType::Rich), Some("T"), Some(255))
    );
    let footer: EmbedFooter = e.footer.clone().unwrap();
    assert_eq!(footer.proxy_icon_url.as_deref(), Some("https://pfi"));
    let image: EmbedImage = e.image.clone().unwrap();
    assert_eq!(
        (image.proxy_url.as_deref(), image.height, image.width),
        (Some("https://pi"), Some(1), Some(2))
    );
    let media: EmbedMediaInfo = image.media.clone();
    assert_eq!(
        (media.content_type.as_deref(), media.description.as_deref(), media.flags),
        (
            Some("image/png"),
            Some("alt"),
            Some(EmbedMediaFlags::from_bits_retain(1))
        )
    );
    assert_eq!(
        (
            media.is_animated,
            media.placeholder.as_deref(),
            media.placeholder_version
        ),
        (Some(false), Some("ph"), Some(1))
    );
    assert!(e.thumbnail.is_some());
    let video: EmbedVideo = e.video.clone().unwrap();
    assert_eq!(
        (
            video.url.as_deref(),
            video.proxy_url.as_deref(),
            video.height,
            video.width
        ),
        (Some("https://v"), Some("https://pv"), Some(5), Some(6))
    );
    let audio: EmbedAudio = e.audio.clone().unwrap();
    assert_eq!(
        (
            audio.url.as_deref(),
            audio.proxy_url.as_deref(),
            audio.content_type.as_deref(),
            audio.description.as_deref()
        ),
        (Some("https://a"), Some("https://pa"), Some("audio/ogg"), Some("song"))
    );
    let provider: EmbedProvider = e.provider.clone().unwrap();
    assert_eq!(
        (provider.name.as_deref(), provider.url.as_deref()),
        (Some("P"), Some("https://p"))
    );
    let author: EmbedAuthor = e.author.clone().unwrap();
    assert_eq!(author.proxy_icon_url.as_deref(), Some("https://pai"));
    let field: &EmbedField = &e.fields.as_ref().unwrap()[0];
    assert_eq!(
        (field.name.as_str(), field.value.as_str(), field.inline),
        ("n", "v", Some(true))
    );
    assert_eq!(
        (e.flags, e.components.as_ref().map(Vec::len)),
        (Some(EmbedFlags::from_bits_retain(32)), Some(1))
    );
}

#[test]
fn embed_types() {
    for (s, v) in [
        ("rich", EmbedType::Rich),
        ("image", EmbedType::Image),
        ("video", EmbedType::Video),
        ("audio", EmbedType::Audio),
        ("gifv", EmbedType::Gifv),
        ("article", EmbedType::Article),
        ("link", EmbedType::Link),
        ("poll_result", EmbedType::PollResult),
        ("components", EmbedType::Components),
    ] {
        assert_eq!(serde_json::from_value::<EmbedType>(json!(s)).unwrap(), v);
    }
    assert_eq!(EmbedType::from_value("new_kind"), EmbedType::Unknown("new_kind".into()));
}

#[test]
fn poll_embed() {
    let e: Embed = serde_json::from_value(json!({ "type": "poll_result", "fields": [
        { "name": "poll_question_text", "value": "Best?", "inline": false },
        { "name": "victor_answer_votes", "value": "3" }, { "name": "total_votes", "value": "5" }, { "name": "victor_answer_id", "value": "1" },
        { "name": "victor_answer_text", "value": "Rust" }, { "name": "victor_answer_emoji_id", "value": "9" },
        { "name": "victor_answer_emoji_name", "value": "crab" }, { "name": "victor_answer_emoji_animated", "value": "false" }
    ] }))
    .unwrap();
    let poll = e.poll_result().unwrap();
    assert_eq!(poll.kind, EmbedType::PollResult);
    let names: Vec<PollEmbedFieldName> = poll.fields.iter().map(|f| f.name.clone()).collect();
    assert_eq!(names, PollEmbedFieldName::VARIANTS.to_vec());
    assert_eq!(
        (poll.fields[0].value.as_str(), poll.fields[0].inline),
        ("Best?", Some(false))
    );
    let rich: Embed = serde_json::from_value(json!({ "type": "rich", "fields": [] })).unwrap();
    assert!(rich.poll_result().is_none());
}

#[test]
fn emoji() {
    let e: Emoji = round_trip(json!({
        "id": "5", "name": "e", "animated": true, "available": true, "managed": false, "require_colons": true, "roles": ["7"], "user": user("1")
    }));
    assert_eq!(
        (
            e.id.map(|i| i.get()),
            e.animated,
            e.available,
            e.managed,
            e.require_colons
        ),
        (Some(5), true, true, false, true)
    );
    assert_eq!(
        (e.roles.clone(), e.user.as_ref().map(|u| u.id)),
        (vec![RoleId::new(7)], Some(UserId::new(1)))
    );
}

#[test]
fn sticker_and_sticker_items() {
    let s: Sticker = round_trip(json!({
        "id": "1", "pack_id": "2", "name": "wave", "description": "d", "tags": "👋", "type": 2, "format_type": 1, "available": true,
        "guild_id": "100", "user": user("3"), "sort_value": 4
    }));
    assert_eq!(
        (
            s.pack_id.map(|p| p.get()),
            s.description.as_deref(),
            s.tags.as_str(),
            s.kind
        ),
        (Some(2), Some("d"), "👋", Some(StickerType::Guild))
    );
    assert_eq!(
        (s.available, s.guild_id, s.user.as_ref().map(|u| u.id), s.sort_value),
        (Some(true), Some(GuildId::new(100)), Some(UserId::new(3)), Some(4))
    );
    let i: StickerItems = round_trip(json!({ "id": "1", "name": "wave", "format_type": 4 }));
    assert_eq!(
        (i.id.get(), i.name.as_str(), i.format_type),
        (1, "wave", StickerFormat::Gif)
    );
}

#[test]
fn guild_incident_data() {
    let g = GuildIncidentData::from_payload(
        &json!({ "dms_disabled_until": "2021-01-01T00:00:00Z", "dm_spam_detected_at": null, "invites_disabled_until": "2021-01-02T00:00:00Z", "raid_detected_at": null }),
    );
    assert_eq!(
        (
            g.dms_disabled_until,
            g.dm_spam_detected_at,
            g.invites_disabled_until,
            g.raid_detected_at
        ),
        (Some(1609459200000), None, Some(1609545600000), None)
    );
}

#[test]
fn welcome_screen_and_channel() {
    let w = WelcomeScreen::from_payload(
        &json!({ "description": "hi", "welcome_channels": [{ "channel_id": "1", "description": "d", "emoji_id": "2", "emoji_name": "e" }] }),
    );
    let c: &WelcomeChannel = &w.welcome_channels.as_ref().unwrap()[0];
    assert_eq!(
        (
            w.description.as_deref(),
            c.channel_id,
            c.description.as_deref(),
            c.emoji_id,
            c.emoji_name.as_deref()
        ),
        (
            Some("hi"),
            Some(ChannelId::new(1)),
            Some("d"),
            Some(EmojiId::new(2)),
            Some("e")
        )
    );
}

#[test]
fn guild_scheduled_event_parts() {
    let x = GuildScheduledEventException::from_payload(
        &json!({ "event_exception_id": "1", "event_id": "2", "is_canceled": true, "scheduled_start_time": "2021-01-01T00:00:00Z", "scheduled_end_time": "2021-01-02T00:00:00Z" }),
    );
    assert_eq!(
        (x.event_exception_id.get(), x.event_id.map(|e| e.get()), x.is_canceled),
        (1, Some(2), true)
    );
    assert_eq!(
        (x.scheduled_start_time, x.scheduled_end_time),
        (Some(1609459200000), Some(1609545600000))
    );
    let m: GuildScheduledEventMetadata = round_trip(json!({ "location": "Paris" }));
    assert_eq!(m.location.as_deref(), Some("Paris"));
    let r = GuildScheduledEventUserRsvp::from_payload(
        &json!({ "guild_scheduled_event_exception_id": "3", "response": 1, "user_id": "4" }),
    );
    assert_eq!(
        (r.guild_scheduled_event_exception_id, r.response, r.user_id),
        (
            Some(Snowflake::new(3)),
            Some(GuildScheduledEventUserResponse::Interested),
            Some(UserId::new(4))
        )
    );
    let rule = GuildScheduledEventRecurrenceRule::from_payload(&json!({
        "start": "2021-01-01T00:00:00Z", "end": "2021-02-01T00:00:00Z", "frequency": 0, "interval": 1, "by_weekday": [0],
        "by_n_weekday": [{ "n": 1, "day": 0 }], "by_month": [1], "by_month_day": [1], "by_year_day": [1], "count": 3
    }));
    assert_eq!(
        (rule.start, rule.end, rule.frequency, rule.interval, rule.count),
        (
            Some(1609459200000),
            Some(1612137600000),
            Some(GuildScheduledEventRecurrenceRuleFrequency::from_value(0)),
            Some(1),
            Some(3)
        )
    );
    assert_eq!(
        (rule.by_weekday.clone(), rule.by_month.clone()),
        (
            Some(vec![GuildScheduledEventRecurrenceRuleWeekday::from_value(0)]),
            Some(vec![GuildScheduledEventRecurrenceRuleMonth::from_value(1)])
        )
    );
    assert_eq!(
        (rule.by_month_day.clone(), rule.by_year_day.clone()),
        (Some(vec![1]), Some(vec![1]))
    );
    let n: GuildScheduledEventRecurrenceRuleNWeekday = rule.by_n_weekday.unwrap()[0];
    assert_eq!(
        (n.n, n.day),
        (1, GuildScheduledEventRecurrenceRuleWeekday::from_value(0))
    );
}

#[test]
fn message_activity_application_and_reference() {
    let a: MessageActivity = round_trip(json!({ "type": 3, "party_id": "p" }));
    assert_eq!(
        (a.kind, a.party_id.as_deref()),
        (MessageActivityType::from_value(3), Some("p"))
    );
    let app: MessageApplication =
        round_trip(json!({ "id": "7", "name": "App", "description": "d", "icon": "i", "cover_image": "c" }));
    assert_eq!(
        (
            app.id.get(),
            app.name.as_str(),
            app.description.as_str(),
            app.icon.as_deref(),
            app.cover_image.as_deref()
        ),
        (7, "App", "d", Some("i"), Some("c"))
    );
    let r =
        MessageReference::from_payload(&json!({ "type": 1, "message_id": "1", "channel_id": "2", "guild_id": "3" }));
    assert_eq!(
        (r.kind, r.message_id, r.channel_id, r.guild_id),
        (
            Some(MessageReferenceType::Forward),
            Some(MessageId::new(1)),
            Some(ChannelId::new(2)),
            Some(GuildId::new(3))
        )
    );
}

#[test]
fn reactions_and_counts() {
    let r: Reaction = round_trip(
        json!({ "burst_colors": ["#fff"], "count": 3, "count_details": { "burst": 1, "normal": 2 }, "me": true, "me_burst": false, "type": 1 }),
    );
    let d: ReactionCountDetails = r.count_details;
    assert_eq!(
        (
            r.burst_colors.len(),
            r.count,
            d.burst,
            d.normal,
            r.me,
            r.me_burst,
            r.kind
        ),
        (1, 3, 1, 2, true, false, Some(ReactionType::from_value(1)))
    );
}

#[test]
fn polls() {
    let p = Poll::from_payload(&json!({
        "question": { "text": "Q?" }, "answers": [{ "answer_id": 1, "poll_media": { "text": "A", "emoji": { "id": "5", "name": "e", "animated": false } } }],
        "expiry": "2021-01-01T00:00:00Z", "allow_multiselect": true, "layout_type": 1,
        "results": { "is_finalized": true, "answer_counts": [{ "id": 1, "count": 2, "me_voted": true }] }
    }));
    assert_eq!(
        (p.question.text.as_deref(), p.expiry, p.allow_multiselect, p.layout_type),
        (Some("Q?"), Some(1609459200000), true, PollLayoutType::from_value(1))
    );
    let answer: &PollAnswer = &p.answers[0];
    let media: &PollMedia = &answer.poll_media;
    let emoji: &PartialEmoji = media.emoji.as_ref().unwrap();
    assert_eq!(
        (
            answer.answer_id,
            media.text.as_deref(),
            emoji.id,
            emoji.name.as_deref(),
            emoji.animated
        ),
        (1, Some("A"), Some(EmojiId::new(5)), Some("e"), Some(false))
    );
    let count: PollAnswerCount = p.results.as_ref().unwrap().answer_counts[0];
    assert_eq!((count.id, count.count, count.me_voted), (1, 2, true));
}

#[test]
fn overwrite() {
    let o: Overwrite = round_trip(json!({ "id": "1", "type": 1, "allow": "1024", "deny": "2048" }));
    assert_eq!(
        (o.id.get(), o.kind, o.allow, o.deny),
        (
            1,
            PermissionOverwriteType::from_value(1),
            Permissions::VIEW_CHANNEL,
            Permissions::SEND_MESSAGES
        )
    );
}

#[test]
fn role_colors_and_tags() {
    let c = RoleColors::from_payload(&json!({ "primary_color": 1, "secondary_color": 2, "tertiary_color": 3 }));
    assert_eq!(
        (c.primary_color, c.secondary_color, c.tertiary_color),
        (1, Some(2), Some(3))
    );
    let t = RoleTags::from_payload(
        &json!({ "bot_id": "1", "integration_id": "2", "premium_subscriber": null, "subscription_listing_id": "3", "available_for_purchase": null, "guild_connections": null }),
    );
    assert_eq!(
        (
            t.bot_id.map(|b| b.get()),
            t.integration_id.map(|i| i.get()),
            t.subscription_listing_id.map(|s| s.get())
        ),
        (Some(1), Some(2), Some(3))
    );
    assert!(
        t.premium_subscriber && t.available_for_purchase && t.guild_connections,
        "present null keys mean true"
    );
}

#[test]
fn thread_metadata_and_durations() {
    let m = ThreadMetadata::from_payload(
        &json!({ "archived": true, "archive_timestamp": "2021-01-01T00:00:00Z", "auto_archive_duration": 10080, "locked": true, "create_timestamp": null, "invitable": false }),
    );
    assert_eq!(
        (
            m.archived,
            m.archive_timestamp,
            m.auto_archive_duration,
            m.create_timestamp,
            m.locked
        ),
        (
            true,
            Some(1609459200000),
            AutoArchiveDuration::OneWeek,
            Some(None),
            true
        )
    );
    for (n, d) in [
        (60, AutoArchiveDuration::OneHour),
        (1440, AutoArchiveDuration::OneDay),
        (4320, AutoArchiveDuration::ThreeDays),
        (10080, AutoArchiveDuration::OneWeek),
    ] {
        assert_eq!(serde_json::from_value::<AutoArchiveDuration>(json!(n)).unwrap(), d);
        assert_eq!(d.value(), n);
    }
    assert_eq!(AutoArchiveDuration::from_value(5), AutoArchiveDuration::Unknown(5));
}

#[test]
fn private_thread_metadata() {
    let c = crate::test_util::client();
    let t = crate::structures::channel::AnyThreadChannel::from_payload(
        &json!({ "id": "1", "type": 12, "guild_id": "100", "thread_metadata": { "archived": false, "archive_timestamp": "2021-01-01T00:00:00Z", "auto_archive_duration": 60, "locked": false, "invitable": true } }),
        &c,
    );
    assert_eq!(t.thread().thread_metadata.and_then(|m| m.invitable), Some(true));
}

#[test]
fn search_message_types() {
    for (s, v) in [
        ("user", SearchMessagesAuthorType::User),
        ("bot", SearchMessagesAuthorType::Bot),
        ("webhook", SearchMessagesAuthorType::Webhook),
    ] {
        assert_eq!(serde_json::from_value::<SearchMessagesAuthorType>(json!(s)).unwrap(), v);
    }
    let has = [
        "image", "sound", "video", "file", "sticker", "embed", "link", "poll", "snapshot",
    ];
    assert_eq!(
        SearchMessagesHasType::VARIANTS
            .iter()
            .map(|v| v.as_str().to_string())
            .collect::<Vec<_>>(),
        has
    );
}

#[test]
fn member_roles() {
    let c = crate::test_util::client();
    let g = c
        .guilds()
        .add_raw(&json!({ "id": "100", "roles": [{ "id": "100", "permissions": "1024" }, { "id": "5", "permissions": "2048" }], "channels": [{ "id": "1", "type": 0 }] }), &c, false)
        .unwrap();
    let roles = MemberRoles {
        id: UserId::new(9),
        roles: vec![RoleId::new(5)],
    };
    assert_eq!(
        g.permissions_of_member(&roles).allow,
        Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES
    );
    let channel = g.channels.get(&ChannelId::new(1)).unwrap();
    assert_eq!(
        channel.permissions_of_member(&roles).unwrap().allow,
        Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES
    );
}

#[test]
fn base_data_and_json_forms() {
    let c = crate::test_util::client();
    let data: crate::types::BaseData = json!({ "id": "5", "username": "u", "discriminator": "0", "anything": true });
    let u = crate::structures::user::User::new(&data, &c);
    assert_eq!(u.id, UserId::new(5));
    let j = u.to_json();
    assert_eq!((j["id"].clone(), j["username"].clone()), (json!("5"), json!("u")));
}

#[test]
fn invite_partial_channel() {
    let c: crate::structures::invite::InvitePartialChannel = round_trip(json!({
        "id": "1", "name": "group", "type": 3, "icon": "ic", "recipients": [{ "username": "a" }, { "username": "b" }], "nsfw": false
    }));
    assert_eq!(
        (
            c.id,
            c.name.as_deref(),
            c.kind.map(|k| k.value()),
            c.icon.as_deref(),
            c.nsfw
        ),
        (ChannelId::new(1), Some("group"), Some(3), Some("ic"), Some(false))
    );
    assert_eq!(
        c.recipients
            .unwrap()
            .iter()
            .map(|r| r.username.as_str())
            .collect::<Vec<_>>(),
        vec!["a", "b"]
    );
}

#[test]
fn guild_creation_types_and_integration_options() {
    use crate::types::guild_settings::{IntegrationOptions, PartialChannel, PartialRole};
    let channel: PartialChannel = round_trip(json!({
        "bitrate": 64000, "id": "1", "name": "voice", "nsfw": false, "parent_id": 2, "rate_limit_per_user": 0, "topic": null,
        "type": 2, "user_limit": 5, "permission_overwrites": [{ "id": "3", "type": 0, "allow": "1024", "deny": "0" }]
    }));
    assert_eq!(
        (channel.kind, channel.topic.clone(), channel.parent_id),
        (2, Some(None), Some(2))
    );
    let role: PartialRole = round_trip(
        json!({ "color": 1, "flags": 0, "hoist": true, "id": "4", "mentionable": false, "name": "r", "permissions": 8, "position": 1 }),
    );
    assert_eq!((role.id, role.permissions), (Snowflake::new(4), Some(8)));
    let options: IntegrationOptions =
        round_trip(json!({ "enableEmoticons": "true", "expireBehavior": "0", "expireGracePeriod": "7" }));
    assert_eq!(options.expire_grace_period.as_deref(), Some("7"));
}

#[test]
fn a_new_poll_answer_has_no_id() {
    use crate::types::message::{PollAnswer, PollMedia};
    let answer = PollAnswer {
        poll_media: PollMedia {
            text: Some("Friday".into()),
            ..PollMedia::default()
        },
        ..PollAnswer::default()
    };
    // Discord gives the ids (from 1): a new answer is sent without one.
    assert!(serde_json::to_value(&answer).unwrap().get("answer_id").is_none());
    let read: PollAnswer =
        serde_json::from_value(serde_json::json!({ "answer_id": 2, "poll_media": { "text": "x" } })).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap()["answer_id"], 2);
}

#[test]
fn role_tags_read_null_as_true() {
    // Discord sends a true tag as null: serde reads it as Eris's from_payload does.
    let tags: crate::types::role::RoleTags =
        serde_json::from_value(json!({ "premium_subscriber": null, "guild_connections": false, "bot_id": "5" }))
            .unwrap();
    assert!(tags.premium_subscriber && !tags.guild_connections && !tags.available_for_purchase);
}

#[test]
fn client_status_keeps_other_platforms() {
    // Eris keeps the whole object: a platform the struct does not name is kept too.
    let status: crate::types::presence::ClientStatus =
        serde_json::from_value(json!({ "desktop": "online", "embedded": "idle" })).unwrap();
    assert_eq!(status.extra.get("embedded"), Some(&json!("idle")));
    assert_eq!(serde_json::to_value(&status).unwrap()["embedded"], "idle");
}
