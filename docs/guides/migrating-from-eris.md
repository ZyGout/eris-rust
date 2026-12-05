# Migrating from Eris

This crate is a port of [`@zygout/eris`](https://github.com/ZyGout/eris) 0.21.1, itself a
maintained fork of Eris: the same classes, methods, options and events, in their Rust form. A bot
translates mostly line by line, and the documentation of each item names its Eris counterpart
(*"Sends a message to a channel (Eris's `createMessage`)"*).

## Installing

Where you ran `npm install @zygout/eris`, add the crate and a Tokio runtime to `Cargo.toml`, as
[Getting started](crate::guides::getting_started) shows:

```toml
[dependencies]
eris-rust = { git = "https://github.com/ZyGout/eris-rust" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

## The same bot, both ways

```js
const Eris = require("@zygout/eris");

const bot = new Eris(`Bot ${process.env.DISCORD_TOKEN}`, {
  intents: ["guilds", "guildMessages", "messageContent"],
});

bot.on("ready", () => console.log("Ready!"));
bot.on("error", (err) => console.error(err));
bot.on("messageCreate", async (msg) => {
  if (msg.content === "!ping") {
    await bot.createMessage(msg.channel.id, "Pong!");
  }
});

bot.connect();
```

```rust,no_run
use eris_rust::constants::Intents;
use eris_rust::events::Event;
use eris_rust::{Client, ClientOptions};

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN");
    let bot = Client::new(
        format!("Bot {token}"),
        ClientOptions {
            intents: (Intents::GUILDS | Intents::GUILD_MESSAGES | Intents::MESSAGE_CONTENT)
                .into(),
            ..ClientOptions::default()
        },
    )?;

    let mut events = bot.subscribe();
    bot.connect().await?;
    while let Some(event) = events.recv().await {
        match &*event {
            Event::Ready => println!("Ready!"),
            Event::Error { error, .. } => eprintln!("{error}"),
            Event::MessageCreate { message } if message.content == "!ping" => {
                bot.create_message(message.channel_id, "Pong!", None).await?;
            }
            _ => {}
        }
    }
    Ok(())
}
```

Each of Eris's ten examples has its Rust version in the
[`examples`](https://github.com/ZyGout/eris-rust/tree/main/examples) folder, under the same name
in snake_case.

## Names

| Eris | Rust |
| --- | --- |
| `bot.createMessage(...)`, `guild.fetchMembers(...)` | `client.create_message(...)`, `guild.fetch_members(...)` |
| `msg.channel.id`, `msg.guildID`, `member.joinedAt` | `message.channel_id`, `message.guild_id`, `member.joined_at` |
| `Constants.ChannelTypes.GUILD_TEXT` | [`ChannelType::GuildText`](crate::constants::ChannelType::GuildText) |
| `Constants.Intents.guildMembers` | [`Intents::GUILD_MEMBERS`](crate::constants::Intents::GUILD_MEMBERS) |
| `Constants.Permissions.manageMessages` | [`Permissions::MANAGE_MESSAGES`](crate::constants::Permissions::MANAGE_MESSAGES) |
| `"123456789012345678"` (an id string) | [`UserId`](crate::id::UserId), [`ChannelId`](crate::id::ChannelId)... (typed ids) |
| `new Eris.CommandClient(...)` | `CommandClient::new` (`command` feature, see [Prefix commands](crate::guides::prefix_commands)) |

Classes keep their names (`Guild`, `Member`, `CommandInteraction`, `VoiceConnection`), and so do
the options, in snake_case (`getAllUsers` → `get_all_users`). The enums of `Constants` also keep
Eris's names as data: `ComponentType::from_eris_name("STRING_SELECT")` finds `StringSelect`, and
`eris_name()` gives the name back.

## Options and overloads

An Eris options object is a struct, most often with a `Default`: set what you need, end with
`..Default::default()`. Fill in the fields Discord requires yourself (a thread's `name`, a
lobby's `secret`): their default is an empty value, which Discord refuses. A few structs whose
required fields have no sensible empty value, such as
[`AutoModerationCreateOptions`](crate::client::rest::auto_moderation::AutoModerationCreateOptions),
have no `Default`: write all of their fields. A key you leave out is `None`, as Eris leaves
`undefined` keys out. Where Eris sends `null` to clear a value, the field is an
`Option<Option<T>>` and `Some(None)` sends `null`.

Where an Eris method takes a string or an object (`createMessage(channelID, "text")` or
`createMessage(channelID, { content })`), the Rust method takes anything that converts into its
content type, so `"text"` still works. Positional arguments that Eris later moved into an object
are only taken in their object form.

## Events

`bot.on(name, listener)` becomes a stream of [`Event`](crate::events::Event)s from
[`Client::subscribe`](crate::Client::subscribe). The arguments of a listener are the named fields
of its variant: Eris's `guildMemberUpdate (guild, member, oldMember)` is
`Event::GuildMemberUpdate { guild, member, old_member }`.

- `bot.once(...)`: stop reading after the first match.
- `bot.off(...)`: drop the receiver. A receiver you keep but no longer read buffers every event,
  so drop it.
- Without an `error` listener, Node.js stops the process on an `error` event; here an event you
  don't match is ignored.
- Eris calls the listeners without waiting for them. A loop that awaits handles one event at a
  time; spawn a task per event to keep Eris's concurrency (see
  [Getting started](crate::guides::getting_started#events-are-a-stream)).

`instanceof` checks become `match`es on enums: the kinds of
[`Interaction`](crate::structures::interaction::Interaction), the channel types of
[`AnyChannel`](crate::structures::channel::AnyChannel), and the cached or uncached forms of
[`PossiblyUncached`](crate::events::PossiblyUncached).

## Promises and errors

`await` works the same. A rejected promise is an `Err`:

| Eris | Rust |
| --- | --- |
| `DiscordRESTError` | [`Error::Rest`](crate::Error::Rest), with `code()` and `message()` |
| `DiscordHTTPError` | [`Error::Http`](crate::Error::Http), with the HTTP status as `code()` |
| a thrown `Error` (`"Missing object id"`) | [`Error::Invalid`](crate::Error::Invalid), with the same message |
| request timeout | [`Error::Timeout`](crate::Error::Timeout) |

## The cache

`bot.guilds`, `guild.members` and the other collections are
[`Collection`](crate::util::collection::Collection)s keyed by typed ids:
`client.guilds().get(&guild_id)` returns an `Option<Arc<Guild>>`. What you get is a snapshot: the
client replaces the cached object when Discord updates it, so get it again for the latest state
rather than keeping it around. The cache is shared by every clone of the client, across tasks.

Structures keep a weak handle to their client, so `message.delete(None)` and the other
structure methods work as in Eris, as long as the client is alive.

## Voice and the command framework

Voice is behind the `voice` cargo feature. Nothing else needs installing except FFmpeg: DAVE,
Opus and the transport encryption are compiled in. `connection.play(path)` becomes
`connection.play(AudioSource::from(path), PlayOptions::default())`, and
`connection.once("end", ...)` waits for `VoiceConnectionEvent::End` on `connection.subscribe()`.
See [Voice](crate::guides::voice).

`CommandClient` is behind the `command` feature. A generator is a text, a list of texts, or an
async closure (`CommandGenerator::function`). See [Prefix commands](crate::guides::prefix_commands).

## What is not ported

- APIs Eris marks deprecated (`getOpenIDUserInfo`, `Message#interaction`, the positional
  `options` numbers...), Eris's browser WebSocket and its ETF encoding. Deprecated values that
  Discord may still send, such as an old interaction response type, are read as `Unknown(raw)`.
- `util.inspect` and the other Node.js hooks: the structures implement `Debug`, and the
  [`ToJson`](crate::util::collection::ToJson) trait gives Eris's `toJSON` form.

Where the port deliberately does something else, the repository's
[`PLAN.md`](https://github.com/ZyGout/eris-rust/blob/main/PLAN.md) lists it, each with Eris's
behavior and the reason (Appendix A). Most are Eris crashes on unexpected data, turned into an
`Error` or a `None`, and security limits, such as voice audio never sent unencrypted in an
end-to-end encrypted call.

## From Eris 0.18

`@zygout/eris` changed a few things since the last Eris release, 0.18.0, and the crate follows
them:

- **Removed guild methods.** `createGuild`, `createGuildFromTemplate`, `deleteGuild`,
  `editGuildMFALevel`, `Guild#delete`, `Guild#editMFALevel` and `GuildTemplate#createGuild` are
  gone: Discord no longer lets bots use them.
- **Auto moderation.** The auto moderation methods and events return
  [`AutoModerationRule`](crate::structures::auto_moderation_rule::AutoModerationRule)s, and
  `AutoModerationRuleUpdate` carries `{ guild, rule, old_rule }`.
- **Voice.** `VoiceConnection#sendBuffer` and `sendNonce` are gone: `send_header()` replaces
  them, and `modes()` is a list (see [Voice](crate::guides::voice)). DAVE end-to-end encryption
  is required by Discord.
- **Modal submissions.** The rows of a modal submission can also be labels and text displays:
  match the [`ModalSubmitComponent`](crate::structures::interaction::ModalSubmitComponent)
  variants, or use `data.fields()`, which walks the rows and the labels.
- **Retired guild features**, such as `COMMERCE` and `PRIVATE_THREADS`, are no longer listed.
- **Renamed constants and types.** `ComponentTypes.SELECT_MENU` is `StringSelect`, and
  `ActivityTypes.GAME` is `Playing`. The option types `SelectMenuOptions`,
  `CreateAutoModerationRuleOptions` and `EditAutoModerationRuleOptions` are
  [`StringSelectOption`](crate::types::component::StringSelectOption),
  [`AutoModerationCreateOptions`](crate::client::rest::auto_moderation::AutoModerationCreateOptions)
  and [`AutoModerationEditOptions`](crate::client::rest::auto_moderation::AutoModerationEditOptions).
  Eris keeps the old names as deprecated aliases. The crate has no `SelectMenuOptions`, and keeps
  the two auto moderation names as aliases of the new types.
- **New since 0.18:** components V2 messages, modals with labels, text displays, file uploads,
  radio groups and checkboxes; entitlements, SKUs, subscriptions and premium buttons; lobbies
  and the Social SDK, user-installable apps, entry point commands, message search, recurring
  scheduled events, guild join requests, thread search and every field Discord added since
  2024.
- **Fixed since 0.18**, and fixed here too: command localizations and
  `default_member_permissions` reach Discord, reaction buttons work in DMs, and a request
  retries a `502` at most 3 times instead of forever.

## Versions

The crate is at 0.1 and not published yet. Like `@zygout/eris` from 0.19.0, a 0.x minor release
may change the API, a patch release never does, and the release notes list every breaking
change.
