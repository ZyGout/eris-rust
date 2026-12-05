//! `ApplicationCommand`: its fields, its JSON form, and its edit and delete methods.

use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;
use crate::constants::{ApplicationCommandOptionType, Permissions};

// parity: ApplicationCommand.constructor:fields, ApplicationCommand.constructor:default-member-permissions, ApplicationCommand.constructor:type-partial, ApplicationCommand.constructor:guild, ApplicationCommand.constructor:name-localizations-partial, ApplicationCommand.constructor:description-localizations-partial, ApplicationCommand.constructor:name-localized-partial, ApplicationCommand.constructor:description-localized-partial, ApplicationCommand.constructor:options-raw, ApplicationCommand.constructor:nsfw-partial, ApplicationCommand.constructor:contexts-partial, ApplicationCommand.constructor:handler-partial, ApplicationCommand.constructor:integration-types-partial, ApplicationCommand.toJSON:props
#[tokio::test]
async fn fields_and_json() {
    let (_server, c) = mock().await;
    let full = ApplicationCommand::new(
        &json!({
            "id": "5", "application_id": "7", "name": "ping", "description": "Ping", "version": "9",
            "default_member_permissions": "8", "type": 1, "guild_id": "100",
            "name_localizations": { "fr": "pong" }, "description_localizations": null,
            "name_localized": "pong", "description_localized": "Pong",
            "options": [{ "type": 3, "name": "q", "description": "Query", "required": true, "name_localized": "requête",
                          "choices": [{ "name": "a", "value": "a", "name_localized": "à" }] }],
            "nsfw": false, "contexts": null, "handler": 2, "integration_types": [0, 1],
        }),
        &c,
    );
    assert_eq!((full.id.get(), full.application_id.map(|a| a.get())), (5, Some(7)));
    assert_eq!(
        (full.name.as_deref(), full.description.as_deref()),
        (Some("ping"), Some("Ping"))
    );
    assert_eq!(full.version.map(|v| v.get()), Some(9));
    assert_eq!(
        full.default_member_permissions.as_ref().map(|p| p.allow),
        Some(Permissions::ADMINISTRATOR)
    );
    assert_eq!(full.kind, Some(ApplicationCommandType::ChatInput));
    assert_eq!(full.guild_id.map(|g| g.get()), Some(100));
    assert!(full.guild().is_none(), "guild 100 is not cached");
    assert_eq!(full.name_localizations, Some(Some(BTreeMapExt::of("fr", "pong"))));
    assert_eq!(full.description_localizations, Some(None));
    assert_eq!(
        (full.name_localized.as_deref(), full.description_localized.as_deref()),
        (Some("pong"), Some("Pong"))
    );
    let options = full.options.as_ref().expect("options");
    assert_eq!(
        (options[0].kind, options[0].required),
        (ApplicationCommandOptionType::String, Some(true))
    );
    // Keys this crate has no field for stay, as in Eris's raw option objects.
    assert_eq!(options[0].extra["name_localized"], "requête");
    let choices = options[0].choices.clone().flatten().expect("choices");
    assert_eq!(choices[0].extra["name_localized"], "à");
    assert_eq!(full.nsfw, Some(false));
    assert_eq!(full.contexts, Some(None));
    assert_eq!(full.handler, Some(EntryPointCommandHandlerType::DiscordLaunchActivity));
    assert_eq!(
        full.integration_types,
        Some(vec![
            ApplicationIntegrationType::GuildInstall,
            ApplicationIntegrationType::UserInstall
        ])
    );
    assert_eq!(
        full.to_json(),
        json!({
            "id": "5", "createdAt": 1420070400000_u64, "applicationID": "7", "contexts": null, "defaultMemberPermissions": { "allow": "8", "deny": "0" },
            "description": "Ping", "descriptionLocalizations": null, "guild": { "id": "100" }, "handler": 2,
            "integrationTypes": [0, 1], "name": "ping", "nameLocalizations": { "fr": "pong" }, "nsfw": false,
            "options": [{ "type": 3, "name": "q", "description": "Query", "required": true, "name_localized": "requête",
                          "choices": [{ "name": "a", "value": "a", "name_localized": "à" }] }], "type": 1, "version": "9",
        })
    );
    let bare = ApplicationCommand::new(
        &json!({ "id": "6", "name": "x", "default_member_permissions": null }),
        &c,
    );
    assert!(bare.default_member_permissions.is_none() && bare.kind.is_none() && bare.guild_id.is_none());
    assert!(bare.name_localizations.is_none() && bare.description_localizations.is_none());
    assert!(bare.name_localized.is_none() && bare.description_localized.is_none());
    assert!(bare.options.is_none() && bare.nsfw.is_none() && bare.contexts.is_none());
    assert!(bare.handler.is_none() && bare.integration_types.is_none());
    assert_eq!(bare.to_json()["defaultMemberPermissions"], Value::Null);
}

/// A map of one localization.
struct BTreeMapExt;

impl BTreeMapExt {
    fn of(locale: &str, text: &str) -> Localizations {
        Localizations::from([(locale.to_string(), text.to_string())])
    }
}

// parity: ApplicationCommand.delete:global, ApplicationCommand.delete:guild, ApplicationCommand.edit:global, ApplicationCommand.edit:guild
#[tokio::test]
async fn edit_and_delete() {
    let (server, c) = mock().await;
    let global = ApplicationCommand::new(&json!({ "id": "5", "name": "a" }), &c);
    let guild = ApplicationCommand::new(&json!({ "id": "6", "name": "b", "guild_id": "100" }), &c);
    server.respond_json(json!({ "id": "5", "name": "renamed" }));
    server.respond_json(json!({ "id": "6", "name": "renamed", "guild_id": "100" }));
    let edit = ApplicationCommandEditOptions {
        name: Some("renamed".into()),
        ..Default::default()
    };
    assert_eq!(
        global.edit(edit.clone()).await.unwrap().name.as_deref(),
        Some("renamed")
    );
    assert_eq!(guild.edit(edit).await.unwrap().guild_id.map(|g| g.get()), Some(100));
    global.delete().await.unwrap();
    guild.delete().await.unwrap();
    // A message command keeps the case and spaces of its new name.
    let message_command = ApplicationCommand::new(&json!({ "id": "8", "name": "Report", "type": 3 }), &c);
    server.respond_json(json!({ "id": "8", "name": "Report Message", "type": 3 }));
    message_command
        .edit(ApplicationCommandEditOptions {
            name: Some("Report Message".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    let rename = server.requests().pop().unwrap();
    assert_eq!(rename.json(), json!({ "name": "Report Message" }));
    let seen: Vec<_> = server
        .requests()
        .iter()
        .map(|r| format!("{} {}", r.method, r.route()))
        .collect();
    assert_eq!(
        seen,
        [
            "PATCH /api/v10/applications/7/commands/5",
            "PATCH /api/v10/applications/7/guilds/100/commands/6",
            "DELETE /api/v10/applications/7/commands/5",
            "DELETE /api/v10/applications/7/guilds/100/commands/6",
            "PATCH /api/v10/applications/7/commands/8",
        ]
    );
}
