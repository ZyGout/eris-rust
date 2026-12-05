# Voice

With the `voice` cargo feature, the client joins voice channels, plays files, streams and URLs,
and receives what users say. Discord requires end-to-end encryption (the DAVE protocol) on every
call, and the client supports it.

## What you need

```toml
[dependencies]
eris-rust = { git = "https://github.com/ZyGout/eris-rust", features = ["voice"] }
```

Eris loads optional npm packages for voice; here everything is compiled in:

| Eris package | Here |
| --- | --- |
| `@snazzah/davey` (DAVE) | the [`davey`](https://crates.io/crates/davey) crate |
| `opusscript` or `@discordjs/opus` (Opus) | [`opus-pure`](https://crates.io/crates/opus-pure), pure Rust, no native library |
| `@stablelib/xchacha20poly1305` or `sodium-native` (transport encryption) | `aes-gcm` and `chacha20poly1305` |

You still need [FFmpeg](https://ffmpeg.org) on your `PATH` to play anything that is not already
Opus in an Ogg, WebM or DCA container, or raw PCM. The bot needs the `GUILD_VOICE_STATES` intent.

## Play a file

```rust,no_run
use eris_rust::structures::interaction::Interaction;
use eris_rust::voice::{AudioSource, JoinVoiceChannelOptions, PlayOptions, VoiceConnectionEvent};
# async fn run(client: eris_rust::Client, interaction: &Interaction) -> eris_rust::Result<()> {

if let Interaction::Command(command) = interaction
    && command.data.name == "play"
{
    let voice_channel = command.member.as_ref().and_then(|m| m.voice_state().channel_id);
    let Some(channel_id) = voice_channel else {
        command.create_message("Join a voice channel first.", None).await?;
        return Ok(());
    };

    let connection = client
        .join_voice_channel(channel_id, JoinVoiceChannelOptions::default())
        .await?;
    let mut voice_events = connection.subscribe();
    connection.play(AudioSource::from("./music/song.mp3"), PlayOptions::default())?;
    command.create_message("Now playing 🎵", None).await?;

    while let Some(event) = voice_events.recv().await {
        if let VoiceConnectionEvent::End = *event {
            client.leave_voice_channel(channel_id)?;
            break;
        }
    }
}
# Ok(())
# }
```

[`join_voice_channel`](crate::Client::join_voice_channel) returns a
[`VoiceConnection`](crate::voice::VoiceConnection) once the connection is ready. `play` takes an
[`AudioSource`](crate::voice::AudioSource): a file path or an `http(s)` URL, a byte stream
(anything `AsyncRead`), or Opus packets.

## Control playback

```rust,no_run
# use eris_rust::voice::{AudioSource, PlayOptions, VoiceConnection};
# fn run(connection: &VoiceConnection, stream: AudioSource) -> eris_rust::Result<()> {
connection.pause();
connection.resume();
connection.stop_playing();

// Change the volume on the fly. Costs some CPU, so turn it on when you start playing.
connection.play(
    stream,
    PlayOptions {
        inline_volume: true,
        ..PlayOptions::default()
    },
)?;
connection.set_volume(0.5)?;
# Ok(())
# }
```

The connection emits `Start` and `End` around each track, and `Error` when something fails, as
[`VoiceConnectionEvent`](crate::voice::VoiceConnectionEvent)s from `connection.subscribe()`.

## Receive audio

```rust,no_run
use eris_rust::voice::VoiceDataType;
# async fn run(connection: eris_rust::voice::VoiceConnection) {

let mut receiver = connection.receive(VoiceDataType::Pcm).subscribe(); // or VoiceDataType::Opus
while let Some(data) = receiver.recv().await {
    // data.data is 48 kHz stereo PCM from data.user_id, with its RTP timestamp and sequence
    println!("{} bytes from {:?}", data.data.len(), data.user_id);
}
# }
```

`SpeakingStart` and `SpeakingStop` tell you who is talking.

## One stream, many channels

To play the same audio in many channels, like a radio, use a
[`SharedStream`](crate::voice::SharedStream): it encodes once and sends to every connection added
to it.

```rust,no_run
use eris_rust::voice::{AudioSource, PlayOptions, SharedStream};
# fn run(connections: Vec<eris_rust::voice::VoiceConnection>) {

let radio = SharedStream::new();
for connection in connections {
    radio.add(connection);
}
radio.play(AudioSource::from("https://example.com/stream.mp3"), PlayOptions::default());
# }
```

## End-to-end encryption

A call is encrypted end to end as soon as two members are in it. Alone in a channel, the bot's
DAVE group waits for someone to join, and its audio frames are dropped rather than sent
unencrypted. `connection.dave_session()` tells whether the group can encrypt yet,
`connection.voice_privacy_code()` gives the code Discord shows in the call panel, and
`connection.get_verification_code(user_id).await` the code to compare with one member.

## Troubleshooting

- **No sound:** FFmpeg is not on the `PATH`, or the file is in a format it cannot read. `play`
  still returns `Ok(())`; the connection's `Error` events say why: "FFmpeg/avconv was not found on
  this system…" then "Unable to encode source" for a missing FFmpeg, "Command failed: …" with
  FFmpeg's own message for a file it cannot read.
- **`4017` when joining:** the `dave_encryption` option of
  [`JoinVoiceChannelOptions`](crate::voice::JoinVoiceChannelOptions) is off; Discord requires
  DAVE.
- **Choppy audio:** build in release mode (`cargo run --release`), and avoid `inline_volume` when
  you don't need it.
