//! Tests of the application command methods against a mock server.

use std::collections::BTreeMap;

use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;
use crate::constants::{
    ApplicationCommandOptionType, ApplicationCommandPermissionType, ApplicationIntegrationType, ChannelType,
    EntryPointCommandHandlerType, InteractionContextType,
};
use crate::id::Snowflake;
use crate::types::application_command::{ApplicationCommandOptionChoice, Localizations};

fn command(id: u64, guild: Option<u64>) -> Value {
    let mut c = json!({ "id": id.to_string(), "application_id": "7", "name": "ping", "description": "Ping", "version": "1", "type": 1, "default_member_permissions": null });
    if let Some(g) = guild {
        c["guild_id"] = json!(g.to_string());
    }
    c
}

fn localizations(text: &str) -> Localizations {
    BTreeMap::from([("fr".to_string(), text.to_string())])
}

fn error_text<T: std::fmt::Debug>(r: Result<T>) -> String {
    match r {
        Err(Error::Invalid(m)) => m,
        other => panic!("expected an error, got {other:?}"),
    }
}

// parity: formatCommandOption:keys, formatCommandOption:other-keys, formatCommandOption:choices-recursive, formatCommandOption:options-recursive, formatCommandOption:copy
#[test]
fn command_options_use_discord_keys() {
    let mut number = ApplicationCommandOption::new(ApplicationCommandOptionType::Number, "n", "A number");
    number.min_value = Some(Some(1.into()));
    number.max_value = Some(None);
    number.required = Some(true);
    let mut text = ApplicationCommandOption::new(ApplicationCommandOptionType::String, "s", "Text");
    text.min_length = Some(1);
    text.max_length = Some(10);
    text.name_localizations = Some(Some(localizations("texte")));
    text.description_localizations = Some(None);
    text.choices = Some(Some(vec![ApplicationCommandOptionChoice {
        name_localizations: Some(Some(localizations("un"))),
        ..ApplicationCommandOptionChoice::new("one", "1")
    }]));
    let mut channel = ApplicationCommandOption::new(ApplicationCommandOptionType::Channel, "c", "Channel");
    channel.channel_types = Some(vec![ChannelType::GuildText]);
    let mut file = ApplicationCommandOption::new(ApplicationCommandOptionType::Attachment, "f", "File");
    file.file_types = Some(vec!["image".into(), ".pdf".into()]);
    let mut sub = ApplicationCommandOption::new(ApplicationCommandOptionType::SubCommand, "sub", "Sub");
    sub.options = Some(vec![number, text, channel, file]);
    let before = sub.clone();
    let formatted = format_command_option(&sub);
    assert_eq!(sub, before, "the option is not changed");
    assert_eq!(
        formatted,
        json!({ "type": 1, "name": "sub", "description": "Sub", "options": [
            { "type": 10, "name": "n", "description": "A number", "min_value": 1, "max_value": null, "required": true },
            { "type": 3, "name": "s", "description": "Text", "min_length": 1, "max_length": 10,
              "name_localizations": { "fr": "texte" }, "description_localizations": null,
              "choices": [{ "name": "one", "name_localizations": { "fr": "un" }, "value": "1" }] },
            { "type": 7, "name": "c", "description": "Channel", "channel_types": [0] },
            { "type": 11, "name": "f", "description": "File", "file_types": ["image", ".pdf"] },
        ] })
    );
    // Discord's option payloads read back into the same type.
    let read: ApplicationCommandOption = serde_json::from_value(formatted).unwrap();
    assert_eq!(read, sub);
}

// parity: Client._formatCommand:options, Client._formatCommand:name-lowercase, Client._formatCommand:name-check, Client._formatCommand:other-types-name, Client._formatCommand:default-member-permissions, Client._formatCommand:integration-types, Client._formatCommand:other-keys
#[test]
fn format_commands() {
    let chat = ApplicationCommandCreateOptions {
        name: "Ping-Pong_é२๑".into(),
        description: "Ping".into(),
        default_member_permissions: Some(Some(Permissions::ADMINISTRATOR | Permissions::KICK_MEMBERS)),
        integration_types: Some(vec![ApplicationIntegrationType::GuildInstall]),
        contexts: Some(Some(vec![InteractionContextType::Guild])),
        nsfw: Some(false),
        handler: Some(EntryPointCommandHandlerType::AppHandler),
        options: Some(vec![ApplicationCommandOption::new(
            ApplicationCommandOptionType::Boolean,
            "b",
            "B",
        )]),
        ..Default::default()
    };
    let body = format_command(chat.fields(), chat.kind).unwrap();
    assert_eq!(
        body,
        json!({ "name": "ping-pong_é२๑", "description": "Ping", "contexts": [0], "handler": 1, "integration_types": [0],
                "nsfw": false, "options": [{ "type": 5, "name": "b", "description": "B" }], "default_member_permissions": "10" })
    );
    // Everyone may use it: null is kept.
    let everyone = ApplicationCommandEditOptions {
        default_member_permissions: Some(None),
        ..Default::default()
    };
    assert_eq!(
        format_command(everyone.fields(), None).unwrap(),
        json!({ "default_member_permissions": null })
    );
    // Chat input names are checked, other types are not.
    for bad in ["has space", "", "a".repeat(33).as_str(), "dot.name"] {
        let c = ApplicationCommandCreateOptions {
            name: bad.into(),
            ..Default::default()
        };
        assert_eq!(
            error_text(format_command(c.fields(), c.kind)),
            "Slash Command names must match the regular expression \"^[-_\\p{L}\\p{N}\\p{sc=Deva}\\p{sc=Thai}]{1,32}$\""
        );
    }
    let user = ApplicationCommandCreateOptions {
        name: "Show Profile".into(),
        kind: Some(ApplicationCommandType::User),
        ..Default::default()
    };
    assert_eq!(
        format_command(user.fields(), user.kind).unwrap(),
        json!({ "name": "Show Profile", "description": "", "type": 2 })
    );
    let edit = ApplicationCommandEditOptions {
        name: Some("Renamed".into()),
        ..Default::default()
    };
    assert_eq!(
        format_command(edit.fields(), edit.kind).unwrap(),
        json!({ "name": "renamed" })
    );
    // An edit that names a message command keeps its name as given, and does not send the type.
    let rename = ApplicationCommandEditOptions {
        name: Some("Report Message".into()),
        kind: Some(ApplicationCommandType::Message),
        ..Default::default()
    };
    assert_eq!(
        format_command(rename.fields(), rename.kind).unwrap(),
        json!({ "name": "Report Message" })
    );
}

// parity: Client.createCommand:request, Client.createCommand:body, Client.createCommand:response, Client.createCommand:endpoint, endpoint:COMMANDS, Client.createGuildCommand:request, Client.createGuildCommand:body, Client.createGuildCommand:response, Client.createGuildCommand:endpoint, endpoint:GUILD_COMMANDS
#[tokio::test]
async fn create_commands() {
    let (server, c) = mock().await;
    server.respond_json(command(5, None));
    server.respond_json(command(6, Some(1)));
    let options = ApplicationCommandCreateOptions {
        name: "PING".into(),
        description: "Ping".into(),
        ..Default::default()
    };
    let global = c.create_command(options.clone()).await.unwrap();
    assert_eq!((global.id, global.guild_id), (CommandId::new(5), None));
    let guild = c.create_guild_command(GuildId::new(1), options).await.unwrap();
    assert_eq!((guild.id, guild.guild_id), (CommandId::new(6), Some(GuildId::new(1))));
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("POST", "/api/v10/applications/7/commands")
    );
    assert!(r[0].header("authorization").is_some());
    assert_eq!(r[0].json(), json!({ "name": "ping", "description": "Ping" }));
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("POST", "/api/v10/applications/7/guilds/1/commands")
    );
    assert_eq!(r[1].json(), json!({ "name": "ping", "description": "Ping" }));
}

// parity: Client.bulkEditCommands:request, Client.bulkEditCommands:body, Client.bulkEditCommands:response, Client.bulkEditCommands:application-required, Client.bulkEditCommands:endpoint, Client.bulkEditGuildCommands:request, Client.bulkEditGuildCommands:body, Client.bulkEditGuildCommands:response, Client.bulkEditGuildCommands:endpoint
#[tokio::test]
async fn bulk_edit_commands() {
    let (server, c) = mock().await;
    server.respond_json(json!([command(5, None), command(6, None)]));
    server.respond_json(json!([command(7, Some(1))]));
    let commands = vec![
        ApplicationCommandBulkEditOptions {
            id: Some(CommandId::new(5)),
            name: "a".into(),
            description: "A".into(),
            ..Default::default()
        },
        ApplicationCommandBulkEditOptions {
            name: "Msg".into(),
            kind: Some(ApplicationCommandType::Message),
            ..Default::default()
        },
    ];
    let global = c.bulk_edit_commands(commands.clone()).await.unwrap();
    assert_eq!(global.len(), 2);
    let guild = c.bulk_edit_guild_commands(GuildId::new(1), commands).await.unwrap();
    assert_eq!(guild[0].guild_id, Some(GuildId::new(1)));
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("PUT", "/api/v10/applications/7/commands")
    );
    assert_eq!(
        r[0].json(),
        json!([{ "name": "a", "description": "A", "id": "5" }, { "name": "Msg", "description": "", "type": 3 }])
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("PUT", "/api/v10/applications/7/guilds/1/commands")
    );
    // Before the client knows its application, nothing is sent.
    let (server, c) = crate::client::rest::test_support::rest_mode().await;
    assert!(c.bulk_edit_commands(Vec::new()).await.is_err());
    assert!(server.requests().is_empty());
}

// parity: Client.editCommand:missing-id, Client.editCommand:body, Client.editCommand:response, Client.editCommand:endpoint, endpoint:COMMAND, Client.editGuildCommand:missing-id, Client.editGuildCommand:body, Client.editGuildCommand:response, Client.editGuildCommand:endpoint, endpoint:GUILD_COMMAND
#[tokio::test]
async fn edit_commands() {
    let (server, c) = mock().await;
    assert_eq!(
        error_text(c.edit_command(CommandId::new(0), Default::default()).await),
        "You must provide an id of the command to edit."
    );
    assert_eq!(
        error_text(
            c.edit_guild_command(GuildId::new(1), CommandId::new(0), Default::default())
                .await
        ),
        "You must provide an id of the command to edit."
    );
    assert!(server.requests().is_empty());
    server.respond_json(command(5, None));
    server.respond_json(command(5, Some(1)));
    let edit = ApplicationCommandEditOptions {
        description: Some("New".into()),
        nsfw: Some(true),
        ..Default::default()
    };
    let edited = c.edit_command(CommandId::new(5), edit.clone()).await.unwrap();
    assert_eq!(edited.name.as_deref(), Some("ping"));
    c.edit_guild_command(GuildId::new(1), CommandId::new(5), edit)
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("PATCH", "/api/v10/applications/7/commands/5")
    );
    assert_eq!(r[0].json(), json!({ "description": "New", "nsfw": true }));
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("PATCH", "/api/v10/applications/7/guilds/1/commands/5")
    );
}

// parity: Client.deleteCommand:missing-id, Client.deleteCommand:endpoint, Client.deleteGuildCommand:missing-guild, Client.deleteGuildCommand:missing-id, Client.deleteGuildCommand:endpoint
#[tokio::test]
async fn delete_commands() {
    let (server, c) = mock().await;
    assert_eq!(
        error_text(c.delete_command(CommandId::new(0)).await),
        "You must provide an id of the command to delete."
    );
    assert_eq!(
        error_text(c.delete_guild_command(GuildId::new(0), CommandId::new(5)).await),
        "You must provide an id of the guild which the command is in."
    );
    assert_eq!(
        error_text(c.delete_guild_command(GuildId::new(1), CommandId::new(0)).await),
        "You must provide an id of the command to delete."
    );
    assert!(server.requests().is_empty());
    c.delete_command(CommandId::new(5)).await.unwrap();
    c.delete_guild_command(GuildId::new(1), CommandId::new(5))
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("DELETE", "/api/v10/applications/7/commands/5")
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].path.as_str()),
        ("DELETE", "/api/v10/applications/7/guilds/1/commands/5")
    );
}

// parity: Client.getCommand:missing-id, Client.getCommand:response, Client.getCommand:endpoint, Client.getGuildCommand:missing-id, Client.getGuildCommand:response, Client.getGuildCommand:endpoint, Client.getCommands:query, Client.getCommands:response, Client.getCommands:endpoint, Client.getGuildCommands:query, Client.getGuildCommands:response, Client.getGuildCommands:endpoint
#[tokio::test]
async fn get_commands() {
    let (server, c) = mock().await;
    assert_eq!(
        error_text(c.get_command(CommandId::new(0)).await),
        "You must provide an id of the command to get."
    );
    assert_eq!(
        error_text(c.get_guild_command(GuildId::new(1), CommandId::new(0)).await),
        "You must provide an id of the command to get."
    );
    assert!(server.requests().is_empty());
    server.respond_json(command(5, None));
    server.respond_json(command(6, Some(1)));
    server.respond_json(json!([command(5, None)]));
    server.respond_json(json!([command(6, Some(1))]));
    server.respond_json(json!([]));
    assert_eq!(c.get_command(CommandId::new(5)).await.unwrap().id, CommandId::new(5));
    assert_eq!(
        c.get_guild_command(GuildId::new(1), CommandId::new(6))
            .await
            .unwrap()
            .guild_id,
        Some(GuildId::new(1))
    );
    assert_eq!(c.get_commands(Some(true)).await.unwrap().len(), 1);
    assert_eq!(
        c.get_guild_commands(GuildId::new(1), Some(false)).await.unwrap().len(),
        1
    );
    assert!(c.get_commands(None).await.unwrap().is_empty());
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].route()),
        ("GET", "/api/v10/applications/7/commands/5")
    );
    assert_eq!(r[1].route(), "/api/v10/applications/7/guilds/1/commands/6");
    assert_eq!(r[2].path, "/api/v10/applications/7/commands?with_localizations=true");
    assert_eq!(
        r[3].path,
        "/api/v10/applications/7/guilds/1/commands?with_localizations=false"
    );
    assert_eq!(r[4].query(), Vec::<(String, String)>::new());
}

// parity: Client.editCommandPermissions:missing-guild, Client.editCommandPermissions:missing-command, Client.editCommandPermissions:body, Client.editCommandPermissions:reason, Client.editCommandPermissions:endpoint, endpoint:COMMAND_PERMISSIONS, Client.getCommandPermissions:missing-guild, Client.getCommandPermissions:missing-command, Client.getCommandPermissions:response, Client.getCommandPermissions:endpoint, Client.getGuildCommandPermissions:missing-guild, Client.getGuildCommandPermissions:response, Client.getGuildCommandPermissions:endpoint, endpoint:GUILD_COMMAND_PERMISSIONS
#[tokio::test]
async fn command_permissions() {
    let (server, c) = mock().await;
    let (g, cmd) = (GuildId::new(1), CommandId::new(5));
    assert_eq!(
        error_text(c.edit_command_permissions(GuildId::new(0), cmd, Vec::new(), None).await),
        "You must provide an id of the guild whose permissions you want to edit."
    );
    assert_eq!(
        error_text(c.edit_command_permissions(g, CommandId::new(0), Vec::new(), None).await),
        "You must provide an id of the command whose permissions you want to edit."
    );
    assert_eq!(
        error_text(c.get_command_permissions(GuildId::new(0), cmd).await),
        "You must provide an id of the guild whose permissions you want to get."
    );
    assert_eq!(
        error_text(c.get_command_permissions(g, CommandId::new(0)).await),
        "You must provide an id of the command whose permissions you want to get."
    );
    assert_eq!(
        error_text(c.get_guild_command_permissions(GuildId::new(0)).await),
        "You must provide an id of the guild whose permissions you want to get."
    );
    assert!(server.requests().is_empty());
    let permissions = json!({ "id": "5", "application_id": "7", "guild_id": "1",
                              "permissions": [{ "id": "110", "type": 1, "permission": true }] });
    server.respond_json(permissions.clone());
    server.respond_json(permissions.clone());
    server.respond_json(json!([permissions]));
    let given = vec![ApplicationCommandPermissions {
        id: Snowflake::new(110),
        permission: true,
        kind: ApplicationCommandPermissionType::Role,
    }];
    let edited = c
        .edit_command_permissions(g, cmd, given.clone(), Some("ci"))
        .await
        .unwrap();
    assert_eq!(edited.permissions, given);
    assert_eq!(c.get_command_permissions(g, cmd).await.unwrap().id, Snowflake::new(5));
    assert_eq!(c.get_guild_command_permissions(g).await.unwrap().len(), 1);
    let r = server.requests();
    assert_eq!(
        (
            r[0].method.as_str(),
            r[0].path.as_str(),
            r[0].header("x-audit-log-reason")
        ),
        (
            "PUT",
            "/api/v10/applications/7/guilds/1/commands/5/permissions",
            Some("ci")
        )
    );
    assert_eq!(
        r[0].json(),
        json!({ "permissions": [{ "id": "110", "permission": true, "type": 1 }] })
    );
    assert_eq!(
        (r[1].method.as_str(), r[1].route()),
        ("GET", "/api/v10/applications/7/guilds/1/commands/5/permissions")
    );
    assert_eq!(r[2].route(), "/api/v10/applications/7/guilds/1/commands/permissions");
}
