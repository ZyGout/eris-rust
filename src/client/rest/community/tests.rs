//! Tests of the community methods against a mock server.

use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;
use crate::constants::{GuildMemberVerificationFormFieldType, NewMemberActionType};
use crate::id::ChannelId;

// parity: Client.addGuildDiscoverySubcategory:request, Client.addGuildDiscoverySubcategory:reason, Client.addGuildDiscoverySubcategory:endpoint, Client.deleteGuildDiscoverySubcategory:reason, Client.deleteGuildDiscoverySubcategory:endpoint, endpoint:GUILD_DISCOVERY_CATEGORY
#[tokio::test]
async fn discovery_subcategories() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "guild_id": "1", "category_id": 5 }));
    let added = c
        .add_guild_discovery_subcategory(GuildId::new(1), 5, Some("tag"))
        .await
        .unwrap();
    assert_eq!(
        added,
        DiscoverySubcategoryResponse {
            guild_id: GuildId::new(1),
            category_id: 5
        }
    );
    c.delete_guild_discovery_subcategory(GuildId::new(1), 5, Some("untag"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("POST", "/api/v10/guilds/1/discovery-categories/5", Some("tag"))
    );
    assert_eq!(
        (
            r[1].method.as_str(),
            r[1].path.as_str(),
            r[1].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/guilds/1/discovery-categories/5?", Some("untag"))
    );
}

// parity: Client.editGuildDiscovery:body, Client.editGuildDiscovery:reason, Client.editGuildDiscovery:options-default, Client.editGuildDiscovery:endpoint, Client.getGuildDiscovery:response, Client.getGuildDiscovery:endpoint, endpoint:GUILD_DISCOVERY
#[tokio::test]
async fn discovery_metadata() {
    let metadata = json!({ "guild_id": "1", "primary_category_id": 3, "keywords": ["rust"], "emoji_discoverability_enabled": true, "category_ids": [5] });
    let (server, c) = mock().await;
    server.respond_json(metadata.clone());
    server.respond_json(metadata.clone());
    server.respond_json(metadata);
    let got = c.get_guild_discovery(GuildId::new(1)).await.unwrap();
    assert_eq!(
        (got.primary_category_id, got.keywords.clone(), got.category_ids.clone()),
        (3, Some(vec!["rust".to_string()]), vec![5])
    );
    let options = DiscoveryOptions {
        emoji_discoverability_enabled: Some(false),
        keywords: Some(vec!["a".into()]),
        primary_category_id: Some(Snowflake::new(3)),
        reason: Some("why".into()),
    };
    c.edit_guild_discovery(GuildId::new(1), options).await.unwrap();
    c.edit_guild_discovery(GuildId::new(1), DiscoveryOptions::default())
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/guilds/1/discovery-metadata");
    assert_eq!(
        (r[1].method.as_str(), r[1].header("x-audit-log-reason")),
        ("PATCH", Some("why"))
    );
    assert_eq!(
        r[1].json(),
        json!({ "primary_category_id": "3", "keywords": ["a"], "emoji_discoverability_enabled": false })
    );
    assert_eq!(r[2].json(), json!({}));
}

// parity: Client.getDiscoveryCategories:response, Client.getDiscoveryCategories:endpoint, endpoint:DISCOVERY_CATEGORIES, Client.validateDiscoverySearchTerm:query, Client.validateDiscoverySearchTerm:response, Client.validateDiscoverySearchTerm:endpoint, endpoint:DISCOVERY_VALIDATION
#[tokio::test]
async fn discovery_categories_and_terms() {
    let (server, c) = mock().await;
    server.respond_json(
        json!([{ "id": 1, "is_primary": true, "name": { "default": "Gaming", "localizations": { "fr": "Jeux" } } }]),
    );
    server.respond_json(json!({ "valid": true }));
    server.respond_json(json!({ "valid": false }));
    let categories = c.get_discovery_categories().await.unwrap();
    assert_eq!((categories[0].id, categories[0].name.default.as_str()), (1, "Gaming"));
    assert!(c.validate_discovery_search_term("rust lang").await.unwrap());
    assert!(!c.validate_discovery_search_term("a&b=c#d/é").await.unwrap());
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/discovery/categories");
    assert_eq!(r[1].path, "/api/v10/discovery/valid-term?term=rust%20lang");
    assert_eq!(
        r[2].path, "/api/v10/discovery/valid-term?term=a%26b%3Dc%23d%2F%C3%A9",
        "the term stays one query value"
    );
    assert_eq!(r[2].query(), vec![("term".to_string(), "a&b=c#d/é".to_string())]);
}

// parity: Client.editGuildIncidentActions:body, Client.editGuildIncidentActions:response, Client.editGuildIncidentActions:endpoint, endpoint:GUILD_INCIDENT_ACTIONS
#[tokio::test]
async fn incident_actions() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "dms_disabled_until": "2021-01-01T00:00:00Z", "invites_disabled_until": null, "dm_spam_detected_at": null, "raid_detected_at": "2021-01-01T00:00:00Z" }));
    let options = EditGuildIncidentDataOptions {
        dms_disabled_until: Some(Some(1609459200000)),
        invites_disabled_until: Some(None),
    };
    let data = c.edit_guild_incident_actions(GuildId::new(1), options).await.unwrap();
    assert_eq!(
        data,
        GuildIncidentData {
            dms_disabled_until: Some(1609459200000),
            dm_spam_detected_at: None,
            invites_disabled_until: None,
            raid_detected_at: Some(1609459200000)
        }
    );
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str()),
        ("PUT", "/api/v10/guilds/1/incident-actions")
    );
    assert_eq!(
        r.json(),
        json!({ "dms_disabled_until": "2021-01-01T00:00:00.000Z", "invites_disabled_until": null })
    );
}

fn join_request() -> Value {
    json!({
        "id": "9", "guild_id": "1", "user_id": "2", "created_at": "2021-01-01T00:00:00Z", "reviewed_at": null, "application_status": "SUBMITTED",
        "rejection_reason": null, "user": { "id": "2", "username": "u", "discriminator": "0" }, "actioned_by_user": null,
        "form_responses": [{ "field_type": "TERMS", "label": "Rules", "values": ["be nice"], "required": true, "response": true }]
    })
}

// parity: Client.getGuildJoinRequests:query, Client.getGuildJoinRequests:options-default, Client.getGuildJoinRequests:response, Client.getGuildJoinRequests:endpoint, endpoint:GUILD_JOIN_REQUESTS, Client._formatGuildJoinRequest:fields, Client._formatGuildJoinRequest:form-responses
#[tokio::test]
async fn join_requests() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "guild_join_requests": [join_request()], "total": 1 }));
    server.respond_json(json!({}));
    let options = GetGuildJoinRequestsOptions {
        after: Some(Snowflake::new(1)),
        before: Some(Snowflake::new(99)),
        limit: Some(10),
        status: Some(GuildJoinRequestStatus::from("SUBMITTED")),
    };
    let page = c.get_guild_join_requests(GuildId::new(1), options).await.unwrap();
    assert_eq!(page.total, Some(1));
    let request = &page.guild_join_requests[0];
    assert_eq!(
        (request.id, request.user_id, request.guild_id),
        (Snowflake::new(9), Some(UserId::new(2)), Some(GuildId::new(1)))
    );
    assert_eq!(
        (
            request.created_at,
            request.reviewed_at,
            request.actioned_by_user.is_none()
        ),
        (Some(1609459200000), None, true)
    );
    assert_eq!(request.user.as_ref().unwrap().id, UserId::new(2));
    assert!(c.users().get(&UserId::new(2)).is_some(), "the user is cached");
    let form = request.form_responses.as_ref().unwrap();
    assert_eq!(
        (
            form[0].field_type.clone(),
            form[0].response.clone(),
            form[0].choices.clone()
        ),
        (
            Some(GuildMemberVerificationFormFieldType::from("TERMS")),
            Some(json!(true)),
            None
        )
    );
    let empty = c
        .get_guild_join_requests(GuildId::new(1), Default::default())
        .await
        .unwrap();
    assert!(empty.guild_join_requests.is_empty() && empty.total.is_none());
    let r = server.requests();
    assert_eq!(
        r[0].path,
        "/api/v10/guilds/1/requests?after=1&before=99&limit=10&status=SUBMITTED"
    );
    assert_eq!(r[1].path, "/api/v10/guilds/1/requests?");
}

// parity: Client.editGuildJoinRequest:body, Client.editGuildJoinRequest:response, Client.editGuildJoinRequest:endpoint, endpoint:GUILD_JOIN_REQUEST
#[tokio::test]
async fn edit_join_request() {
    let (server, c) = mock().await;
    let mut answer = join_request();
    answer["application_status"] = json!("REJECTED");
    answer["reviewed_at"] = json!("2021-01-02T00:00:00Z");
    answer["actioned_by_user"] = json!({ "id": "3", "username": "mod", "discriminator": "0" });
    answer["form_responses"] = Value::Null;
    server.respond_json(answer);
    let options = EditGuildJoinRequestOptions {
        action: Some(GuildJoinRequestStatus::from("REJECTED")),
        rejection_reason: Some(Some("no".into())),
    };
    let request = c
        .edit_guild_join_request(GuildId::new(1), Snowflake::new(9), options)
        .await
        .unwrap();
    assert_eq!(
        (
            request.reviewed_at,
            request.actioned_by_user.unwrap().id,
            request.form_responses.is_none()
        ),
        (Some(1609545600000), UserId::new(3), true)
    );
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str()),
        ("PATCH", "/api/v10/guilds/1/requests/9")
    );
    assert_eq!(r.json(), json!({ "action": "REJECTED", "rejection_reason": "no" }));
}

// parity: Client.getGuildNewMemberWelcome:null, Client.getGuildNewMemberWelcome:response, Client.getGuildNewMemberWelcome:lists-default, Client.getGuildNewMemberWelcome:endpoint, endpoint:GUILD_NEW_MEMBER_WELCOME
#[tokio::test]
async fn new_member_welcome() {
    let (server, c) = mock().await;
    server.respond_json(json!({
        "enabled": true, "guild_id": "1",
        "new_member_actions": [{ "action_type": 1, "channel_id": "10", "description": "say hi", "emoji": { "name": "👋" }, "title": "Hi" }],
        "resource_channels": [{ "channel_id": "11", "description": "faq", "icon": "h", "title": "FAQ" }],
        "welcome_message": { "author_ids": ["2"], "message": "welcome" }
    }));
    server.respond_json(json!({ "enabled": false, "guild_id": "1", "welcome_message": null }));
    let welcome = c.get_guild_new_member_welcome(GuildId::new(1)).await.unwrap().unwrap();
    assert_eq!(
        welcome.new_member_actions[0].action_type,
        Some(NewMemberActionType::from_value(1))
    );
    assert_eq!(
        welcome.new_member_actions[0].channel.channel_id,
        Some(ChannelId::new(10))
    );
    assert_eq!(welcome.resource_channels[0].icon.as_deref(), Some("h"));
    assert_eq!(welcome.welcome_message.unwrap().author_ids, vec![UserId::new(2)]);
    let bare = c.get_guild_new_member_welcome(GuildId::new(1)).await.unwrap().unwrap();
    assert!(bare.new_member_actions.is_empty() && bare.resource_channels.is_empty() && bare.welcome_message.is_none());
    assert!(
        c.get_guild_new_member_welcome(GuildId::new(1)).await.unwrap().is_none(),
        "an empty answer is None"
    );
    assert_eq!(server.requests()[0].path, "/api/v10/guilds/1/new-member-welcome");
}

// parity: Client.getVoiceRegions:guild, Client.getVoiceRegions:global, Client.getVoiceRegions:response, Client.getVoiceRegions:endpoint-1, Client.getVoiceRegions:endpoint-2, endpoint:GUILD_VOICE_REGIONS, endpoint:VOICE_REGIONS
#[tokio::test]
async fn voice_regions() {
    let region = json!([{ "id": "rotterdam", "name": "Rotterdam", "optimal": true, "deprecated": false, "custom": false, "vip": false }]);
    let (server, c) = mock().await;
    server.respond_json(region.clone());
    server.respond_json(region);
    assert!(c.get_voice_regions(Some(GuildId::new(1))).await.unwrap()[0].optimal);
    assert_eq!(c.get_voice_regions(None).await.unwrap()[0].id, "rotterdam");
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[1].path.as_str()),
        ("/api/v10/guilds/1/regions", "/api/v10/voice/regions")
    );
}
