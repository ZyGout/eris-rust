# Sending messages

[`Client::create_message`](crate::Client::create_message) sends a message to a channel. Pass a
string for plain text, or an
[`AdvancedMessageContent`](crate::client::rest::AdvancedMessageContent) for anything else; the
last argument takes files.

```rust,no_run
use eris_rust::client::rest::AdvancedMessageContent;
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {

client.create_message(channel_id, "Hello!", None).await?;

client
    .create_message(
        channel_id,
        AdvancedMessageContent {
            content: Some("Hello again!".into()),
            tts: Some(false),
            ..AdvancedMessageContent::default()
        },
        None,
    )
    .await?;
# Ok(())
# }
```

It returns the sent [`Message`](crate::structures::message::Message). Text channels, threads
and DMs also have a shortcut: `channel.create_message(...)`.

Every content type of the crate has a `Default`: set the fields you need and end with
`..Default::default()`. A field that is an `Option` and left `None` is not sent, as Eris leaves
out the keys you don't set; give a value to the ones Discord requires, such as an answer's
`text`. A field that is not an `Option` (a poll's `duration`, for example) is sent with its value,
apart from an answer's `answer_id`, left out at 0. For messages sent by the bot,
`allowed_mentions` left `None` sends the client's default allowed mentions, as Eris does; a
webhook message sends none then, and Discord's own default applies.

## Embeds

```rust,no_run
use eris_rust::client::rest::{
    AdvancedMessageContent, EmbedFieldOptions, EmbedFooterOptions, EmbedOptions,
};
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {

let field = |name: &str, value: &str| EmbedFieldOptions {
    name: name.into(),
    value: value.into(),
    inline: Some(true),
};
let embed = EmbedOptions {
    title: Some("Server stats".into()),
    description: Some("Updated every hour".into()),
    color: Some(0xE9B13A),
    fields: Some(vec![field("Members", "1,204"), field("Online", "312")]),
    footer: Some(EmbedFooterOptions {
        text: "eris-rust".into(),
        ..EmbedFooterOptions::default()
    }),
    timestamp: Some("2026-12-03T12:00:00.000Z".into()),
    ..EmbedOptions::default()
};
client
    .create_message(
        channel_id,
        AdvancedMessageContent {
            embeds: Some(vec![embed]),
            ..AdvancedMessageContent::default()
        },
        None,
    )
    .await?;
# Ok(())
# }
```

A message holds up to 10 embeds. The fields follow
[Discord's embed object](https://discord.com/developers/docs/resources/message#embed-object), in
snake_case (`icon_url`, `proxy_url`).

## Files

The last argument takes one file or several, as [`RequestFiles`](crate::rest::RequestFiles) of
[`FileContent`](crate::rest::FileContent)s, the bytes and a name:

```rust,no_run
use eris_rust::rest::{FileContent, RequestFiles};
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {

let report = FileContent {
    file: std::fs::read("report.pdf")?.into(),
    name: "report.pdf".into(),
    ..FileContent::default()
};
client
    .create_message(channel_id, "Here is the report", Some(RequestFiles::One(report)))
    .await?;
# Ok(())
# }
```

To show an attached image inside an embed, point the embed at it with `attachment://`:

```rust,no_run
use eris_rust::client::rest::{AdvancedMessageContent, EmbedImageOptions, EmbedOptions};
use eris_rust::rest::{FileContent, RequestFiles};
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId, chart: Vec<u8>) -> eris_rust::Result<()> {

let embed = EmbedOptions {
    image: Some(EmbedImageOptions {
        url: Some("attachment://chart.png".into()),
    }),
    ..EmbedOptions::default()
};
let chart = FileContent {
    file: chart.into(),
    name: "chart.png".into(),
    ..FileContent::default()
};
let content = AdvancedMessageContent {
    embeds: Some(vec![embed]),
    ..AdvancedMessageContent::default()
};
client.create_message(channel_id, content, Some(RequestFiles::One(chart))).await?;
# Ok(())
# }
```

## Replies

```rust,no_run
use eris_rust::client::rest::{
    AdvancedMessageContent, MessageReferenceOptions, MessageReferenceReply,
};
# async fn run(client: eris_rust::Client, message: eris_rust::structures::message::Message) -> eris_rust::Result<()> {

let reply = AdvancedMessageContent {
    content: Some("Got it!".into()),
    message_reference: Some(MessageReferenceOptions::Reply(MessageReferenceReply {
        message_id: message.id,
        ..MessageReferenceReply::default()
    })),
    ..AdvancedMessageContent::default()
};
client.create_message(message.channel_id, reply, None).await?;
# Ok(())
# }
```

The replied user is not pinged: the client's default allowed mentions do not include it, and
Discord does not ping without it. Ping them with `replied_user: Some(true)` in the
`allowed_mentions` of the message. `MessageReferenceOptions::Forward` forwards a message
instead.

## Mentions

[`AllowedMentions`](crate::client::rest::AllowedMentions) controls who a message really pings,
whatever its text says. Set a default for the whole client, then override it per message:

```rust,no_run
use eris_rust::client::rest::{AdvancedMessageContent, AllowedMentions, MentionTargets};
use eris_rust::id::RoleId;
use eris_rust::{Client, ClientOptions};
# async fn run(channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {

let client = Client::new(
    "Bot TOKEN",
    ClientOptions {
        allowed_mentions: AllowedMentions {
            everyone: false,
            roles: None,
            users: Some(MentionTargets::All),
            ..AllowedMentions::default()
        },
        ..ClientOptions::default()
    },
)?;

let raiders = RoleId::new(123456789012345678);
let content = AdvancedMessageContent {
    content: Some(format!("<@&{raiders}> the raid starts!")),
    allowed_mentions: Some(AllowedMentions {
        roles: Some(MentionTargets::Only(vec![raiders])),
        ..AllowedMentions::default()
    }),
    ..AdvancedMessageContent::default()
};
client.create_message(channel_id, content, None).await?;
# Ok(())
# }
```

## Editing, deleting and reacting

```rust,no_run
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {
let sent = client.create_message(channel_id, "Working…", None).await?;
let sent = sent.edit("Done ✅").await?;
sent.add_reaction("👍").await?;
sent.delete(None).await?;
# Ok(())
# }
```

`delete` and the other moderation methods take an optional reason, shown in the audit log.

## Message flags

[`MessageFlags`](crate::constants::MessageFlags) change how a message behaves. For example,
`SUPPRESS_NOTIFICATIONS` sends it without a push notification:

```rust,no_run
use eris_rust::client::rest::AdvancedMessageContent;
use eris_rust::constants::MessageFlags;
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {

let content = AdvancedMessageContent {
    content: Some("Nightly backup finished".into()),
    flags: Some(MessageFlags::SUPPRESS_NOTIFICATIONS),
    ..AdvancedMessageContent::default()
};
client.create_message(channel_id, content, None).await?;
# Ok(())
# }
```

## Polls

```rust,no_run
use eris_rust::client::rest::{AdvancedMessageContent, PollCreateOptions};
use eris_rust::types::message::{PollAnswer, PollMedia};
# async fn run(client: eris_rust::Client, channel_id: eris_rust::id::ChannelId) -> eris_rust::Result<()> {

let text = |text: &str| PollMedia {
    text: Some(text.into()),
    ..PollMedia::default()
};
let answer = |answer: &str| PollAnswer {
    poll_media: text(answer),
    ..PollAnswer::default()
};
let poll = PollCreateOptions {
    question: text("Next game night?"),
    answers: vec![answer("Friday"), answer("Saturday")],
    duration: 24, // hours: always sent, so set it
    allow_multiselect: false,
    ..PollCreateOptions::default()
};
let content = AdvancedMessageContent {
    poll: Some(poll),
    ..AdvancedMessageContent::default()
};
client.create_message(channel_id, content, None).await?;
# Ok(())
# }
```

## Direct messages

Open the DM channel first, then send to it:

```rust,no_run
# async fn run(client: eris_rust::Client, user_id: eris_rust::id::UserId) -> eris_rust::Result<()> {
let dm = client.get_dm_channel(user_id).await?;
dm.create_message("Thanks for joining!", None).await?;
# Ok(())
# }
```

The user must share a server with the bot and accept DMs from its members, or the request fails
with the error code `50007` (see [Errors and rate limits](crate::guides::errors_and_rate_limits)).
