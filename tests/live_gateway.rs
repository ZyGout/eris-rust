//! A run against the real Discord gateway with a test bot. Ignored by default; run it with the
//! bot token in the environment (never in a file of the repository):
//!
//! ```text
//! DISCORD_TOKEN=... cargo test --all-features --test live_gateway -- --ignored --nocapture
//! ```
//!
//! `DISCORD_INTENTS=all` asks for every intent (the privileged ones must be enabled for the bot).
//! When the bot is in a guild where it may manage channels, a guild scenario runs too: it
//! requests every member, creates a text channel, sends, edits, reacts to and deletes a message,
//! then deletes the channel, checking each gateway event and its effect on the cache.

use std::sync::Arc;
use std::time::Duration;

use eris_rust::constants::{ChannelType, Intents};
use eris_rust::events::{Event, PossiblyUncachedMessage, UpdatedMessage};
use eris_rust::gateway::{DisconnectOptions, Reconnect, RequestGuildMembersOptions};
use eris_rust::types::presence::{ActivityPartial, Status};
use eris_rust::{Client, ClientOptions};
use tokio::sync::mpsc::UnboundedReceiver;

async fn until<T>(events: &mut UnboundedReceiver<Arc<Event>>, secs: u64, mut f: impl FnMut(&Event) -> Option<T>) -> T {
    tokio::time::timeout(Duration::from_secs(secs), async {
        loop {
            let event = events.recv().await.expect("the client is alive");
            match &*event {
                Event::Error { error, shard_id } => eprintln!("error (shard {shard_id:?}): {error}"),
                Event::Warn { message, .. } => eprintln!("warn: {message}"),
                _ => {}
            }
            if let Some(found) = f(&event) {
                return found;
            }
        }
    })
    .await
    .expect("the event in time")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs DISCORD_TOKEN and the network"]
async fn a_bot_connects_resumes_and_disconnects() {
    let token = std::env::var("DISCORD_TOKEN").expect("DISCORD_TOKEN is set");
    let token = if token.starts_with("Bot ") {
        token
    } else {
        format!("Bot {token}")
    };
    let client = Client::new(
        token,
        ClientOptions {
            #[cfg(feature = "compression")]
            compress: true,
            intents: if std::env::var("DISCORD_INTENTS").as_deref() == Ok("all") {
                Intents::all().into()
            } else {
                Default::default()
            },
            ..Default::default()
        },
    )
    .expect("valid options");
    let mut events = client.subscribe();

    client.connect().await.expect("the gateway answers");
    eprintln!("gateway URL: {}", client.gateway_url().unwrap_or_default());
    eprintln!(
        "shards: {}, concurrency {}",
        client.max_shards(),
        client.shards().options().concurrency
    );

    let mut guild_creates = 0;
    until(&mut events, 60, |e| match e {
        Event::RawWs { packet, .. } if packet.t.as_deref() == Some("GUILD_CREATE") => {
            guild_creates += 1;
            None
        }
        Event::Ready => Some(()),
        _ => None,
    })
    .await;
    let user = client.user().expect("the bot user");
    assert!(user.bot, "a bot account");
    let shard = (*client.shards().get(&0).expect("shard 0")).clone();
    assert!(shard.ready() && client.ready());
    assert!(shard.session_id().is_some() && shard.resume_url().is_some());
    eprintln!(
        "ready as {} ({}), {} guild(s) cached, {} still unavailable, application {:?}",
        user.username,
        user.id,
        client.guilds().len(),
        client.unavailable_guilds().len(),
        client.application().map(|a| a.id)
    );

    // The bot itself, requested by id over the gateway (no privileged intent needed).
    if let Some(guild) = client.guilds().values().first().cloned() {
        let members = guild
            .fetch_members(RequestGuildMembersOptions {
                user_ids: Some(vec![user.id]),
                timeout: Some(10_000),
                ..Default::default()
            })
            .await
            .expect("a valid request");
        eprintln!("guild {}: {} member(s) for the bot's id", guild.name, members.len());
        assert_eq!(members.first().map(|m| m.id), Some(user.id));
        let info = guild
            .fetch_channel_info(Default::default())
            .await
            .expect("a valid request");
        eprintln!("guild {}: channel info for {} channel(s)", guild.name, info.len());
        guild_scenario(&client, &mut events, &guild).await;
    } else {
        eprintln!("the bot is in no guild: member request skipped");
    }

    client.edit_status(
        Some(Status::Online),
        Some(vec![ActivityPartial {
            name: "eris-rust live check".to_string(),
            ..Default::default()
        }]),
    );

    // A reconnection that keeps the session resumes it.
    shard
        .disconnect(
            DisconnectOptions {
                reconnect: Reconnect::Auto,
            },
            None,
        )
        .expect("the client is alive");
    until(&mut events, 60, |e| {
        matches!(e, Event::ShardResume { shard_id: 0 }).then_some(())
    })
    .await;
    eprintln!("resumed session {}", shard.session_id().unwrap_or_default());

    // A heartbeat acknowledgement gives the latency (Discord asks for one every ~41 s).
    tokio::time::timeout(Duration::from_secs(60), async {
        while shard.latency().is_none() {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .expect("a heartbeat acknowledged in time");
    eprintln!("latency: {} ms", shard.latency().unwrap_or_default());

    client.disconnect(DisconnectOptions::default());
    until(&mut events, 10, |e| matches!(e, Event::Disconnect).then_some(())).await;
    assert!(!client.ready());
    eprintln!("disconnected; {guild_creates} GUILD_CREATE event(s) seen before ready");
}

/// Channel and message events of a guild, against the real gateway.
async fn guild_scenario(
    client: &Client,
    events: &mut UnboundedReceiver<Arc<Event>>,
    guild: &eris_rust::structures::guild::Guild,
) {
    if client.intents().contains(Intents::GUILD_MEMBERS) {
        let members = guild.fetch_all_members(Some(15_000)).await.expect("a valid request");
        eprintln!(
            "guild {}: {members} member(s) fetched, {} cached",
            guild.name,
            client.guilds().get(&guild.id).unwrap().members.len()
        );
    }
    let channel = match client
        .create_channel(
            guild.id,
            "eris-rust-live",
            Some(ChannelType::GuildText),
            Default::default(),
        )
        .await
    {
        Ok(channel) => channel,
        Err(e) => {
            eprintln!("guild {}: no channel scenario ({e})", guild.name);
            return;
        }
    };
    let channel_id = channel.id();
    until(events, 30, |e| match e {
        Event::ChannelCreate { channel } if channel.id() == channel_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(client.channel_guild_id(channel_id), Some(guild.id));
    eprintln!("CHANNEL_CREATE: channel {channel_id} cached");

    let sent = client
        .create_message(channel_id, "eris-rust live check", None)
        .await
        .expect("sent");
    let created = until(events, 30, |e| match e {
        Event::MessageCreate { message } if message.id == sent.id => Some(Arc::clone(message)),
        _ => None,
    })
    .await;
    assert_eq!(created.content, "eris-rust live check");
    let cache = client
        .get_channel(channel_id)
        .and_then(|c| c.messages().cloned())
        .expect("a text channel");
    assert!(cache.has(&sent.id));
    eprintln!("MESSAGE_CREATE: message {} cached", sent.id);

    client
        .edit_message(channel_id, sent.id, "eris-rust live check (edited)")
        .await
        .expect("edited");
    let old = until(events, 30, |e| match e {
        Event::MessageUpdate {
            message: UpdatedMessage::Message(m),
            old_message,
        } if m.id == sent.id => Some(old_message.as_ref().map(|o| o.content.clone())),
        _ => None,
    })
    .await;
    assert_eq!(old.as_deref(), Some("eris-rust live check"));
    assert_eq!(cache.get(&sent.id).unwrap().content, "eris-rust live check (edited)");
    eprintln!("MESSAGE_UPDATE: old content reported, cache updated");

    if client.intents().contains(Intents::GUILD_MESSAGE_REACTIONS) {
        client
            .add_message_reaction(channel_id, sent.id, "👍")
            .await
            .expect("reacted");
        until(events, 30, |e| match e {
            Event::MessageReactionAdd {
                message: PossiblyUncachedMessage::Cached(m),
                ..
            } if m.id == sent.id => Some(()),
            _ => None,
        })
        .await;
        let reaction = cache
            .get(&sent.id)
            .unwrap()
            .reactions
            .get("👍")
            .cloned()
            .expect("the reaction");
        assert!(reaction.me && reaction.count == 1);
        eprintln!("MESSAGE_REACTION_ADD: count 1, me");
    }

    client.delete_message(channel_id, sent.id, None).await.expect("deleted");
    until(events, 30, |e| match e {
        Event::MessageDelete {
            message: PossiblyUncachedMessage::Cached(m),
        } if m.id == sent.id => Some(()),
        _ => None,
    })
    .await;
    assert!(!cache.has(&sent.id));
    eprintln!("MESSAGE_DELETE: the cached message is reported and removed");

    client
        .delete_channel(channel_id, Some("eris-rust live check"))
        .await
        .expect("channel deleted");
    until(events, 30, |e| match e {
        Event::ChannelDelete { channel } if channel.id() == channel_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(client.channel_guild_id(channel_id), None);
    eprintln!("CHANNEL_DELETE: channel {channel_id} unmapped");
}
