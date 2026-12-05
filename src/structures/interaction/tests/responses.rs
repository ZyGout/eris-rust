//! The responses of each interaction kind: the request each method sends, and the checks of
//! `acknowledged` that make a method fail before sending anything.

use bytes::Bytes;
use serde_json::{Value, json};

use super::{payload, with};
use crate::client::Client;
use crate::client::rest::test_support::mock;
use crate::client::rest::{
    InteractionCallbackData, InteractionCallbackResponse, InteractionContent, InteractionContentEdit, InteractionModal,
    InteractionOptions,
};
use crate::constants::{InteractionResponseType, MessageFlags, TextInputStyle};
use crate::error::{Error, Result};
use crate::id::MessageId;
use crate::rest::{FileContent, RequestFiles};
use crate::structures::interaction::*;
use crate::structures::message::Message;
use crate::test_util::MockServer;
use crate::types::application_command::ApplicationCommandOptionChoice;
use crate::types::component::{ActionRow, Label, TextInput};

const CALLBACK: &str = "/api/v10/interactions/1/tok/callback";

fn message(id: u64) -> Value {
    json!({ "id": id.to_string(), "channel_id": "20", "content": "m", "timestamp": "2024-01-01T00:00:00Z", "webhook_id": "7" })
}

fn file() -> Option<RequestFiles> {
    Some(RequestFiles::One(FileContent {
        file: Bytes::from_static(b"data"),
        name: "a.txt".into(),
        field_name: None,
    }))
}

fn error_text<T: std::fmt::Debug>(r: Result<T>) -> String {
    match r {
        Err(Error::Invalid(m)) => m,
        other => panic!("expected an error, got {other:?}"),
    }
}

fn command(c: &Client) -> CommandInteraction {
    CommandInteraction::new(
        &with(
            payload(2),
            json!({ "channel_id": "20", "data": { "id": "5", "name": "cmd", "type": 1 } }),
        ),
        c,
    )
}

fn component(c: &Client) -> ComponentInteraction {
    ComponentInteraction::new(
        &with(
            payload(3),
            json!({ "channel_id": "20", "data": { "component_type": 2, "custom_id": "b" }, "message": message(8) }),
        ),
        c,
    )
}

fn modal_submit(c: &Client) -> ModalSubmitInteraction {
    ModalSubmitInteraction::new(
        &with(
            payload(5),
            json!({ "channel_id": "20", "data": { "custom_id": "m", "components": [] } }),
        ),
        c,
    )
}

fn unknown(c: &Client) -> UnknownInteraction {
    UnknownInteraction::new(&with(payload(99), json!({ "channel_id": "20" })), c)
}

/// The message methods of the four kinds that have them, through each kind's own methods.
#[allow(async_fn_in_trait)]
trait Messages {
    fn base(&self) -> &InteractionBase;
    async fn followup(&self, c: InteractionContent, f: Option<RequestFiles>) -> Result<Message>;
    async fn message(&self, c: InteractionContent, f: Option<RequestFiles>) -> Result<Option<Message>>;
    async fn deferred(&self, flags: Option<MessageFlags>) -> Result<()>;
    async fn delete(&self, id: MessageId) -> Result<()>;
    async fn delete_original(&self) -> Result<()>;
    async fn edit(&self, id: MessageId, c: InteractionContentEdit, f: Option<RequestFiles>) -> Result<Message>;
    async fn edit_original(&self, c: InteractionContentEdit, f: Option<RequestFiles>) -> Result<Message>;
    async fn original(&self) -> Result<Message>;
    async fn activity(&self) -> Result<Option<InteractionCallbackResponse>>;
}

macro_rules! messages {
    ($($ty:ident),*) => {$(
        impl Messages for $ty {
            fn base(&self) -> &InteractionBase {
                &self.base
            }
            async fn followup(&self, c: InteractionContent, f: Option<RequestFiles>) -> Result<Message> {
                self.create_followup(c, f).await
            }
            async fn message(&self, c: InteractionContent, f: Option<RequestFiles>) -> Result<Option<Message>> {
                self.create_message(c, f).await
            }
            async fn deferred(&self, flags: Option<MessageFlags>) -> Result<()> {
                self.defer(flags).await
            }
            async fn delete(&self, id: MessageId) -> Result<()> {
                self.delete_message(id).await
            }
            async fn delete_original(&self) -> Result<()> {
                self.delete_original_message().await
            }
            async fn edit(&self, id: MessageId, c: InteractionContentEdit, f: Option<RequestFiles>) -> Result<Message> {
                self.edit_message(id, c, f).await
            }
            async fn edit_original(&self, c: InteractionContentEdit, f: Option<RequestFiles>) -> Result<Message> {
                self.edit_original_message(c, f).await
            }
            async fn original(&self) -> Result<Message> {
                self.get_original_message().await
            }
            async fn activity(&self) -> Result<Option<InteractionCallbackResponse>> {
                self.launch_activity().await
            }
        }
    )*};
}

messages!(
    CommandInteraction,
    ComponentInteraction,
    ModalSubmitInteraction,
    UnknownInteraction
);

/// The `deferUpdate` and `editParent` of the component, modal and unknown interactions.
#[allow(async_fn_in_trait)]
trait Updates: Messages {
    async fn update_deferred(&self) -> Result<()>;
    async fn parent(&self, c: InteractionContent, f: Option<RequestFiles>) -> Result<Option<Message>>;
}

macro_rules! updates {
    ($($ty:ident),*) => {$(
        impl Updates for $ty {
            async fn update_deferred(&self) -> Result<()> {
                self.defer_update().await
            }
            async fn parent(&self, c: InteractionContent, f: Option<RequestFiles>) -> Result<Option<Message>> {
                self.edit_parent(c, f).await
            }
        }
    )*};
}

updates!(ComponentInteraction, ModalSubmitInteraction, UnknownInteraction);

/// `createFollowup`: fails before the interaction is answered, then sends the content through
/// the interaction's webhook, waiting for the message (the Rust content has no `wait` key:
/// followups always wait).
async fn check_followups<T: Messages>(make: fn(&Client) -> T, first: &str) {
    let (server, c) = mock().await;
    let i = make(&c);
    assert_eq!(
        error_text(i.followup("x".into(), None).await),
        format!("createFollowup cannot be used to acknowledge an interaction, please use {first} first.")
    );
    assert!(server.requests().is_empty());
    i.base().update();
    for id in [9, 10, 11] {
        server.respond_json(message(id));
    }
    let sent = i.followup("hello".into(), None).await.unwrap();
    assert_eq!(sent.id, MessageId::new(9));
    i.followup(InteractionContent::default(), None).await.unwrap();
    i.followup(String::from("file").into(), file()).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("POST", "/api/v10/webhooks/7/tok?wait=true")
    );
    assert_eq!(r[0].header("authorization"), None);
    assert_eq!(r[0].json(), json!({ "content": "hello" }));
    assert_eq!(r[1].json(), json!({}));
    let text = r[2].text();
    assert!(
        text.contains("name=\"payload_json\"")
            && text.contains("\"content\":\"file\"")
            && text.contains("filename=\"a.txt\""),
        "{text}"
    );
}

/// `createMessage`: a `CHANNEL_MESSAGE_WITH_SOURCE` response with the client's allowed mentions
/// when it has text or embeds; once answered, a followup.
async fn check_messages<T: Messages>(make: fn(&Client) -> T) {
    let (server, c) = mock().await;
    let i = make(&c);
    assert!(i.message("hi".into(), None).await.unwrap().is_none());
    assert!(i.base().acknowledged());
    server.respond_json(message(9));
    let followup = i.message("again".into(), None).await.unwrap();
    assert_eq!(followup.map(|m| m.id), Some(MessageId::new(9)));
    make(&c).message(InteractionContent::default(), None).await.unwrap();
    let components = InteractionContent {
        components: Some(vec![ActionRow::default().into()]),
        flags: Some(MessageFlags::EPHEMERAL),
        ..Default::default()
    };
    make(&c).message(components, file()).await.unwrap();
    let r = server.requests();
    assert_eq!((r[0].method.as_str(), r[0].path.as_str()), ("POST", CALLBACK));
    assert_eq!(
        r[0].json(),
        json!({ "type": 4, "data": { "content": "hi", "allowed_mentions": { "parse": ["roles", "users"] } } })
    );
    assert_eq!(r[1].path, "/api/v10/webhooks/7/tok?wait=true");
    assert_eq!(r[2].json(), json!({ "type": 4 }));
    let text = r[3].text();
    assert!(
        text.contains("name=\"payload_json\"") && text.contains("\"flags\":64") && !text.contains("allowed_mentions"),
        "{text}"
    );
    // A response that only carries a file still has data, as Eris's createMessage({}, file).
    make(&c).message(InteractionContent::default(), file()).await.unwrap();
    let text = server.requests()[4].text();
    assert!(text.contains("\"data\":{"), "{text}");
}

/// `defer`: a deferred response with flags 0 by default; a second answer fails.
async fn check_defer<T: Messages>(make: fn(&Client) -> T) {
    let (server, c) = mock().await;
    let i = make(&c);
    i.deferred(None).await.unwrap();
    assert_eq!(
        error_text(i.deferred(None).await),
        "You have already acknowledged this interaction."
    );
    make(&c).deferred(Some(MessageFlags::EPHEMERAL)).await.unwrap();
    let r = server.requests();
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].json(), json!({ "type": 5, "data": { "flags": 0 } }));
    assert_eq!(r[1].json(), json!({ "type": 5, "data": { "flags": 64 } }));
}

/// `deleteMessage` and `deleteOriginalMessage`.
async fn check_deletes<T: Messages>(make: fn(&Client) -> T, first: &str) {
    let (server, c) = mock().await;
    let i = make(&c);
    assert_eq!(
        error_text(i.delete(MessageId::new(9)).await),
        format!("deleteMessage cannot be used to acknowledge an interaction, please use {first} first.")
    );
    assert_eq!(
        error_text(i.delete_original().await),
        format!("deleteOriginalMessage cannot be used to acknowledge an interaction, please use {first} first.")
    );
    assert!(server.requests().is_empty());
    i.base().update();
    i.delete(MessageId::new(9)).await.unwrap();
    i.delete_original().await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].route()),
        ("DELETE", "/api/v10/webhooks/7/tok/messages/9")
    );
    assert_eq!(r[1].route(), "/api/v10/webhooks/7/tok/messages/@original");
}

/// `editMessage` and `editOriginalMessage`.
async fn check_edits<T: Messages>(make: fn(&Client) -> T, first: &str) {
    let (server, c) = mock().await;
    let i = make(&c);
    assert_eq!(
        error_text(i.edit(MessageId::new(9), "x".into(), None).await),
        format!("editMessage cannot be used to acknowledge an interaction, please use {first} first.")
    );
    assert_eq!(
        error_text(i.edit_original("x".into(), None).await),
        format!("editOriginalMessage cannot be used to acknowledge an interaction, please use {first} first.")
    );
    assert!(server.requests().is_empty());
    i.base().update();
    for id in [9, 10, 11, 12] {
        server.respond_json(message(id));
    }
    let edited = i
        .edit(MessageId::new(9), String::from("new").into(), None)
        .await
        .unwrap();
    assert_eq!(edited.id, MessageId::new(9));
    i.edit_original("orig".into(), None).await.unwrap();
    i.edit_original(InteractionContentEdit::default(), None).await.unwrap();
    i.edit(MessageId::new(9), "f".into(), file()).await.unwrap();
    let r = server.requests();
    assert_eq!(
        (r[0].method.as_str(), r[0].path.as_str()),
        ("PATCH", "/api/v10/webhooks/7/tok/messages/9")
    );
    assert_eq!(r[0].json(), json!({ "content": "new" }));
    assert_eq!(r[1].path, "/api/v10/webhooks/7/tok/messages/@original");
    assert_eq!(r[1].json(), json!({ "content": "orig" }));
    assert_eq!(r[2].json(), json!({}));
    assert!(r[3].text().contains("name=\"payload_json\""));
}

/// `getOriginalMessage`.
async fn check_original<T: Messages>(make: fn(&Client) -> T, first: &str) {
    let (server, c) = mock().await;
    let i = make(&c);
    assert_eq!(
        error_text(i.original().await),
        format!("getOriginalMessage cannot be used to acknowledge an interaction, please use {first} first.")
    );
    i.base().update();
    server.respond_json(message(9));
    assert_eq!(i.original().await.unwrap().id, MessageId::new(9));
    let r = server.single();
    assert_eq!(
        (r.method.as_str(), r.route()),
        ("GET", "/api/v10/webhooks/7/tok/messages/@original")
    );
}

/// `launchActivity`: a `LAUNCH_ACTIVITY` response asking for the callback response.
async fn check_activity<T: Messages>(make: fn(&Client) -> T) {
    let (server, c) = mock().await;
    let i = make(&c);
    server.respond_json(json!({
        "interaction": { "id": "1", "type": 2, "activity_instance_id": "i-1" },
        "resource": { "type": 12, "activity_instance": { "id": "i-1" } },
    }));
    let response = i.activity().await.unwrap().expect("a callback response");
    assert_eq!(response.interaction.activity_instance_id.as_deref(), Some("i-1"));
    let instance = response.resource.and_then(|r| r.activity_instance).map(|a| a.id);
    assert_eq!(instance.as_deref(), Some("i-1"));
    assert!(i.base().acknowledged());
    assert_eq!(
        error_text(i.activity().await),
        "You have already acknowledged this interaction."
    );
    let r = server.single();
    assert_eq!(r.path, format!("{CALLBACK}?with_response=true"));
    assert_eq!(r.json(), json!({ "type": 12 }));
    // An answer without body: launched all the same (Eris resolves undefined), not an error.
    let other = make(&c);
    server.respond(crate::test_util::MockResponse::empty(204));
    assert!(other.activity().await.unwrap().is_none());
    assert!(other.base().acknowledged());
}

/// `deferUpdate` and `editParent`.
async fn check_updates<T: Updates>(make: fn(&Client) -> T) {
    let (server, c) = mock().await;
    let i = make(&c);
    i.update_deferred().await.unwrap();
    assert_eq!(
        error_text(i.update_deferred().await),
        "You have already acknowledged this interaction."
    );
    let i = make(&c);
    assert!(i.parent("updated".into(), None).await.unwrap().is_none());
    server.respond_json(message(8));
    let edited = i.parent("again".into(), None).await.unwrap();
    assert_eq!(edited.map(|m| m.id), Some(MessageId::new(8)));
    make(&c).parent(InteractionContent::default(), None).await.unwrap();
    let r = server.requests();
    assert_eq!(r[0].json(), json!({ "type": 6 }));
    assert_eq!(
        r[1].json(),
        json!({ "type": 7, "data": { "content": "updated", "allowed_mentions": { "parse": ["roles", "users"] } } })
    );
    assert_eq!(
        (r[2].method.as_str(), r[2].path.as_str()),
        ("PATCH", "/api/v10/webhooks/7/tok/messages/@original")
    );
    assert_eq!(r[2].json()["content"], "again");
    assert_eq!(r[3].json(), json!({ "type": 7 }));
}

fn modal() -> InteractionModal {
    InteractionModal {
        components: vec![Label::new("Name", TextInput::new("name", TextInputStyle::Short)).into()],
        custom_id: "form".into(),
        title: "Form".into(),
    }
}

/// `createModal`: a `MODAL` response, sent even once the interaction is answered.
fn check_modal(server: &MockServer) {
    let r = server.requests();
    assert_eq!(r.len(), 2);
    assert_eq!(
        r[0].json(),
        json!({ "type": 9, "data": { "custom_id": "form", "title": "Form", "components": [
            { "type": 18, "label": "Name", "component": { "type": 4, "custom_id": "name", "style": 1 } }
        ] } })
    );
}

const COMMAND_FIRST: &str = "acknowledge, createMessage, or defer";
const UPDATE_FIRST: &str = "acknowledge, createMessage, defer, deferUpdate, or editParent";
const UNKNOWN_EDIT_FIRST: &str = "acknowledge, createMessage, defer, deferUpdate, editParent, pong, or result";
const UNKNOWN_OTHER_FIRST: &str = "acknowledge, createMessage, defer, deferUpdate, editParent, or pong";

// parity: CommandInteraction.createFollowup:not-acknowledged, CommandInteraction.createFollowup:content-string, CommandInteraction.createFollowup:content-coerced, CommandInteraction.createFollowup:content-undefined, CommandInteraction.createFollowup:file, CommandInteraction.createFollowup:request, CommandInteraction.createFollowup:wait-overridable
#[tokio::test]
async fn command_followups() {
    check_followups(command, COMMAND_FIRST).await;
}

// parity: CommandInteraction.createMessage:already-acknowledged-followup, CommandInteraction.createMessage:content-string, CommandInteraction.createMessage:content-coerced, CommandInteraction.createMessage:content-undefined, CommandInteraction.createMessage:allowed-mentions, CommandInteraction.createMessage:request
#[tokio::test]
async fn command_messages() {
    check_messages(command).await;
}

// parity: CommandInteraction.defer:already-acknowledged, CommandInteraction.defer:request, CommandInteraction.defer:flags-default, CommandInteraction.acknowledge:delegates
#[tokio::test]
async fn command_defer() {
    check_defer(command).await;
    let (server, c) = mock().await;
    command(&c).acknowledge(None).await.unwrap();
    assert_eq!(server.single().json(), json!({ "type": 5, "data": { "flags": 0 } }));
}

// parity: CommandInteraction.deleteMessage:not-acknowledged, CommandInteraction.deleteMessage:request, CommandInteraction.deleteOriginalMessage:not-acknowledged, CommandInteraction.deleteOriginalMessage:request
#[tokio::test]
async fn command_deletes() {
    check_deletes(command, COMMAND_FIRST).await;
}

// parity: CommandInteraction.editMessage:not-acknowledged, CommandInteraction.editMessage:content-string, CommandInteraction.editMessage:content-coerced, CommandInteraction.editMessage:content-undefined, CommandInteraction.editMessage:file, CommandInteraction.editMessage:request, CommandInteraction.editOriginalMessage:not-acknowledged, CommandInteraction.editOriginalMessage:content-string, CommandInteraction.editOriginalMessage:content-coerced, CommandInteraction.editOriginalMessage:content-undefined, CommandInteraction.editOriginalMessage:file, CommandInteraction.editOriginalMessage:request
#[tokio::test]
async fn command_edits() {
    check_edits(command, COMMAND_FIRST).await;
}

// parity: CommandInteraction.getOriginalMessage:not-acknowledged, CommandInteraction.getOriginalMessage:request
#[tokio::test]
async fn command_original() {
    check_original(command, COMMAND_FIRST).await;
}

// parity: CommandInteraction.launchActivity:already-acknowledged, CommandInteraction.launchActivity:request, CommandInteraction.launchActivity:returns-response
#[tokio::test]
async fn command_activity() {
    check_activity(command).await;
}

// parity: CommandInteraction.createModal:request, CommandInteraction.createModal:no-ack-check
#[tokio::test]
async fn command_modal() {
    let (server, c) = mock().await;
    let i = command(&c);
    i.create_modal(modal()).await.unwrap();
    assert!(i.acknowledged());
    i.create_modal(modal()).await.unwrap();
    check_modal(&server);
}

// parity: ComponentInteraction.createFollowup:not-acknowledged, ComponentInteraction.createFollowup:content-string, ComponentInteraction.createFollowup:content-coerced, ComponentInteraction.createFollowup:content-undefined, ComponentInteraction.createFollowup:file, ComponentInteraction.createFollowup:request, ComponentInteraction.createFollowup:wait-overridable
#[tokio::test]
async fn component_followups() {
    check_followups(component, UPDATE_FIRST).await;
}

// parity: ComponentInteraction.createMessage:already-acknowledged-followup, ComponentInteraction.createMessage:content-string, ComponentInteraction.createMessage:content-coerced, ComponentInteraction.createMessage:content-undefined, ComponentInteraction.createMessage:allowed-mentions, ComponentInteraction.createMessage:request
#[tokio::test]
async fn component_messages() {
    check_messages(component).await;
}

// parity: ComponentInteraction.defer:already-acknowledged, ComponentInteraction.defer:request, ComponentInteraction.defer:flags-default
#[tokio::test]
async fn component_defer() {
    check_defer(component).await;
}

// parity: ComponentInteraction.deleteMessage:not-acknowledged, ComponentInteraction.deleteMessage:request, ComponentInteraction.deleteOriginalMessage:not-acknowledged, ComponentInteraction.deleteOriginalMessage:request
#[tokio::test]
async fn component_deletes() {
    check_deletes(component, UPDATE_FIRST).await;
}

// parity: ComponentInteraction.editMessage:not-acknowledged, ComponentInteraction.editMessage:content-string, ComponentInteraction.editMessage:content-coerced, ComponentInteraction.editMessage:content-undefined, ComponentInteraction.editMessage:file, ComponentInteraction.editMessage:request, ComponentInteraction.editOriginalMessage:not-acknowledged, ComponentInteraction.editOriginalMessage:content-string, ComponentInteraction.editOriginalMessage:content-coerced, ComponentInteraction.editOriginalMessage:content-undefined, ComponentInteraction.editOriginalMessage:file, ComponentInteraction.editOriginalMessage:request
#[tokio::test]
async fn component_edits() {
    check_edits(component, UPDATE_FIRST).await;
}

// parity: ComponentInteraction.getOriginalMessage:not-acknowledged, ComponentInteraction.getOriginalMessage:request
#[tokio::test]
async fn component_original() {
    check_original(component, UPDATE_FIRST).await;
}

// parity: ComponentInteraction.launchActivity:already-acknowledged, ComponentInteraction.launchActivity:request, ComponentInteraction.launchActivity:returns-response
#[tokio::test]
async fn component_activity() {
    check_activity(component).await;
}

// parity: ComponentInteraction.deferUpdate:already-acknowledged, ComponentInteraction.deferUpdate:request, ComponentInteraction.editParent:already-acknowledged-edit-original, ComponentInteraction.editParent:content-string, ComponentInteraction.editParent:content-coerced, ComponentInteraction.editParent:content-undefined, ComponentInteraction.editParent:allowed-mentions, ComponentInteraction.editParent:request, ComponentInteraction.acknowledge:delegates
#[tokio::test]
async fn component_updates() {
    check_updates(component).await;
    let (server, c) = mock().await;
    component(&c).acknowledge().await.unwrap();
    assert_eq!(server.single().json(), json!({ "type": 6 }));
}

// parity: ComponentInteraction.createModal:request, ComponentInteraction.createModal:no-ack-check
#[tokio::test]
async fn component_modal() {
    let (server, c) = mock().await;
    let i = component(&c);
    i.create_modal(modal()).await.unwrap();
    assert!(i.acknowledged());
    i.create_modal(modal()).await.unwrap();
    check_modal(&server);
}

// parity: ModalSubmitInteraction.createFollowup:not-acknowledged, ModalSubmitInteraction.createFollowup:content-string, ModalSubmitInteraction.createFollowup:content-coerced, ModalSubmitInteraction.createFollowup:content-undefined, ModalSubmitInteraction.createFollowup:file, ModalSubmitInteraction.createFollowup:request, ModalSubmitInteraction.createFollowup:wait-overridable
#[tokio::test]
async fn modal_submit_followups() {
    check_followups(modal_submit, UPDATE_FIRST).await;
}

// parity: ModalSubmitInteraction.createMessage:already-acknowledged-followup, ModalSubmitInteraction.createMessage:content-string, ModalSubmitInteraction.createMessage:content-coerced, ModalSubmitInteraction.createMessage:content-undefined, ModalSubmitInteraction.createMessage:allowed-mentions, ModalSubmitInteraction.createMessage:request
#[tokio::test]
async fn modal_submit_messages() {
    check_messages(modal_submit).await;
}

// parity: ModalSubmitInteraction.defer:already-acknowledged, ModalSubmitInteraction.defer:request, ModalSubmitInteraction.defer:flags-default
#[tokio::test]
async fn modal_submit_defer() {
    check_defer(modal_submit).await;
}

// parity: ModalSubmitInteraction.deleteMessage:not-acknowledged, ModalSubmitInteraction.deleteMessage:request, ModalSubmitInteraction.deleteOriginalMessage:not-acknowledged, ModalSubmitInteraction.deleteOriginalMessage:request
#[tokio::test]
async fn modal_submit_deletes() {
    check_deletes(modal_submit, UPDATE_FIRST).await;
}

// parity: ModalSubmitInteraction.editMessage:not-acknowledged, ModalSubmitInteraction.editMessage:content-string, ModalSubmitInteraction.editMessage:content-coerced, ModalSubmitInteraction.editMessage:content-undefined, ModalSubmitInteraction.editMessage:file, ModalSubmitInteraction.editMessage:request, ModalSubmitInteraction.editOriginalMessage:not-acknowledged, ModalSubmitInteraction.editOriginalMessage:content-string, ModalSubmitInteraction.editOriginalMessage:content-coerced, ModalSubmitInteraction.editOriginalMessage:content-undefined, ModalSubmitInteraction.editOriginalMessage:file, ModalSubmitInteraction.editOriginalMessage:request
#[tokio::test]
async fn modal_submit_edits() {
    check_edits(modal_submit, UPDATE_FIRST).await;
}

// parity: ModalSubmitInteraction.getOriginalMessage:not-acknowledged, ModalSubmitInteraction.getOriginalMessage:request
#[tokio::test]
async fn modal_submit_original() {
    check_original(modal_submit, UPDATE_FIRST).await;
}

// parity: ModalSubmitInteraction.launchActivity:already-acknowledged, ModalSubmitInteraction.launchActivity:request, ModalSubmitInteraction.launchActivity:returns-response
#[tokio::test]
async fn modal_submit_activity() {
    check_activity(modal_submit).await;
}

// parity: ModalSubmitInteraction.deferUpdate:already-acknowledged, ModalSubmitInteraction.deferUpdate:request, ModalSubmitInteraction.editParent:already-acknowledged-edit-original, ModalSubmitInteraction.editParent:content-string, ModalSubmitInteraction.editParent:content-coerced, ModalSubmitInteraction.editParent:content-undefined, ModalSubmitInteraction.editParent:allowed-mentions, ModalSubmitInteraction.editParent:request, ModalSubmitInteraction.acknowledge:delegates
#[tokio::test]
async fn modal_submit_updates() {
    check_updates(modal_submit).await;
    let (server, c) = mock().await;
    modal_submit(&c).acknowledge().await.unwrap();
    assert_eq!(server.single().json(), json!({ "type": 6 }));
}

// parity: UnknownInteraction.createFollowup:not-acknowledged, UnknownInteraction.createFollowup:content-string, UnknownInteraction.createFollowup:content-coerced, UnknownInteraction.createFollowup:content-undefined, UnknownInteraction.createFollowup:file, UnknownInteraction.createFollowup:request, UnknownInteraction.createFollowup:wait-overridable
#[tokio::test]
async fn unknown_followups() {
    check_followups(unknown, UNKNOWN_EDIT_FIRST).await;
}

// parity: UnknownInteraction.createMessage:already-acknowledged-followup, UnknownInteraction.createMessage:content-string, UnknownInteraction.createMessage:content-coerced, UnknownInteraction.createMessage:content-undefined, UnknownInteraction.createMessage:allowed-mentions, UnknownInteraction.createMessage:request
#[tokio::test]
async fn unknown_messages() {
    check_messages(unknown).await;
}

// parity: UnknownInteraction.defer:already-acknowledged, UnknownInteraction.defer:request, UnknownInteraction.defer:flags-default
#[tokio::test]
async fn unknown_defer() {
    check_defer(unknown).await;
}

// parity: UnknownInteraction.deleteMessage:not-acknowledged, UnknownInteraction.deleteMessage:request, UnknownInteraction.deleteOriginalMessage:not-acknowledged, UnknownInteraction.deleteOriginalMessage:request
#[tokio::test]
async fn unknown_deletes() {
    check_deletes(unknown, UNKNOWN_OTHER_FIRST).await;
}

// parity: UnknownInteraction.editMessage:not-acknowledged, UnknownInteraction.editMessage:content-string, UnknownInteraction.editMessage:content-coerced, UnknownInteraction.editMessage:content-undefined, UnknownInteraction.editMessage:file, UnknownInteraction.editMessage:request, UnknownInteraction.editOriginalMessage:not-acknowledged, UnknownInteraction.editOriginalMessage:content-string, UnknownInteraction.editOriginalMessage:content-coerced, UnknownInteraction.editOriginalMessage:content-undefined, UnknownInteraction.editOriginalMessage:file, UnknownInteraction.editOriginalMessage:request
#[tokio::test]
async fn unknown_edits() {
    check_edits(unknown, UNKNOWN_EDIT_FIRST).await;
}

// parity: UnknownInteraction.getOriginalMessage:not-acknowledged, UnknownInteraction.getOriginalMessage:request
#[tokio::test]
async fn unknown_original() {
    check_original(unknown, UNKNOWN_OTHER_FIRST).await;
}

// parity: UnknownInteraction.launchActivity:already-acknowledged, UnknownInteraction.launchActivity:request, UnknownInteraction.launchActivity:returns-response
#[tokio::test]
async fn unknown_activity() {
    check_activity(unknown).await;
}

// parity: UnknownInteraction.deferUpdate:already-acknowledged, UnknownInteraction.deferUpdate:request, UnknownInteraction.editParent:already-acknowledged-edit-original, UnknownInteraction.editParent:content-string, UnknownInteraction.editParent:content-coerced, UnknownInteraction.editParent:content-undefined, UnknownInteraction.editParent:allowed-mentions, UnknownInteraction.editParent:request
#[tokio::test]
async fn unknown_updates() {
    check_updates(unknown).await;
}

// parity: UnknownInteraction.acknowledge:already-acknowledged, UnknownInteraction.acknowledge:raw-response, UnknownInteraction.pong:already-acknowledged, UnknownInteraction.pong:request, UnknownInteraction.result:already-acknowledged, UnknownInteraction.result:request
#[tokio::test]
async fn unknown_raw_responses() {
    let (server, c) = mock().await;
    let i = unknown(&c);
    i.acknowledge(InteractionOptions::with_data(
        InteractionResponseType::Unknown(13),
        InteractionCallbackData::Raw(json!({ "sku_id": "4" })),
    ))
    .await
    .unwrap();
    assert_eq!(
        error_text(
            i.acknowledge(InteractionOptions::new(InteractionResponseType::Pong))
                .await
        ),
        "You have already acknowledged this interaction."
    );
    assert_eq!(
        error_text(i.pong().await),
        "You have already acknowledged this interaction."
    );
    assert_eq!(
        error_text(i.result(Vec::new()).await),
        "You have already acknowledged this interaction."
    );
    unknown(&c).pong().await.unwrap();
    unknown(&c)
        .result(vec![ApplicationCommandOptionChoice::new("a", "1")])
        .await
        .unwrap();
    let r = server.requests();
    assert_eq!(r.len(), 3);
    assert_eq!(r[0].json(), json!({ "type": 13, "data": { "sku_id": "4" } }));
    assert_eq!(r[1].json(), json!({ "type": 1 }));
    assert_eq!(
        r[2].json(),
        json!({ "type": 8, "data": { "choices": [{ "name": "a", "value": "1" }] } })
    );
}

// parity: PingInteraction.pong:already-acknowledged, PingInteraction.pong:marks-acknowledged, PingInteraction.pong:request, PingInteraction.acknowledge:delegates
#[tokio::test]
async fn ping_pong() {
    let (server, c) = mock().await;
    let ping = PingInteraction::new(&payload(1), &c);
    ping.acknowledge().await.unwrap();
    assert!(ping.acknowledged());
    assert_eq!(
        error_text(ping.pong().await),
        "You have already acknowledged this interaction."
    );
    let r = server.single();
    assert_eq!((r.path.as_str(), r.json()), (CALLBACK, json!({ "type": 1 })));
}

// parity: AutocompleteInteraction.result:already-acknowledged, AutocompleteInteraction.result:request, AutocompleteInteraction.acknowledge:delegates
#[tokio::test]
async fn autocomplete_result() {
    let (server, c) = mock().await;
    let i = AutocompleteInteraction::new(
        &with(
            payload(4),
            json!({ "channel_id": "20", "data": { "id": "5", "name": "cmd", "type": 1, "options": [] } }),
        ),
        &c,
    );
    i.acknowledge(vec![
        ApplicationCommandOptionChoice::new("One", 1_i64),
        ApplicationCommandOptionChoice::new("Half", 0.5),
    ])
    .await
    .unwrap();
    assert_eq!(
        error_text(i.result(Vec::new()).await),
        "You have already acknowledged this interaction."
    );
    assert_eq!(
        server.single().json(),
        json!({ "type": 8, "data": { "choices": [{ "name": "One", "value": 1 }, { "name": "Half", "value": 0.5 }] } })
    );
}
