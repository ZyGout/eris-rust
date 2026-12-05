//! `Command`: a prefix command with its response, checks and subcommands (Eris's `Command`).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use indexmap::IndexMap;
use serde_json::{Value, json};
use tokio::task::AbortHandle;

use super::options::{
    CommandCooldownExclusions, CommandGenerator, CommandGeneratorFunction, CommandGeneratorItem, CommandOptions,
    CommandReactionButtonsOptions, CommandReply, CommandRequirements, ErrorReply, GeneratorFunctionReturn,
    HookOverride, Hooks, ReactionButtonType, ReactionButtonsFilterFunction, ReactionButtonsGenerator,
    ReactionButtonsGeneratorFunction, ReactionButtonsGeneratorItem, Requirement, error_reply_json, reply_json,
};
use super::{BoxFuture, CommandMessage, CommandResponse};
use crate::client::Client;
use crate::client::rest::MessageContent;
use crate::error::{Error, Result};
use crate::events::Event;
use crate::id::{GuildId, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::message::Message;

/// A reaction button of a command, ready to run (Eris's `CommandReactionButtons`): the options it
/// was given, plus the functions of its response.
#[derive(Clone)]
pub struct CommandReactionButtons {
    /// The emoji: the character of a unicode emoji, or `name:id` for a custom emoji.
    pub emoji: String,
    /// What the button does (Eris's `type`).
    pub kind: ReactionButtonType,
    /// The response as given.
    pub response: Option<ReactionButtonsGenerator>,
    /// The function that may ignore a reaction.
    pub filter: Option<ReactionButtonsFilterFunction>,
    /// For a list response, one function per item, a text item answering its text (Eris's
    /// `responses`).
    pub responses: Option<Vec<ReactionButtonsGeneratorFunction>>,
    execute: Option<ButtonExecute>,
}

#[derive(Clone)]
enum ButtonExecute {
    Text(String),
    Random(Vec<ReactionButtonsGeneratorFunction>),
    Function(ReactionButtonsGeneratorFunction),
}

impl CommandReactionButtons {
    /// Builds a button from its options (one of the `map` callbacks of Eris's constructor).
    fn build(index: usize, options: CommandReactionButtonsOptions) -> Result<Self> {
        let CommandReactionButtonsOptions {
            emoji,
            kind,
            response,
            filter,
        } = options;
        let (responses, execute) = match &response {
            Some(ReactionButtonsGenerator::Text(text)) => (None, Some(ButtonExecute::Text(text.clone()))),
            Some(ReactionButtonsGenerator::List(items)) => {
                let functions: Vec<ReactionButtonsGeneratorFunction> = items
                    .iter()
                    .map(|item| match item {
                        ReactionButtonsGeneratorItem::Text(text) => {
                            let text = text.clone();
                            let f: ReactionButtonsGeneratorFunction = Arc::new(move |_, _, _| {
                                let text = text.clone();
                                Box::pin(async move { Ok(Some(MessageContent::Text(text))) })
                            });
                            f
                        }
                        ReactionButtonsGeneratorItem::Function(f) => Arc::clone(f),
                    })
                    .collect();
                (Some(functions.clone()), Some(ButtonExecute::Random(functions)))
            }
            Some(ReactionButtonsGenerator::Function(f)) => (None, Some(ButtonExecute::Function(Arc::clone(f)))),
            None if kind == ReactionButtonType::Cancel => (None, None),
            None => {
                return Err(Error::Invalid(format!(
                    "Invalid reaction button response generator (index {index})"
                )));
            }
        };
        Ok(Self {
            emoji,
            kind,
            response,
            filter,
            responses,
            execute,
        })
    }

    /// Runs the response of the button for a message, the command arguments and the user who
    /// reacted (Eris's `execute`); `None` for a cancel button without response.
    pub fn execute(
        &self,
        msg: Arc<Message>,
        args: Vec<String>,
        user_id: UserId,
    ) -> Option<BoxFuture<Result<Option<MessageContent>>>> {
        Some(match self.execute.as_ref()? {
            ButtonExecute::Text(text) => {
                let text = text.clone();
                Box::pin(async move { Ok(Some(MessageContent::Text(text))) })
            }
            ButtonExecute::Random(list) => {
                if list.is_empty() {
                    return Some(Box::pin(async {
                        Err(Error::Invalid("Reaction button response list is empty".to_string()))
                    }));
                }
                list[fastrand::usize(..list.len())](msg, args, user_id)
            }
            ButtonExecute::Function(f) => f(msg, args, user_id),
        })
    }

    fn to_json(&self) -> Value {
        let mut out = CommandReactionButtonsOptions {
            emoji: self.emoji.clone(),
            kind: self.kind,
            response: self.response.clone(),
            filter: self.filter.clone(),
        }
        .to_json();
        // `execute` is a function, left out; `responses` is an array of functions, each null in
        // `JSON.stringify`.
        if let Some(r) = &self.responses {
            out.insert("responses".into(), Value::Array(vec![Value::Null; r.len()]));
        }
        Value::Object(out)
    }
}

impl fmt::Debug for CommandReactionButtons {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandReactionButtons")
            .field("emoji", &self.emoji)
            .field("kind", &self.kind)
            .field("response", &self.response)
            .field("filter", &self.filter.is_some())
            .finish_non_exhaustive()
    }
}

enum Generator {
    /// A text, kept as Eris's `response`.
    Response(String),
    /// Eris's `responses`.
    Responses(Vec<CommandGeneratorItem>),
    Function(CommandGeneratorFunction),
}

/// The users on cooldown, with their timers and their attempt counts.
#[derive(Default)]
struct CooldownState {
    users: HashSet<UserId>,
    /// The timer of each user (Eris's `cooldownTimeouts`, kept with `restartCooldown`).
    timeouts: Option<HashMap<UserId, AbortHandle>>,
    /// Attempts during the cooldown (Eris's `cooldownAmounts`, kept with `cooldownReturns`).
    amounts: Option<HashMap<UserId, u64>>,
    /// The number of the last timer started for each user: an older timer leaves the user alone.
    timer_numbers: HashMap<UserId, u64>,
    next_timer: u64,
}

struct CommandState {
    aliases: Vec<String>,
    subcommands: IndexMap<String, Command>,
    subcommand_aliases: IndexMap<String, String>,
    cooldown: Option<CooldownState>,
}

struct CommandInner {
    label: String,
    parent: Option<Weak<CommandInner>>,
    description: String,
    full_description: String,
    usage: String,
    case_insensitive: bool,
    hooks: Hooks,
    requirements: CommandRequirements,
    delete_command: bool,
    args_required: bool,
    guild_only: bool,
    dm_only: bool,
    cooldown: u64,
    cooldown_exclusions: CommandCooldownExclusions,
    restart_cooldown: bool,
    cooldown_returns: u64,
    cooldown_message: Option<CommandReply>,
    invalid_usage_message: Option<CommandReply>,
    permission_message: Option<CommandReply>,
    error_message: Option<ErrorReply>,
    reaction_buttons: Option<Vec<CommandReactionButtons>>,
    reaction_button_timeout: u64,
    generator: Generator,
    default_subcommand_options: CommandOptions,
    hidden: bool,
    state: Mutex<CommandState>,
}

/// A prefix command (Eris's `Command`). Cloning it is cheap: clones are the same command, as
/// Eris's command objects are shared between the client, the messages and the subcommands.
///
/// The options are fixed when the command is built; aliases and subcommands are added through
/// the registration methods.
#[derive(Clone)]
pub struct Command(Arc<CommandInner>);

impl PartialEq for Command {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Command {}

/// The cached guild channel of a message and its guild (Eris's `msg.channel.guild`, set only for a
/// cached guild channel).
pub(crate) fn guild_channel(msg: &Message) -> Option<(AnyChannel, GuildId)> {
    let channel = msg.channel()?;
    let guild = channel.guild_id()?;
    Some((channel, guild))
}

/// Emits an error of a request the framework does not wait for (Eris leaves its rejection
/// unhandled).
pub(crate) fn spawn_reported(client: Client, fut: impl Future<Output = Result<()>> + Send + 'static) {
    tokio::spawn(async move {
        if let Err(error) = fut.await {
            client.emit(Event::Error {
                error: Arc::new(error),
                shard_id: None,
            });
        }
    });
}

/// The author id of a message (Eris reads `msg.author.id`; the framework only runs commands for
/// messages with an author).
fn author_id(msg: &Message) -> UserId {
    msg.author.as_ref().map(|a| a.id).unwrap_or_default()
}

impl Command {
    /// A command (Eris's constructor) with a label, what it answers and its options. Fails with
    /// Eris's message for a reaction button without response that is not a cancel button.
    pub fn new(label: impl Into<String>, generator: CommandGenerator, options: CommandOptions) -> Result<Self> {
        Self::build(label.into(), generator, options, None)
    }

    pub(crate) fn build(
        label: String,
        generator: CommandGenerator,
        options: CommandOptions,
        parent: Option<&Command>,
    ) -> Result<Self> {
        let mut requirements = options.requirements.unwrap_or_default();
        if requirements.user_ids.is_none() {
            requirements.user_ids = Some(Requirement::Value(Vec::new()));
        }
        if requirements.permissions.is_none() {
            requirements.permissions = Some(Requirement::Value(IndexMap::new()));
        }
        let reaction_buttons = match options.reaction_buttons {
            Some(buttons) => Some(
                buttons
                    .into_iter()
                    .enumerate()
                    .map(|(index, button)| CommandReactionButtons::build(index, button))
                    .collect::<Result<Vec<_>>>()?,
            ),
            None => None,
        };
        let cooldown = options.cooldown.unwrap_or(0);
        let restart_cooldown = options.restart_cooldown.unwrap_or(false);
        let cooldown_returns = options.cooldown_returns.unwrap_or(0);
        let cooldown_state = (cooldown != 0).then(|| CooldownState {
            timeouts: restart_cooldown.then(HashMap::new),
            amounts: (cooldown_returns != 0).then(HashMap::new),
            ..CooldownState::default()
        });
        let generator = match generator {
            CommandGenerator::Text(text) => Generator::Response(text),
            CommandGenerator::List(items) => Generator::Responses(items),
            CommandGenerator::Function(f) => Generator::Function(f),
        };
        let non_empty =
            |s: Option<String>, default: &str| s.filter(|s| !s.is_empty()).unwrap_or_else(|| default.to_string());
        Ok(Self(Arc::new(CommandInner {
            parent: parent.map(|p| Arc::downgrade(&p.0)),
            label,
            description: non_empty(options.description, "No description"),
            full_description: non_empty(options.full_description, "No full description"),
            usage: options.usage.unwrap_or_default(),
            case_insensitive: options.case_insensitive.unwrap_or(false),
            hooks: options.hooks.unwrap_or_default(),
            requirements,
            delete_command: options.delete_command.unwrap_or(false),
            args_required: options.args_required.unwrap_or(false),
            guild_only: options.guild_only.unwrap_or(false),
            dm_only: options.dm_only.unwrap_or(false),
            cooldown,
            cooldown_exclusions: options.cooldown_exclusions.unwrap_or_default(),
            restart_cooldown,
            cooldown_returns,
            cooldown_message: options.cooldown_message.and_then(CommandReply::normalized),
            invalid_usage_message: options.invalid_usage_message.and_then(CommandReply::normalized),
            permission_message: options.permission_message.and_then(CommandReply::normalized),
            error_message: options.error_message.and_then(ErrorReply::normalized),
            reaction_buttons,
            reaction_button_timeout: options.reaction_button_timeout.filter(|t| *t != 0).unwrap_or(60000),
            generator,
            default_subcommand_options: options.default_subcommand_options.map(|o| *o).unwrap_or_default(),
            hidden: options.hidden.unwrap_or(false),
            state: Mutex::new(CommandState {
                aliases: options.aliases.unwrap_or_default(),
                subcommands: IndexMap::new(),
                subcommand_aliases: IndexMap::new(),
                cooldown: cooldown_state,
            }),
        })))
    }

    fn state(&self) -> MutexGuard<'_, CommandState> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The label.
    pub fn label(&self) -> &str {
        &self.0.label
    }

    /// The labels of the parent commands and this one, separated by spaces (Eris's `fullLabel`).
    pub fn full_label(&self) -> String {
        match self.parent_command() {
            Some(parent) => format!("{} {}", parent.full_label(), self.0.label),
            None => self.0.label.clone(),
        }
    }

    /// The parent command of a subcommand (Eris's `parentCommand`).
    pub fn parent_command(&self) -> Option<Command> {
        self.0.parent.as_ref()?.upgrade().map(Command)
    }

    /// The other labels of the command.
    pub fn aliases(&self) -> Vec<String> {
        self.state().aliases.clone()
    }

    /// Whether the command needs arguments.
    pub fn args_required(&self) -> bool {
        self.0.args_required
    }

    /// Whether the label and aliases ignore case.
    pub fn case_insensitive(&self) -> bool {
        self.0.case_insensitive
    }

    /// Milliseconds between two uses by a user (0: no cooldown).
    pub fn cooldown(&self) -> u64 {
        self.0.cooldown
    }

    /// Where the cooldown does not apply.
    pub fn cooldown_exclusions(&self) -> &CommandCooldownExclusions {
        &self.0.cooldown_exclusions
    }

    /// What is sent during the cooldown (`None`: Eris's `false`).
    pub fn cooldown_message(&self) -> Option<&CommandReply> {
        self.0.cooldown_message.as_ref()
    }

    /// How many times the cooldown message is sent during one cooldown (0: always).
    pub fn cooldown_returns(&self) -> u64 {
        self.0.cooldown_returns
    }

    /// Default options of the subcommands.
    pub fn default_subcommand_options(&self) -> &CommandOptions {
        &self.0.default_subcommand_options
    }

    /// Whether the invoking message is deleted.
    pub fn delete_command(&self) -> bool {
        self.0.delete_command
    }

    /// The short description.
    pub fn description(&self) -> &str {
        &self.0.description
    }

    /// Whether the command only works in direct messages.
    pub fn dm_only(&self) -> bool {
        self.0.dm_only
    }

    /// What is sent when the command fails (`None`: Eris's `""`).
    pub fn error_message(&self) -> Option<&ErrorReply> {
        self.0.error_message.as_ref()
    }

    /// The long description.
    pub fn full_description(&self) -> &str {
        &self.0.full_description
    }

    /// Whether the command only works in guilds.
    pub fn guild_only(&self) -> bool {
        self.0.guild_only
    }

    /// Whether the help command leaves the command out of its list.
    pub fn hidden(&self) -> bool {
        self.0.hidden
    }

    /// The hooks.
    pub fn hooks(&self) -> &Hooks {
        &self.0.hooks
    }

    /// What is sent when arguments are missing (`None`: Eris's `false`).
    pub fn invalid_usage_message(&self) -> Option<&CommandReply> {
        self.0.invalid_usage_message.as_ref()
    }

    /// What is sent when the requirements are not met (`None`: Eris's `false`).
    pub fn permission_message(&self) -> Option<&CommandReply> {
        self.0.permission_message.as_ref()
    }

    /// The reaction buttons (`None`: Eris's `null`).
    pub fn reaction_buttons(&self) -> Option<&[CommandReactionButtons]> {
        self.0.reaction_buttons.as_deref()
    }

    /// Milliseconds before the reaction buttons stop working.
    pub fn reaction_button_timeout(&self) -> u64 {
        self.0.reaction_button_timeout
    }

    /// Who may use the command (`user_ids` and `permissions` are always set, empty by default).
    pub fn requirements(&self) -> &CommandRequirements {
        &self.0.requirements
    }

    /// Whether each use during the cooldown starts it again.
    pub fn restart_cooldown(&self) -> bool {
        self.0.restart_cooldown
    }

    /// The subcommands, by label.
    pub fn subcommands(&self) -> IndexMap<String, Command> {
        self.state().subcommands.clone()
    }

    /// The subcommand aliases, mapped to their subcommand label.
    pub fn subcommand_aliases(&self) -> IndexMap<String, String> {
        self.state().subcommand_aliases.clone()
    }

    /// How to use the command.
    pub fn usage(&self) -> &str {
        &self.0.usage
    }

    /// The text of a text command (Eris's `response`).
    pub fn response(&self) -> Option<&str> {
        match &self.0.generator {
            Generator::Response(text) => Some(text),
            _ => None,
        }
    }

    /// The users on cooldown (Eris's `usersOnCooldown`), sorted; empty without cooldown.
    pub fn users_on_cooldown(&self) -> Vec<UserId> {
        let mut users: Vec<UserId> = self
            .state()
            .cooldown
            .as_ref()
            .map(|c| c.users.iter().copied().collect())
            .unwrap_or_default();
        users.sort();
        users
    }

    /// The attempts of each user during their cooldown (Eris's `cooldownAmounts`), counted with
    /// `cooldown_returns` only (`None` otherwise).
    pub fn cooldown_amounts(&self) -> Option<std::collections::HashMap<UserId, u64>> {
        self.state().cooldown.as_ref()?.amounts.clone()
    }

    /// The users whose cooldown timer is kept to be restarted (the keys of Eris's
    /// `cooldownTimeouts`), with `restart_cooldown` only (`None` otherwise); sorted.
    pub fn cooldown_timeouts(&self) -> Option<Vec<UserId>> {
        let state = self.state();
        let mut users: Vec<UserId> = state.cooldown.as_ref()?.timeouts.as_ref()?.keys().copied().collect();
        users.sort();
        Some(users)
    }

    /// How many users have a cooldown timer number.
    #[cfg(test)]
    pub(crate) fn timer_numbers(&self) -> usize {
        self.state().cooldown.as_ref().map_or(0, |c| c.timer_numbers.len())
    }

    /// The attempt count of a user during the cooldown, and whether their timer is kept.
    #[cfg(test)]
    pub(crate) fn cooldown_entry(&self, user: UserId) -> (Option<u64>, bool) {
        let state = self.state();
        let Some(c) = state.cooldown.as_ref() else {
            return (None, false);
        };
        (
            c.amounts.as_ref().and_then(|a| a.get(&user).copied()),
            c.timeouts.as_ref().is_some_and(|t| t.contains_key(&user)),
        )
    }

    /// Runs the response of the command (Eris's `execute`): the text, a random item of the list,
    /// or the function, with the message and the arguments.
    pub fn execute(&self, msg: CommandMessage, args: Vec<String>) -> GeneratorFunctionReturn {
        match &self.0.generator {
            Generator::Response(text) => {
                let text = text.clone();
                Box::pin(async move { Ok(Some(CommandResponse::from(text))) })
            }
            Generator::Responses(items) => {
                if items.is_empty() {
                    return Box::pin(async { Err(Error::Invalid("Command response list is empty".to_string())) });
                }
                items[fastrand::usize(..items.len())].call(msg, args)
            }
            Generator::Function(f) => f(msg, args),
        }
    }

    /// Applies the cooldown of the author and says whether the command may run (Eris's
    /// `cooldownCheck`): an excluded message passes; a user on cooldown fails (their attempts
    /// counted, and their cooldown restarted with `restart_cooldown`); otherwise the user goes on
    /// cooldown for `cooldown` milliseconds and passes. A command without cooldown always passes.
    ///
    /// # Panics
    ///
    /// Outside a Tokio runtime, when it starts a cooldown timer.
    pub fn cooldown_check(&self, msg: &Message) -> bool {
        if self.cooldown_exclusion_check(msg) {
            return true;
        }
        let user = author_id(msg);
        let mut state = self.state();
        let Some(cooldown) = state.cooldown.as_mut() else {
            return true;
        };
        if cooldown.users.contains(&user) {
            if let Some(amounts) = cooldown.amounts.as_mut() {
                *amounts.entry(user).or_insert(0) += 1;
            }
            if self.0.restart_cooldown {
                let timer = self.start_cooldown_timer(cooldown, user);
                if let Some(old) = cooldown.timeouts.get_or_insert_with(HashMap::new).insert(user, timer) {
                    old.abort();
                }
            }
            return false;
        }
        if let Some(amounts) = cooldown.amounts.as_mut() {
            amounts.insert(user, 0);
        }
        cooldown.users.insert(user);
        let timer = self.start_cooldown_timer(cooldown, user);
        if self.0.restart_cooldown
            && let Some(old) = cooldown.timeouts.get_or_insert_with(HashMap::new).insert(user, timer)
        {
            old.abort();
        }
        true
    }

    /// Starts the timer that ends the cooldown of a user (the timers of `cooldownCheck`).
    fn start_cooldown_timer(&self, cooldown: &mut CooldownState, user: UserId) -> AbortHandle {
        cooldown.next_timer += 1;
        let number = cooldown.next_timer;
        cooldown.timer_numbers.insert(user, number);
        let weak = Arc::downgrade(&self.0);
        let deadline = tokio::time::Instant::now() + Duration::from_millis(self.0.cooldown);
        tokio::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let mut state = inner.state.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(c) = state.cooldown.as_mut()
                && c.timer_numbers.get(&user) == Some(&number)
            {
                c.users.remove(&user);
                // The number only exists to tell an older timer apart: it goes with the user,
                // so nothing per user outlives the cooldown (as in Eris without the options).
                c.timer_numbers.remove(&user);
            }
        })
        .abort_handle()
    }

    /// Whether a message is excluded from the cooldown (Eris's `cooldownExclusionCheck`): its
    /// channel, author or guild is in the matching exclusion list. The guild is the message's,
    /// cached channel or not.
    pub fn cooldown_exclusion_check(&self, msg: &Message) -> bool {
        let ex = &self.0.cooldown_exclusions;
        ex.channel_ids.contains(&msg.channel_id)
            || ex.user_ids.contains(&author_id(msg))
            || msg.guild_id.is_some_and(|guild| ex.guild_ids.contains(&guild))
    }

    /// Runs the command once the checks passed (Eris's `executeCommand`): the `postCheck` hook
    /// (which may replace the message and the arguments), the response, then the
    /// `postExecution` hook, called before the response is awaited, as in Eris. The response
    /// starts first (polled once, as Eris calls the generator, which runs up to its first
    /// `await`), and a failing hook does not stop it: it runs to its end, then the hook's error
    /// is returned (Eris's promise keeps running while `executeCommand` rejects).
    pub async fn execute_command(&self, msg: CommandMessage, args: Vec<String>) -> Result<Option<CommandResponse>> {
        let (msg, args) = self.post_check(msg, args, true).await?;
        let mut ret = self.execute(msg.clone(), args.clone());
        let early = std::future::poll_fn(|cx| std::task::Poll::Ready(ret.as_mut().poll(cx))).await;
        let hooked = match &self.0.hooks.post_execution {
            Some(hook) => hook(&msg, &args, true),
            None => Ok(()),
        };
        let result = match early {
            std::task::Poll::Ready(result) => result,
            std::task::Poll::Pending => ret.await,
        };
        hooked?;
        result
    }

    /// Runs the `postCheck` hook, if any, and applies what it replaces.
    async fn post_check(
        &self,
        msg: CommandMessage,
        args: Vec<String>,
        passed: bool,
    ) -> Result<(CommandMessage, Vec<String>)> {
        match &self.0.hooks.post_check {
            Some(hook) => {
                let response = hook(msg.clone(), args.clone(), passed).await?;
                Ok(apply_override(msg, args, response))
            }
            None => Ok((msg, args)),
        }
    }

    /// Whether the author meets the requirements (Eris's `permissionCheck`): the custom check,
    /// the users, then for a guild message `dm_only`, the permissions, the role ids and the role
    /// names; for a direct message, `guild_only`. A guild message whose channel is not cached
    /// fails a permission requirement (Eris skips it), and the names of roles that are not cached
    /// are unknown.
    pub async fn permission_check(&self, msg: &CommandMessage) -> Result<bool> {
        let req = &self.0.requirements;
        if let Some(custom) = &req.custom
            && !custom(msg.clone()).await?
        {
            return Ok(false);
        }
        if let Some(user_ids) = &req.user_ids {
            let user_ids = user_ids.resolve(msg).await?;
            if !user_ids.is_empty() && !user_ids.contains(&author_id(msg)) {
                return Ok(false);
            }
        }
        // The guild comes from the message itself: Eris takes a message whose channel is not
        // cached for a direct message and skips the guild requirements, which would let anyone
        // run a command restricted by permissions or roles.
        if let Some(guild_id) = msg.guild_id {
            if self.0.dm_only {
                return Ok(false);
            }
            if let Some(permissions) = &req.permissions {
                let required = permissions.resolve(msg).await?;
                if !required.is_empty() {
                    // Without the cached channel the permissions cannot be computed: refuse.
                    let Some((channel, _)) = guild_channel(msg) else {
                        return Ok(false);
                    };
                    let permissions = channel.permissions_of(author_id(msg))?;
                    if required.keys().any(|p| !permissions.has(p.as_str())) {
                        return Ok(false);
                    }
                }
            }
            let role_ids = msg.member.as_ref().map(|m| m.roles.clone()).unwrap_or_default();
            if let Some(required) = &req.role_ids {
                let required = required.resolve(msg).await?;
                if required.iter().any(|r| !role_ids.contains(r)) {
                    return Ok(false);
                }
            }
            if let Some(required) = &req.role_names {
                let guild = msg.client.get().and_then(|c| c.guilds().get(&guild_id));
                let role_names: Vec<String> = role_ids
                    .iter()
                    .filter_map(|id| guild.as_ref()?.roles.get(id).map(|r| r.name.clone()))
                    .collect();
                let required = required.resolve(msg).await?;
                if required.iter().any(|n| !role_names.contains(n)) {
                    return Ok(false);
                }
            }
        } else if self.0.guild_only {
            return Ok(false);
        }
        Ok(true)
    }

    /// Processes the command for a message (Eris's `process`): the `preCommand` hook, the
    /// cooldown, the requirements, the missing arguments, then the subcommand named by the first
    /// argument or the command itself. The replies of failed checks and the deletion of the
    /// invoking message are not awaited; their failures are emitted as `error`.
    pub async fn process(&self, args: Vec<String>, msg: CommandMessage) -> Result<Option<CommandResponse>> {
        let should_delete = self.0.delete_command
            && match guild_channel(&msg) {
                Some((channel, _)) => {
                    let client = msg.client.require()?;
                    let bot = client.user_id().unwrap_or_default();
                    channel.permissions_of(bot)?.has("manageMessages")
                }
                None => false,
            };
        let (msg, mut args) = match &self.0.hooks.pre_command {
            Some(hook) => {
                let response = hook(msg.clone(), args.clone()).await?;
                apply_override(msg, args, response)
            }
            None => (msg, args),
        };
        if self.0.cooldown != 0 && !self.cooldown_check(&msg) {
            let (msg, _) = self.post_check(msg, args, true).await?;
            if let Some(reply) = &self.0.cooldown_message {
                // `cooldownAmounts[id] <= cooldownReturns`: an author without a count (a message
                // swapped in by postCheck) compares `undefined`, which is false.
                let attempts_ok = self.0.cooldown_returns == 0 || {
                    let user = author_id(&msg);
                    self.state()
                        .cooldown
                        .as_ref()
                        .and_then(|c| c.amounts.as_ref()?.get(&user).copied())
                        .is_some_and(|n| n <= self.0.cooldown_returns)
                };
                if attempts_ok && let Some(content) = reply.resolve(&msg).await? {
                    send(&msg, content);
                }
            }
            return Ok(None);
        }
        if !self.permission_check(&msg).await? {
            let (msg, _) = self.post_check(msg, args, false).await?;
            if should_delete {
                delete(&msg);
            }
            if let Some(reply) = &self.0.permission_message
                && let Some(content) = reply.resolve(&msg).await?
            {
                send(&msg, content);
            }
            return Ok(None);
        }
        if args.is_empty() {
            if should_delete {
                delete(&msg);
            }
            if self.0.args_required {
                let (msg, _) = self.post_check(msg, args, true).await?;
                if let Some(reply) = &self.0.invalid_usage_message
                    && let Some(content) = reply.resolve(&msg).await?
                {
                    let label = self.full_label();
                    // String.replace: `$` patterns in the prefix or label are expanded.
                    let fill = |text: &str| {
                        super::js_replace_all(&super::js_replace_all(text, "%prefix%", &msg.prefix), "%label%", &label)
                    };
                    let content = match content {
                        MessageContent::Text(text) => MessageContent::Text(fill(&text)),
                        MessageContent::Advanced(mut c) => {
                            if let Some(text) = c.content.as_mut().filter(|t| !t.is_empty()) {
                                *text = fill(text);
                            }
                            MessageContent::Advanced(c)
                        }
                        MessageContent::Empty => MessageContent::Empty,
                    };
                    send(&msg, content);
                }
                return Ok(None);
            }
            return self.execute_command(msg, args).await;
        }
        let first = args[0].clone();
        let subcommand = {
            let state = self.state();
            let label = state.subcommand_aliases.get(&first).cloned().unwrap_or(first);
            state.subcommands.get(&label).cloned().or_else(|| {
                state
                    .subcommands
                    .get(&label.to_lowercase())
                    .filter(|s| s.0.case_insensitive)
                    .cloned()
            })
        };
        match subcommand {
            Some(subcommand) => {
                msg.set_command(Some(subcommand.clone()));
                args.remove(0);
                Box::pin(subcommand.process(args, msg)).await
            }
            None => {
                if should_delete {
                    delete(&msg);
                }
                self.execute_command(msg, args).await
            }
        }
    }

    /// Registers a subcommand (Eris's `registerSubcommand`): the label may not have spaces nor be
    /// registered already; the parent's `default_subcommand_options` fill the options left unset;
    /// a case-insensitive subcommand is stored under its lowercase label (and must not exist
    /// under it either); each alias maps to the label.
    pub fn register_subcommand(
        &self,
        label: impl Into<String>,
        generator: CommandGenerator,
        mut options: CommandOptions,
    ) -> Result<Command> {
        let mut label = label.into();
        if label.contains(' ') {
            return Err(Error::Invalid("Subcommand label may not have spaces".to_string()));
        }
        let mut state = self.state();
        if state.subcommands.contains_key(&label) {
            return Err(Error::Invalid(format!(
                "You have already registered a subcommand for {label}"
            )));
        }
        options.apply_defaults(&self.0.default_subcommand_options);
        if options.case_insensitive == Some(true) {
            label = label.to_lowercase();
            if state.subcommands.contains_key(&label) {
                return Err(Error::Invalid(format!(
                    "You have already registered a subcommand for {label}"
                )));
            }
        }
        let aliases = options.aliases.clone().unwrap_or_default();
        let subcommand = Command::build(label.clone(), generator, options, Some(self))?;
        state.subcommands.insert(label.clone(), subcommand.clone());
        for alias in aliases {
            state.subcommand_aliases.insert(alias, label.clone());
        }
        state.subcommands.sort_by(|a, _, b, _| super::js_key_order(a, b));
        state.subcommand_aliases.sort_by(|a, _, b, _| super::js_key_order(a, b));
        Ok(subcommand)
    }

    /// Adds an alias to a subcommand (Eris's `registerSubcommandAlias`).
    pub fn register_subcommand_alias(&self, alias: impl Into<String>, label: &str) -> Result<()> {
        let alias = alias.into();
        let mut state = self.state();
        let Some(subcommand) = state.subcommands.get(label).cloned() else {
            return Err(Error::Invalid(format!("No subcommand registered for {label}")));
        };
        if state.subcommand_aliases.contains_key(&alias) {
            return Err(Error::Invalid(format!("Alias {label} already registered")));
        }
        state.subcommand_aliases.insert(alias.clone(), label.to_string());
        state.subcommand_aliases.sort_by(|a, _, b, _| super::js_key_order(a, b));
        drop(state);
        subcommand.add_alias(alias);
        Ok(())
    }

    /// Appends an alias to the command's aliases (what Eris's `registerCommandAlias` does).
    pub(crate) fn add_alias(&self, alias: String) {
        self.state().aliases.push(alias);
    }

    /// Removes an alias from the command's aliases, if it is listed.
    pub(crate) fn remove_alias(&self, alias: &str) {
        let mut state = self.state();
        if let Some(i) = state.aliases.iter().position(|a| a == alias) {
            state.aliases.remove(i);
        }
    }

    /// Removes a subcommand alias, or a subcommand (Eris's `unregisterSubcommand`): an alias
    /// leaves its subcommand's aliases and the alias map; otherwise the subcommand stored under
    /// that label is removed, its aliases staying mapped.
    pub fn unregister_subcommand(&self, label: &str) {
        let mut state = self.state();
        match state.subcommand_aliases.shift_remove(label) {
            Some(original) => {
                let subcommand = state.subcommands.get(&original).cloned();
                drop(state);
                if let Some(subcommand) = subcommand {
                    subcommand.remove_alias(label);
                }
            }
            None => {
                state.subcommands.shift_remove(label);
            }
        }
    }

    /// Eris's `toJSON`, as `JSON.stringify` writes it: functions are left out (`null` inside an
    /// array), and the parent command is its label (Eris's form would recurse between parent and
    /// subcommands).
    pub fn to_json(&self) -> Value {
        let state = self.state();
        let inner = &self.0;
        let mut out = serde_json::Map::new();
        out.insert("aliases".into(), json!(state.aliases));
        out.insert("argsRequired".into(), json!(inner.args_required));
        out.insert("caseInsensitive".into(), json!(inner.case_insensitive));
        out.insert("cooldown".into(), json!(inner.cooldown));
        out.insert("cooldownExclusions".into(), inner.cooldown_exclusions.to_json());
        if let Some(reply) = reply_json(inner.cooldown_message.as_ref()) {
            out.insert("cooldownMessage".into(), reply);
        }
        out.insert("cooldownReturns".into(), json!(inner.cooldown_returns));
        out.insert(
            "defaultSubcommandOptions".into(),
            inner.default_subcommand_options.to_json(),
        );
        out.insert("deleteCommand".into(), json!(inner.delete_command));
        out.insert("description".into(), json!(inner.description));
        out.insert("dmOnly".into(), json!(inner.dm_only));
        if let Some(reply) = error_reply_json(inner.error_message.as_ref()) {
            out.insert("errorMessage".into(), reply);
        }
        out.insert("fullDescription".into(), json!(inner.full_description));
        out.insert("guildOnly".into(), json!(inner.guild_only));
        out.insert("hidden".into(), json!(inner.hidden));
        out.insert("hooks".into(), inner.hooks.to_json());
        if let Some(reply) = reply_json(inner.invalid_usage_message.as_ref()) {
            out.insert("invalidUsageMessage".into(), reply);
        }
        out.insert("label".into(), json!(inner.label));
        if let Some(parent) = self.parent_command() {
            out.insert("parentCommand".into(), json!(parent.label()));
        }
        if let Some(reply) = reply_json(inner.permission_message.as_ref()) {
            out.insert("permissionMessage".into(), reply);
        }
        out.insert(
            "reactionButtons".into(),
            match &inner.reaction_buttons {
                Some(buttons) => Value::Array(buttons.iter().map(CommandReactionButtons::to_json).collect()),
                None => Value::Null,
            },
        );
        out.insert("reactionButtonTimeout".into(), json!(inner.reaction_button_timeout));
        out.insert("requirements".into(), inner.requirements.to_json());
        out.insert("restartCooldown".into(), json!(inner.restart_cooldown));
        let subcommands: Vec<(String, Command)> =
            state.subcommands.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        out.insert("subcommandAliases".into(), json!(state.subcommand_aliases));
        out.insert("usage".into(), json!(inner.usage));
        drop(state);
        out.insert(
            "subcommands".into(),
            Value::Object(subcommands.into_iter().map(|(k, v)| (k, v.to_json())).collect()),
        );
        Value::Object(out)
    }
}

/// Applies the `{ msg, args }` a hook returned (Eris's `response.msg || msg` and
/// `response.args || args`).
fn apply_override(
    msg: CommandMessage,
    args: Vec<String>,
    response: Option<HookOverride>,
) -> (CommandMessage, Vec<String>) {
    match response {
        Some(r) => (r.msg.unwrap_or(msg), r.args.unwrap_or(args)),
        None => (msg, args),
    }
}

/// Sends a reply to the channel of the message without waiting (Eris's
/// `msg.channel.createMessage(reply)`).
fn send(msg: &Message, content: MessageContent) {
    if let Some(client) = msg.client.get() {
        let channel = msg.channel_id;
        let sender = client.clone();
        spawn_reported(client, async move {
            sender.create_message(channel, content, None).await.map(|_| ())
        });
    }
}

/// Deletes the message without waiting (Eris's `msg.delete()`).
fn delete(msg: &CommandMessage) {
    if let Some(client) = msg.client.get() {
        let message = Arc::clone(&msg.message);
        spawn_reported(client, async move { message.delete(None).await });
    }
}

/// `[Command <label>]`, Eris's `toString`.
impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[Command {}]", self.0.label)
    }
}

impl fmt::Debug for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.state();
        f.debug_struct("Command")
            .field("label", &self.0.label)
            .field("aliases", &state.aliases)
            .field("description", &self.0.description)
            .field("subcommands", &state.subcommands.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}
