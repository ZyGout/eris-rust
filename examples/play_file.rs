//! `!play <file>` joins the author's voice channel and plays a file from the `music` folder
//! (Eris's `examples/playFile.js`).
//!
//! ```sh
//! DISCORD_TOKEN=... cargo run --example play_file --features voice
//! ```
//!
//! FFmpeg must be on the `PATH`: the example lets FFmpeg read every file, whatever its format.
//! `MESSAGE_CONTENT` is privileged: turn on "Message Content Intent" on your application's Bot
//! page first.
//!
//! Unlike Eris's example, which plays whatever path or URL it is given, this one only plays
//! files of `MUSIC_DIR` (default `music`): otherwise anyone in the server could make the bot read
//! any file it can access, or fetch any URL.

use std::path::{Path, PathBuf};

use eris_rust::client::rest::MessageContent;
use eris_rust::constants::Intents;
use eris_rust::events::Event;
use eris_rust::id::ChannelId;
use eris_rust::structures::message::Message;
use eris_rust::voice::{AudioSource, JoinVoiceChannelOptions, PlayOptions, VoiceConnectionEvent};
use eris_rust::{Client, ClientOptions};

const PLAY_COMMAND: &str = "!play";

#[tokio::main]
async fn main() -> eris_rust::Result<()> {
    let token = std::env::var("DISCORD_TOKEN").expect("set DISCORD_TOKEN to your bot's token");
    let client = Client::new(
        format!("Bot {token}"),
        ClientOptions {
            intents: (Intents::GUILDS
                | Intents::GUILD_MESSAGES
                | Intents::GUILD_VOICE_STATES
                | Intents::MESSAGE_CONTENT)
                .into(),
            ..ClientOptions::default()
        },
    )?;
    let mut events = client.subscribe();
    client.connect().await?;

    while let Some(event) = events.recv().await {
        match &*event {
            Event::Ready => println!("Ready!"),
            Event::Error { error, .. } => eprintln!("{error}"),
            Event::MessageCreate { message } if message.content.starts_with(PLAY_COMMAND) => {
                let client = client.clone();
                let message = message.clone();
                tokio::spawn(async move {
                    if let Err(err) = play(&client, &message).await {
                        eprintln!("{err}");
                    }
                });
            }
            _ => {}
        }
    }
    Ok(())
}

/// Sends a reply without waiting on its outcome, as Eris's example does: a reply that fails is
/// logged, and the command goes on.
async fn say(client: &Client, channel: ChannelId, content: impl Into<MessageContent>) {
    if let Err(err) = client.create_message(channel, content, None).await {
        eprintln!("Could not reply: {err}");
    }
}

async fn play(client: &Client, message: &Message) -> eris_rust::Result<()> {
    let channel = message.channel_id;
    // As in Eris's example, the name starts after "!play" and one more character.
    let Some(name) = message
        .content
        .char_indices()
        .nth(PLAY_COMMAND.len() + 1)
        .map(|(at, _)| &message.content[at..])
    else {
        say(client, channel, "Please specify a filename.").await;
        return Ok(());
    };
    let Some(member) = message.member.as_ref().filter(|_| message.guild_id.is_some()) else {
        say(client, channel, "This command can only be run in a server.").await;
        return Ok(());
    };
    let Some(voice_channel) = member.voice_state().channel_id else {
        say(client, channel, "You are not in a voice channel.").await;
        return Ok(());
    };
    let Some(path) = music_file(name).await else {
        say(client, channel, "No such file in the music folder.").await;
        return Ok(());
    };

    // Join the user's voice channel
    let connection = match client
        .join_voice_channel(voice_channel, JoinVoiceChannelOptions::default())
        .await
    {
        Ok(connection) => connection,
        Err(err) => {
            say(client, channel, format!("Error joining voice channel: {err}")).await;
            return Err(err);
        }
    };
    if connection.playing() {
        connection.stop_playing(); // Stop playing if the connection is playing something
    }
    let mut voice_events = connection.subscribe();
    // In Eris, play runs inside the join's then: its error reaches the same catch.
    if let Err(err) = connection.play(
        AudioSource::from(path.to_string_lossy().into_owned()),
        PlayOptions::default(),
    ) {
        say(client, channel, format!("Error joining voice channel: {err}")).await;
        return Err(err);
    }
    say(client, channel, format!("Now playing **{name}**")).await;

    // Say when the file has finished playing
    while let Some(event) = voice_events.recv().await {
        match &*event {
            VoiceConnectionEvent::End => {
                say(client, channel, format!("Finished **{name}**")).await;
                break;
            }
            VoiceConnectionEvent::Error(err) => {
                say(client, channel, format!("Voice error: {err}")).await;
                // Some errors do not end the playback (a voice reconnect): wait for its end
                // unless it stopped.
                if !connection.playing() {
                    break;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The file of the music folder with this name: a plain file name, without directories.
async fn music_file(name: &str) -> Option<PathBuf> {
    let plain = Path::new(name).file_name().is_some_and(|file| file == name);
    if !plain {
        return None;
    }
    let dir = std::env::var("MUSIC_DIR").unwrap_or_else(|_| "music".to_string());
    let path = Path::new(&dir).join(name);
    let file = tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_file());
    file.then_some(path)
}
