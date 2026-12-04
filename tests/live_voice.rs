//! A run of voice against Discord with a test bot. Ignored by default; run it with the bot token
//! in the environment (never in a file of the repository) and FFmpeg on PATH:
//!
//! ```text
//! DISCORD_TOKEN=... cargo test --features voice --test live_voice -- --ignored --nocapture
//! ```
//!
//! In the first guild where it may manage channels, the bot creates two voice channels, joins
//! the first one (voice gateway, UDP, transport encryption and, when Discord asks for it, DAVE),
//! plays a tone through FFmpeg, PCM it generates itself through the Rust Opus encoder, and a
//! shared stream, moves to the second channel and plays again, then leaves. The channels are
//! deleted at the end, even when a check fails, and the ones an interrupted run left are deleted
//! first. Nothing is played in a channel other people may be in.
//!
//! Alone in an end-to-end encrypted call, the bot's DAVE group stays pending: Discord forms it
//! when another member joins. Until then the audio frames are dropped rather than sent
//! unencrypted, as Eris does, so nobody hears them. With `DISCORD_INTERACTIVE=1`, the run waits
//! after joining (5 minutes by default, `DISCORD_INTERACTIVE_WAIT` seconds) for someone to join
//! the first channel. It then checks that the group forms (voice privacy code), receives that
//! person's voice, decrypted and decoded, while they talk, and plays a tone they should hear.
#![cfg(feature = "voice")]

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use eris_rust::client::rest::CreateChannelOptions;
use eris_rust::constants::{ChannelType, Permissions};
use eris_rust::events::Event;
use eris_rust::id::{ChannelId, GuildId};
use eris_rust::voice::{
    AudioFormat, AudioSource, JoinVoiceChannelOptions, PlayOptions, SharedStream, SharedStreamEvent, VoiceConnection,
    VoiceConnectionEvent, VoiceDataType,
};
use eris_rust::{Client, ClientOptions};
use futures_util::FutureExt;
use tokio::sync::mpsc::UnboundedReceiver;

const PREFIX: &str = "eris-rust-voice-test";

async fn until<E, T>(events: &mut UnboundedReceiver<Arc<E>>, secs: u64, mut f: impl FnMut(&E) -> Option<T>) -> T {
    tokio::time::timeout(Duration::from_secs(secs), async {
        loop {
            let event = events.recv().await.expect("the emitter is alive");
            if let Some(found) = f(&event) {
                return found;
            }
        }
    })
    .await
    .expect("the event in time")
}

/// Prints the connection's diagnostics as they come.
fn log_events(vc: &VoiceConnection) {
    vc.events().on(|e| match e {
        VoiceConnectionEvent::Debug(m) => eprintln!("  voice debug: {m}"),
        VoiceConnectionEvent::Warn(m) => eprintln!("  voice warn: {m}"),
        VoiceConnectionEvent::Error(err) => eprintln!("  voice error: {err}"),
        VoiceConnectionEvent::DaveTransition {
            transition_id,
            protocol_version,
        } => eprintln!("  DAVE transition {transition_id} (protocol {protocol_version})"),
        _ => {}
    });
}

/// Plays a source on the connection and waits for its end; returns the frames sent.
async fn play(vc: &VoiceConnection, source: AudioSource, options: PlayOptions) -> u16 {
    let mut events = vc.subscribe();
    let before = vc.sequence();
    vc.play(source, options).expect("the connection plays");
    until(&mut events, 15, |e| {
        matches!(e, VoiceConnectionEvent::Start).then_some(())
    })
    .await;
    until(&mut events, 30, |e| match e {
        VoiceConnectionEvent::End => Some(()),
        VoiceConnectionEvent::Error(err) => panic!("playback error: {err}"),
        _ => None,
    })
    .await;
    vc.sequence().wrapping_sub(before)
}

/// `seconds` of a 440 Hz tone as 48 kHz stereo s16le PCM.
fn tone(seconds: usize) -> Vec<u8> {
    let mut pcm = Vec::with_capacity(48_000 * seconds * 4);
    for i in 0..48_000 * seconds {
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let sample = ((i as f64 * 440.0 * std::f64::consts::TAU / 48_000.0).sin() * 6000.0) as i16;
        for _ in 0..2 {
            pcm.extend_from_slice(&sample.to_le_bytes());
        }
    }
    pcm
}

fn lavfi_tone(seconds: u32) -> (AudioSource, PlayOptions) {
    (
        AudioSource::from(format!("sine=frequency=660:duration={seconds}")),
        PlayOptions {
            input_args: vec!["-f".into(), "lavfi".into()],
            ..PlayOptions::default()
        },
    )
}

/// Waits until the connection is ready and, when the call is end-to-end encrypted, has a DAVE
/// session. Its group only forms once another member is in the call.
async fn settled(vc: &VoiceConnection) {
    for _ in 0..100 {
        if vc.ready() && (vc.dave_protocol_version() == 0 || vc.has_dave_session()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "not settled: ready {}, DAVE protocol {}",
        vc.ready(),
        vc.dave_protocol_version()
    );
}

/// Waits until the DAVE group of an end-to-end encrypted call has formed; returns the voice
/// privacy code.
async fn group_formed(vc: &VoiceConnection, secs: u64) -> String {
    for _ in 0..secs * 10 {
        if let Some(code) = vc.voice_privacy_code() {
            return code;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("no DAVE group after {secs} s");
}

/// How long to wait for someone to join (`DISCORD_INTERACTIVE_WAIT`, in seconds; 300 by default).
fn interactive_wait() -> u64 {
    std::env::var("DISCORD_INTERACTIVE_WAIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300)
}

/// With someone in the call: the DAVE group, their voice received, a tone for them.
async fn with_someone(
    client: &Client,
    events: &mut UnboundedReceiver<Arc<Event>>,
    vc: &VoiceConnection,
    channel: ChannelId,
) {
    let bot = client.user().expect("the bot user").id;
    let name = client
        .get_channel(channel)
        .and_then(|c| c.name().map(str::to_string))
        .unwrap_or_default();
    let wait = interactive_wait();
    eprintln!("waiting {wait} s for someone to join the voice channel {name}");
    let person = until(events, wait, |e| match e {
        Event::VoiceChannelJoin { member, new_channel } if member.id != bot && new_channel.id() == channel => {
            Some(member.id)
        }
        _ => None,
    })
    .await;
    eprintln!("{person} joined");
    if vc.dave_protocol_version() != 0 {
        let code = group_formed(vc, 30).await;
        eprintln!("DAVE group formed; voice privacy code {code}");
        let verification = vc
            .get_verification_code(person)
            .await
            .expect("a verification code for the member");
        eprintln!("verification code of {person}: {verification}");
    }

    // Their voice: received, decrypted (transport, then DAVE) and decoded to PCM.
    let mut voice = vc.receive(VoiceDataType::Pcm).subscribe();
    eprintln!("talk now: waiting for 2 s of voice");
    let mut frames = 0;
    let mut loud = 0;
    until(&mut voice, 60, |data| {
        if data.user_id == Some(person) {
            frames += 1;
            if data
                .data
                .as_chunks::<2>()
                .0
                .iter()
                .any(|s| i16::from_le_bytes(*s).unsigned_abs() > 500)
            {
                loud += 1;
            }
        }
        (frames >= 100).then_some(())
    })
    .await;
    eprintln!("received {frames} frames of voice from {person}, {loud} of them above the silence");
    assert!(loud > 0, "decoded voice, not silence or noise");

    // A tone they should hear, end-to-end encrypted.
    eprintln!("playing a 3 s tone: it should be heard in the channel");
    let (source, options) = lavfi_tone(3);
    let frames = play(vc, source, options).await;
    assert!(frames >= 140);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs DISCORD_TOKEN, FFmpeg and the network"]
async fn a_bot_joins_plays_moves_and_leaves() {
    let token = std::env::var("DISCORD_TOKEN").expect("DISCORD_TOKEN is set");
    let token = if token.starts_with("Bot ") {
        token
    } else {
        format!("Bot {token}")
    };
    let client = Client::new(token, ClientOptions::default()).expect("valid options");
    let mut events = client.subscribe();
    client.connect().await.expect("the gateway answers");
    until(&mut events, 60, |e| matches!(e, Event::Ready).then_some(())).await;
    let me = client.user().expect("the bot user").id;
    let guild = client
        .guilds()
        .values()
        .into_iter()
        .find(|g| {
            g.permissions_of(me).is_ok_and(|p| {
                p.allow.contains(Permissions::MANAGE_CHANNELS)
                    && p.allow.contains(Permissions::VOICE_CONNECT)
                    && p.allow.contains(Permissions::VOICE_SPEAK)
            })
        })
        .expect("a guild where the bot may manage channels, connect and speak");
    eprintln!("ready; guild {} ({})", guild.name, guild.id);
    // Leftovers of an interrupted run.
    for c in guild.channels.values() {
        if c.name().is_some_and(|n| n.starts_with(PREFIX)) {
            let _ = client.delete_channel(c.id(), None).await;
        }
    }
    let mut created = Vec::new();
    for n in 1..=2 {
        let channel = client
            .create_channel(
                guild.id,
                &format!("{PREFIX}-{n}"),
                Some(ChannelType::GuildVoice),
                CreateChannelOptions::default(),
            )
            .await
            .expect("voice channel created");
        created.push(channel.id());
    }
    // Wait for the channels in the cache (CHANNEL_CREATE).
    for _ in 0..50 {
        if created.iter().all(|c| client.get_channel(*c).is_some()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    eprintln!("voice channels {created:?}");

    let outcome = AssertUnwindSafe(checks(&client, &mut events, guild.id, &created))
        .catch_unwind()
        .await;
    let _ = client.close_voice_connection(guild.id);
    for id in created {
        if let Err(e) = client.delete_channel(id, None).await {
            eprintln!("delete {id}: {e}");
        }
    }
    client.disconnect(Default::default());
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
    eprintln!("done");
}

async fn checks(client: &Client, events: &mut UnboundedReceiver<Arc<Event>>, guild: GuildId, channels: &[ChannelId]) {
    // Join: VOICE_STATE_UPDATE and VOICE_SERVER_UPDATE, then the voice gateway and UDP. The
    // connection is logged from its creation (VOICE_SERVER_UPDATE), before its gateway opens.
    let started = std::time::Instant::now();
    let watcher = {
        let manager = client.voice_connections().clone();
        tokio::spawn(async move {
            loop {
                if let Some(vc) = manager.get(guild) {
                    log_events(&vc);
                    return;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    };
    let vc = tokio::time::timeout(
        Duration::from_secs(20),
        client.join_voice_channel(channels[0], JoinVoiceChannelOptions::default()),
    )
    .await
    .expect("joined in time")
    .expect("joined");
    watcher.await.expect("the connection was logged");
    eprintln!(
        "joined in {:?}: mode {:?}, endpoint {:?}, DAVE protocol {}",
        started.elapsed(),
        vc.mode(),
        vc.endpoint(),
        vc.dave_protocol_version()
    );
    assert!(vc.ready() && vc.mode().is_some() && vc.ssrc().is_some());
    assert_eq!(vc.channel_id(), Some(channels[0]));
    assert_eq!(client.voice_connections().get(guild).map(|c| c.id()), Some(guild));
    settled(&vc).await;
    if vc.dave_protocol_version() != 0 {
        eprintln!("end-to-end encrypted; DAVE group pending until someone else joins");
    }
    if std::env::var("DISCORD_INTERACTIVE").as_deref() == Ok("1") {
        with_someone(client, events, &vc, channels[0]).await;
    }

    // Through FFmpeg, then PCM encoded in Rust.
    let (source, options) = lavfi_tone(2);
    let frames = play(&vc, source, options).await;
    eprintln!("FFmpeg tone: {frames} frames");
    assert!(frames >= 90, "about 100 frames of 20 ms, plus the silence");
    let pcm = tone(2);
    let frames = play(
        &vc,
        AudioSource::Reader(Box::new(std::io::Cursor::new(pcm))),
        PlayOptions {
            format: Some(AudioFormat::Pcm),
            ..PlayOptions::default()
        },
    )
    .await;
    eprintln!("Rust-encoded PCM: {frames} frames");
    assert!(frames >= 90);

    // A shared stream playing to the connection.
    let shared = SharedStream::new();
    shared.add(vc.clone());
    let mut stream_events = shared.subscribe();
    let before = vc.sequence();
    let (source, options) = lavfi_tone(1);
    shared.play(source, options);
    until(&mut stream_events, 30, |e| match e {
        SharedStreamEvent::End => Some(()),
        SharedStreamEvent::Error(err) => panic!("shared stream error: {err}"),
        SharedStreamEvent::Start => None,
    })
    .await;
    let frames = vc.sequence().wrapping_sub(before);
    eprintln!("shared stream: {frames} ticks");
    assert!(frames >= 45);
    shared.remove(&vc);

    // Moving to the other channel: the connection follows (and reconnects when Discord gives
    // another voice server).
    let mut vc_events = vc.subscribe();
    client
        .join_voice_channel(channels[1], JoinVoiceChannelOptions::default())
        .await
        .expect("moved");
    let bot = client.user().unwrap().id;
    until(events, 20, |e| match e {
        Event::VoiceChannelSwitch { member, .. } if member.id == bot => Some(()),
        _ => None,
    })
    .await;
    let reconnected = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(e) = vc_events.recv().await
                && matches!(*e, VoiceConnectionEvent::Ready)
            {
                return;
            }
        }
    })
    .await
    .is_ok();
    settled(&vc).await;
    eprintln!("moved to {:?} (reconnected: {reconnected})", vc.channel_id());
    assert_eq!(vc.channel_id(), Some(channels[1]));
    let (source, options) = lavfi_tone(1);
    let frames = play(&vc, source, options).await;
    assert!(frames >= 45);

    // Leaving: the connection is closed and forgotten.
    client.leave_voice_channel(channels[1]).expect("left");
    assert!(client.voice_connections().get(guild).is_none());
    until(events, 20, |e| match e {
        Event::VoiceChannelLeave { member, .. } if member.id == bot => Some(()),
        _ => None,
    })
    .await;
    assert!(!vc.ready() && vc.channel_id().is_none());
    eprintln!("left");
}
