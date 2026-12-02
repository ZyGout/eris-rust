//! Tests of the soundboard, stage instance and template methods against a mock server.

use serde_json::{Value, json};

use super::*;
use crate::client::rest::test_support::mock;
use crate::id::StageInstanceId;

fn sound(id: u64) -> Value {
    json!({ "sound_id": id.to_string(), "name": "boom", "volume": 0.5, "emoji_id": null, "emoji_name": "💥", "guild_id": "1", "available": true })
}

fn stage(topic: &str) -> Value {
    json!({ "id": "4", "guild_id": "1", "channel_id": "10", "topic": topic, "privacy_level": 2, "discoverable_disabled": false, "guild_scheduled_event_id": null })
}

fn template(code: &str) -> Value {
    json!({ "code": code, "name": "t", "description": null, "usage_count": 0, "creator_id": "2", "created_at": "2021-01-01T00:00:00Z",
            "updated_at": "2021-01-01T00:00:00Z", "source_guild_id": "1", "serialized_source_guild": { "name": "g" }, "is_dirty": null })
}

// parity: Client.createGuildSoundboardSound:request, Client.createGuildSoundboardSound:body, Client.createGuildSoundboardSound:reason, Client.createGuildSoundboardSound:eris-extra-keys, Client.createGuildSoundboardSound:response, Client.createGuildSoundboardSound:endpoint, endpoint:SOUNDBOARD_SOUNDS_GUILD
#[tokio::test]
async fn create_sound() {
    let (server, c) = mock().await;
    server.respond_json(sound(5));
    let options = GuildSoundboardSoundCreate {
        base: GuildSoundboardSoundBase {
            emoji_id: Some(None),
            emoji_name: Some(Some("💥".into())),
            name: None,
            volume: Some(Some(0.5)),
        },
        name: "boom".into(),
        sound: "data:audio/ogg;base64,AA".into(),
    };
    let created = c
        .create_guild_soundboard_sound(GuildId::new(1), options, Some("fun"))
        .await
        .unwrap();
    assert_eq!((created.id, created.volume), (SoundId::new(5), Some(0.5)));
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.path.as_str(), r.header("x-audit-log-reason")),
        ("POST", "/api/v10/guilds/1/soundboard-sounds", Some("fun"))
    );
    assert_eq!(
        r.json(),
        json!({ "emoji_id": null, "emoji_name": "💥", "volume": 0.5, "name": "boom", "sound": "data:audio/ogg;base64,AA" })
    );
    assert!(r.json().get("emojiName").is_none());
}

// parity: Client.editGuildSoundboardSound:body, Client.editGuildSoundboardSound:eris-extra-keys, Client.editGuildSoundboardSound:reason, Client.editGuildSoundboardSound:response, Client.editGuildSoundboardSound:endpoint, endpoint:SOUNDBOARD_SOUND_GUILD, Client.deleteGuildSoundboardSound:reason, Client.deleteGuildSoundboardSound:endpoint, Client.getGuildSoundboardSound:response, Client.getGuildSoundboardSound:endpoint
#[tokio::test]
async fn edit_get_and_delete_sound() {
    let (server, c) = mock().await;
    server.respond_json(sound(5));
    server.respond_json(sound(5));
    let options = GuildSoundboardSoundEdit {
        base: GuildSoundboardSoundBase {
            emoji_id: Some(Some(EmojiId::new(3))),
            emoji_name: None,
            name: Some("bang".into()),
            volume: Some(None),
        },
        reason: Some("rename".into()),
    };
    c.edit_guild_soundboard_sound(GuildId::new(1), SoundId::new(5), options)
        .await
        .unwrap();
    assert_eq!(
        c.get_guild_soundboard_sound(GuildId::new(1), SoundId::new(5))
            .await
            .unwrap()
            .name
            .as_deref(),
        Some("boom")
    );
    c.delete_guild_soundboard_sound(GuildId::new(1), SoundId::new(5), Some("old"))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        ("PATCH", "/api/v10/guilds/1/soundboard-sounds/5", Some("rename"))
    );
    assert_eq!(r[0].json(), json!({ "emoji_id": "3", "name": "bang", "volume": null }));
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("GET", "/api/v10/guilds/1/soundboard-sounds/5")
    );
    assert_eq!(
        (
            r[2].method.as_str(),
            r[2].path.as_str(),
            r[2].header("x-audit-log-reason")
        ),
        ("DELETE", "/api/v10/guilds/1/soundboard-sounds/5?", Some("old"))
    );
}

// parity: Client.getGuildSoundboardSounds:response, Client.getGuildSoundboardSounds:endpoint, Client.getSoundboardSounds:response, Client.getSoundboardSounds:endpoint, endpoint:SOUNDBOARD_SOUNDS_DEFAULT
#[tokio::test]
async fn list_sounds() {
    let (server, c) = mock().await;
    server.respond_json(json!({ "items": [sound(5), sound(6)] }));
    server.respond_json(
        json!([{ "sound_id": "1", "name": "quack", "volume": 1.0, "emoji_name": "🦆", "available": true }]),
    );
    let guild = c.get_guild_soundboard_sounds(GuildId::new(1)).await.unwrap();
    assert_eq!(guild.len(), 2, "read from items");
    let defaults = c.get_soundboard_sounds().await.unwrap();
    assert_eq!((defaults[0].id, defaults[0].guild_id), (SoundId::new(1), None));
    let r = server.requests();
    assert_eq!(
        (r[0].path.as_str(), r[1].path.as_str()),
        (
            "/api/v10/guilds/1/soundboard-sounds",
            "/api/v10/soundboard-default-sounds"
        )
    );
}

// parity: Client.sendSoundboardSound:body, Client.sendSoundboardSound:eris-extra-keys, Client.sendSoundboardSound:endpoint, endpoint:SOUNDBOARD_SOUNDS_SEND
#[tokio::test]
async fn send_sound() {
    let (server, c) = mock().await;
    c.send_soundboard_sound(
        ChannelId::new(10),
        GuildSoundboardSoundSend {
            sound_id: SoundId::new(5),
            source_guild_id: Some(GuildId::new(2)),
        },
    )
    .await
    .unwrap();
    c.send_soundboard_sound(
        ChannelId::new(10),
        GuildSoundboardSoundSend {
            sound_id: SoundId::new(1),
            source_guild_id: None,
        },
    )
    .await
    .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("POST", "/api/v10/channels/10/send-soundboard-sound")
    );
    assert_eq!(
        (r[0].json(), r[1].json()),
        (
            json!({ "sound_id": "5", "source_guild_id": "2" }),
            json!({ "sound_id": "1" })
        )
    );
}

// parity: Client.createStageInstance:body, Client.createStageInstance:response, Client.createStageInstance:endpoint, endpoint:STAGE_INSTANCES, Client.editStageInstance:body, Client.editStageInstance:response, Client.editStageInstance:endpoint, endpoint:STAGE_INSTANCE, Client.deleteStageInstance:no-body, Client.deleteStageInstance:endpoint, Client.getStageInstance:response, Client.getStageInstance:endpoint
#[tokio::test]
async fn stage_instances() {
    let (server, c) = mock().await;
    server.respond_json(stage("talk"));
    server.respond_json(stage("new"));
    server.respond_json(stage("new"));
    let options = CreateStageInstanceOptions {
        stage: StageInstanceOptions {
            privacy_level: Some(StageInstancePrivacyLevel::from_value(2)),
            topic: Some("talk".into()),
        },
        guild_scheduled_event_id: Some(None),
        send_start_notification: Some(true),
    };
    let created = c.create_stage_instance(ChannelId::new(10), options).await.unwrap();
    assert_eq!(
        (created.id, created.topic.as_deref()),
        (StageInstanceId::new(4), Some("talk"))
    );
    let edit = StageInstanceOptions {
        topic: Some("new".into()),
        privacy_level: None,
    };
    assert_eq!(
        c.edit_stage_instance(ChannelId::new(10), edit)
            .await
            .unwrap()
            .topic
            .as_deref(),
        Some("new")
    );
    assert_eq!(
        c.get_stage_instance(ChannelId::new(10)).await.unwrap().channel_id,
        ChannelId::new(10)
    );
    c.delete_stage_instance(ChannelId::new(10)).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("POST", "/api/v10/stage-instances")
    );
    assert_eq!(
        r[0].json(),
        json!({ "channel_id": "10", "guild_scheduled_event_id": null, "privacy_level": 2, "send_start_notification": true, "topic": "talk" })
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str(), r[1].json()),
        ("PATCH", "/api/v10/stage-instances/10", json!({ "topic": "new" }))
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str()),
        ("GET", "/api/v10/stage-instances/10")
    );
    assert_eq!(
        (r[3].method.as_str(), r[3].path.as_str(), r[3].body.is_empty()),
        ("DELETE", "/api/v10/stage-instances/10", true)
    );
}

// parity: Client.createGuildTemplate:request, Client.createGuildTemplate:body, Client.createGuildTemplate:response, Client.createGuildTemplate:endpoint, endpoint:GUILD_TEMPLATES, Client.getGuildTemplates:response, Client.getGuildTemplates:endpoint, Client.getGuildTemplate:response, Client.getGuildTemplate:endpoint, endpoint:GUILD_TEMPLATE
#[tokio::test]
async fn create_and_fetch_templates() {
    let (server, c) = mock().await;
    server.respond_json(template("abc"));
    server.respond_json(template("def"));
    server.respond_json(json!([template("abc"), template("def")]));
    server.respond_json(template("abc"));
    assert_eq!(
        c.create_guild_template(GuildId::new(1), "t", Some(Some("d")))
            .await
            .unwrap()
            .code
            .as_deref(),
        Some("abc")
    );
    c.create_guild_template(GuildId::new(1), "t", None).await.unwrap();
    assert_eq!(c.get_guild_templates(GuildId::new(1)).await.unwrap().len(), 2);
    assert_eq!(
        c.get_guild_template("abc").await.unwrap().source_guild_id,
        Some(GuildId::new(1))
    );
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("POST", "/api/v10/guilds/1/templates")
    );
    assert_eq!(
        (r[0].json(), r[1].json()),
        (json!({ "name": "t", "description": "d" }), json!({ "name": "t" }))
    );
    assert_eq!(
        (r[2].path.as_str(), r[3].path.as_str()),
        ("/api/v10/guilds/1/templates", "/api/v10/guilds/templates/abc")
    );
}

// parity: Client.editGuildTemplate:body, Client.editGuildTemplate:response, Client.editGuildTemplate:endpoint, endpoint:GUILD_TEMPLATE_GUILD, Client.deleteGuildTemplate:response, Client.deleteGuildTemplate:endpoint, Client.syncGuildTemplate:response, Client.syncGuildTemplate:endpoint
#[tokio::test]
async fn edit_sync_and_delete_templates() {
    let (server, c) = mock().await;
    server.respond_json(template("abc"));
    server.respond_json(template("abc"));
    server.respond_json(template("abc"));
    let options = GuildTemplateOptions {
        description: Some(None),
        name: Some("n".into()),
    };
    c.edit_guild_template(GuildId::new(1), "abc", options).await.unwrap();
    c.sync_guild_template(GuildId::new(1), "abc").await.unwrap();
    assert_eq!(
        c.delete_guild_template(GuildId::new(1), "abc")
            .await
            .unwrap()
            .code
            .as_deref(),
        Some("abc"),
        "the deleted template"
    );
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str(), r[0].json()),
        (
            "PATCH",
            "/api/v10/guilds/1/templates/abc",
            json!({ "name": "n", "description": null })
        )
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str(), r[1].body.is_empty()),
        ("PUT", "/api/v10/guilds/1/templates/abc", true)
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str()),
        ("DELETE", "/api/v10/guilds/1/templates/abc")
    );
}
