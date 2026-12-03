//! Tests of `createInteractionResponse` against a mock server.

use bytes::Bytes;
use serde_json::json;

use super::*;
use crate::client::rest::test_support::mock;
use crate::rest::FileContent;
use crate::types::component::{ActionRow, Button, Component, TextDisplay};

const CALLBACK: &str = "/api/v10/interactions/1/tok/callback";

// parity: Client.createInteractionResponse:request, Client.createInteractionResponse:body, Client.createInteractionResponse:endpoint, Client.createInteractionResponse:no-response, Client.createInteractionResponse:copy, Client.createInteractionResponse:allowed-mentions, Client.createInteractionResponse:components-v2, Client.createInteractionResponse:eris-extra-keys, endpoint:INTERACTION_RESPOND
#[tokio::test]
async fn create_interaction_response() {
    let (server, c) = mock().await;
    let content = InteractionContent {
        content: Some("hi".into()),
        allowed_mentions: Some(AllowedMentions::default()),
        components: Some(vec![Component::TextDisplay(TextDisplay::new("v2"))]),
        flags: Some(MessageFlags::EPHEMERAL),
        tts: Some(false),
        ..Default::default()
    };
    let options = InteractionOptions::with_data(InteractionResponseType::ChannelMessageWithSource, content.clone());
    let answer = c
        .create_interaction_response(InteractionId::new(1), "tok", options.clone(), None)
        .await
        .unwrap();
    assert!(answer.is_none());
    assert_eq!(
        options.data,
        Some(InteractionCallbackData::Content(content.clone())),
        "the options are not changed"
    );
    // UPDATE_MESSAGE adds the components V2 flag too; a deferred update has no data.
    c.create_interaction_response(
        InteractionId::new(1),
        "tok",
        InteractionOptions::with_data(InteractionResponseType::UpdateMessage, content.clone()),
        None,
    )
    .await
    .unwrap();
    c.create_interaction_response(
        InteractionId::new(1),
        "tok",
        InteractionOptions::with_data(InteractionResponseType::DeferredChannelMessageWithSource, content),
        None,
    )
    .await
    .unwrap();
    c.create_interaction_response(
        InteractionId::new(1),
        "tok",
        InteractionOptions::new(InteractionResponseType::DeferredUpdateMessage),
        None,
    )
    .await
    .unwrap();
    let r = server.requests();
    assert_eq!((r[0].method.as_str(), r[0].path.as_str()), ("POST", CALLBACK));
    assert!(r[0].header("authorization").is_some());
    assert_eq!(
        r[0].json(),
        json!({ "type": 4, "data": { "content": "hi", "tts": false, "allowed_mentions": { "parse": [] },
                                     "components": [{ "type": 10, "content": "v2" }], "flags": 64 | 32768 } })
    );
    assert_eq!(r[1].json()["data"]["flags"], 64 | 32768);
    assert_eq!(r[2].json()["data"]["flags"], 64, "no V2 flag for other response types");
    assert_eq!(r[3].json(), json!({ "type": 6 }));
}

// parity: Client.createInteractionResponse:with-response, Client.createInteractionResponse:callback-response, Client.createInteractionResponse:file
#[tokio::test]
async fn interaction_response_with_callback_and_files() {
    let (server, c) = mock().await;
    server.respond_json(json!({
        "interaction": { "id": "1", "type": 3, "channel_id": "20", "guild_id": "100", "response_message_id": "9",
                         "response_message_loading": false, "response_message_ephemeral": true },
        "resource": { "type": 7, "message": { "id": "9", "channel_id": "20", "content": "updated", "timestamp": "2024-01-01T00:00:00Z" } },
    }));
    let response = c
        .create_interaction_response(
            InteractionId::new(1),
            "tok",
            InteractionOptions {
                kind: InteractionResponseType::UpdateMessage,
                data: Some(
                    InteractionContent {
                        components: Some(vec![
                            ActionRow::new([Button::link("https://example.com", "Site")]).into(),
                        ]),
                        ..Default::default()
                    }
                    .into(),
                ),
                with_response: true,
            },
            Some(RequestFiles::One(FileContent {
                file: Bytes::from_static(b"data"),
                name: "a.txt".into(),
                field_name: None,
            })),
        )
        .await
        .unwrap()
        .expect("the callback response");
    let i = &response.interaction;
    assert_eq!((i.id.get(), i.kind), (1, InteractionType::MessageComponent));
    assert_eq!(
        (i.channel_id.map(|c| c.get()), i.guild_id.map(|g| g.get())),
        (Some(20), Some(100))
    );
    assert_eq!(
        (
            i.response_message_id.map(|m| m.get()),
            i.response_message_loading,
            i.response_message_ephemeral
        ),
        (Some(9), Some(false), Some(true))
    );
    assert!(i.activity_instance_id.is_none());
    let resource = response.resource.expect("a resource");
    assert_eq!(resource.kind, InteractionResponseType::UpdateMessage);
    assert_eq!(resource.message.map(|m| m.content), Some("updated".to_string()));
    let r = server.single();
    assert_eq!(r.path, format!("{CALLBACK}?with_response=true"));
    let text = r.text();
    assert!(
        text.contains("name=\"payload_json\"")
            && text.contains("\"style\":5")
            && text.contains("filename=\"a.txt\"")
            && !text.contains("32768")
            && !text.contains("with_response"),
        "{text}"
    );
    // A callback response without resource.
    server.respond_json(json!({ "interaction": { "id": "1", "type": 2 } }));
    let response = c
        .create_interaction_response(
            InteractionId::new(1),
            "tok",
            InteractionOptions {
                with_response: true,
                ..InteractionOptions::new(InteractionResponseType::DeferredChannelMessageWithSource)
            },
            None,
        )
        .await
        .unwrap()
        .expect("the callback response");
    assert!(response.resource.is_none());
}

#[tokio::test]
async fn modal_and_autocomplete_data() {
    let (server, c) = mock().await;
    let modal = InteractionModal {
        components: vec![TextDisplay::new("Fill it").into()],
        custom_id: "m".into(),
        title: "T".into(),
    };
    c.create_interaction_response(
        InteractionId::new(1),
        "tok",
        InteractionOptions::with_data(InteractionResponseType::Modal, modal),
        None,
    )
    .await
    .unwrap();
    c.create_interaction_response(
        InteractionId::new(1),
        "tok",
        InteractionOptions::with_data(
            InteractionResponseType::ApplicationCommandAutocompleteResult,
            InteractionAutocomplete {
                choices: vec![ApplicationCommandOptionChoice::new("a", 1_i64)],
            },
        ),
        None,
    )
    .await
    .unwrap();
    let r = server.requests();
    assert_eq!(
        r[0].json(),
        json!({ "type": 9, "data": { "custom_id": "m", "title": "T", "components": [{ "type": 10, "content": "Fill it" }] } })
    );
    assert_eq!(
        r[1].json(),
        json!({ "type": 8, "data": { "choices": [{ "name": "a", "value": 1 }] } })
    );
}
