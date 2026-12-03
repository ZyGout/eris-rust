//! Components read from and written to Discord's JSON.

use serde_json::json;

use super::*;
use crate::constants::{ButtonStyle, ChannelType, SeparatorSpacingSize, TextInputStyle};

fn round_trip(value: Value) -> Component {
    let component: Component = serde_json::from_value(value.clone()).expect("a component");
    assert_eq!(serde_json::to_value(&component).unwrap(), value, "{component:?}");
    component
}

#[test]
fn message_components() {
    let row = round_trip(json!({ "type": 1, "id": 1, "components": [
        { "type": 2, "style": 1, "custom_id": "ok", "label": "OK", "emoji": { "name": "👍" }, "disabled": false, "id": 2 },
        { "type": 2, "style": 5, "url": "https://example.com", "label": "Site" },
        { "type": 2, "style": 6, "sku_id": "42" },
    ] }));
    let Component::ActionRow(row) = row else {
        panic!("an action row")
    };
    assert_eq!(row.components.len(), 3);
    assert!(matches!(&row.components[1], Component::Button(b) if b.style == ButtonStyle::Link));
    round_trip(
        json!({ "type": 3, "custom_id": "s", "placeholder": "Pick", "min_values": 1, "max_values": 2, "options": [
        { "label": "A", "value": "a", "description": "first", "default": true, "emoji": { "id": "800", "name": "blob", "animated": true } },
    ] }),
    );
    for kind in [5, 6, 7] {
        round_trip(json!({ "type": kind, "custom_id": "r", "default_values": [{ "id": "1", "type": "user" }] }));
    }
    let channel = round_trip(json!({ "type": 8, "custom_id": "c", "channel_types": [0, 2], "required": true }));
    assert!(
        matches!(channel, Component::ChannelSelect(ref m) if m.channel_types == Some(vec![ChannelType::GuildText, ChannelType::GuildVoice]))
    );
    assert_eq!(channel.kind(), ComponentType::ChannelSelect);
}

#[test]
fn components_v2() {
    let container = round_trip(
        json!({ "type": 17, "id": 1, "accent_color": null, "spoiler": false, "components": [
        { "type": 9, "components": [{ "type": 10, "content": "# Title" }],
          "accessory": { "type": 11, "media": { "url": "https://example.com/a.png" }, "description": null, "spoiler": true } },
        { "type": 12, "items": [{ "media": { "url": "attachment://b.png", "width": 10, "height": null,
                                              "content_scan_metadata": { "flags": 0 }, "placeholder_version": 1 } }] },
        { "type": 13, "file": { "url": "attachment://c.txt" }, "name": "c.txt", "size": 4 },
        { "type": 14, "divider": true, "spacing": 2 },
        { "type": 1, "components": [{ "type": 2, "style": 2, "custom_id": "x" }] },
    ] }),
    );
    assert!(container.is_v2());
    let Component::Container(c) = container else {
        panic!("a container")
    };
    assert_eq!(c.accent_color, Some(None));
    assert!(matches!(&c.components[3], Component::Separator(s) if s.spacing == Some(SeparatorSpacingSize::Large)));
    assert!(!Component::ActionRow(ActionRow::default()).is_v2());
}

#[test]
fn modal_components() {
    let label = round_trip(
        json!({ "type": 18, "label": "Name", "description": "Your name", "component": {
        "type": 4, "custom_id": "name", "style": 2, "min_length": 1, "max_length": 100, "placeholder": "Ann", "required": true, "value": "x" } }),
    );
    assert!(
        matches!(label, Component::Label(ref l) if matches!(*l.component, Component::TextInput(ref t) if t.style == TextInputStyle::Paragraph))
    );
    round_trip(json!({ "type": 19, "custom_id": "f", "file_types": ["image"], "min_values": 1, "max_values": 3 }));
    round_trip(
        json!({ "type": 21, "custom_id": "r", "required": false, "options": [{ "label": "A", "value": "a", "default": true }] }),
    );
    round_trip(
        json!({ "type": 22, "custom_id": "g", "options": [{ "label": "B", "value": "b", "description": "bee" }], "max_values": 2 }),
    );
    round_trip(json!({ "type": 23, "custom_id": "c", "default": true }));
    round_trip(json!({ "type": 1, "components": [{ "type": 4, "custom_id": "legacy", "style": 1, "label": "Old" }] }));
}

#[test]
fn unknown_and_malformed_components_are_kept() {
    let future = round_trip(json!({ "type": 99, "anything": [1] }));
    assert_eq!(future.kind(), ComponentType::Unknown(99));
    // A known type in a shape the port cannot read stays raw too.
    let odd = round_trip(json!({ "type": 2, "style": "big" }));
    assert!(matches!(odd, Component::Unknown(_)));
}

#[test]
fn builders() {
    let row = ActionRow::new([
        Button::interaction(ButtonStyle::Primary, "yes", "Yes"),
        Button::premium(SkuId::new(4)),
    ]);
    assert_eq!(
        serde_json::to_value(Component::from(row)).unwrap(),
        json!({ "type": 1, "components": [
            { "type": 2, "style": 1, "custom_id": "yes", "label": "Yes" },
            { "type": 2, "style": 6, "sku_id": "4" },
        ] })
    );
    let media = UnfurledMediaItem::new("attachment://a.png");
    assert_eq!(
        serde_json::to_value(&media).unwrap(),
        json!({ "url": "attachment://a.png" })
    );
}
