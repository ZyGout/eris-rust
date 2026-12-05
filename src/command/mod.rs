//! The prefix command framework (Eris's `CommandClient` and `Command`), behind the `command`
//! cargo feature.
//!
//! A [`CommandClient`] is a [`Client`](crate::Client) (it dereferences to one) that reads the
//! messages it receives: a message that starts with one of its prefixes runs the command named by
//! its first word, with the other words as arguments. Commands answer with a text, a random text
//! of a list, or an async function; they can have subcommands, aliases, requirements, a cooldown,
//! hooks and reaction buttons, and a `help` command lists them.
//!
//! ```no_run
//! use eris_rust::ClientOptions;
//! use eris_rust::command::{CommandClient, CommandClientOptions, CommandGenerator, CommandOptions};
//!
//! # async fn run() -> eris_rust::Result<()> {
//! let bot = CommandClient::new(
//!     "Bot TOKEN",
//!     ClientOptions::default(),
//!     CommandClientOptions { prefix: "!".into(), ..Default::default() },
//! )?;
//! bot.register_command("ping", "Pong!".into(), CommandOptions::default())?;
//! bot.register_command(
//!     "echo",
//!     CommandGenerator::function(|_msg, args| async move { Ok(Some(args.join(" ").into())) }),
//!     CommandOptions { args_required: Some(true), ..Default::default() },
//! )?;
//! bot.connect().await?;
//! # Ok(())
//! # }
//! ```
//!
//! Differences with Eris that come from Rust: the options are typed, so the checks Eris makes on
//! their JavaScript types (`Invalid command response generator`, `... requirement is not an
//! array`, `Unsupported prefix format`) cannot fail; the `prefix` and `command` Eris sets on the
//! message object are carried by a [`CommandMessage`] next to the message, and the other
//! subscribers of the client's events get them with [`CommandClient::command_of`] (to skip
//! commands, as Eris bots test `msg.command`); the options of a [`Command`] are fixed once it is
//! built (re-register it to change them), while the client's own options change with
//! [`CommandClient::edit_command_options`]; and the functions are `Send + Sync` closures
//! returning futures.

#[allow(clippy::module_inception)]
pub mod command;
pub mod command_client;
pub mod options;

use std::fmt;
use std::future::Future;
use std::ops::Deref;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;

use crate::client::rest::{AdvancedMessageContent, MessageContent};
use crate::structures::message::Message;

pub use command::{Command, CommandReactionButtons};
pub use command_client::{ActiveMessage, CommandClient};
pub use options::{
    ArgsSplitter, CommandClientOptions, CommandCooldownExclusions, CommandGenerator, CommandGeneratorFunction,
    CommandGeneratorItem, CommandOptions, CommandReactionButtonsOptions, CommandReply, CommandRequirements, ErrorReply,
    GeneratorFunctionReturn, GenericCheckFunction, HookOverride, Hooks, Prefix, ReactionButtonType,
    ReactionButtonsFilterFunction, ReactionButtonsGenerator, ReactionButtonsGeneratorFunction,
    ReactionButtonsGeneratorItem, Requirement,
};

/// A boxed future, as the functions of the framework return.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// What a command answers (Eris's generator results): content to send to the channel, or a
/// message the command already sent itself (Eris checks `instanceof Message` and sends nothing
/// then).
#[derive(Clone, Debug)]
pub enum CommandResponse {
    /// Content sent to the channel of the command.
    Content(MessageContent),
    /// A message already sent; it gets the reaction buttons.
    Message(Arc<Message>),
}

impl From<&str> for CommandResponse {
    fn from(s: &str) -> Self {
        Self::Content(s.into())
    }
}

impl From<String> for CommandResponse {
    fn from(s: String) -> Self {
        Self::Content(s.into())
    }
}

impl From<MessageContent> for CommandResponse {
    fn from(c: MessageContent) -> Self {
        Self::Content(c)
    }
}

impl From<AdvancedMessageContent> for CommandResponse {
    fn from(c: AdvancedMessageContent) -> Self {
        Self::Content(c.into())
    }
}

impl From<Message> for CommandResponse {
    fn from(m: Message) -> Self {
        Self::Message(Arc::new(m))
    }
}

impl From<Arc<Message>> for CommandResponse {
    fn from(m: Arc<Message>) -> Self {
        Self::Message(m)
    }
}

/// The message a command runs for, with what Eris sets on it: the prefix it starts with
/// (Eris's `msg.prefix`) and the command being processed (Eris's `msg.command`, replaced by a
/// subcommand when one is found).
///
/// It dereferences to the [`Message`]. Clones share the command, as Eris's properties belong to
/// one message object: a hook that returns a clone with another `message` keeps it.
#[derive(Clone)]
pub struct CommandMessage {
    /// The message.
    pub message: Arc<Message>,
    /// The prefix the message starts with (Eris's `msg.prefix`).
    pub prefix: String,
    command: Arc<Mutex<Option<Command>>>,
}

impl CommandMessage {
    /// A message with its prefix, without command yet.
    pub fn new(message: Arc<Message>, prefix: impl Into<String>) -> Self {
        Self {
            message,
            prefix: prefix.into(),
            command: Arc::new(Mutex::new(None)),
        }
    }

    /// The command being processed (Eris's `msg.command`; `None` for Eris's `false`).
    pub fn command(&self) -> Option<Command> {
        self.command.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Sets the command being processed, for this message and its clones.
    pub fn set_command(&self, command: Option<Command>) {
        *self.command.lock().unwrap_or_else(PoisonError::into_inner) = command;
    }
}

impl Deref for CommandMessage {
    type Target = Message;

    fn deref(&self) -> &Message {
        &self.message
    }
}

impl fmt::Debug for CommandMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandMessage")
            .field("message", &self.message.id)
            .field("prefix", &self.prefix)
            .field("command", &self.command().map(|c| c.label().to_string()))
            .finish()
    }
}

/// Whether a character is whitespace for JavaScript's `\s` and `trim` (Unicode spaces, line
/// terminators and the byte order mark).
pub(crate) fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{000B}' | '\u{000C}' | '\r' | ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// JavaScript's `str.trim()`.
pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// JavaScript's `text.replace(/pattern/g, replacement)` for a pattern without special characters:
/// in the replacement, `$$` is `$`, `$&` the match, `` $` `` the text before it and `$'` the text
/// after it; any other `$` stays as is.
pub(crate) fn js_replace_all(text: &str, pattern: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (at, matched) in text.match_indices(pattern) {
        out.push_str(&text[last..at]);
        let after = &text[at + matched.len()..];
        let mut chars = replacement.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '$' {
                out.push(c);
                continue;
            }
            match chars.peek() {
                Some('$') => out.push('$'),
                Some('&') => out.push_str(matched),
                Some('`') => out.push_str(&text[..at]),
                Some('\'') => out.push_str(after),
                _ => {
                    out.push('$');
                    continue;
                }
            }
            chars.next();
        }
        last = at + matched.len();
    }
    out.push_str(&text[last..]);
    out
}

/// JavaScript's `str.split(/\s+/g)`: pieces between runs of whitespace, with the empty pieces
/// before a leading run and after a trailing one (`""` gives `[""]`).
pub(crate) fn split_whitespace(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_space = false;
    for c in s.chars() {
        if is_js_space(c) {
            if !in_space {
                out.push(std::mem::take(&mut current));
                in_space = true;
            }
        } else {
            in_space = false;
            current.push(c);
        }
    }
    out.push(current);
    out
}

/// The JSON form of message content: the text, or the content object with Discord's keys.
pub(crate) fn content_json(content: &MessageContent) -> Value {
    match content {
        MessageContent::Text(t) => Value::String(t.clone()),
        MessageContent::Advanced(c) => c.to_json(),
        MessageContent::Empty => Value::Null,
    }
}

#[cfg(test)]
mod tests;

/// The order in which JavaScript lists the keys of a plain object: integer keys (`"1"`, `"10"`)
/// first, in ascending order, then the other keys in insertion order. Eris keeps commands and
/// subcommands in plain objects, and the help command and `toJSON` list them in that order.
pub(crate) fn js_key_order(a: &str, b: &str) -> std::cmp::Ordering {
    let index = |k: &str| k.parse::<u32>().ok().filter(|n| *n != u32::MAX && n.to_string() == k);
    match (index(a), index(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}
