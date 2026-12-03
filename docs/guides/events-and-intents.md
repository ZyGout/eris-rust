# Events and intents

The client connects to the Discord gateway and emits an [`Event`](crate::events::Event) for
each thing that happens: a message is sent, a member joins, a voice state changes. You read them
from [`Client::subscribe`](crate::Client::subscribe):

```rust,no_run
# use eris_rust::events::Event;
# async fn run(client: eris_rust::Client) {
let mut events = client.subscribe();
while let Some(event) = events.recv().await {
    if let Event::GuildMemberAdd { guild, member } = &*event {
        println!("{} joined {}", member.username().unwrap_or_default(), guild.name);
    }
}
# }
```

Each variant of [`Event`](crate::events::Event) is one of Eris's events, with its arguments as
named fields: Eris's `guildMemberAdd (guild, member)` is
`Event::GuildMemberAdd { guild, member }`. Its documentation lists every event.

## Intents

Discord only sends the events of the intents your bot subscribes to. Pass them in the `intents`
option, as [`Intents`](crate::constants::Intents) flags:

```rust,no_run
use eris_rust::constants::Intents;
use eris_rust::{Client, ClientOptions};

# fn run() -> eris_rust::Result<()> {
let client = Client::new(
    "Bot TOKEN",
    ClientOptions {
        intents: (Intents::GUILDS | Intents::GUILD_MEMBERS | Intents::GUILD_MESSAGES).into(),
        ..ClientOptions::default()
    },
)?;
# Ok(())
# }
```

Eris's names still work, as an
[`IntentsOption::List`](crate::client::IntentsOption::List) of
[`IntentName`](crate::client::IntentName)s (`"guildMembers"`). Without the option, the client
subscribes to `ALL_NON_PRIVILEGED`: every intent except the privileged ones.

| Intent | Main events |
| --- | --- |
| `GUILDS` | `GuildCreate`, `GuildUpdate`, `GuildDelete`, `GuildRoleCreate`, `ChannelCreate`, `ThreadCreate` and the other guild, role, channel and thread events |
| `GUILD_MEMBERS` (privileged) | `GuildMemberAdd`, `GuildMemberUpdate`, `GuildMemberRemove`, `ThreadMembersUpdate` |
| `GUILD_MODERATION` | `GuildBanAdd`, `GuildBanRemove`, `GuildAuditLogEntryCreate` |
| `GUILD_EXPRESSIONS` | `GuildEmojisUpdate`, `GuildStickersUpdate`, the soundboard events |
| `GUILD_INTEGRATIONS` | `GuildIntegrationsUpdate`, `IntegrationCreate`, `IntegrationUpdate`, `IntegrationDelete` |
| `GUILD_WEBHOOKS` | `WebhooksUpdate` |
| `GUILD_INVITES` | `InviteCreate`, `InviteDelete` |
| `GUILD_VOICE_STATES` | `VoiceChannelJoin`, `VoiceChannelLeave`, `VoiceChannelSwitch`, `VoiceStateUpdate` |
| `GUILD_PRESENCES` (privileged) | `PresenceUpdate` |
| `GUILD_MESSAGES` | `MessageCreate`, `MessageUpdate`, `MessageDelete`, `MessageDeleteBulk` in guilds |
| `GUILD_MESSAGE_REACTIONS` | `MessageReactionAdd`, `MessageReactionRemove` and the other reaction events in guilds |
| `GUILD_MESSAGE_TYPING` | `TypingStart` in guilds |
| `DIRECT_MESSAGES` | `MessageCreate`, `MessageUpdate`, `MessageDelete` in DMs |
| `DIRECT_MESSAGE_REACTIONS` | reaction events in DMs |
| `DIRECT_MESSAGE_TYPING` | `TypingStart` in DMs |
| `MESSAGE_CONTENT` (privileged) | Not an event: fills `content`, `embeds`, `attachments` and `components` of the messages the bot did not send and is not mentioned in |
| `GUILD_SCHEDULED_EVENTS` | `GuildScheduledEventCreate`, `GuildScheduledEventUpdate`, `GuildScheduledEventDelete`, `GuildScheduledEventUserAdd`, `GuildScheduledEventUserRemove` |
| `AUTO_MODERATION_CONFIGURATION` | `AutoModerationRuleCreate`, `AutoModerationRuleUpdate`, `AutoModerationRuleDelete` |
| `AUTO_MODERATION_EXECUTION` | `AutoModerationActionExecution` |
| `GUILD_MESSAGE_POLLS`, `DIRECT_MESSAGE_POLLS` | `MessagePollVoteAdd`, `MessagePollVoteRemove` |

`InteractionCreate` needs no intent: Discord always sends interactions.

> Privileged intents must be turned on in the **Bot** page of your application. Once your bot is
> in 100 servers or more, Discord also has to approve them. If you ask for a privileged intent
> that is not turned on, Discord closes the connection with the code `4014`.

## Partial and uncached data

The client keeps a cache of what the gateway sends: guilds, channels, roles, members and users.
Some events can be about something that is not cached, such as a reaction on an old message.
Eris passes an object with only the ids then; here the type says so, with an enum such as
[`PossiblyUncachedMessage`](crate::events::PossiblyUncachedMessage) or
[`PossiblyUncached`](crate::events::PossiblyUncached), so you cannot forget the case:

```rust,no_run
# use eris_rust::events::{Event, PossiblyUncachedMessage};
# async fn run(client: eris_rust::Client, event: &Event) -> eris_rust::Result<()> {
if let Event::MessageReactionAdd { message, reactor, .. } = event {
    let author = match message {
        PossiblyUncachedMessage::Cached(message) => message.author.clone(),
        // Only the ids are known: fetch the message.
        PossiblyUncachedMessage::Uncached(message) => {
            client.get_message(message.channel.id(), message.id).await?.author
        }
    };
    if let Some(author) = author {
        println!("{} reacted to {}", reactor.id(), author.username);
    }
}
# Ok(())
# }
```

## Turning events off

On big bots, handling events you never use costs CPU. The `disable_events` option skips them
entirely:

```rust
use eris_rust::ClientOptions;

let options = ClientOptions {
    disable_events: ["TYPING_START", "PRESENCE_UPDATE"].map(String::from).into(),
    ..ClientOptions::default()
};
```

The names are the gateway event names, in upper case, as listed in
[Discord's docs](https://discord.com/developers/docs/events/gateway-events#receive-events).

## Debugging

`Event::Debug` traces what the client does (gateway messages, reconnections, rate limits), and
`Event::Warn` reports what works but looks wrong. They are cheap to ignore: match them only
while you investigate.
