//! Tests of the emoji and sticker methods against a mock server.

use bytes::Bytes;
use serde_json::json;

use super::*;
use crate::client::rest::test_support::{mock, rest_mode};
use crate::id::UserId;

fn emoji(id: u64) -> Value {
    json!({ "id": id.to_string(), "name": "e", "animated": false, "available": true, "managed": false, "require_colons": true, "roles": [],
            "user": { "id": "2", "username": "maker", "discriminator": "0" } })
}

fn sticker(id: u64) -> Value {
    json!({ "id": id.to_string(), "name": "s", "description": null, "tags": "smile", "type": 2, "format_type": 1, "guild_id": "1" })
}

// parity: Client.createEmoji:request, Client.createEmoji:body, Client.createEmoji:response, Client.createEmoji:endpoint, endpoint:APPLICATION_EMOJIS, Client.editEmoji:body, Client.editEmoji:response, Client.editEmoji:endpoint, Client.deleteEmoji:no-body, Client.deleteEmoji:endpoint, endpoint:APPLICATION_EMOJI
#[tokio::test]
async fn application_emojis() {
    let (server, c) = mock().await;
    server.respond_json(emoji(5));
    server.respond_json(emoji(5));
    let created = c
        .create_emoji(ApplicationEmojiOptions {
            image: "data:image/png;base64,AA".into(),
            name: "e".into(),
        })
        .await
        .unwrap();
    assert_eq!(created.id, Some(EmojiId::new(5)));
    c.edit_emoji(EmojiId::new(5), EditApplicationEmojiOptions { name: "renamed".into() })
        .await
        .unwrap();
    c.delete_emoji(EmojiId::new(5)).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("POST", "/api/v10/applications/7/emojis")
    );
    assert_eq!(r[0].json(), json!({ "image": "data:image/png;base64,AA", "name": "e" }));
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str(), r[1].json()),
        (
            "PATCH",
            "/api/v10/applications/7/emojis/5",
            json!({ "name": "renamed" })
        )
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str(), r[2].body.is_empty()),
        ("DELETE", "/api/v10/applications/7/emojis/5", true)
    );
}

// parity: Client.getEmoji:user-cached, Client.getEmoji:response, Client.getEmoji:endpoint, Client.getEmojis:user-cached, Client.getEmojis:response, Client.getEmojis:endpoint
#[tokio::test]
async fn fetch_application_emojis() {
    let (server, c) = mock().await;
    server.respond_json(emoji(5));
    server.respond_json(json!({ "items": [emoji(5), { "id": "6", "name": "x" }] }));
    let got = c.get_emoji(EmojiId::new(5)).await.unwrap();
    assert_eq!(got.user.unwrap().username, "maker");
    assert_eq!(
        c.users().get(&UserId::new(2)).unwrap().username,
        "maker",
        "the creator is cached"
    );
    let list = c.get_emojis().await.unwrap();
    assert_eq!((list.items.len(), list.items[1].user.is_none()), (2, true));
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[1].path.as_str()),
        ("/api/v10/applications/7/emojis/5", "/api/v10/applications/7/emojis")
    );
}

#[tokio::test]
async fn application_emojis_need_the_application() {
    let server = crate::test_util::MockServer::start().await;
    let c = crate::test_util::client_for(&server);
    assert!(c.get_emojis().await.is_err());
    assert!(server.requests().is_empty());
}

// parity: Client.getEmojiGuild:response, Client.getEmojiGuild:endpoint, endpoint:CUSTOM_EMOJI_GUILD
#[tokio::test]
async fn emoji_guild() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "id": "1", "name": "home" }));
    let guild = c.get_emoji_guild(EmojiId::new(5)).await.unwrap();
    assert_eq!((guild.id, guild.name.as_str()), (GuildId::new(1), "home"));
    assert!(c.guilds().get(&GuildId::new(1)).is_none());
    assert_eq!(server.single().path, "/api/v10/emojis/5/guild");
}

// parity: Client.createGuildEmoji:request, Client.createGuildEmoji:body, Client.createGuildEmoji:reason, Client.createGuildEmoji:response, Client.createGuildEmoji:endpoint, endpoint:GUILD_EMOJIS, Client.editGuildEmoji:body, Client.editGuildEmoji:reason, Client.editGuildEmoji:response, Client.editGuildEmoji:endpoint, endpoint:GUILD_EMOJI, Client.deleteGuildEmoji:reason, Client.deleteGuildEmoji:endpoint
#[tokio::test]
async fn guild_emojis() {
    let (server, c) = mock().await;
    server.respond_json(emoji(5));
    server.respond_json(emoji(5));
    let options = EmojiOptions {
        image: "data:x".into(),
        name: "e".into(),
        roles: Some(vec![RoleId::new(3)]),
    };
    assert_eq!(
        c.create_guild_emoji(GuildId::new(1), options, Some("add"))
            .await
            .unwrap()
            .name
            .as_deref(),
        Some("e")
    );
    let edit = EditGuildEmojiOptions {
        name: Some("f".into()),
        roles: None,
    };
    c.edit_guild_emoji(GuildId::new(1), EmojiId::new(5), edit, Some("rename"))
        .await
        .unwrap();
    c.delete_guild_emoji(GuildId::new(1), EmojiId::new(5), Some("remove"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("POST", "/api/v10/guilds/1/emojis", Some("add"))
    );
    assert_eq!(r[0].json(), json!({ "name": "e", "image": "data:x", "roles": ["3"] }));
    assert_eq!(
        (
            r[1].method.as_str(),
            r[1].path.as_str(),
            r[1].header("x-audit-log-reason")
        ),
        ("PATCH", "/api/v10/guilds/1/emojis/5", Some("rename"))
    );
    assert_eq!(r[1].json(), json!({ "name": "f" }));
    assert_eq!(
        (
            r[2].method.as_str(),
            r[2].path.as_str(),
            r[2].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/guilds/1/emojis/5?", Some("remove"))
    );
}

// parity: Client.getRESTGuildEmoji:rest-mode, Client.getRESTGuildEmoji:response, Client.getRESTGuildEmoji:endpoint, Client.getRESTGuildEmojis:rest-mode, Client.getRESTGuildEmojis:response, Client.getRESTGuildEmojis:endpoint, Client.getRESTGuildSticker:rest-mode, Client.getRESTGuildSticker:response, Client.getRESTGuildSticker:endpoint, Client.getRESTGuildStickers:rest-mode, Client.getRESTGuildStickers:response, Client.getRESTGuildStickers:endpoint, Client.getRESTSticker:rest-mode, Client.getRESTSticker:response, Client.getRESTSticker:endpoint, endpoint:STICKER
#[tokio::test]
async fn rest_emojis_and_stickers() {
    let (server, c) = mock().await;
    assert!(c.get_rest_guild_emoji(GuildId::new(1), EmojiId::new(5)).await.is_err());
    assert!(c.get_rest_guild_emojis(GuildId::new(1)).await.is_err());
    assert!(
        c.get_rest_guild_sticker(GuildId::new(1), StickerId::new(8))
            .await
            .is_err()
    );
    assert!(c.get_rest_guild_stickers(GuildId::new(1)).await.is_err());
    assert!(c.get_rest_sticker(StickerId::new(8)).await.is_err());
    assert!(server.requests().is_empty(), "no request outside REST mode");
    let (server, c) = rest_mode().await;
    server.respond_json(emoji(5));
    server.respond_json(json!([emoji(5)]));
    server.respond_json(sticker(8));
    server.respond_json(json!([sticker(8), sticker(9)]));
    server.respond_json(sticker(8));
    assert_eq!(
        c.get_rest_guild_emoji(GuildId::new(1), EmojiId::new(5))
            .await
            .unwrap()
            .id,
        Some(EmojiId::new(5))
    );
    assert_eq!(c.get_rest_guild_emojis(GuildId::new(1)).await.unwrap().len(), 1);
    assert_eq!(
        c.get_rest_guild_sticker(GuildId::new(1), StickerId::new(8))
            .await
            .unwrap()
            .tags,
        "smile"
    );
    assert_eq!(c.get_rest_guild_stickers(GuildId::new(1)).await.unwrap().len(), 2);
    assert_eq!(
        c.get_rest_sticker(StickerId::new(8)).await.unwrap().id,
        StickerId::new(8)
    );
    let paths: Vec<String> = server.requests().iter().map(|r| r.path.clone()).collect();
    assert_eq!(
        paths,
        [
            "/api/v10/guilds/1/emojis/5",
            "/api/v10/guilds/1/emojis",
            "/api/v10/guilds/1/stickers/8",
            "/api/v10/guilds/1/stickers",
            "/api/v10/stickers/8"
        ]
    );
}

// parity: Client.createGuildSticker:request, Client.createGuildSticker:body, Client.createGuildSticker:reason, Client.createGuildSticker:response, Client.createGuildSticker:endpoint, endpoint:GUILD_STICKERS
#[tokio::test]
async fn create_sticker() {
    let (server, c) = mock().await;
    server.respond_json(sticker(8));
    let options = CreateStickerOptions {
        description: None,
        file: FileContent {
            file: Bytes::from_static(b"PNG"),
            name: "s.png".into(),
            field_name: None,
        },
        name: "s".into(),
        tags: "smile".into(),
    };
    let created = c
        .create_guild_sticker(GuildId::new(1), options, Some("new"))
        .await
        .unwrap();
    assert_eq!(created.guild_id, Some(GuildId::new(1)));
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("POST", "/api/v10/guilds/1/stickers", Some("new"))
    );
    let text = r.text();
    assert!(text.contains("name=\"file\"; filename=\"s.png\""), "{text}");
    for (field, value) in [("description", ""), ("name", "s"), ("tags", "smile")] {
        assert!(
            text.contains(&format!("name=\"{field}\"\r\n\r\n{value}\r\n")),
            "{field} in {text}"
        );
    }
}

// parity: Client.editGuildSticker:body, Client.editGuildSticker:reason, Client.editGuildSticker:response, Client.editGuildSticker:endpoint, endpoint:GUILD_STICKER, Client.deleteGuildSticker:reason, Client.deleteGuildSticker:endpoint
#[tokio::test]
async fn edit_and_delete_sticker() {
    let (server, c) = mock().await;
    server.respond_json(sticker(8));
    let options = EditStickerOptions {
        description: Some("d".into()),
        name: None,
        tags: Some("t".into()),
    };
    c.edit_guild_sticker(GuildId::new(1), StickerId::new(8), options, Some("why"))
        .await
        .unwrap();
    c.delete_guild_sticker(GuildId::new(1), StickerId::new(8), None)
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("PATCH", "/api/v10/guilds/1/stickers/8", Some("why"))
    );
    assert_eq!(r[0].json(), json!({ "description": "d", "tags": "t" }));
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("DELETE", "/api/v10/guilds/1/stickers/8?")
    );
}

// parity: Client.getStickerPack:response, Client.getStickerPack:endpoint, endpoint:STICKER_PACK, Client.getStickerPacks:response, Client.getStickerPacks:endpoint, endpoint:STICKER_PACKS
#[tokio::test]
async fn sticker_packs() {
    let pack = json!({ "id": "3", "name": "Wumpus", "sku_id": "4", "description": "d", "banner_asset_id": "5", "cover_sticker_id": "8", "stickers": [sticker(8)] });
    let (server, c) = mock().await;
    server.respond_json(pack.clone());
    server.respond_json(json!({ "sticker_packs": [pack] }));
    let got = c.get_sticker_pack(StickerPackId::new(3)).await.unwrap();
    assert_eq!(
        (got.name.as_str(), got.stickers.len(), got.cover_sticker_id),
        ("Wumpus", 1, Some(StickerId::new(8)))
    );
    assert_eq!(
        c.get_sticker_packs().await.unwrap().sticker_packs[0].id,
        StickerPackId::new(3)
    );
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[1].path.as_str()),
        ("/api/v10/sticker-packs/3", "/api/v10/sticker-packs")
    );
}
