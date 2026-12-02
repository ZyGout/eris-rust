//! Tests of the role methods against a mock server.

use serde_json::json;

use super::*;
use crate::client::rest::test_support::{mock, rest_mode};
use crate::structures::guild::Guild;

fn role(id: u64, position: i64) -> Value {
    json!({ "id": id.to_string(), "name": format!("r{id}"), "position": position, "permissions": "8", "color": 0, "hoist": false, "managed": false, "mentionable": false })
}

fn cached_guild(c: &Client) -> Arc<Guild> {
    let roles: Vec<Value> = vec![role(1, 0), role(2, 1), role(3, 2), role(4, 3), role(5, 4)];
    c.guilds()
        .add(Guild::new(&json!({ "id": "1", "name": "g", "roles": roles }), c), false)
}

// parity: Client.createRole:permissions, Client.createRole:body, Client.createRole:colors, Client.createRole:reason, Client.createRole:response-uncached, Client.createRole:endpoint
#[tokio::test]
async fn create_role_uncached() {
    let (server, c) = mock().await;
    server.respond_json(role(9, 1));
    let options = RoleOptions {
        color: Some(0xff0000),
        colors: Some(RoleColors {
            primary_color: 1,
            secondary_color: Some(2),
            tertiary_color: None,
        }),
        hoist: Some(true),
        icon: Some(None),
        mentionable: Some(false),
        name: Some("mod".into()),
        permissions: Some(Permissions::KICK_MEMBERS | Permissions::BAN_MEMBERS),
        unicode_emoji: Some(Some("🛡️".into())),
    };
    let created = c.create_role(GuildId::new(1), options, Some("staff")).await.unwrap();
    assert_eq!(
        (created.id, created.guild_id),
        (RoleId::new(9), GuildId::new(1)),
        "the Rust role keeps the guild id"
    );
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("POST", "/api/v10/guilds/1/roles", Some("staff"))
    );
    assert_eq!(
        r.json(),
        json!({ "name": "mod", "permissions": "6", "color": 16711680, "colors": { "primary_color": 1, "secondary_color": 2, "tertiary_color": null },
                "hoist": true, "icon": null, "mentionable": false, "unicode_emoji": "🛡️" })
    );
}

// parity: Client.createRole:response-cached-guild
#[tokio::test]
async fn create_role_cached_guild() {
    let (server, c) = mock().await;
    let guild = cached_guild(&c);
    server.respond_json(role(9, 1));
    server.respond_json(json!({ "id": "1", "name": "changed", "position": 0, "permissions": "0" }));
    let created = c
        .create_role(GuildId::new(1), RoleOptions::default(), None)
        .await
        .unwrap();
    assert!(
        Arc::ptr_eq(&created, &guild.roles.get(&RoleId::new(9)).unwrap()),
        "added to the guild"
    );
    let cached = c
        .create_role(
            GuildId::new(1),
            RoleOptions::from(&*guild.roles.get(&RoleId::new(2)).unwrap()),
            None,
        )
        .await
        .unwrap();
    assert_eq!(cached.name, "r1", "the already cached role is returned");
    let copy = server.requests()[1].json();
    assert_eq!(
        (copy["name"].clone(), copy["permissions"].clone()),
        (json!("r2"), json!("8")),
        "a role gives its options"
    );
    assert_eq!(server.requests()[0].json(), json!({}));
}

// parity: Client.editRole:unicode-emoji, Client.editRole:permissions, Client.editRole:colors, Client.editRole:other-keys, Client.editRole:reason, Client.editRole:eris-extra-keys, Client.editRole:response, Client.editRole:endpoint, endpoint:GUILD_ROLE, Client.deleteRole:reason, Client.deleteRole:endpoint
#[tokio::test]
async fn edit_and_delete_role() {
    let (server, c) = mock().await;
    let guild = cached_guild(&c);
    server.respond_json(json!({ "id": "2", "name": "renamed", "position": 1, "permissions": "0" }));
    let options = RoleOptions {
        name: Some("renamed".into()),
        permissions: Some(Permissions::empty()),
        unicode_emoji: Some(None),
        colors: Some(RoleColors {
            primary_color: 5,
            secondary_color: None,
            tertiary_color: None,
        }),
        ..Default::default()
    };
    let edited = c
        .edit_role(GuildId::new(1), RoleId::new(2), options, Some("why"))
        .await
        .unwrap();
    assert_eq!((edited.name.as_str(), edited.guild_id), ("renamed", GuildId::new(1)));
    assert_eq!(guild.roles.get(&RoleId::new(2)).unwrap().name, "r2", "not cached");
    c.delete_role(GuildId::new(1), RoleId::new(2), Some("bye"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("PATCH", "/api/v10/guilds/1/roles/2", Some("why"))
    );
    assert_eq!(
        r[0].json(),
        json!({ "name": "renamed", "permissions": "0", "colors": { "primary_color": 5, "secondary_color": null, "tertiary_color": null }, "unicode_emoji": null })
    );
    assert!(r[0].json().get("unicodeEmoji").is_none());
    assert_eq!(
        (
            r[1].method.as_str(),
            r[1].path.as_str(),
            r[1].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/guilds/1/roles/2?", Some("bye"))
    );
}

// parity: Client.editRolePosition:default-role, Client.editRolePosition:role-not-found, Client.editRolePosition:guild-not-cached, Client.editRolePosition:same-position, Client.editRolePosition:siblings, Client.editRolePosition:move-direction, Client.editRolePosition:positions, Client.editRolePosition:endpoint, endpoint:GUILD_ROLES
#[tokio::test]
async fn edit_role_position() {
    let (server, c) = mock().await;
    let err = |e: Error| e.to_string();
    assert_eq!(
        err(c
            .edit_role_position(GuildId::new(1), RoleId::new(2), 1)
            .await
            .unwrap_err()),
        "Guild 1 is not cached"
    );
    cached_guild(&c);
    assert_eq!(
        err(c
            .edit_role_position(GuildId::new(1), RoleId::new(1), 3)
            .await
            .unwrap_err()),
        "Cannot move default role"
    );
    assert_eq!(
        err(c
            .edit_role_position(GuildId::new(1), RoleId::new(8), 3)
            .await
            .unwrap_err()),
        "Role 8 not found"
    );
    c.edit_role_position(GuildId::new(1), RoleId::new(3), 2).await.unwrap();
    assert!(server.requests().is_empty(), "same position: no request");
    c.edit_role_position(GuildId::new(1), RoleId::new(2), 3).await.unwrap();
    c.edit_role_position(GuildId::new(1), RoleId::new(5), 2).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("PATCH", "/api/v10/guilds/1/roles")
    );
    assert_eq!(
        r[0].json(),
        json!([{ "id": "3", "position": 1 }, { "id": "4", "position": 2 }, { "id": "2", "position": 3 }]),
        "moved up: appended"
    );
    assert_eq!(
        r[1].json(),
        json!([{ "id": "5", "position": 2 }, { "id": "3", "position": 3 }, { "id": "4", "position": 4 }]),
        "moved down: prepended"
    );
}

// parity: Client.getGuildRoleMemberCounts:response, Client.getGuildRoleMemberCounts:endpoint, endpoint:GUILD_ROLE_MEMBER_COUNTS, Client.getGuildRolePermissions:response, Client.getGuildRolePermissions:endpoint, endpoint:GUILD_PERMISSIONS_ROLE
#[tokio::test]
async fn role_counts_and_permissions() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "2": 5, "3": 0 }));
    server.respond_json(json!({ "permissions": "2048" }));
    let counts = c.get_guild_role_member_counts(GuildId::new(1)).await.unwrap();
    assert_eq!(counts, BTreeMap::from([(RoleId::new(2), 5), (RoleId::new(3), 0)]));
    let p = c
        .get_guild_role_permissions(GuildId::new(1), RoleId::new(2))
        .await
        .unwrap();
    assert_eq!((p.allow, p.deny), (Permissions::SEND_MESSAGES, Permissions::empty()));
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[1].path.as_str()),
        (
            "/api/v10/guilds/1/roles/member-counts",
            "/api/v10/guilds/1/permissions/role/2"
        )
    );
}

// parity: Client.getRESTGuildRole:rest-mode, Client.getRESTGuildRole:response, Client.getRESTGuildRole:rust-guild-id, Client.getRESTGuildRole:endpoint, Client.getRESTGuildRoles:rest-mode, Client.getRESTGuildRoles:response, Client.getRESTGuildRoles:endpoint
#[tokio::test]
async fn rest_roles() {
    let (server, c) = mock().await;
    assert!(c.get_rest_guild_role(GuildId::new(1), RoleId::new(2)).await.is_err());
    assert!(c.get_rest_guild_roles(GuildId::new(1)).await.is_err());
    assert!(server.requests().is_empty());
    let (server, c) = rest_mode().await;
    server.respond_json(role(2, 1));
    server.respond_json(json!([role(1, 0), role(2, 1)]));
    assert_eq!(
        c.get_rest_guild_role(GuildId::new(1), RoleId::new(2))
            .await
            .unwrap()
            .guild_id,
        GuildId::new(1)
    );
    let roles = c.get_rest_guild_roles(GuildId::new(1)).await.unwrap();
    assert_eq!((roles.len(), roles[1].guild_id), (2, GuildId::new(1)));
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[1].path.as_str()),
        ("/api/v10/guilds/1/roles/2", "/api/v10/guilds/1/roles")
    );
}
