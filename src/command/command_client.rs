//! `CommandClient`: a client that runs prefix commands (Eris's `CommandClient`).

use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use indexmap::IndexMap;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::task::AbortHandle;

use super::command::{Command, guild_channel};
use super::options::{
    CommandClientOptions, CommandGenerator, CommandOptions, CommandReply, ErrorReply, Prefix, truthy,
};
use super::{CommandMessage, CommandResponse, js_trim};
use crate::client::{Client, ClientOptions};
use crate::error::{Error, Result};
use crate::events::{Event, PossiblyUncached, PossiblyUncachedMessage};
use crate::id::{ChannelId, GuildId, MessageId, UserId};
use crate::structures::message::Message;
use crate::structures::user::User;
use crate::types::message::PartialEmoji;
use crate::util::collection::ToJson;
use crate::util::latency::now_ms;

/// A response watched for its reaction buttons (Eris's `ActiveMessages` entry).
#[derive(Clone, Debug)]
pub struct ActiveMessage {
    /// The arguments of the command.
    pub args: Vec<String>,
    /// The command that answered.
    pub command: Command,
    /// The response, replaced by the edited message after each button press.
    pub message: Arc<Message>,
    /// The timer that stops watching the response after the command's
    /// `reaction_button_timeout`.
    pub timeout: AbortHandle,
}

struct CommandClientState {
    command_options: CommandClientOptions,
    guild_prefixes: IndexMap<GuildId, Prefix>,
    commands: IndexMap<String, Command>,
    command_aliases: IndexMap<String, String>,
    active_messages: IndexMap<MessageId, ActiveMessage>,
    pre_ready: bool,
}

struct CommandClientInner {
    client: Client,
    state: Mutex<CommandClientState>,
    /// The client's events, until the listener takes them.
    events: Mutex<Option<UnboundedReceiver<Arc<Event>>>>,
    /// Held while `edit_command_options` runs: edits on copies would otherwise lose each other.
    editing: Mutex<()>,
}

/// Runs a listener as JavaScript runs an async listener: at once up to its first wait, the rest
/// in a task. Events are so taken in order, as on Eris's one thread: a command's cooldown is
/// taken (and its reply started) before the next message is looked at.
fn start(listener: impl std::future::Future<Output = ()> + Send + 'static) {
    let mut listener = Box::pin(listener);
    // The task polls it again at once (spawning schedules it): no wake-up is lost.
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    // A listener that panics ends there, as a panicking task would: the client goes on handling
    // the next events.
    let polled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener.as_mut().poll(&mut cx)));
    if matches!(polled, Ok(std::task::Poll::Pending)) {
        tokio::spawn(listener);
    }
}

/// What the first `shardPreReady` completes in the options: the bot's name, when none was given,
/// and `@mention` in the prefix.
fn complete_options(options: &mut CommandClientOptions, user: &crate::structures::extended_user::ExtendedUser) {
    if options.name.as_deref().is_none_or(str::is_empty) {
        options.name = Some(format!("**{}**", user.username));
    }
    options.prefix.replace_mention(&user.mention());
}

/// A client with the prefix command framework (Eris's `CommandClient`). It dereferences to its
/// [`Client`]; cloning it is cheap, and clones share the same commands.
///
/// It listens to the client's events as Eris's listeners do: `messageCreate` runs commands,
/// `messageReactionAdd` and `messageReactionRemove` run reaction buttons, and the first
/// `shardPreReady` completes the bot name and the `@mention` prefixes. Listening starts when the
/// command client is built inside a Tokio runtime, or else at [`CommandClient::connect`].
#[derive(Clone)]
pub struct CommandClient {
    inner: Arc<CommandClientInner>,
}

impl Deref for CommandClient {
    type Target = Client;

    fn deref(&self) -> &Client {
        &self.inner.client
    }
}

impl CommandClient {
    /// A command client (Eris's constructor): a [`Client`] for the token and options, the command
    /// options, and the `help` command unless `default_help_command` is `false`.
    pub fn new(
        token: impl Into<String>,
        options: ClientOptions,
        command_options: CommandClientOptions,
    ) -> Result<Self> {
        Self::from_client(Client::new(token, options)?, command_options)
    }

    /// A command client around a client already built, otherwise as [`CommandClient::new`]. It
    /// fails, as Eris's constructor throws, when the default command options hold a reaction
    /// button the `help` command cannot be built with.
    ///
    /// Built inside a Tokio runtime, it listens to the client's events at once. Built outside
    /// one, it listens only from [`CommandClient::connect`]: connect through it, as a client
    /// connected otherwise would leave the commands unanswered while its events pile up.
    pub fn from_client(client: Client, command_options: CommandClientOptions) -> Result<Self> {
        let events = client.subscribe();
        let help = command_options.default_help_command;
        let this = Self {
            inner: Arc::new(CommandClientInner {
                client,
                state: Mutex::new(CommandClientState {
                    command_options,
                    guild_prefixes: IndexMap::new(),
                    commands: IndexMap::new(),
                    command_aliases: IndexMap::new(),
                    active_messages: IndexMap::new(),
                    pre_ready: false,
                }),
                events: Mutex::new(Some(events)),
                editing: Mutex::new(()),
            }),
        };
        let default_invalid_usage = if help {
            this.register_help_command()?;
            "Invalid usage. Do `%prefix%help %label%` to view proper usage."
        } else {
            "Invalid usage."
        };
        {
            let mut state = this.state();
            let defaults = &mut state.command_options.default_command_options;
            let set = match &defaults.invalid_usage_message {
                Some(CommandReply::Content(c)) => truthy(c),
                Some(CommandReply::Function(_)) => true,
                None => false,
            };
            if !set {
                defaults.invalid_usage_message = Some(CommandReply::from(default_invalid_usage));
            }
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            this.listen();
        }
        // Built on a client whose shard already processed READY (Eris's command client is the
        // client, so it never misses it): that shardPreReady came before this listened.
        if this.inner.client.shards().some(|s| s.pre_ready()) {
            this.on_shard_pre_ready();
        }
        Ok(this)
    }

    fn state(&self) -> MutexGuard<'_, CommandClientState> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The client.
    pub fn client(&self) -> &Client {
        &self.inner.client
    }

    /// Connects the client (see [`Client::connect`]), and starts listening to its events if it
    /// was not started yet.
    pub async fn connect(&self) -> Result<()> {
        self.listen();
        self.inner.client.connect().await
    }

    /// Starts the task that handles the client's events (once).
    fn listen(&self) {
        let Some(mut events) = self.inner.events.lock().unwrap_or_else(PoisonError::into_inner).take() else {
            return;
        };
        let weak = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                let Some(inner) = weak.upgrade() else {
                    break;
                };
                CommandClient { inner }.handle_event(&event);
            }
        });
    }

    /// Eris's listeners.
    fn handle_event(&self, event: &Event) {
        match event {
            Event::ShardPreReady { .. } => self.on_shard_pre_ready(),
            Event::MessageCreate { message } => {
                let this = self.clone();
                let message = Arc::clone(message);
                start(async move { this.on_message_create(message).await });
            }
            Event::MessageReactionAdd {
                message,
                emoji,
                reactor,
                ..
            } => {
                let reactor = match reactor {
                    PossiblyUncached::Cached(member) => member.id,
                    PossiblyUncached::Uncached { id } => *id,
                };
                self.spawn_reaction(message.clone(), emoji.clone(), reactor);
            }
            Event::MessageReactionRemove {
                message,
                emoji,
                user_id,
                ..
            } => self.spawn_reaction(message.clone(), emoji.clone(), *user_id),
            _ => {}
        }
    }

    fn spawn_reaction(&self, message: PossiblyUncachedMessage, emoji: PartialEmoji, reactor: UserId) {
        let this = self.clone();
        start(async move { this.on_message_reaction_event(message, emoji, reactor).await });
    }

    /// The first `shardPreReady`: marks the client pre-ready, names the bot `**<username>**`
    /// when no name was given, and replaces `@mention` by the bot's mention in the prefixes and
    /// the guild prefixes.
    fn on_shard_pre_ready(&self) {
        let Some(user) = self.inner.client.user() else {
            return;
        };
        let mut state = self.state();
        if state.pre_ready {
            return;
        }
        state.pre_ready = true;
        complete_options(&mut state.command_options, &user);
        let mention = user.mention();
        for prefix in state.guild_prefixes.values_mut() {
            prefix.replace_mention(&mention);
        }
    }

    /// The command options (Eris's `commandOptions`).
    pub fn command_options(&self) -> CommandClientOptions {
        self.state().command_options.clone()
    }

    /// The prefixes of guilds (Eris's `guildPrefixes`).
    pub fn guild_prefixes(&self) -> IndexMap<GuildId, Prefix> {
        self.state().guild_prefixes.clone()
    }

    /// The commands, by label (Eris's `commands`).
    pub fn commands(&self) -> IndexMap<String, Command> {
        self.state().commands.clone()
    }

    /// The command aliases, mapped to their command label (Eris's `commandAliases`).
    pub fn command_aliases(&self) -> IndexMap<String, String> {
        self.state().command_aliases.clone()
    }

    /// The responses watched for their reaction buttons (Eris's `activeMessages`).
    pub fn active_messages(&self) -> IndexMap<MessageId, ActiveMessage> {
        self.state().active_messages.clone()
    }

    /// Whether a shard processed READY (Eris's `preReady`).
    pub fn pre_ready(&self) -> bool {
        self.state().pre_ready
    }

    /// The prefix a message starts with (Eris's `checkPrefix`): the prefix of the message's guild
    /// replaces the global one, even when the channel is not cached (Eris needs it cached); `<@!`
    /// mentions compare as `<@`; with several prefixes, the first that matches. An empty prefix
    /// matches every message, but the client never runs a command for it (Eris treats it as
    /// false).
    pub fn check_prefix(&self, msg: &Message) -> Option<String> {
        let guild = msg.guild_id;
        let prefixes = {
            let state = self.state();
            guild
                .and_then(|g| state.guild_prefixes.get(&g))
                .unwrap_or(&state.command_options.prefix)
                .clone()
        };
        let content = msg.content.replace("<@!", "<@");
        match prefixes {
            Prefix::One(prefix) => content.starts_with(&prefix).then_some(prefix),
            Prefix::Many(list) => list.into_iter().find(|p| content.starts_with(p.as_str())),
        }
    }

    /// What Eris's message handler sets on the message for the other `messageCreate` listeners,
    /// `msg.prefix` and `msg.command`: the prefix and the command of a message this client runs
    /// as a command (`None` otherwise, Eris's `msg.command = false`). The other subscribers of
    /// the client's events use it to skip commands, as Eris bots test `msg.command`.
    pub fn command_of(&self, msg: &Message) -> Option<(String, Command)> {
        let author = msg.author.clone()?;
        self.resolve_message(msg, &author)
            .map(|(prefix, _, command)| (prefix, command))
    }

    /// The prefix, the arguments and the command of a message, once the bot and bot authors are
    /// filtered as the options say.
    fn resolve_message(&self, msg: &Message, author: &User) -> Option<(String, Vec<String>, Command)> {
        let (ignore_self, ignore_bots, splitter) = {
            let state = self.state();
            (
                state.command_options.ignore_self,
                state.command_options.ignore_bots,
                state.command_options.args_splitter.clone(),
            )
        };
        if (ignore_self && Some(author.id) == self.inner.client.user_id()) || (ignore_bots && author.bot) {
            return None;
        }
        let prefix = self.check_prefix(msg).filter(|p| !p.is_empty())?;
        let content = msg.content.replace("<@!", "<@");
        let mut args = splitter.split(js_trim(&content[prefix.len()..]));
        if args.is_empty() {
            return None;
        }
        let label = args.remove(0);
        let command = self.resolve_command(&label)?;
        Some((prefix, args, command))
    }

    /// Runs the command a message invokes (Eris's `onMessageCreate`), once the client is ready:
    /// a message without author is reported as `warn`; the bot's own messages and other bots'
    /// are ignored by default; the text after the prefix is split into arguments, the first
    /// being the label. The response is sent unless it is a message already, gets the reaction
    /// buttons, and the `postCommand` hook runs. A failure emits `error`, runs `postExecution`
    /// with `false`, sends the error message and runs `postCommand`.
    pub async fn on_message_create(&self, msg: Arc<Message>) {
        let client = self.inner.client.clone();
        if !client.ready() {
            return;
        }
        let Some(author) = msg.author.clone() else {
            client.warn(format!(
                "Message {} has author=undefined | Channel {}, timestamp {}",
                msg.id,
                msg.channel_id,
                now_ms()
            ));
            return;
        };
        let Some((prefix, args, command)) = self.resolve_message(&msg, &author) else {
            return;
        };
        let msg = CommandMessage::new(msg, prefix);
        msg.set_command(Some(command));
        if let Err(error) = self.run_command(&msg, &args).await {
            let error = Arc::new(error);
            client.emit(Event::Error {
                error: Arc::clone(&error),
                shard_id: None,
            });
            // Eris's catch reads `msg.command` again: a command cleared by user code throws there.
            let Some(command) = msg.command() else { return };
            if let Some(hook) = &command.hooks().post_execution
                && let Err(e) = hook(&msg, &args, false)
            {
                self.report(e);
            }
            let mut new_msg = None;
            if let Some(reply) = command.error_message() {
                let sent = async {
                    let content = match reply {
                        ErrorReply::Function(f) => f(msg.clone(), Arc::clone(&error)).await?,
                        ErrorReply::Content(c) => Some(c.clone()),
                    };
                    match content {
                        Some(content) => Ok::<_, Error>(Some(Arc::new(
                            client.create_message(msg.channel_id, content, None).await?,
                        ))),
                        None => Ok(None),
                    }
                }
                .await;
                match sent {
                    Ok(sent) => new_msg = sent,
                    Err(e) => self.report(e),
                }
            }
            if let Some(hook) = &command.hooks().post_command
                && let Err(e) = hook(&msg, &args, new_msg)
            {
                self.report(e);
            }
        }
    }

    /// The part of Eris's `onMessageCreate` inside its `try`.
    async fn run_command(&self, msg: &CommandMessage, args: &[String]) -> Result<()> {
        // User code may clear `msg.command` (a hook): Eris then throws a TypeError, which its
        // catch reports.
        let cleared =
            || Error::Invalid("Cannot read properties of undefined (the message's command was cleared)".into());
        let command = msg.command().ok_or_else(cleared)?;
        let response = command.process(args.to_vec(), msg.clone()).await?;
        let mut sent = None;
        if let Some(response) = response {
            let message = match response {
                CommandResponse::Message(m) => m,
                CommandResponse::Content(content) => {
                    Arc::new(self.inner.client.create_message(msg.channel_id, content, None).await?)
                }
            };
            let command = msg.command().ok_or_else(cleared)?;
            if let Some(buttons) = command.reaction_buttons() {
                let emojis: Vec<String> = buttons.iter().map(|b| b.emoji.clone()).collect();
                let reacted = Arc::clone(&message);
                let client = self.inner.client.clone();
                tokio::spawn(async move {
                    for emoji in emojis {
                        if let Err(error) = reacted.add_reaction(&emoji).await {
                            client.emit(Event::Error {
                                error: Arc::new(error),
                                shard_id: None,
                            });
                        }
                    }
                });
                self.watch(Arc::clone(&message), args.to_vec(), command);
            }
            sent = Some(message);
        }
        let command = msg.command().ok_or_else(cleared)?;
        if let Some(hook) = &command.hooks().post_command {
            hook(msg, args, sent)?;
        }
        Ok(())
    }

    /// Watches a response for its reaction buttons until the command's timeout.
    fn watch(&self, message: Arc<Message>, args: Vec<String>, command: Command) {
        let weak = Arc::downgrade(&self.inner);
        let (id, channel) = (message.id, message.channel_id);
        let deadline = tokio::time::Instant::now() + Duration::from_millis(command.reaction_button_timeout());
        let timeout = tokio::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            if let Some(inner) = weak.upgrade() {
                CommandClient { inner }.unwatch_message(id, Some(channel));
            }
        })
        .abort_handle();
        let previous = self.state().active_messages.insert(
            id,
            ActiveMessage {
                args,
                command,
                message,
                timeout,
            },
        );
        if let Some(previous) = previous {
            previous.timeout.abort();
        }
    }

    /// Emits an error the framework cannot pass on (Eris leaves it unhandled).
    fn report(&self, error: Error) {
        self.inner.client.emit(Event::Error {
            error: Arc::new(error),
            shard_id: None,
        });
    }

    /// Runs the reaction button a reaction triggers (Eris's `onMessageReactionEvent`, for
    /// `messageReactionAdd` and `messageReactionRemove`): only on a watched response, once the
    /// client is ready, and not for the bot's own reactions. The reactor is reduced to its id (a
    /// member, an uncached user or an id in Eris). A message that is not cached is replaced by
    /// the watched response. A cancel button stops watching (removing the reactions in a guild
    /// channel); then the button's response, if not `None`, edits the message, and for other
    /// buttons the edited message is watched. Errors of the response or of the edit are ignored.
    pub async fn on_message_reaction_event(&self, msg: PossiblyUncachedMessage, emoji: PartialEmoji, reactor: UserId) {
        let client = self.inner.client.clone();
        let active = self.state().active_messages.get(&msg.id()).cloned();
        let Some(active) = active else {
            return;
        };
        if !client.ready() || Some(reactor) == client.user_id() {
            return;
        }
        let msg = match msg {
            PossiblyUncachedMessage::Cached(m) => m,
            PossiblyUncachedMessage::Uncached(_) => Arc::clone(&active.message),
        };
        let name = emoji.name.as_deref().unwrap_or("null");
        let key = match emoji.id {
            Some(id) => format!("{name}:{id}"),
            None => name.to_string(),
        };
        let Some(buttons) = active.command.reaction_buttons() else {
            return;
        };
        let Some(action) = buttons.iter().find(|b| b.emoji == key) else {
            return;
        };
        if let Some(filter) = &action.filter
            && !filter(&msg, &key, reactor)
        {
            return;
        }
        let cancel = action.kind == super::ReactionButtonType::Cancel;
        if cancel {
            let channel = guild_channel(&msg).map(|_| msg.channel_id);
            self.unwatch_message(msg.id, channel);
        }
        let Some(response) = action.execute(Arc::clone(&msg), active.args.clone(), reactor) else {
            return;
        };
        let Ok(Some(content)) = response.await else {
            return;
        };
        if let Ok(edited) = client.edit_message(msg.channel_id, msg.id, content).await
            && !cancel
            && let Some(entry) = self.state().active_messages.get_mut(&msg.id)
        {
            entry.message = Arc::new(edited);
        }
    }

    /// Registers the `help` command.
    fn register_help_command(&self) -> Result<()> {
        let weak = Arc::downgrade(&self.inner);
        let generator = CommandGenerator::function(move |msg, args| {
            let weak = weak.clone();
            async move {
                match weak.upgrade() {
                    Some(inner) => CommandClient { inner }.help(&msg, &args).await.map(|t| Some(t.into())),
                    None => Ok(None),
                }
            }
        });
        let options = CommandOptions {
            description: Some("This help text".to_string()),
            full_description: Some(
                "This command is used to view information of different bot commands, including this one.".to_string(),
            ),
            ..CommandOptions::default()
        };
        // The default command options apply to help too: invalid reaction buttons in them
        // fail the constructor, as Eris's throws.
        self.register_command("help", generator, options).map(|_| ())
    }

    /// The text of the `help` command: the bot and its commands, or one command and its
    /// subcommands (looked up by exact label or alias).
    async fn help(&self, msg: &CommandMessage, args: &[String]) -> Result<String> {
        let (commands, aliases, name, description, owner) = {
            let state = self.state();
            (
                state.commands.clone(),
                state.command_aliases.clone(),
                state.command_options.name.clone(),
                state.command_options.description.clone(),
                state.command_options.owner.clone(),
            )
        };
        let mut result = String::new();
        if let Some(first) = args.first() {
            let key = aliases.get(first).unwrap_or(first);
            let Some(mut current) = commands.get(key).cloned() else {
                return Ok("Command not found".to_string());
            };
            let mut label = current.label().to_string();
            for arg in &args[1..] {
                let sub_aliases = current.subcommand_aliases();
                let key = sub_aliases.get(arg).unwrap_or(arg);
                let Some(next) = current.subcommands().get(key).cloned() else {
                    return Ok("Command not found".to_string());
                };
                label.push(' ');
                label.push_str(next.label());
                current = next;
            }
            result.push_str(&format!(
                "**{}{label}** {}\n{}",
                msg.prefix,
                current.usage(),
                current.full_description()
            ));
            let aliases = current.aliases();
            if !aliases.is_empty() {
                result.push_str(&format!("\n\n**Aliases:** {}", aliases.join(", ")));
            }
            let subcommands = current.subcommands();
            if !subcommands.is_empty() {
                result.push_str("\n\n**Subcommands:**");
                for (sub_label, sub) in subcommands {
                    if sub.permission_check(msg).await? {
                        result.push_str(&format!("\n  **{sub_label}** - {}", sub.description()));
                    }
                }
            }
        } else {
            result.push_str(&format!("{} - {description}\n", name.as_deref().unwrap_or("null")));
            if !owner.is_empty() {
                result.push_str(&format!("by {owner}\n"));
            }
            result.push_str("\n**Commands:**\n");
            for (label, command) in commands {
                if command.permission_check(msg).await? && !command.hidden() {
                    result.push_str(&format!("  **{}{label}** - {}\n", msg.prefix, command.description()));
                }
            }
            result.push_str(&format!(
                "\nType {}help <command> for more info on a command.",
                msg.prefix
            ));
        }
        Ok(result)
    }

    /// Registers a command (Eris's `registerCommand`). The label may not have spaces, nor be a
    /// command or an alias already (its lowercase form included for case-insensitive commands);
    /// the client's `default_command_options` fill the options left unset; a case-insensitive
    /// command is stored under its lowercase label; every alias is checked the same way before
    /// any is mapped.
    pub fn register_command(
        &self,
        label: impl Into<String>,
        generator: CommandGenerator,
        mut options: CommandOptions,
    ) -> Result<Command> {
        let mut label = label.into();
        if label.contains(' ') {
            return Err(Error::Invalid("Command label may not have spaces".to_string()));
        }
        let mut state = self.state();
        let ci_command = |state: &CommandClientState, key: Option<&String>| {
            key.and_then(|k| state.commands.get(k))
                .is_some_and(Command::case_insensitive)
        };
        let lowercase = label.to_lowercase();
        if state.commands.contains_key(&label) || ci_command(&state, Some(&lowercase)) {
            return Err(Error::Invalid(format!(
                "You have already registered a command for {label}"
            )));
        }
        let aliased = |state: &CommandClientState, key: &str| {
            state
                .command_aliases
                .get(key)
                .is_some_and(|c| state.commands.contains_key(c))
        };
        if aliased(&state, &label) || ci_command(&state, state.command_aliases.get(&lowercase)) {
            return Err(Error::Invalid(format!("Alias {label} already registered")));
        }
        options.apply_defaults(&state.command_options.default_command_options);
        let case_insensitive = options.case_insensitive == Some(true);
        if case_insensitive {
            label = lowercase;
        }
        if state.commands.contains_key(&label) {
            return Err(Error::Invalid(format!(
                "You have already registered a command for {label}"
            )));
        }
        if let Some(existing) = state.command_aliases.get(&label)
            && state.commands.contains_key(existing)
        {
            return Err(Error::Invalid(format!("Alias {existing} already registered")));
        }
        let mut aliases = Vec::new();
        for alias in options.aliases.clone().unwrap_or_default() {
            let lowercase = alias.to_lowercase();
            if state.commands.contains_key(&alias) || ci_command(&state, Some(&lowercase)) {
                return Err(Error::Invalid(format!(
                    "You have already registered a command for alias {alias}"
                )));
            }
            if aliased(&state, &alias) || ci_command(&state, state.command_aliases.get(&lowercase)) {
                return Err(Error::Invalid(format!("Alias {alias} already registered")));
            }
            let alias = if case_insensitive { lowercase } else { alias };
            if state.commands.contains_key(&alias) {
                return Err(Error::Invalid(format!(
                    "You have already registered a command for alias {alias}"
                )));
            }
            if aliased(&state, &alias) {
                return Err(Error::Invalid(format!("Alias {alias} already registered")));
            }
            aliases.push(alias);
        }
        let command = Command::build(label.clone(), generator, options, None)?;
        for alias in aliases {
            state.command_aliases.insert(alias, label.clone());
        }
        state.commands.insert(label, command.clone());
        // Eris keeps them in plain objects: integer labels come first.
        state.commands.sort_by(|a, _, b, _| super::js_key_order(a, b));
        state.command_aliases.sort_by(|a, _, b, _| super::js_key_order(a, b));
        Ok(command)
    }

    /// Adds an alias to a command (Eris's `registerCommandAlias`). A label that is not a command
    /// is looked up in lowercase, for a case-insensitive command, whose alias is then lowercased
    /// too.
    pub fn register_command_alias(&self, alias: impl Into<String>, label: &str) -> Result<()> {
        let mut alias = alias.into();
        let mut state = self.state();
        let mut label = label.to_string();
        if !state.commands.contains_key(&label) {
            label = label.to_lowercase();
            if !state.commands.get(&label).is_some_and(Command::case_insensitive) {
                return Err(Error::Invalid(format!("No command registered for {label}")));
            }
            alias = alias.to_lowercase();
        }
        if state.command_aliases.contains_key(&alias) {
            return Err(Error::Invalid(format!("Alias {alias} already registered")));
        }
        state.command_aliases.insert(alias.clone(), label.clone());
        state.command_aliases.sort_by(|a, _, b, _| super::js_key_order(a, b));
        let command = state.commands.get(&label).cloned().expect("checked above");
        drop(state);
        command.add_alias(alias);
        Ok(())
    }

    /// Sets the prefix of a guild (Eris's `registerGuildPrefix`); `@mention` is replaced by the
    /// bot's mention, at once when a shard is pre-ready, otherwise when the first one is.
    pub fn register_guild_prefix(&self, guild_id: GuildId, prefix: impl Into<Prefix>) {
        let mut prefix = prefix.into();
        // Pre-ready and the bot user are read together, under the lock the first shardPreReady
        // takes: either the prefix is stored as given and rewritten then, or rewritten here.
        let mut state = self.state();
        if state.pre_ready
            && let Some(user) = self.inner.client.user()
        {
            prefix.replace_mention(&user.mention());
        }
        state.guild_prefixes.insert(guild_id, prefix);
    }

    /// Removes the prefix of a guild, which then uses the default ones again (Eris's
    /// `delete bot.guildPrefixes[guildID]`).
    pub fn remove_guild_prefix(&self, guild_id: GuildId) -> Option<Prefix> {
        self.state().guild_prefixes.shift_remove(&guild_id)
    }

    /// Changes the command options while the bot runs, as Eris's `commandOptions` object is
    /// changed in place: the prefix, `ignore_bots`, `ignore_self`, the default command options
    /// of the commands registered from then on... A prefix set here is taken as is (Eris
    /// replaces `@mention` only at the first `shardPreReady`). The closure works on a copy, stored
    /// once it returns, so it may use the command client, except `edit_command_options` itself:
    /// edits run one at a time.
    pub fn edit_command_options(&self, edit: impl FnOnce(&mut CommandClientOptions)) {
        let _editing = self.inner.editing.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut options, was_pre_ready) = {
            let state = self.state();
            (state.command_options.clone(), state.pre_ready)
        };
        edit(&mut options);
        let mut state = self.state();
        // A first shardPreReady handled while the closure ran completed the options it replaced:
        // these get the same completion.
        if state.pre_ready
            && !was_pre_ready
            && let Some(user) = self.inner.client.user()
        {
            complete_options(&mut options, &user);
        }
        state.command_options = options;
    }

    /// The command of a label or alias (Eris's `resolveCommand`), else of its lowercase form
    /// for a case-insensitive command.
    pub fn resolve_command(&self, label: &str) -> Option<Command> {
        let state = self.state();
        let label = state.command_aliases.get(label).map_or(label, String::as_str);
        if let Some(command) = state.commands.get(label) {
            return Some(command.clone());
        }
        let lowercase = label.to_lowercase();
        let label = state.command_aliases.get(&lowercase).unwrap_or(&lowercase);
        state.commands.get(label).filter(|c| c.case_insensitive()).cloned()
    }

    /// Removes a command alias, or a command (Eris's `unregisterCommand`): an alias leaves its
    /// command's aliases and the alias map; otherwise the command stored under that exact label
    /// is removed, its aliases staying mapped to nothing.
    pub fn unregister_command(&self, label: &str) {
        let mut state = self.state();
        match state.command_aliases.shift_remove(label) {
            Some(original) => {
                let command = state.commands.get(&original).cloned();
                drop(state);
                if let Some(command) = command {
                    command.remove_alias(label);
                }
            }
            None => {
                state.commands.shift_remove(label);
            }
        }
    }

    /// Stops watching a response for its reaction buttons (Eris's `unwatchMessage`), and with a
    /// channel removes its reactions (failures ignored). Unlike Eris, the expiry timer is
    /// cancelled too.
    ///
    /// # Panics
    ///
    /// With a channel, outside a Tokio runtime: the reactions are removed by a task.
    pub fn unwatch_message(&self, id: MessageId, channel_id: Option<ChannelId>) {
        let removed = self.state().active_messages.shift_remove(&id);
        if let Some(active) = removed {
            active.timeout.abort();
        }
        if let Some(channel) = channel_id {
            let client = self.inner.client.clone();
            tokio::spawn(async move {
                let _ = client.remove_message_reactions(channel, id).await;
            });
        }
    }

    /// Eris's `toJSON`: the client's form plus `activeMessages`, `commandAliases`,
    /// `commandOptions`, `commands` and `guildPrefixes`.
    pub fn to_json(&self) -> Value {
        let mut json = self.inner.client.to_json();
        let (active, aliases, options, commands, prefixes) = {
            let state = self.state();
            (
                state.active_messages.clone(),
                state.command_aliases.clone(),
                state.command_options.to_json(),
                state.commands.clone(),
                state.guild_prefixes.clone(),
            )
        };
        if let Value::Object(map) = &mut json {
            map.insert(
                "activeMessages".into(),
                Value::Object(
                    active
                        .iter()
                        .map(|(id, a)| {
                            (
                                id.to_string(),
                                json!({
                                    "args": a.args,
                                    "command": a.command.to_json(),
                                    "message": a.message.to_json(),
                                    "timeout": true,
                                }),
                            )
                        })
                        .collect(),
                ),
            );
            map.insert("commandAliases".into(), json!(aliases));
            map.insert("commandOptions".into(), options);
            map.insert(
                "commands".into(),
                Value::Object(commands.iter().map(|(k, c)| (k.clone(), c.to_json())).collect()),
            );
            map.insert(
                "guildPrefixes".into(),
                Value::Object(prefixes.iter().map(|(g, p)| (g.to_string(), p.to_json())).collect()),
            );
        }
        json
    }
}

/// `[CommandClient <bot user id>]`, Eris's `toString`; `[CommandClient]` before the bot user is
/// known (Eris throws then).
impl fmt::Display for CommandClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.inner.client.user() {
            Some(user) => write!(f, "[CommandClient {}]", user.id),
            None => f.write_str("[CommandClient]"),
        }
    }
}

impl fmt::Debug for CommandClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.state();
        f.debug_struct("CommandClient")
            .field("client", &self.inner.client)
            .field("commands", &state.commands.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}
