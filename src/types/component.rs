//! Message and modal components (`Component`, `MessageComponent`, `ModalComponent` and their
//! parts in `index.d.ts`), read and written with Discord's keys. Eris passes them through as
//! given; the port types them, and keeps a component of a type it does not know as raw JSON.

use serde::de::Deserializer;
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constants::{ButtonStyle, ChannelType, ComponentType, SeparatorSpacingSize, TextInputStyle};
use crate::id::{AttachmentId, SkuId, Snowflake};
use crate::types::message::PartialEmoji;

/// Any component, by type (`Component`, `MessageComponent`, `ModalComponent`,
/// `ContainerComponent`, `ActionRowComponents` and `LabelChildComponent` of `index.d.ts`).
/// Serialized with its `type`.
#[derive(Debug, Clone, PartialEq)]
pub enum Component {
    /// `ACTION_ROW`: a row of buttons or one select menu (or text inputs, in a legacy modal).
    ActionRow(ActionRow),
    /// `BUTTON`.
    Button(Button),
    /// `STRING_SELECT`.
    StringSelect(SelectMenu),
    /// `TEXT_INPUT` (modals).
    TextInput(TextInput),
    /// `USER_SELECT`.
    UserSelect(SelectMenu),
    /// `ROLE_SELECT`.
    RoleSelect(SelectMenu),
    /// `MENTIONABLE_SELECT`.
    MentionableSelect(SelectMenu),
    /// `CHANNEL_SELECT`.
    ChannelSelect(SelectMenu),
    /// `SECTION` (components V2).
    Section(Section),
    /// `TEXT_DISPLAY` (components V2, modals).
    TextDisplay(TextDisplay),
    /// `THUMBNAIL` (components V2).
    Thumbnail(Thumbnail),
    /// `MEDIA_GALLERY` (components V2).
    MediaGallery(MediaGallery),
    /// `FILE` (components V2).
    File(File),
    /// `SEPARATOR` (components V2).
    Separator(Separator),
    /// `CONTAINER` (components V2).
    Container(Container),
    /// `LABEL` (modals).
    Label(Label),
    /// `FILE_UPLOAD` (modals).
    FileUpload(FileUpload),
    /// `RADIO_GROUP` (modals).
    RadioGroup(RadioGroup),
    /// `CHECKBOX_GROUP` (modals).
    CheckboxGroup(CheckboxGroup),
    /// `CHECKBOX` (modals).
    Checkbox(Checkbox),
    /// A component of a type this version does not know (or that Discord sent in a shape it
    /// cannot read), kept as received.
    Unknown(Value),
}

impl Component {
    /// The component type.
    pub fn kind(&self) -> ComponentType {
        match self {
            Self::ActionRow(_) => ComponentType::ActionRow,
            Self::Button(_) => ComponentType::Button,
            Self::StringSelect(_) => ComponentType::StringSelect,
            Self::TextInput(_) => ComponentType::TextInput,
            Self::UserSelect(_) => ComponentType::UserSelect,
            Self::RoleSelect(_) => ComponentType::RoleSelect,
            Self::MentionableSelect(_) => ComponentType::MentionableSelect,
            Self::ChannelSelect(_) => ComponentType::ChannelSelect,
            Self::Section(_) => ComponentType::Section,
            Self::TextDisplay(_) => ComponentType::TextDisplay,
            Self::Thumbnail(_) => ComponentType::Thumbnail,
            Self::MediaGallery(_) => ComponentType::MediaGallery,
            Self::File(_) => ComponentType::File,
            Self::Separator(_) => ComponentType::Separator,
            Self::Container(_) => ComponentType::Container,
            Self::Label(_) => ComponentType::Label,
            Self::FileUpload(_) => ComponentType::FileUpload,
            Self::RadioGroup(_) => ComponentType::RadioGroup,
            Self::CheckboxGroup(_) => ComponentType::CheckboxGroup,
            Self::Checkbox(_) => ComponentType::Checkbox,
            Self::Unknown(raw) => {
                ComponentType::from_value(raw.get("type").and_then(Value::as_u64).unwrap_or(u64::MAX))
            }
        }
    }

    /// The component as Discord reads it (with its `type`).
    pub fn to_value(&self) -> Value {
        fn tagged<T: Serialize>(kind: ComponentType, inner: &T) -> Value {
            let mut out = Map::new();
            out.insert("type".to_string(), Value::from(kind.value()));
            if let Ok(Value::Object(fields)) = serde_json::to_value(inner) {
                out.extend(fields);
            }
            Value::Object(out)
        }
        let kind = self.kind();
        match self {
            Self::ActionRow(c) => tagged(kind, c),
            Self::Button(c) => tagged(kind, c),
            Self::StringSelect(c)
            | Self::UserSelect(c)
            | Self::RoleSelect(c)
            | Self::MentionableSelect(c)
            | Self::ChannelSelect(c) => tagged(kind, c),
            Self::TextInput(c) => tagged(kind, c),
            Self::Section(c) => tagged(kind, c),
            Self::TextDisplay(c) => tagged(kind, c),
            Self::Thumbnail(c) => tagged(kind, c),
            Self::MediaGallery(c) => tagged(kind, c),
            Self::File(c) => tagged(kind, c),
            Self::Separator(c) => tagged(kind, c),
            Self::Container(c) => tagged(kind, c),
            Self::Label(c) => tagged(kind, c),
            Self::FileUpload(c) => tagged(kind, c),
            Self::RadioGroup(c) => tagged(kind, c),
            Self::CheckboxGroup(c) => tagged(kind, c),
            Self::Checkbox(c) => tagged(kind, c),
            Self::Unknown(raw) => raw.clone(),
        }
    }

    /// A component from Discord's JSON, by its `type`; an unknown type, or a shape that does
    /// not fit the type, gives [`Component::Unknown`].
    pub fn from_value(value: Value) -> Self {
        fn read<T: serde::de::DeserializeOwned>(value: &Value, wrap: impl FnOnce(T) -> Component) -> Option<Component> {
            serde_json::from_value(value.clone()).ok().map(wrap)
        }
        let kind = value.get("type").and_then(Value::as_u64).map(ComponentType::from_value);
        let typed = match kind {
            Some(ComponentType::ActionRow) => read(&value, Self::ActionRow),
            Some(ComponentType::Button) => read(&value, Self::Button),
            Some(ComponentType::StringSelect) => read(&value, Self::StringSelect),
            Some(ComponentType::TextInput) => read(&value, Self::TextInput),
            Some(ComponentType::UserSelect) => read(&value, Self::UserSelect),
            Some(ComponentType::RoleSelect) => read(&value, Self::RoleSelect),
            Some(ComponentType::MentionableSelect) => read(&value, Self::MentionableSelect),
            Some(ComponentType::ChannelSelect) => read(&value, Self::ChannelSelect),
            Some(ComponentType::Section) => read(&value, Self::Section),
            Some(ComponentType::TextDisplay) => read(&value, Self::TextDisplay),
            Some(ComponentType::Thumbnail) => read(&value, Self::Thumbnail),
            Some(ComponentType::MediaGallery) => read(&value, Self::MediaGallery),
            Some(ComponentType::File) => read(&value, Self::File),
            Some(ComponentType::Separator) => read(&value, Self::Separator),
            Some(ComponentType::Container) => read(&value, Self::Container),
            Some(ComponentType::Label) => read(&value, Self::Label),
            Some(ComponentType::FileUpload) => read(&value, Self::FileUpload),
            Some(ComponentType::RadioGroup) => read(&value, Self::RadioGroup),
            Some(ComponentType::CheckboxGroup) => read(&value, Self::CheckboxGroup),
            Some(ComponentType::Checkbox) => read(&value, Self::Checkbox),
            _ => None,
        };
        typed.unwrap_or(Self::Unknown(value))
    }

    /// Whether the component makes a message a components V2 message (anything but an action
    /// row at the top level).
    pub fn is_v2(&self) -> bool {
        !matches!(self, Self::ActionRow(_))
    }
}

impl Serialize for Component {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_value().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Component {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Value::deserialize(deserializer).map(Self::from_value)
    }
}

macro_rules! component_from {
    ($($variant:ident($ty:ty)),* $(,)?) => {
        $(impl From<$ty> for Component {
            fn from(c: $ty) -> Self {
                Component::$variant(c)
            }
        })*
    };
}

component_from!(
    ActionRow(ActionRow),
    Button(Button),
    TextInput(TextInput),
    Section(Section),
    TextDisplay(TextDisplay),
    Thumbnail(Thumbnail),
    MediaGallery(MediaGallery),
    File(File),
    Separator(Separator),
    Container(Container),
    Label(Label),
    FileUpload(FileUpload),
    RadioGroup(RadioGroup),
    CheckboxGroup(CheckboxGroup),
    Checkbox(Checkbox),
);

/// `ACTION_ROW` (`ActionRow`, and `ModalContentActionRow` of a legacy modal holding text
/// inputs).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ActionRow {
    /// The buttons, the select menu (or the text inputs of a legacy modal).
    #[serde(default)]
    pub components: Vec<Component>,
    /// The id of the component in the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
}

impl ActionRow {
    /// A row of components.
    pub fn new(components: impl IntoIterator<Item = impl Into<Component>>) -> Self {
        Self {
            components: components.into_iter().map(Into::into).collect(),
            id: None,
        }
    }
}

/// `BUTTON`: an interaction button (`InteractionButton`: a style from primary to danger and a
/// custom id), a link button (`URLButton`: the link style and a URL) or a premium button
/// (`PremiumButton`: the premium style and a SKU). `ButtonBase` holds the common fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Button {
    /// The style.
    pub style: ButtonStyle,
    /// The custom id (interaction buttons).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_id: Option<String>,
    /// Whether the button is disabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    /// The emoji (not for premium buttons).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<PartialEmoji>,
    /// The id of the component in the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The text (not for premium buttons).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The SKU to buy (premium buttons).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sku_id: Option<SkuId>,
    /// The link (link buttons).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

impl Button {
    /// An interaction button (`InteractionButton`).
    pub fn interaction(style: ButtonStyle, custom_id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            custom_id: Some(custom_id.into()),
            label: Some(label.into()),
            ..Self::empty(style)
        }
    }

    /// A link button (`URLButton`).
    pub fn link(url: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            url: Some(url.into()),
            label: Some(label.into()),
            ..Self::empty(ButtonStyle::Link)
        }
    }

    /// A premium button (`PremiumButton`).
    pub fn premium(sku_id: SkuId) -> Self {
        Self {
            sku_id: Some(sku_id),
            ..Self::empty(ButtonStyle::Premium)
        }
    }

    fn empty(style: ButtonStyle) -> Self {
        Self {
            style,
            custom_id: None,
            disabled: None,
            emoji: None,
            id: None,
            label: None,
            sku_id: None,
            url: None,
        }
    }
}

/// A select menu (`SelectMenuBase` with `StringSelectMenu`, `ChannelSelectMenu` and
/// `ResolvedSelectMenus`); its kind is the [`Component`] variant holding it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SelectMenu {
    /// The custom id.
    pub custom_id: String,
    /// The channel types offered (channel selects).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_types: Option<Vec<ChannelType>>,
    /// The values selected by default (user, role, mentionable and channel selects).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_values: Option<Vec<SelectDefaultValue>>,
    /// Whether the menu is disabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    /// The id of the component in the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The most values that can be chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_values: Option<u32>,
    /// The fewest values that must be chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_values: Option<u32>,
    /// The choices (string selects).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<StringSelectOption>>,
    /// The text shown when nothing is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// Whether the menu must be filled before a modal is submitted (modals only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

/// A choice of a string select (`StringSelectOptions`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StringSelectOption {
    /// Whether it is chosen by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<bool>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<PartialEmoji>,
    /// The text.
    pub label: String,
    /// The value sent back when chosen.
    pub value: String,
}

/// A value selected by default in a user, role, mentionable or channel select
/// (`SelectDefaultValues`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SelectDefaultValue {
    /// The id of the user, role or channel.
    pub id: Snowflake,
    /// `user`, `role` or `channel`.
    #[serde(rename = "type")]
    pub kind: String,
}

/// `TEXT_INPUT`: a text field of a modal (`TextInput`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextInput {
    /// The custom id.
    pub custom_id: String,
    /// The style (short or paragraph).
    pub style: TextInputStyle,
    /// The id of the component in the modal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The text above the field (deprecated: put the input in a [`Label`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The longest text accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u32>,
    /// The shortest text accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_length: Option<u32>,
    /// The text shown when the field is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// Whether the field must be filled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    /// The text the field starts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl TextInput {
    /// A text field.
    pub fn new(custom_id: impl Into<String>, style: TextInputStyle) -> Self {
        Self {
            custom_id: custom_id.into(),
            style,
            id: None,
            label: None,
            max_length: None,
            min_length: None,
            placeholder: None,
            required: None,
            value: None,
        }
    }
}

/// `SECTION`: text with an accessory (`Section`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Section {
    /// A thumbnail or a button beside the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessory: Option<Box<Component>>,
    /// The text displays.
    #[serde(default)]
    pub components: Vec<Component>,
    /// The id of the component in the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
}

/// `TEXT_DISPLAY`: markdown text (`TextDisplay`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TextDisplay {
    /// The text.
    pub content: String,
    /// The id of the component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
}

impl TextDisplay {
    /// A text display.
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            id: None,
        }
    }
}

/// `THUMBNAIL`: a small image, as the accessory of a section (`Thumbnail`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Thumbnail {
    /// The alternative text (`Some(None)` for `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub description: Option<Option<String>>,
    /// The id of the component in the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The image.
    pub media: UnfurledMediaItem,
    /// Whether the image is blurred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoiler: Option<bool>,
}

/// `MEDIA_GALLERY`: a grid of images and videos (`MediaGallery`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MediaGallery {
    /// The id of the component in the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The items.
    #[serde(default)]
    pub items: Vec<MediaGalleryItem>,
}

/// An item of a media gallery (`MediaGalleryItem`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MediaGalleryItem {
    /// The alternative text (`Some(None)` for `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub description: Option<Option<String>>,
    /// The image or video.
    pub media: UnfurledMediaItem,
    /// Whether the item is blurred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoiler: Option<bool>,
}

/// `FILE`: an attached file shown in the message (`File`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct File {
    /// The file (an `attachment://` reference).
    pub file: UnfurledMediaItem,
    /// The id of the component in the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The file name (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The size in bytes (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Whether the file is blurred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoiler: Option<bool>,
}

/// `SEPARATOR`: space between components, with an optional line (`Separator`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Separator {
    /// Whether a line is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub divider: Option<bool>,
    /// The id of the component in the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The size of the space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<SeparatorSpacingSize>,
}

/// `CONTAINER`: components in a box with an accent color (`Container`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Container {
    /// The accent color (`Some(None)` for `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub accent_color: Option<Option<u32>>,
    /// The components (`ContainerComponent`).
    #[serde(default)]
    pub components: Vec<Component>,
    /// The id of the component in the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// Whether the content is blurred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoiler: Option<bool>,
}

/// A media item of a component (`UnfurledMediaItem`): the URL given, and what Discord adds.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UnfurledMediaItem {
    /// The attachment the item points to (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<AttachmentId>,
    /// The result of the content scan (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_scan_metadata: Option<ContentScanMetadata>,
    /// The media type (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Flags (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<u64>,
    /// The height (set by Discord; `Some(None)` for `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub height: Option<Option<u32>>,
    /// The id (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Snowflake>,
    /// A thumbhash of the media (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// The version of the placeholder (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder_version: Option<u32>,
    /// The proxied URL (set by Discord).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    /// The URL, or `attachment://<file name>`.
    pub url: String,
    /// The width (set by Discord; `Some(None)` for `null`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::util::serde::double_option"
    )]
    pub width: Option<Option<u32>>,
}

impl UnfurledMediaItem {
    /// A media item from a URL (or `attachment://<file name>`).
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            ..Default::default()
        }
    }
}

/// The content scan result of a media item (`UnfurledMediaItem.content_scan_metadata`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ContentScanMetadata {
    /// Flags.
    pub flags: u64,
}

/// `LABEL`: a modal field with its label and description (`Label`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Label {
    /// The field (`LabelChildComponent`: text input, select menu, file upload, radio group,
    /// checkbox group or checkbox).
    pub component: Box<Component>,
    /// The description under the label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The id of the component in the modal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The label.
    pub label: String,
}

impl Label {
    /// A labelled field.
    pub fn new(label: impl Into<String>, component: impl Into<Component>) -> Self {
        Self {
            component: Box::new(component.into()),
            description: None,
            id: None,
            label: label.into(),
        }
    }
}

/// `FILE_UPLOAD`: a file field of a modal (`FileUpload`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FileUpload {
    /// The custom id.
    pub custom_id: String,
    /// The file types accepted: `image`, `video`, `audio` or a dot-prefixed extension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_types: Option<Vec<String>>,
    /// The id of the component in the modal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The most files accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_values: Option<u32>,
    /// The fewest files accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_values: Option<u32>,
    /// Whether a file must be given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

/// `RADIO_GROUP`: one choice among several, in a modal (`RadioGroup`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RadioGroup {
    /// The custom id.
    pub custom_id: String,
    /// The id of the component in the modal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The choices.
    #[serde(default)]
    pub options: Vec<ModalChoiceOption>,
    /// Whether a choice must be made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

/// `CHECKBOX_GROUP`: several choices, in a modal (`CheckboxGroup`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CheckboxGroup {
    /// The custom id.
    pub custom_id: String,
    /// The id of the component in the modal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// The most choices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_values: Option<u32>,
    /// The fewest choices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_values: Option<u32>,
    /// The choices.
    #[serde(default)]
    pub options: Vec<ModalChoiceOption>,
    /// Whether a choice must be made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

/// `CHECKBOX`: a single checkbox, in a modal (`Checkbox`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Checkbox {
    /// The custom id.
    pub custom_id: String,
    /// Whether it starts checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<bool>,
    /// The id of the component in the modal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
}

/// A choice of a radio or checkbox group (`ModalChoiceOption`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ModalChoiceOption {
    /// Whether it is chosen by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<bool>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The text.
    pub label: String,
    /// The value sent back when chosen.
    pub value: String,
}

#[cfg(test)]
mod tests;
