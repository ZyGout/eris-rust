//! Tests of the application, OAuth2 and Social SDK methods against a mock server.

use bytes::Bytes;
use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;
use crate::constants::ProfileDynamicFieldType;
use crate::types::application::{ApplicationIdentityProfileDynamicField, ApplicationIdentityProfileFieldValue};

fn application() -> Value {
    json!({ "id": "7", "name": "app", "icon": null, "description": "d", "bot_public": true, "bot_require_code_grant": false, "verify_key": "k",
            "owner": { "id": "2", "username": "owner", "discriminator": "0" }, "team": null })
}

fn token() -> Value {
    json!({ "access_token": "a", "token_type": "Bearer", "expires_in": 3600, "expires_at_s": 1609459200, "refresh_token": "r", "scope": "identify",
            "scopes": ["identify"], "id_token": "i" })
}

fn external() -> ExternalAuthOptions {
    ExternalAuthOptions {
        client_id: ApplicationId::new(7),
        client_secret: Some(None),
        external_auth_token: "ext".into(),
        external_auth_type: ProvisionalAccountAuthType::from("OIDC"),
    }
}

// parity: Client.getCurrentApplication:response, Client.getCurrentApplication:endpoint, Client.editCurrentApplication:body, Client.editCurrentApplication:response, Client.editCurrentApplication:endpoint, endpoint:APPLICATION
#[tokio::test]
async fn current_application() {
    let (server, c) = mock().await;
    server.respond_json(application());
    // -1 is "no limit": the answer keeps it.
    let mut edited = application();
    edited["max_participants"] = json!(-1);
    server.respond_json(edited);
    assert_eq!(c.get_current_application().await.unwrap().name.as_deref(), Some("app"));
    let options = EditApplicationOptions {
        cover_image: Some(None),
        custom_install_url: Some("https://i".into()),
        description: Some("d".into()),
        event_webhooks_status: Some(ApplicationEventWebhookStatus::from_value(2)),
        event_webhooks_types: Some(vec!["APPLICATION_AUTHORIZED".into()]),
        event_webhooks_url: Some("https://e".into()),
        explicit_content_filter: Some(Some(ApplicationExplicitContentFilterType::from_value(1))),
        flags: Some(8),
        icon: Some(Some("data:i".into())),
        install_params: Some(ApplicationInstallParams {
            permissions: "8".into(),
            scopes: vec!["bot".into()],
        }),
        integration_types_config: Some(vec![(
            ApplicationIntegrationType::from_value(0),
            ApplicationIntegrationTypeConfiguration::default(),
        )]),
        interactions_endpoint_url: Some("https://x".into()),
        max_participants: Some(Some(-1)),
        role_connections_verification_url: Some("https://v".into()),
        tags: Some(vec!["fun".into()]),
        team_id: Some(None),
    };
    let edited = c.edit_current_application(options).await.unwrap();
    assert_eq!(edited.max_participants, Some(-1));
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("GET", "/api/v10/applications/@me")
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("PATCH", "/api/v10/applications/@me")
    );
    assert_eq!(
        r[1].json(),
        json!({ "cover_image": null, "custom_install_url": "https://i", "description": "d", "event_webhooks_status": 2, "event_webhooks_types": ["APPLICATION_AUTHORIZED"],
                "event_webhooks_url": "https://e", "explicit_content_filter": 1, "flags": 8, "icon": "data:i", "install_params": { "permissions": "8", "scopes": ["bot"] },
                "integration_types_config": { "0": {} }, "interactions_endpoint_url": "https://x", "max_participants": -1,
                "role_connections_verification_url": "https://v", "tags": ["fun"], "team_id": null })
    );
}

// parity: Client.getOAuthApplication:response, Client.getOAuthApplication:endpoint, endpoint:OAUTH2_APPLICATION, Client.getOAuth2Authorization:response, Client.getOAuth2Authorization:endpoint, endpoint:OAUTH2_AUTHORIZATION, Client.getOAuth2Keys:response, Client.getOAuth2Keys:endpoint, endpoint:OAUTH2_KEYS
#[tokio::test]
async fn oauth2() {
    let (server, c) = mock().await;
    server.respond_json(application());
    server.respond_json(
        json!({ "application": { "id": "7", "name": "app" }, "expires": "2021-01-01T00:00:00Z", "scopes": ["identify"],
                                "user": { "id": "2", "username": "u", "discriminator": "0" } }),
    );
    server.respond_json(json!({ "application": { "id": "7" }, "expires": "2021-01-01T00:00:00Z", "scopes": [] }));
    server.respond_json(
        json!({ "keys": [{ "alg": "RS256", "e": "AQAB", "kid": "1", "kty": "RSA", "n": "x", "use": "sig" }] }),
    );
    assert_eq!(
        c.get_oauth_application().await.unwrap().verify_key.as_deref(),
        Some("k")
    );
    let auth = c.get_oauth2_authorization().await.unwrap();
    assert_eq!(
        (auth.expires, auth.scopes.clone(), auth.user.unwrap().id),
        (Some(1609459200000), vec!["identify".to_string()], UserId::new(2))
    );
    assert!(c.users().get(&UserId::new(2)).is_some(), "the user is cached");
    assert!(c.get_oauth2_authorization().await.unwrap().user.is_none());
    let keys = c.get_oauth2_keys().await.unwrap();
    assert_eq!((keys[0].kid.as_str(), keys[0].usage.as_str()), ("1", "sig"));
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/oauth2/applications/@me");
    assert_eq!(r[1].path, "/api/v10/oauth2/@me");
    assert_eq!(
        (r[3].path.as_str(), r[3].header("authorization")),
        ("/api/v10/oauth2/keys", None)
    );
}

// parity: Client.uploadApplicationAttachment:application-default, Client.uploadApplicationAttachment:multipart, Client.uploadApplicationAttachment:response, Client.uploadApplicationAttachment:endpoint, endpoint:APPLICATION_ATTACHMENT
#[tokio::test]
async fn upload_attachment() {
    let (server, c) = mock().await;
    let attachment = json!({ "attachment": { "id": "9", "filename": "a.png", "size": 3, "url": "https://cdn", "proxy_url": "https://proxy" } });
    server.respond_json(attachment.clone());
    server.respond_json(attachment);
    let file = FileContent {
        file: Bytes::from_static(b"PNG"),
        name: "a.png".into(),
        field_name: None,
    };
    let uploaded = c.upload_application_attachment(file.clone(), None).await.unwrap();
    assert_eq!(uploaded.filename, "a.png");
    c.upload_application_attachment(file, Some(ApplicationId::new(8)))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[1].path.as_str()),
        (
            "POST",
            "/api/v10/applications/7/attachment",
            "/api/v10/applications/8/attachment"
        )
    );
    let text = r[0].text();
    assert!(
        text.contains("name=\"file\"; filename=\"a.png\"") && !text.contains("payload_json"),
        "{text}"
    );
}

// parity: Client.getApplicationActivityInstance:response, Client.getApplicationActivityInstance:endpoint, endpoint:APPLICATION_ACTIVITY_INSTANCE
#[tokio::test]
async fn activity_instance() {
    let (server, c) = mock().await;
    server.respond_json(
        json!({ "application_id": "7", "instance_id": "i-1", "launch_id": "l", "users": ["2"],
                                "location": { "id": "gc-1-10", "kind": "gc", "channel_id": "10", "guild_id": "1" } }),
    );
    server.respond_json(json!({ "application_id": "7", "instance_id": "i-2", "launch_id": "l", "users": [] }));
    let instance = c.get_application_activity_instance("i-1").await.unwrap();
    let location = instance.location.unwrap();
    assert_eq!(
        (location.channel_id, location.guild_id, location.kind.as_deref()),
        (Some(ChannelId::new(10)), Some(GuildId::new(1)), Some("gc"))
    );
    assert_eq!(instance.users, vec![UserId::new(2)]);
    assert!(
        c.get_application_activity_instance("i-2")
            .await
            .unwrap()
            .location
            .is_none()
    );
    assert_eq!(
        server.requests()[0].path,
        "/api/v10/applications/7/activity-instances/i-1"
    );
}

// parity: Client._formatAccessToken:fields, Client._formatAccessToken:expires-at, Client.createChildApplicationToken:request, Client.createChildApplicationToken:body, Client.createChildApplicationToken:response, Client.createChildApplicationToken:endpoint, endpoint:PARTNER_SDK_CHILD_TOKEN
#[tokio::test]
async fn child_token() {
    let (server, c) = mock().await;
    server.respond_json(token());
    let options = ChildApplicationTokenOptions {
        child_application_id: ApplicationId::new(8),
        parent_access_token: "p".into(),
        parent_client_secret: "s".into(),
    };
    let t = c.create_child_application_token(options).await.unwrap();
    assert_eq!(
        t,
        AccessToken {
            access_token: Some("a".into()),
            expires_at: Some(1609459200000),
            expires_in: Some(3600),
            id_token: Some("i".into()),
            refresh_token: Some("r".into()),
            scope: Some("identify".into()),
            scopes: Some(vec!["identify".into()]),
            token_type: Some("Bearer".into()),
        }
    );
    assert_eq!(format_access_token(&json!({ "access_token": "a" })).expires_at, None);
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("authorization")),
        ("POST", "/api/v10/partner-sdk/child-token", None)
    );
    assert_eq!(
        r.json(),
        json!({ "child_application_id": "8", "parent_access_token": "p", "parent_client_secret": "s" })
    );
}

// parity: Client.createProvisionalAccountToken:body, Client.createProvisionalAccountToken:response, Client.createProvisionalAccountToken:endpoint, endpoint:PARTNER_SDK_TOKEN_BOT, Client.exchangeProvisionalAccountToken:body, Client.exchangeProvisionalAccountToken:response, Client.exchangeProvisionalAccountToken:endpoint, endpoint:PARTNER_SDK_TOKEN
#[tokio::test]
async fn provisional_tokens() {
    let (server, c) = mock().await;
    server.respond_json(token());
    server.respond_json(token());
    let options = ProvisionalAccountTokenOptions {
        external_user_id: "player".into(),
        preferred_global_name: Some(Some("P".into())),
        provisional_user_id: Some(None),
    };
    assert_eq!(
        c.create_provisional_account_token(options)
            .await
            .unwrap()
            .access_token
            .as_deref(),
        Some("a")
    );
    assert_eq!(
        c.exchange_provisional_account_token(external())
            .await
            .unwrap()
            .token_type
            .as_deref(),
        Some("Bearer")
    );
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[0].header("authorization").is_some()),
        ("/api/v10/partner-sdk/token/bot", true)
    );
    assert_eq!(
        r[0].json(),
        json!({ "external_user_id": "player", "preferred_global_name": "P", "provisional_user_id": null })
    );
    assert_eq!(
        (r[1].path.as_str(), r[1].header("authorization")),
        ("/api/v10/partner-sdk/token", None)
    );
    assert_eq!(
        r[1].json(),
        json!({ "client_id": "7", "client_secret": null, "external_auth_token": "ext", "external_auth_type": "OIDC" })
    );
}

// parity: Client.unmergeProvisionalAccount:body, Client.unmergeProvisionalAccount:endpoint, endpoint:PARTNER_SDK_UNMERGE_BOT, Client.unmergeProvisionalAccountWithExternalAuth:body, Client.unmergeProvisionalAccountWithExternalAuth:endpoint, endpoint:PARTNER_SDK_UNMERGE
#[tokio::test]
async fn unmerge() {
    let (server, c) = mock().await;
    c.unmerge_provisional_account("player").await.unwrap();
    c.unmerge_provisional_account_with_external_auth(external())
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[0].json(), r[0].header("authorization").is_some()),
        (
            "/api/v10/partner-sdk/provisional-accounts/unmerge/bot",
            json!({ "external_user_id": "player" }),
            true
        )
    );
    assert_eq!(
        (r[1].path.as_str(), r[1].header("authorization")),
        ("/api/v10/partner-sdk/provisional-accounts/unmerge", None)
    );
    assert_eq!(r[1].json()["external_auth_type"], json!("OIDC"));
}

// parity: Client._formatApplicationIdentity:fields, Client.getUserApplicationIdentities:response, Client.getUserApplicationIdentities:endpoint, endpoint:USER_APPLICATION_IDENTITIES, Client.getExternalApplicationIdentities:encode, Client.getExternalApplicationIdentities:route, Client.getExternalApplicationIdentities:query, Client.getExternalApplicationIdentities:response, Client.getExternalApplicationIdentities:endpoint, endpoint:APPLICATION_IDENTITIES
#[tokio::test]
async fn identities() {
    let (server, c) = mock().await;
    let list = json!({ "identities": [{ "provider_id": "p", "provider_issued_user_id": "u/1", "provider_type": "oidc", "user_id": "2" }, { "provider_issued_user_id": "x", "provider_type": "steam", "user_id": "3" }] });
    server.respond_json(list.clone());
    server.respond_json(list);
    let got = c.get_user_application_identities(UserId::new(2)).await.unwrap();
    assert_eq!(
        got[0],
        ApplicationIdentity {
            provider_id: Some("p".into()),
            provider_issued_user_id: Some("u/1".into()),
            provider_type: Some("oidc".into()),
            user_id: Some(UserId::new(2))
        }
    );
    assert_eq!(got[1].provider_id, None);
    c.get_external_application_identities("o i/dc", "u/1?", Some("p"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/users/2/application-identities/7");
    assert_eq!(
        r[1].path,
        "/api/v10/applications/7/application-identities/o%20i%2Fdc/u%2F1%3F?provider_id=p"
    );
    assert_eq!(
        r[1].route(),
        "/api/v10/applications/7/application-identities/o%20i%2Fdc/u%2F1%3F"
    );
    let bucket = c
        .request_handler()
        .ratelimit("/applications/:id/application-identities/:type/:id");
    assert!(bucket.is_some(), "the request used the given rate limit route");
}

// parity: Client.deleteApplicationIdentity:encode, Client.deleteApplicationIdentity:route, Client.deleteApplicationIdentity:body, Client.deleteApplicationIdentity:endpoint, endpoint:USER_APPLICATION_IDENTITY_DELETE
#[tokio::test]
async fn delete_identity() {
    let (server, c) = mock().await;
    c.delete_application_identity(UserId::new(2), "oidc", "a b", Some("p"))
        .await
        .unwrap();
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str()),
        ("POST", "/api/v10/users/2/application-identities/7/oidc/a%20b/delete")
    );
    assert_eq!(r.json(), json!({ "provider_id": "p" }));
    assert!(
        c.request_handler()
            .ratelimit("/users/:id/application-identities/:id/:type/:id/delete")
            .is_some()
    );
}

// parity: Client.getApplicationIdentityProfile:encode, Client.getApplicationIdentityProfile:route, Client.getApplicationIdentityProfile:response, Client.getApplicationIdentityProfile:endpoint, endpoint:APPLICATION_IDENTITY_PROFILE, Client.editApplicationIdentityProfile:encode, Client.editApplicationIdentityProfile:route, Client.editApplicationIdentityProfile:body, Client.editApplicationIdentityProfile:endpoint
#[tokio::test]
async fn identity_profiles() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "username": "player", "metadata": null,
                                "data": { "primary": { "rank_name": "Gold", "total_wins": 10 }, "dynamic": [{ "name": "level", "type": 2, "value": 5 }] } }));
    let profile = c.get_application_identity_profile(UserId::new(2), "u/1").await.unwrap();
    let data = profile.data.unwrap();
    assert_eq!(
        (data.primary.unwrap().rank_name.as_deref(), profile.username.as_deref()),
        (Some("Gold"), Some("player"))
    );
    assert_eq!(
        data.dynamic.unwrap()[0].value,
        ApplicationIdentityProfileFieldValue::Number(5.0)
    );
    let options = EditApplicationIdentityProfileOptions {
        data: Some(ApplicationIdentityProfileData {
            dynamic: Some(vec![ApplicationIdentityProfileDynamicField {
                name: "level".into(),
                kind: ProfileDynamicFieldType::from_value(2),
                value: ApplicationIdentityProfileFieldValue::Number(6.0),
            }]),
            primary: None,
        }),
        username: Some("player".into()),
    };
    assert!(
        c.edit_application_identity_profile(UserId::new(2), "u/1", options)
            .await
            .unwrap()
            .is_none(),
        "nothing answered"
    );
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/applications/7/users/2/identities/u%2F1/profile");
    assert_eq!(
        (r[1].method.as_str(), r[1].json()),
        (
            "PATCH",
            json!({ "data": { "dynamic": [{ "name": "level", "type": 2, "value": 6.0 }] }, "username": "player" })
        )
    );
    assert!(
        c.request_handler()
            .ratelimit("/applications/:id/users/:id/identities/:id/profile")
            .is_some()
    );
}

#[tokio::test]
async fn an_application_keeps_the_keys_it_does_not_type() {
    // Eris returns the whole object: keys the struct does not declare are kept in `extra`.
    let (server, c) = mock().await;
    let mut answer = application();
    answer["hook"] = json!(true);
    answer["summary"] = json!("");
    server.respond_json(answer);
    let app = c.get_oauth_application().await.unwrap();
    assert_eq!(
        (app.extra.get("hook"), app.extra.get("summary")),
        (Some(&json!(true)), Some(&json!("")))
    );
}
