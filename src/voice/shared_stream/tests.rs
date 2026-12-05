//! A shared stream played to connections of the simulated voice server.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::{SharedStream, SharedStreamEvent};
use crate::gateway::test_support::MockSocket;
use crate::id::GuildId;
use crate::voice::test_support::{Connected, GUILD, VoiceServer, connected, until as until_vc};
use crate::voice::voice_connection::{
    ConverterCommand, EncryptionMode, VoiceConnection, VoiceConnectionEvent, VoiceConnectionOptions,
};
use crate::voice::{AudioFormat, AudioSource, PlayOptions};

/// Waits for a stream event (5 seconds at most).
async fn until(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<SharedStreamEvent>>,
    mut f: impl FnMut(&SharedStreamEvent) -> bool,
) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(e) = rx.recv().await {
            if f(&e) {
                return;
            }
        }
    })
    .await
    .expect("the event within 5 s");
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<SharedStreamEvent>>) -> Vec<Arc<SharedStreamEvent>> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        out.push(e);
    }
    out
}

/// The speaking flags sent so far.
fn speakings(socket: &mut MockSocket) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    while let Ok(p) = socket.incoming.try_recv() {
        if p["op"] == 5 {
            out.push(p["d"]["speaking"].clone());
        }
    }
    out
}

/// The audio payloads the server receives until `n` arrived, with their sequence and timestamp.
async fn frames(server: &VoiceServer, n: usize) -> Vec<(u16, u32, Vec<u8>)> {
    let mut out = Vec::new();
    while out.len() < n {
        let (packet, _) = server.recv_udp().await;
        if packet.len() <= 4 {
            continue;
        }
        let (header, payload) = VoiceServer::open_rtp(EncryptionMode::Aes256GcmRtpsize, &packet).expect("decrypts");
        out.push((
            u16::from_be_bytes([header[2], header[3]]),
            u32::from_be_bytes([header[4], header[5], header[6], header[7]]),
            payload,
        ));
    }
    out
}

/// A ready connection of another guild than the test guild, with its server and socket.
async fn ready_in(guild: u64) -> (VoiceServer, VoiceConnection, MockSocket) {
    let server = VoiceServer::start().await;
    let vc = VoiceConnection::new(GuildId::new(guild), VoiceConnectionOptions::default());
    vc.set_insecure();
    let mut events = vc.subscribe();
    vc.connect(server.data());
    let mut socket = server.accept().await;
    server.handshake(&mut socket, EncryptionMode::Aes256GcmRtpsize, 0).await;
    until_vc(&mut events, |e| matches!(e, VoiceConnectionEvent::Ready).then_some(())).await;
    (server, vc, socket)
}

fn packets(timeout: i64) -> PlayOptions {
    PlayOptions {
        format: Some(AudioFormat::OpusPackets),
        voice_data_timeout: Some(timeout),
        ..PlayOptions::default()
    }
}

// parity: SharedStream.constructor:defaults, SharedStream.constructor:connections, SharedStream.constructor:converter, SharedStream.constructor:piper, SharedStream.constructor:piper-errors, SharedStream.constructor:libopus, SharedStream.constructor:state, SharedStream.get:volume:piper, SharedStream.setVolume:piper, SharedStream.[util.inspect.custom]:debug, SharedStream.play:encode-failure, SharedStream.stopPlaying:ended
#[tokio::test]
async fn constructor() {
    let stream = SharedStream::new();
    assert_eq!(
        (
            stream.sampling_rate(),
            stream.frame_duration(),
            stream.channels(),
            stream.bitrate()
        ),
        (48000, 20, 2, 64000)
    );
    assert!(stream.voice_connections().is_empty());
    assert!(stream.ended() && !stream.playing() && !stream.speaking() && stream.current().is_none());
    // The player uses the converter of the machine and the stream's encoder settings.
    let converter = ConverterCommand::get();
    assert_eq!(stream.piper().converter_command(), converter.cmd.as_deref());
    assert_eq!(stream.piper().libopus(), converter.libopus);
    assert_eq!(stream.piper().opus_factory()().unwrap().bitrate(), 64000);
    // Eris's writable samplingRate, frameDuration and channels: the next playback's defaults
    // and its encoder's.
    stream.set_sampling_rate(24000);
    stream.set_frame_duration(40);
    stream.set_channels(1);
    assert_eq!(
        (stream.sampling_rate(), stream.frame_duration(), stream.channels()),
        (24000, 40, 1)
    );
    assert!(stream.piper().opus_factory()().is_ok());
    stream.set_sampling_rate(48000);
    stream.set_frame_duration(20);
    stream.set_channels(2);
    // Its errors are the stream's.
    let mut events = stream.subscribe();
    stream
        .piper()
        .stop(Some(crate::error::Error::Voice("player failed".into())), None);
    let e = events.try_recv().unwrap();
    assert!(matches!(&*e, SharedStreamEvent::Error(err) if err.to_string() == "player failed"));
    // The volume is the player's.
    assert!((stream.volume() - 1.0).abs() < f64::EPSILON);
    stream.set_volume(0.25).unwrap();
    assert!((stream.volume() - 0.25).abs() < f64::EPSILON);
    assert!(format!("{stream:?}").starts_with("SharedStream { connections: [], ended: true"));
    // A source the player cannot encode.
    stream.play(
        AudioSource::from("x.mp3"),
        PlayOptions {
            format: Some(AudioFormat::Unknown("mp3".into())),
            ..PlayOptions::default()
        },
    );
    tokio::time::sleep(Duration::from_millis(20)).await;
    let errors: Vec<String> = drain(&mut events)
        .iter()
        .filter_map(|e| match &**e {
            SharedStreamEvent::Error(err) => Some(err.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(errors, vec!["Unrecognized format", "Unable to encode source"]);
    assert!(stream.ended() && !stream.playing());
    // Already ended: stopping does nothing.
    stream.stop_playing();
    assert!(drain(&mut events).is_empty());
}

// parity: SharedStream.add:add, SharedStream.add:speaking-ready, SharedStream.add:speaking-later, SharedStream.remove:remove, SharedStream.setSpeaking:changed, SharedStream.setSpeaking:same
#[tokio::test]
async fn connections_and_speaking() {
    let stream = SharedStream::new();
    let Connected { vc, mut socket, .. } = connected().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    speakings(&mut socket);
    // A ready connection gets the stream's speaking state at once.
    assert_eq!(stream.add(vc.clone()).id(), vc.id());
    assert_eq!(stream.voice_connections().len(), 1);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(speakings(&mut socket), vec![json!(0)]);
    // A change goes to every connection; the same value does nothing.
    stream.set_speaking(true);
    stream.set_speaking(true);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(speakings(&mut socket), vec![json!(1)]);
    assert!(stream.speaking() && vc.speaking() == 1);
    // A connection not ready yet gets it once ready.
    let server = VoiceServer::start().await;
    let later = VoiceConnection::new(GuildId::new(GUILD + 1), VoiceConnectionOptions::default());
    later.set_insecure();
    let mut events = later.subscribe();
    stream.add(later.clone());
    later.connect(server.data());
    let mut other = server.accept().await;
    server.handshake(&mut other, EncryptionMode::Aes256GcmRtpsize, 0).await;
    until_vc(&mut events, |e| matches!(e, VoiceConnectionEvent::Ready).then_some(())).await;
    // The connection sends speaking 0 itself when ready, then the stream's state follows.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(speakings(&mut other), vec![json!(0), json!(1)]);
    assert_eq!(later.speaking(), 1);
    // Removing returns the connection; a second time, nothing.
    assert_eq!(stream.remove(&vc).map(|c| c.id()), Some(vc.id()));
    assert!(stream.remove(&vc).is_none());
}

// parity: SharedStream.play:format-default, SharedStream.play:voice-data-timeout-default, SharedStream.play:inline-volume, SharedStream.play:args-default, SharedStream.play:sampling-default, SharedStream.play:frame-size, SharedStream.play:pcm-size, SharedStream.play:state, SharedStream.play:start-event, SharedStream.play:options-default, SharedStream._send:counters, SharedStream._send:packet, SharedStream._send:send, SharedStream._send:schedule, SharedStream._send:finished, SharedStream._incrementSequences:wrap, SharedStream._incrementTimestamps:wrap, SharedStream.stopPlaying:timer, SharedStream.stopPlaying:piper, SharedStream.stopPlaying:speaking, SharedStream.stopPlaying:end-event
#[tokio::test]
async fn plays_to_every_connection() {
    let stream = SharedStream::new();
    let a = connected().await;
    let (b_server, b_vc, _b_socket) = ready_in(GUILD + 1).await;
    frames(&a.server, 1).await;
    frames(&b_server, 1).await;
    stream.add(a.vc.clone());
    stream.add(b_vc.clone());
    assert_eq!(stream.voice_connections().len(), 2);
    let mut events = stream.subscribe();
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    for i in 0..5 {
        tx.send(format!("packet-{i}").into_bytes()).await.unwrap();
    }
    drop(tx);
    let started = std::time::Instant::now();
    stream.play(
        AudioSource::Packets(rx),
        PlayOptions {
            format: Some(AudioFormat::OpusPackets),
            ..PlayOptions::default()
        },
    );
    assert!(stream.playing() && !stream.ended());
    let current = stream.current().expect("a playback");
    assert_eq!(current.options.frame_duration, Some(20));
    assert_eq!(current.options.frame_size, Some(960));
    assert_eq!(current.options.pcm_size, Some(3840));
    assert_eq!(current.options.voice_data_timeout, Some(2000));
    assert_eq!(current.options.sampling_rate, Some(48000));
    assert!(!current.options.inline_volume && current.options.input_args.is_empty());
    assert!(current.options.encoder_args.is_empty());
    until(&mut events, |e| matches!(e, SharedStreamEvent::Start)).await;
    // Both connections get the same packets, each with its own counters.
    let expected: Vec<Vec<u8>> = (0..5).map(|i| format!("packet-{i}").into_bytes()).collect();
    for server in [&a.server, &b_server] {
        let got = frames(server, 5).await;
        assert_eq!(got.iter().map(|f| f.2.clone()).collect::<Vec<_>>(), expected);
        for pair in got.windows(2) {
            assert_eq!(pair[1].0, pair[0].0.wrapping_add(1));
            assert_eq!(pair[1].1, pair[0].1.wrapping_add(960));
        }
    }
    // The source is done: the playback stops.
    until(&mut events, |e| matches!(e, SharedStreamEvent::End)).await;
    assert!(started.elapsed() >= Duration::from_millis(70), "paced at 20 ms");
    assert!(stream.ended() && !stream.playing() && !stream.speaking() && stream.current().is_none());
    assert_eq!(stream.piper().data_packet_count(), 0);
    // The counters wrap.
    a.vc.run(|ctx| {
        ctx.st.sequence = u16::MAX;
        ctx.st.timestamp = u32::MAX;
    });
    SharedStream::increment_sequences(std::slice::from_ref(&a.vc));
    SharedStream::increment_timestamps(std::slice::from_ref(&a.vc), 2);
    assert_eq!((a.vc.sequence(), a.vc.timestamp()), (0, 1));
}

// parity: SharedStream._send:buffering-first, SharedStream._send:buffering-wait, SharedStream._send:buffering-limit, SharedStream._send:counters, SharedStream._send:packet
#[tokio::test]
async fn buffering() {
    let stream = SharedStream::new();
    let Connected {
        server, vc, mut socket, ..
    } = connected().await;
    frames(&server, 1).await;
    stream.add(vc.clone());
    let mut events = stream.subscribe();
    // Without data, voiceDataTimeout 200 ms allows 3 buffering ticks: the first one schedules
    // the next frame normally, the others wait 4 frames and advance the timestamps by 3 more
    // frames; every tick advances the counters by one frame, the last one too.
    let (sequence, timestamp) = (vc.sequence(), vc.timestamp());
    let (tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(4);
    stream.play(AudioSource::Packets(rx), packets(200));
    until(&mut events, |e| matches!(e, SharedStreamEvent::End)).await;
    assert_eq!(vc.sequence(), sequence.wrapping_add(4));
    assert_eq!(vc.timestamp(), timestamp.wrapping_add(4 * 960 + 2 * 2880));
    drop(tx);
    // -1 waits for data as long as it takes; data ends the buffering, speaking again.
    tokio::time::sleep(Duration::from_millis(50)).await;
    speakings(&mut socket);
    let (tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(4);
    stream.play(AudioSource::Packets(rx), packets(-1));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(stream.playing(), "still waiting");
    let ticks = stream.current().unwrap().buffering_ticks;
    assert!(ticks >= 2, "{ticks}");
    assert_eq!(stream.current().unwrap().paused_time, 80 * (ticks - 1));
    tx.send(b"late".to_vec()).await.unwrap();
    let got = frames(&server, 1).await;
    assert_eq!(got[0].2, b"late");
    assert!(stream.speaking());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(speakings(&mut socket), vec![json!(1)]);
    stream.stop_playing();
    assert!(!stream.speaking() && stream.ended());
    drop(tx);
}

#[tokio::test]
async fn a_connection_added_again_after_its_ready_hook_fired_is_hooked_again() {
    // Eris registers a once("ready") listener on every add of a connection that is not ready.
    let stream = SharedStream::new();
    let vc = crate::voice::test_support::connection(crate::voice::VoiceConnectionOptions {
        shared: true,
        ..Default::default()
    });
    assert!(!vc.ready());
    stream.add(vc.clone());
    let hooked = |s: &SharedStream| {
        s.state()
            .connections
            .get(&GuildId::new(GUILD))
            .unwrap()
            .ready_hook
            .is_some()
    };
    assert!(hooked(&stream));
    vc.events().emit(VoiceConnectionEvent::Ready);
    assert!(!hooked(&stream), "the spent hook is forgotten");
    stream.add(vc.clone());
    assert!(hooked(&stream), "a new hook for the next ready");
}

#[test]
fn the_bitrate_is_settable() {
    // Eris's bitrate is a writable property, read when the next encoder is made.
    let stream = SharedStream::new();
    assert_eq!(stream.bitrate(), 64000);
    stream.set_bitrate(96000);
    assert_eq!(stream.bitrate(), 96000);
    let vc = crate::voice::test_support::connection(crate::voice::VoiceConnectionOptions::default());
    vc.set_bitrate(-1);
    assert_eq!(vc.bitrate(), -1);
}

#[tokio::test]
async fn ending_a_playback_leaves_a_pipeline_started_meanwhile() {
    // A play on another thread starts its pipeline just as the ending playback is torn down:
    // only the ending playback's pipeline stops.
    use crate::voice::voice_connection::{CHANNELS, FRAME_DURATION, SAMPLING_RATE};
    let stream = SharedStream::new();
    let (_tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(4);
    stream.play(AudioSource::Packets(rx), packets(-1));
    let playback = stream.state().playback;
    // The playback's source is done (the frame timer is about to find it so), and the racing
    // play's encode runs before it takes the stream's lock.
    let old = stream.inner.piper.generation();
    stream.inner.piper.stop(None, Some(old));
    assert!(!stream.inner.piper.encoding());
    let (_tx2, rx2) = tokio::sync::mpsc::channel::<Vec<u8>>(4);
    let options = packets(-1).resolved(SAMPLING_RATE, FRAME_DURATION, CHANNELS);
    assert!(stream.inner.piper.encode(AudioSource::Packets(rx2), &options));
    let newer = stream.inner.piper.generation();
    stream.stop_playback(Some(playback));
    assert!(stream.ended());
    assert!(stream.inner.piper.encoding(), "the newer pipeline keeps running");
    assert_eq!(stream.inner.piper.generation(), newer);
}
