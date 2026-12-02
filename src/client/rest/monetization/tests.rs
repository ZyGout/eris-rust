//! Tests of the monetization methods against a mock server.

use serde_json::{Value, json};

use super::*;
use crate::client::rest::test_support::mock;

fn entitlement(id: u64) -> Value {
    json!({ "id": id.to_string(), "sku_id": "3", "application_id": "7", "user_id": "2", "type": 8, "deleted": false, "consumed": false })
}

fn subscription(id: u64) -> Value {
    json!({ "id": id.to_string(), "user_id": "2", "sku_ids": ["3"], "entitlement_ids": ["5"], "status": 0,
            "current_period_start": "2021-01-01T00:00:00Z", "current_period_end": "2021-02-01T00:00:00Z" })
}

// parity: Client.consumeEntitlement:request, Client.consumeEntitlement:endpoint, endpoint:ENTITLEMENT_CONSUME, Client.createTestEntitlement:body, Client.createTestEntitlement:response, Client.createTestEntitlement:endpoint, Client.deleteTestEntitlement:no-body, Client.deleteTestEntitlement:endpoint, Client.getEntitlement:response, Client.getEntitlement:endpoint, endpoint:ENTITLEMENT
#[tokio::test]
async fn entitlements() {
    let (server, c) = mock().await;
    c.consume_entitlement(EntitlementId::new(5)).await.unwrap();
    server.respond_json(entitlement(5));
    server.respond_json(entitlement(5));
    let options = CreateTestEntitlementOptions {
        owner_id: Snowflake::new(2),
        owner_type: EntitlementOwnerType::from_value(2),
        sku_id: SkuId::new(3),
    };
    assert_eq!(
        c.create_test_entitlement(options).await.unwrap().id,
        EntitlementId::new(5)
    );
    assert_eq!(
        c.get_entitlement(EntitlementId::new(5)).await.unwrap().sku_id,
        Some(SkuId::new(3))
    );
    c.delete_test_entitlement(EntitlementId::new(5)).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].body.is_empty()),
        ("POST", "/api/v10/applications/7/entitlements/5/consume", true)
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("POST", "/api/v10/applications/7/entitlements")
    );
    assert_eq!(r[1].json(), json!({ "owner_id": "2", "owner_type": 2, "sku_id": "3" }));
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str()),
        ("GET", "/api/v10/applications/7/entitlements/5")
    );
    assert_eq!(
        (r[3].method.as_str(), r[3].path.as_str(), r[3].body.is_empty()),
        ("DELETE", "/api/v10/applications/7/entitlements/5", true)
    );
}

// parity: Client.getEntitlements:query, Client.getEntitlements:sku-ids, Client.getEntitlements:options-default, Client.getEntitlements:response, Client.getEntitlements:endpoint, endpoint:ENTITLEMENTS
#[tokio::test]
async fn list_entitlements() {
    let (server, c) = mock().await;
    server.respond_json(json!([entitlement(5), entitlement(6)]));
    server.respond_json(json!([]));
    let options = GetEntitlementsOptions {
        after: Some(EntitlementId::new(1)),
        before: Some(EntitlementId::new(9)),
        exclude_deleted: Some(true),
        exclude_ended: Some(false),
        guild_id: Some(GuildId::new(4)),
        limit: Some(10),
        only_active: Some(true),
        sku_ids: Some(vec![SkuId::new(3), SkuId::new(4)]),
        user_id: Some(UserId::new(2)),
    };
    assert_eq!(c.get_entitlements(options).await.unwrap().len(), 2);
    c.get_entitlements(Default::default()).await.unwrap();
    let r = server.requests();
    assert_eq!(
        r[0].path,
        "/api/v10/applications/7/entitlements?after=1&before=9&exclude_deleted=true&exclude_ended=false&guild_id=4&limit=10&only_active=true&sku_ids=3%2C4&user_id=2"
    );
    assert_eq!(r[1].path, "/api/v10/applications/7/entitlements?");
}

// parity: Client.getSelfEntitlements:query, Client.getSelfEntitlements:options-default, Client.getSelfEntitlements:response, Client.getSelfEntitlements:endpoint, endpoint:USER_APPLICATION_ENTITLEMENTS
#[tokio::test]
async fn self_entitlements() {
    let (server, c) = mock().await;
    server.respond_json(json!([entitlement(5)]));
    server.respond_json(json!([]));
    let options = GetSelfEntitlementsOptions {
        exclude_consumed: Some(true),
        sku_ids: Some(vec![SkuId::new(3)]),
    };
    assert_eq!(
        c.get_self_entitlements(ApplicationId::new(8), options).await.unwrap()[0].id,
        EntitlementId::new(5)
    );
    c.get_self_entitlements(ApplicationId::new(8), Default::default())
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        r[0].path,
        "/api/v10/users/@me/applications/8/entitlements?exclude_consumed=true&sku_ids=3"
    );
    assert_eq!(r[1].path, "/api/v10/users/@me/applications/8/entitlements?");
}

// parity: Client.getSKUs:response, Client.getSKUs:endpoint, endpoint:APPLICATION_SKUS
#[tokio::test]
async fn skus() {
    let (server, c) = mock().await;
    server.respond_json(
        json!([{ "id": "3", "type": 5, "application_id": "7", "name": "Premium", "slug": "premium", "flags": 128 }]),
    );
    let skus = c.get_skus().await.unwrap();
    assert_eq!((skus[0].id, skus[0].name.as_deref()), (SkuId::new(3), Some("Premium")));
    assert_eq!(server.single().path, "/api/v10/applications/7/skus");
}

// parity: Client.getSKUSubscription:query, Client.getSKUSubscription:response, Client.getSKUSubscription:endpoint, endpoint:SKU_SUBSCRIPTION, Client.getSKUSubscriptions:query, Client.getSKUSubscriptions:options-default, Client.getSKUSubscriptions:response, Client.getSKUSubscriptions:endpoint, endpoint:SKU_SUBSCRIPTIONS
#[tokio::test]
async fn subscriptions() {
    let (server, c) = mock().await;
    server.respond_json(subscription(6));
    server.respond_json(json!([subscription(6), subscription(7)]));
    server.respond_json(json!([]));
    let one = c
        .get_sku_subscription(SkuId::new(3), SubscriptionId::new(6), Some(UserId::new(2)))
        .await
        .unwrap();
    assert_eq!(
        (one.id, one.current_period_start),
        (SubscriptionId::new(6), Some(1609459200000))
    );
    let options = GetSkuSubscriptionsOptions {
        after: Some(SubscriptionId::new(1)),
        before: Some(SubscriptionId::new(9)),
        limit: Some(2),
        user_id: Some(UserId::new(2)),
    };
    assert_eq!(c.get_sku_subscriptions(SkuId::new(3), options).await.unwrap().len(), 2);
    c.get_sku_subscriptions(SkuId::new(3), Default::default())
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(r[0].path, "/api/v10/skus/3/subscriptions/6?user_id=2");
    assert_eq!(
        r[1].path,
        "/api/v10/skus/3/subscriptions?after=1&before=9&limit=2&user_id=2"
    );
    assert_eq!(r[2].path, "/api/v10/skus/3/subscriptions?");
}
