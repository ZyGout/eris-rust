//! Options of commands and of the command client, and the functions they hold: response
//! generators, requirements, hooks and reaction buttons (Eris's `CommandOptions`,
//! `CommandClientOptions` and the types around them).

use std::fmt;
use std::future::Future;
use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::{Value, json};

use super::{BoxFuture, CommandMessage, CommandResponse, content_json};
use crate::client::rest::MessageContent;
use crate::error::{Error, Result};
use crate::id::{ChannelId, GuildId, RoleId, UserId};
use crate::structures::message::Message;

/// What a generator function returns (Eris's `GeneratorFunctionReturn`): a future of the
/// response, `None` for no response (`void`), or the error the command failed with.
pub type GeneratorFunctionReturn = BoxFuture<Result<Option<CommandResponse>>>;

/// A function that answers a command (Eris's `CommandGeneratorFunction`, `generator(msg, args)`).
pub type CommandGeneratorFunction = Arc<dyn Fn(CommandMessage, Vec<String>) -> GeneratorFunctionReturn + Send + Sync>;

/// A function that computes a value from the command message (Eris's `GenericCheckFunction`):
/// a requirement, or a reply.
pub type GenericCheckFunction<T> = Arc<dyn Fn(CommandMessage) -> BoxFuture<Result<T>> + Send + Sync>;

/// A function that filters the reactions of a reaction button (Eris's
/// `ReactionButtonsFilterFunction`, `filter(msg, emoji, userID)`); the emoji is the button key
/// (`name:id` for a custom emoji, the name otherwise). `false` ignores the reaction.
pub type ReactionButtonsFilterFunction = Arc<dyn Fn(&Message, &str, UserId) -> bool + Send + Sync>;

/// A function that gives the new content of a message when its reaction button is pressed
/// (Eris's `ReactionButtonsGeneratorFunction`, `response(msg, args, userID)`); `None` leaves the
/// message as it is.
pub type ReactionButtonsGeneratorFunction =
    Arc<dyn Fn(Arc<Message>, Vec<String>, UserId) -> BoxFuture<Result<Option<MessageContent>>> + Send + Sync>;

/// The function that splits the text after the prefix into arguments (Eris's `argsSplitter`).
pub type ArgsSplitterFunction = Arc<dyn Fn(&str) -> Vec<String> + Send + Sync>;

/// A function of the error reply: it gets the command message and the error (Eris's
/// `errorMessage(msg, err)`); `None` sends nothing.
pub type ErrorReplyFunction =
    Arc<dyn Fn(CommandMessage, Arc<Error>) -> BoxFuture<Result<Option<MessageContent>>> + Send + Sync>;

/// The `preCommand` hook: `(msg, args)`, before any check.
pub type PreCommandHook =
    Arc<dyn Fn(CommandMessage, Vec<String>) -> BoxFuture<Result<Option<HookOverride>>> + Send + Sync>;

/// The `postCheck` hook: `(msg, args, checksPassed)`, once the checks are done.
pub type PostCheckHook =
    Arc<dyn Fn(CommandMessage, Vec<String>, bool) -> BoxFuture<Result<Option<HookOverride>>> + Send + Sync>;

/// The `postExecution` hook: `(msg, args, executionSuccess)`. It is called without being waited
/// for, as in Eris, so it is a plain function; an error counts as a thrown one.
pub type PostExecutionHook = Arc<dyn Fn(&CommandMessage, &[String], bool) -> Result<()> + Send + Sync>;

/// The `postCommand` hook: `(msg, args, sent)`, with the message sent, if any. Called without
/// being waited for, as in Eris; an error counts as a thrown one.
pub type PostCommandHook = Arc<dyn Fn(&CommandMessage, &[String], Option<Arc<Message>>) -> Result<()> + Send + Sync>;

/// A command generator function from a closure returning a future.
pub fn generator_function<F, Fut>(f: F) -> CommandGeneratorFunction
where
    F: Fn(CommandMessage, Vec<String>) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Option<CommandResponse>>> + Send + 'static,
{
    Arc::new(move |msg, args| Box::pin(f(msg, args)))
}

/// A check function from a closure returning a future.
pub fn check_function<T, F, Fut>(f: F) -> GenericCheckFunction<T>
where
    F: Fn(CommandMessage) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<T>> + Send + 'static,
{
    Arc::new(move |msg| Box::pin(f(msg)))
}

/// A reaction button generator function from a closure returning a future.
pub fn button_function<F, Fut>(f: F) -> ReactionButtonsGeneratorFunction
where
    F: Fn(Arc<Message>, Vec<String>, UserId) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Option<MessageContent>>> + Send + 'static,
{
    Arc::new(move |msg, args, user| Box::pin(f(msg, args, user)))
}

/// What a command answers (Eris's `CommandGenerator`): a string, a list of strings and functions
/// from which one is picked at random on each call, or a function. Eris throws `Invalid command
/// response generator` for any other value; this type admits no other value.
#[derive(Clone)]
pub enum CommandGenerator {
    /// A fixed text (Eris keeps it as the command's `response`).
    Text(String),
    /// One item picked at random on each call (Eris's `responses`).
    List(Vec<CommandGeneratorItem>),
    /// A function of the message and the arguments.
    Function(CommandGeneratorFunction),
}

/// An item of a [`CommandGenerator::List`].
#[derive(Clone)]
pub enum CommandGeneratorItem {
    /// A fixed text.
    Text(String),
    /// A function of the message and the arguments.
    Function(CommandGeneratorFunction),
}

impl CommandGenerator {
    /// A generator function from a closure returning a future.
    pub fn function<F, Fut>(f: F) -> Self
    where
        F: Fn(CommandMessage, Vec<String>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Option<CommandResponse>>> + Send + 'static,
    {
        Self::Function(generator_function(f))
    }
}

impl CommandGeneratorItem {
    /// The response of the item (a text item answers its text).
    pub(crate) fn call(&self, msg: CommandMessage, args: Vec<String>) -> GeneratorFunctionReturn {
        match self {
            Self::Text(text) => {
                let text = text.clone();
                Box::pin(async move { Ok(Some(CommandResponse::from(text))) })
            }
            Self::Function(f) => f(msg, args),
        }
    }
}

impl From<&str> for CommandGenerator {
    fn from(s: &str) -> Self {
        Self::Text(s.to_string())
    }
}

impl From<String> for CommandGenerator {
    fn from(s: String) -> Self {
        Self::Text(s)
    }
}

impl From<Vec<&str>> for CommandGenerator {
    fn from(list: Vec<&str>) -> Self {
        Self::List(
            list.into_iter()
                .map(|s| CommandGeneratorItem::Text(s.to_string()))
                .collect(),
        )
    }
}

impl From<Vec<String>> for CommandGenerator {
    fn from(list: Vec<String>) -> Self {
        Self::List(list.into_iter().map(CommandGeneratorItem::Text).collect())
    }
}

impl fmt::Debug for CommandGenerator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(t) => f.debug_tuple("Text").field(t).finish(),
            Self::List(l) => f.debug_tuple("List").field(&l.len()).finish(),
            Self::Function(_) => f.write_str("Function"),
        }
    }
}

/// A requirement: a value, or a function of the command message that gives it (Eris accepts
/// both for `permissions`, `roleIDs`, `roleNames` and `userIDs`). Eris throws `... requirement
/// is not an array` when the value is not a list; this type only holds lists.
#[derive(Clone)]
pub enum Requirement<T> {
    /// A fixed value.
    Value(T),
    /// A function that computes the value for each message.
    Function(GenericCheckFunction<T>),
}

impl<T: Clone + Send + 'static> Requirement<T> {
    /// A requirement function from a closure returning a future.
    pub fn function<F, Fut>(f: F) -> Self
    where
        F: Fn(CommandMessage) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<T>> + Send + 'static,
    {
        Self::Function(check_function(f))
    }

    /// The value for a message (the function's result, or the fixed value).
    pub(crate) async fn resolve(&self, msg: &CommandMessage) -> Result<T> {
        match self {
            Self::Value(v) => Ok(v.clone()),
            Self::Function(f) => f(msg.clone()).await,
        }
    }
}

impl<T> From<T> for Requirement<T> {
    fn from(value: T) -> Self {
        Self::Value(value)
    }
}

impl<T: fmt::Debug> fmt::Debug for Requirement<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(v) => f.debug_tuple("Value").field(v).finish(),
            Self::Function(_) => f.write_str("Function"),
        }
    }
}

impl<T: serde::Serialize> Requirement<T> {
    /// `None` for a function, which Eris's JSON form leaves out (`JSON.stringify` skips it).
    fn to_json(&self) -> Option<Value> {
        match self {
            Self::Value(v) => Some(serde_json::to_value(v).unwrap_or(Value::Null)),
            Self::Function(_) => None,
        }
    }
}

/// Who may use a command (Eris's `CommandRequirements`). Every requirement must be met.
#[derive(Clone, Default)]
pub struct CommandRequirements {
    /// A function that returns `true` when the command may run (Eris's `custom`; Eris throws
    /// `Custom requirement is not a function` for anything else, which this type cannot hold).
    pub custom: Option<GenericCheckFunction<bool>>,
    /// Permission names (`manageMessages`...) the author must have in the channel, in a guild.
    /// As in Eris, every key is required, whatever its value (Eris's `permissions`).
    pub permissions: Option<Requirement<IndexMap<String, bool>>>,
    /// Roles the author must all have, in a guild (Eris's `roleIDs`).
    pub role_ids: Option<Requirement<Vec<RoleId>>>,
    /// Role names the author must all have, in a guild (Eris's `roleNames`).
    pub role_names: Option<Requirement<Vec<String>>>,
    /// Users who may use the command; empty allows everyone (Eris's `userIDs`).
    pub user_ids: Option<Requirement<Vec<UserId>>>,
}

impl fmt::Debug for CommandRequirements {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandRequirements")
            .field("custom", &self.custom.is_some())
            .field("permissions", &self.permissions)
            .field("role_ids", &self.role_ids)
            .field("role_names", &self.role_names)
            .field("user_ids", &self.user_ids)
            .finish()
    }
}

impl CommandRequirements {
    pub(crate) fn to_json(&self) -> Value {
        let mut out = serde_json::Map::new();
        // `custom` is a function: left out, as `JSON.stringify` skips functions.
        if let Some(p) = self.permissions.as_ref().and_then(Requirement::to_json) {
            out.insert("permissions".into(), p);
        }
        if let Some(r) = self.role_ids.as_ref().and_then(Requirement::to_json) {
            out.insert("roleIDs".into(), r);
        }
        if let Some(r) = self.role_names.as_ref().and_then(Requirement::to_json) {
            out.insert("roleNames".into(), r);
        }
        if let Some(u) = self.user_ids.as_ref().and_then(Requirement::to_json) {
            out.insert("userIDs".into(), u);
        }
        Value::Object(out)
    }
}

/// Where a cooldown does not apply (Eris's `CommandCooldownExclusions`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandCooldownExclusions {
    /// Channels without cooldown (Eris's `channelIDs`).
    pub channel_ids: Vec<ChannelId>,
    /// Guilds without cooldown (Eris's `guildIDs`).
    pub guild_ids: Vec<GuildId>,
    /// Users without cooldown (Eris's `userIDs`).
    pub user_ids: Vec<UserId>,
}

impl CommandCooldownExclusions {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "channelIDs": self.channel_ids,
            "guildIDs": self.guild_ids,
            "userIDs": self.user_ids,
        })
    }
}

/// A message a command sends after a failed check (Eris's `cooldownMessage`,
/// `invalidUsageMessage` and `permissionMessage`): content, or a function of the command
/// message. An empty text counts as Eris's `false` (nothing is sent).
#[derive(Clone)]
pub enum CommandReply {
    /// Fixed content.
    Content(MessageContent),
    /// A function of the command message; `None` sends nothing.
    Function(GenericCheckFunction<Option<MessageContent>>),
}

impl CommandReply {
    /// A reply function from a closure returning a future.
    pub fn function<F, Fut>(f: F) -> Self
    where
        F: Fn(CommandMessage) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Option<MessageContent>>> + Send + 'static,
    {
        Self::Function(check_function(f))
    }

    /// The reply, `None` for a falsy one (Eris's `if (reply)`).
    pub(crate) async fn resolve(&self, msg: &CommandMessage) -> Result<Option<MessageContent>> {
        let reply = match self {
            Self::Content(c) => Some(c.clone()),
            Self::Function(f) => f(msg.clone()).await?,
        };
        Ok(reply.filter(truthy))
    }

    /// `None` for a falsy value (Eris's `options.x || false`).
    pub(crate) fn normalized(self) -> Option<Self> {
        match &self {
            Self::Content(c) if !truthy(c) => None,
            _ => Some(self),
        }
    }

    fn to_json(&self) -> Option<Value> {
        match self {
            Self::Content(c) => Some(content_json(c)),
            Self::Function(_) => None,
        }
    }
}

impl From<&str> for CommandReply {
    fn from(s: &str) -> Self {
        Self::Content(s.into())
    }
}

impl From<String> for CommandReply {
    fn from(s: String) -> Self {
        Self::Content(s.into())
    }
}

impl From<MessageContent> for CommandReply {
    fn from(c: MessageContent) -> Self {
        Self::Content(c)
    }
}

impl fmt::Debug for CommandReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Content(c) => f.debug_tuple("Content").field(c).finish(),
            Self::Function(_) => f.write_str("Function"),
        }
    }
}

/// What a command sends when it fails (Eris's `errorMessage`): content, or a function of the
/// command message and the error. An empty text sends nothing (Eris's default `""`).
#[derive(Clone)]
pub enum ErrorReply {
    /// Fixed content.
    Content(MessageContent),
    /// A function of the command message and the error.
    Function(ErrorReplyFunction),
}

impl ErrorReply {
    /// An error reply function from a closure returning a future.
    pub fn function<F, Fut>(f: F) -> Self
    where
        F: Fn(CommandMessage, Arc<Error>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Option<MessageContent>>> + Send + 'static,
    {
        Self::Function(Arc::new(move |msg, err| Box::pin(f(msg, err))))
    }

    /// `None` for a falsy value (Eris's `options.errorMessage || ""`).
    pub(crate) fn normalized(self) -> Option<Self> {
        match &self {
            Self::Content(c) if !truthy(c) => None,
            _ => Some(self),
        }
    }

    fn to_json(&self) -> Option<Value> {
        match self {
            Self::Content(c) => Some(content_json(c)),
            Self::Function(_) => None,
        }
    }
}

impl From<&str> for ErrorReply {
    fn from(s: &str) -> Self {
        Self::Content(s.into())
    }
}

impl From<String> for ErrorReply {
    fn from(s: String) -> Self {
        Self::Content(s.into())
    }
}

impl fmt::Debug for ErrorReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Content(c) => f.debug_tuple("Content").field(c).finish(),
            Self::Function(_) => f.write_str("Function"),
        }
    }
}

/// Whether content is truthy in Eris's sense: a non-empty text, or a content object.
pub(crate) fn truthy(content: &MessageContent) -> bool {
    match content {
        MessageContent::Text(t) => !t.is_empty(),
        MessageContent::Advanced(_) => true,
        MessageContent::Empty => false,
    }
}

/// What a `preCommand` or `postCheck` hook may replace (Eris's `{ msg, args }` result).
#[derive(Clone, Debug, Default)]
pub struct HookOverride {
    /// The message the command continues with.
    pub msg: Option<CommandMessage>,
    /// The arguments the command continues with.
    pub args: Option<Vec<String>>,
}

/// Functions run at different times of a command's processing (Eris's `Hooks`).
#[derive(Clone, Default)]
pub struct Hooks {
    /// After the checks, before the command runs: `(msg, args, checksPassed)` (Eris's
    /// `postCheck`).
    pub post_check: Option<PostCheckHook>,
    /// After a response was sent and the command finished: `(msg, args, sent)` (Eris's
    /// `postCommand`).
    pub post_command: Option<PostCommandHook>,
    /// After the command ran, whether it succeeded or not: `(msg, args, executionSuccess)`
    /// (Eris's `postExecution`).
    pub post_execution: Option<PostExecutionHook>,
    /// Before any check: `(msg, args)` (Eris's `preCommand`).
    pub pre_command: Option<PreCommandHook>,
}

impl Hooks {
    /// Sets the `preCommand` hook from a closure returning a future.
    pub fn pre_command<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(CommandMessage, Vec<String>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Option<HookOverride>>> + Send + 'static,
    {
        self.pre_command = Some(Arc::new(move |m, a| Box::pin(f(m, a))));
        self
    }

    /// Sets the `postCheck` hook from a closure returning a future.
    pub fn post_check<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(CommandMessage, Vec<String>, bool) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Option<HookOverride>>> + Send + 'static,
    {
        self.post_check = Some(Arc::new(move |m, a, c| Box::pin(f(m, a, c))));
        self
    }

    /// Sets the `postExecution` hook.
    pub fn post_execution(
        mut self,
        f: impl Fn(&CommandMessage, &[String], bool) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.post_execution = Some(Arc::new(f));
        self
    }

    /// Sets the `postCommand` hook.
    pub fn post_command(
        mut self,
        f: impl Fn(&CommandMessage, &[String], Option<Arc<Message>>) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.post_command = Some(Arc::new(f));
        self
    }

    pub(crate) fn to_json(&self) -> Value {
        // Every hook is a function, which `JSON.stringify` leaves out: an empty object.
        Value::Object(serde_json::Map::new())
    }
}

impl fmt::Debug for Hooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hooks")
            .field("post_check", &self.post_check.is_some())
            .field("post_command", &self.post_command.is_some())
            .field("post_execution", &self.post_execution.is_some())
            .field("pre_command", &self.pre_command.is_some())
            .finish()
    }
}

/// What a reaction button does (Eris's `type`, `"edit"` or `"cancel"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReactionButtonType {
    /// Edits the message with the button's response (any type other than `cancel` in Eris).
    #[default]
    Edit,
    /// Stops watching the message (and removes its reactions in a guild channel), then edits it
    /// with the button's response, if any.
    Cancel,
}

impl ReactionButtonType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Cancel => "cancel",
        }
    }
}

/// The response of a reaction button (Eris's `ReactionButtonsGenerator`): a string, a list of
/// strings and functions picked at random, or a function.
#[derive(Clone)]
pub enum ReactionButtonsGenerator {
    /// A fixed text.
    Text(String),
    /// One item picked at random on each press.
    List(Vec<ReactionButtonsGeneratorItem>),
    /// A function of the message, the command arguments and the user who reacted.
    Function(ReactionButtonsGeneratorFunction),
}

/// An item of a [`ReactionButtonsGenerator::List`].
#[derive(Clone)]
pub enum ReactionButtonsGeneratorItem {
    /// A fixed text.
    Text(String),
    /// A function of the message, the command arguments and the user who reacted.
    Function(ReactionButtonsGeneratorFunction),
}

impl ReactionButtonsGenerator {
    /// A button function from a closure returning a future.
    pub fn function<F, Fut>(f: F) -> Self
    where
        F: Fn(Arc<Message>, Vec<String>, UserId) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Option<MessageContent>>> + Send + 'static,
    {
        Self::Function(button_function(f))
    }
}

impl From<&str> for ReactionButtonsGenerator {
    fn from(s: &str) -> Self {
        Self::Text(s.to_string())
    }
}

impl From<String> for ReactionButtonsGenerator {
    fn from(s: String) -> Self {
        Self::Text(s)
    }
}

impl fmt::Debug for ReactionButtonsGenerator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(t) => f.debug_tuple("Text").field(t).finish(),
            Self::List(l) => f.debug_tuple("List").field(&l.len()).finish(),
            Self::Function(_) => f.write_str("Function"),
        }
    }
}

/// A reaction button as given in the options (Eris's `CommandReactionButtonsOptions`).
#[derive(Clone)]
pub struct CommandReactionButtonsOptions {
    /// The emoji: the character of a unicode emoji, or `name:id` for a custom emoji.
    pub emoji: String,
    /// What the button does (Eris's `type`).
    pub kind: ReactionButtonType,
    /// What the message becomes when the button is pressed; only a cancel button may have none.
    pub response: Option<ReactionButtonsGenerator>,
    /// A function that may ignore a reaction.
    pub filter: Option<ReactionButtonsFilterFunction>,
}

impl CommandReactionButtonsOptions {
    /// An edit button with a response.
    pub fn edit(emoji: impl Into<String>, response: impl Into<ReactionButtonsGenerator>) -> Self {
        Self {
            emoji: emoji.into(),
            kind: ReactionButtonType::Edit,
            response: Some(response.into()),
            filter: None,
        }
    }

    /// A cancel button without response.
    pub fn cancel(emoji: impl Into<String>) -> Self {
        Self {
            emoji: emoji.into(),
            kind: ReactionButtonType::Cancel,
            response: None,
            filter: None,
        }
    }

    pub(crate) fn to_json(&self) -> serde_json::Map<String, Value> {
        let mut out = serde_json::Map::new();
        out.insert("emoji".into(), Value::String(self.emoji.clone()));
        out.insert("type".into(), Value::String(self.kind.as_str().into()));
        // A function response or filter is left out, as `JSON.stringify` skips functions.
        if let Some(r) = self
            .response
            .as_ref()
            .filter(|r| !matches!(r, ReactionButtonsGenerator::Function(_)))
        {
            out.insert(
                "response".into(),
                match r {
                    ReactionButtonsGenerator::Text(t) => Value::String(t.clone()),
                    ReactionButtonsGenerator::List(l) => Value::Array(
                        l.iter()
                            .map(|i| match i {
                                ReactionButtonsGeneratorItem::Text(t) => Value::String(t.clone()),
                                // A function in an array becomes null in `JSON.stringify`.
                                ReactionButtonsGeneratorItem::Function(_) => Value::Null,
                            })
                            .collect(),
                    ),
                    ReactionButtonsGenerator::Function(_) => Value::Null,
                },
            );
        }
        out
    }
}

impl fmt::Debug for CommandReactionButtonsOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandReactionButtonsOptions")
            .field("emoji", &self.emoji)
            .field("kind", &self.kind)
            .field("response", &self.response)
            .field("filter", &self.filter.is_some())
            .finish()
    }
}

/// Options of a command (Eris's `CommandOptions`). Every field is optional: `None` is Eris's
/// `undefined`, which lets the client's `default_command_options` (or the parent's
/// `default_subcommand_options`) fill it.
#[derive(Clone, Debug, Default)]
pub struct CommandOptions {
    /// Other labels of the command.
    pub aliases: Option<Vec<String>>,
    /// Whether the command needs arguments (default `false`).
    pub args_required: Option<bool>,
    /// Whether the label and aliases ignore case (default `false`).
    pub case_insensitive: Option<bool>,
    /// Milliseconds between two uses by a user (default 0, no cooldown).
    pub cooldown: Option<u64>,
    /// Where the cooldown does not apply.
    pub cooldown_exclusions: Option<CommandCooldownExclusions>,
    /// What is sent when the command is used during its cooldown.
    pub cooldown_message: Option<CommandReply>,
    /// How many times the cooldown message is sent during one cooldown; 0 always sends it
    /// (default 0).
    pub cooldown_returns: Option<u64>,
    /// Default options of the subcommands.
    pub default_subcommand_options: Option<Box<CommandOptions>>,
    /// Whether the message that invoked the command is deleted (default `false`).
    pub delete_command: Option<bool>,
    /// A short description, for the help command (default `No description`).
    pub description: Option<String>,
    /// Whether the command only works in direct messages (default `false`).
    pub dm_only: Option<bool>,
    /// What is sent when the command fails.
    pub error_message: Option<ErrorReply>,
    /// A long description, for the help command (default `No full description`).
    pub full_description: Option<String>,
    /// Whether the command only works in guilds (default `false`).
    pub guild_only: Option<bool>,
    /// Whether the help command leaves the command out of its list (default `false`).
    pub hidden: Option<bool>,
    /// Functions run while the command is processed.
    pub hooks: Option<Hooks>,
    /// What is sent when arguments are required and missing; `%prefix%` and `%label%` in its
    /// content are replaced.
    pub invalid_usage_message: Option<CommandReply>,
    /// What is sent when the author does not meet the requirements.
    pub permission_message: Option<CommandReply>,
    /// Reaction buttons added to the response.
    pub reaction_buttons: Option<Vec<CommandReactionButtonsOptions>>,
    /// Milliseconds before the reaction buttons stop working (default 60000).
    pub reaction_button_timeout: Option<u64>,
    /// Who may use the command.
    pub requirements: Option<CommandRequirements>,
    /// Whether each use during the cooldown starts it again (default `false`).
    pub restart_cooldown: Option<bool>,
    /// How to use the command, for the help command (default empty).
    pub usage: Option<String>,
}

/// Calls `$m!(field)` for every field of [`CommandOptions`] but `default_subcommand_options`.
macro_rules! each_option {
    ($m:ident) => {
        $m!(aliases);
        $m!(args_required);
        $m!(case_insensitive);
        $m!(cooldown);
        $m!(cooldown_exclusions);
        $m!(cooldown_message);
        $m!(cooldown_returns);
        $m!(delete_command);
        $m!(description);
        $m!(dm_only);
        $m!(error_message);
        $m!(full_description);
        $m!(guild_only);
        $m!(hidden);
        $m!(hooks);
        $m!(invalid_usage_message);
        $m!(permission_message);
        $m!(reaction_buttons);
        $m!(reaction_button_timeout);
        $m!(requirements);
        $m!(restart_cooldown);
        $m!(usage);
    };
}

impl CommandOptions {
    /// Fills the options left unset from defaults, as Eris's `registerCommand` and
    /// `registerSubcommand` do: each default whose key is unset in these options is copied into
    /// them and into their `default_subcommand_options` (replacing what the caller put there for
    /// that key).
    pub(crate) fn apply_defaults(&mut self, defaults: &CommandOptions) {
        let mut sub = self.default_subcommand_options.take().unwrap_or_default();
        macro_rules! fill {
            ($f:ident) => {
                if self.$f.is_none() && defaults.$f.is_some() {
                    self.$f = defaults.$f.clone();
                    sub.$f = defaults.$f.clone();
                }
            };
        }
        each_option!(fill);
        self.default_subcommand_options = Some(sub);
    }

    /// Eris's JSON form of the options object (functions appear as `true`).
    pub(crate) fn to_json(&self) -> Value {
        let mut out = serde_json::Map::new();
        let mut put = |key: &str, value: Option<Value>| {
            if let Some(v) = value {
                out.insert(key.to_string(), v);
            }
        };
        put("aliases", self.aliases.as_ref().map(|a| json!(a)));
        put("argsRequired", self.args_required.map(Value::Bool));
        put("caseInsensitive", self.case_insensitive.map(Value::Bool));
        put("cooldown", self.cooldown.map(Value::from));
        put(
            "cooldownExclusions",
            self.cooldown_exclusions
                .as_ref()
                .map(CommandCooldownExclusions::to_json),
        );
        put(
            "cooldownMessage",
            self.cooldown_message.as_ref().and_then(CommandReply::to_json),
        );
        put("cooldownReturns", self.cooldown_returns.map(Value::from));
        put(
            "defaultSubcommandOptions",
            self.default_subcommand_options.as_ref().map(|o| o.to_json()),
        );
        put("deleteCommand", self.delete_command.map(Value::Bool));
        put("description", self.description.clone().map(Value::String));
        put("dmOnly", self.dm_only.map(Value::Bool));
        put(
            "errorMessage",
            self.error_message.as_ref().and_then(ErrorReply::to_json),
        );
        put("fullDescription", self.full_description.clone().map(Value::String));
        put("guildOnly", self.guild_only.map(Value::Bool));
        put("hidden", self.hidden.map(Value::Bool));
        put("hooks", self.hooks.as_ref().map(Hooks::to_json));
        put(
            "invalidUsageMessage",
            self.invalid_usage_message.as_ref().and_then(CommandReply::to_json),
        );
        put(
            "permissionMessage",
            self.permission_message.as_ref().and_then(CommandReply::to_json),
        );
        put(
            "reactionButtons",
            self.reaction_buttons
                .as_ref()
                .map(|b| Value::Array(b.iter().map(|b| Value::Object(b.to_json())).collect())),
        );
        put("reactionButtonTimeout", self.reaction_button_timeout.map(Value::from));
        put(
            "requirements",
            self.requirements.as_ref().map(CommandRequirements::to_json),
        );
        put("restartCooldown", self.restart_cooldown.map(Value::Bool));
        put("usage", self.usage.clone().map(Value::String));
        Value::Object(out)
    }
}

/// The JSON of a reply option: Eris's default when unset, `None` (left out) for a function.
pub(crate) fn reply_json(reply: Option<&CommandReply>) -> Option<Value> {
    reply.map_or(Some(Value::Bool(false)), CommandReply::to_json)
}

/// The JSON of an error reply: Eris's default when unset, `None` (left out) for a function.
pub(crate) fn error_reply_json(reply: Option<&ErrorReply>) -> Option<Value> {
    reply.map_or(Some(Value::String(String::new())), ErrorReply::to_json)
}

/// The prefix of the commands: one, or several (Eris's `string | string[]`). `@mention` in a
/// prefix is replaced by the bot's mention once the bot user is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prefix {
    /// One prefix.
    One(String),
    /// Several prefixes; the first one a message starts with is used.
    Many(Vec<String>),
}

impl Default for Prefix {
    fn default() -> Self {
        Prefix::One("@mention ".to_string())
    }
}

impl From<&str> for Prefix {
    fn from(s: &str) -> Self {
        Prefix::One(s.to_string())
    }
}

impl From<String> for Prefix {
    fn from(s: String) -> Self {
        Prefix::One(s)
    }
}

impl From<Vec<&str>> for Prefix {
    fn from(list: Vec<&str>) -> Self {
        Prefix::Many(list.into_iter().map(str::to_string).collect())
    }
}

impl From<Vec<String>> for Prefix {
    fn from(list: Vec<String>) -> Self {
        Prefix::Many(list)
    }
}

impl Prefix {
    /// Replaces `@mention` by a mention in every prefix.
    pub(crate) fn replace_mention(&mut self, mention: &str) {
        match self {
            Prefix::One(p) => *p = p.replace("@mention", mention),
            Prefix::Many(list) => {
                for p in list {
                    *p = p.replace("@mention", mention);
                }
            }
        }
    }

    pub(crate) fn to_json(&self) -> Value {
        match self {
            Prefix::One(p) => Value::String(p.clone()),
            Prefix::Many(list) => json!(list),
        }
    }
}

/// The function that splits the text after the prefix into arguments (Eris's `argsSplitter`).
/// The default splits on runs of whitespace, as JavaScript's `str.split(/\s+/g)`.
#[derive(Clone)]
pub struct ArgsSplitter(pub ArgsSplitterFunction);

impl ArgsSplitter {
    /// Splits a text.
    pub fn split(&self, text: &str) -> Vec<String> {
        (self.0)(text)
    }
}

impl Default for ArgsSplitter {
    fn default() -> Self {
        Self(Arc::new(super::split_whitespace))
    }
}

impl fmt::Debug for ArgsSplitter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ArgsSplitter")
    }
}

/// Options of a [`CommandClient`](super::CommandClient) (Eris's `CommandClientOptions`), with
/// Eris's defaults.
#[derive(Clone, Debug)]
pub struct CommandClientOptions {
    /// Splits the text after the prefix into arguments (default: on runs of whitespace).
    pub args_splitter: ArgsSplitter,
    /// Options every command gets unless it sets them (default none).
    pub default_command_options: CommandOptions,
    /// Whether the `help` command is registered (default `true`).
    pub default_help_command: bool,
    /// The description of the bot in the help command (default `An Eris-based Discord bot`).
    pub description: String,
    /// Whether messages of bots are ignored (default `true`).
    pub ignore_bots: bool,
    /// Whether the bot's own messages are ignored (default `true`).
    pub ignore_self: bool,
    /// The name of the bot in the help command (default `**<bot username>**`, set once the bot
    /// user is known).
    pub name: Option<String>,
    /// The owner shown by the help command; empty shows no owner (default `an unknown user`).
    pub owner: String,
    /// The prefix or prefixes of the commands (default `@mention `).
    pub prefix: Prefix,
}

impl Default for CommandClientOptions {
    fn default() -> Self {
        Self {
            args_splitter: ArgsSplitter::default(),
            default_command_options: CommandOptions::default(),
            default_help_command: true,
            description: "An Eris-based Discord bot".to_string(),
            ignore_bots: true,
            ignore_self: true,
            name: None,
            owner: "an unknown user".to_string(),
            prefix: Prefix::default(),
        }
    }
}

impl CommandClientOptions {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "argsSplitter": true,
            "defaultHelpCommand": self.default_help_command,
            "description": self.description,
            "ignoreBots": self.ignore_bots,
            "ignoreSelf": self.ignore_self,
            "name": self.name,
            "owner": self.owner,
            "prefix": self.prefix.to_json(),
            "defaultCommandOptions": self.default_command_options.to_json(),
        })
    }
}
