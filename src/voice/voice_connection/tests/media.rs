//! Playback, sending and receiving voice.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::gateway::test_support::MockSocket;
use crate::id::{ChannelId, UserId};
use crate::voice::piper::tests::ogg_pages;
use crate::voice::test_support::{
    Connected, RtpPacket, SSRC, VoiceServer, connected, connected_with, connection, drain, until,
};
use crate::voice::voice_connection::{EncryptionMode, VoiceConnectionEvent, VoiceConnectionOptions};
use crate::voice::{AudioFormat, AudioSource, PlayOptions, VoiceDataType};

fn ogg(n: usize) -> AudioSource {
    AudioSource::Reader(Box::new(crate::voice::piper::tests::ChunkReader::new(ogg_pages(n))))
}

fn ogg_options() -> PlayOptions {
    PlayOptions {
        format: Some(AudioFormat::Ogg),
        ..PlayOptions::default()
    }
}

fn errors(events: &[Arc<VoiceConnectionEvent>]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &**e {
            VoiceConnectionEvent::Error(err) => Some(err.to_string()),
            _ => None,
        })
        .collect()
}

fn warns(events: &[Arc<VoiceConnectionEvent>]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &**e {
            VoiceConnectionEvent::Warn(w) => Some(w.clone()),
            _ => None,
        })
        .collect()
}

/// The audio packets the server receives until `n` arrived: (sequence, timestamp, payload).
async fn frames(server: &VoiceServer, mode: EncryptionMode, n: usize) -> Vec<(u16, u32, Vec<u8>)> {
    let mut out = Vec::new();
    while out.len() < n {
        let (packet, _) = server.recv_udp().await;
        if packet.len() <= 4 {
            continue;
        }
        let (header, payload) = VoiceServer::open_rtp(mode, &packet).expect("decrypts");
        assert_eq!(&header[..2], &[0x80, 0x78]);
        assert_eq!(&header[8..12], &SSRC.to_be_bytes());
        out.push((
            u16::from_be_bytes([header[2], header[3]]),
            u32::from_be_bytes([header[4], header[5], header[6], header[7]]),
            payload,
        ));
    }
    out
}

/// The speaking flags sent so far.
fn speakings(socket: &mut MockSocket) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    while let Ok(p) = socket.incoming.try_recv() {
        if p["op"] == 5 {
            out.push(p["d"].clone());
        }
    }
    out
}

// parity: VoiceConnection.play:encode-failure, VoiceConnection.stopPlaying:piper
#[test]
fn hooks_may_call_back_into_the_connection() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let call = runtime.block_on(async {
        let call = connected().await;
        let (v, s) = (call.vc.clone(), Arc::clone(&seen));
        call.vc.events().on(move |e| {
            if let VoiceConnectionEvent::Error(err) = e {
                let playing = v.playing();
                s.lock().unwrap().push((err.to_string(), playing));
            }
        });
        let (v, s) = (call.vc.clone(), Arc::clone(&seen));
        call.vc.piper().unwrap().events().on(move |e| {
            if matches!(e, crate::voice::PiperEvent::Stop) {
                let playing = v.playing();
                s.lock().unwrap().push(("stop".to_string(), playing));
            }
        });
        let packets = PlayOptions {
            format: Some(AudioFormat::OpusPackets),
            ..PlayOptions::default()
        };
        let (tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        call.vc.play(AudioSource::Packets(rx), packets).unwrap();
        (call, tx)
    });
    // A second source is refused, then the playback stops; the hooks read the connection
    // meanwhile. A std channel waits for it, so that a deadlock fails the test rather than
    // hanging it.
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let (v, handle) = (call.0.vc.clone(), runtime.handle().clone());
    std::thread::spawn(move || {
        let _runtime = handle.enter();
        v.play(ogg(1), ogg_options()).unwrap();
        v.stop_playing();
        let _ = done_tx.send(());
    });
    let finished = done_rx.recv_timeout(Duration::from_secs(5)).is_ok();
    if finished {
        runtime.block_on(async move { drop(call) });
    } else {
        std::mem::forget(call);
    }
    runtime.shutdown_background();
    assert!(finished, "a hook calling back into the connection deadlocked");
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            ("Already encoding".to_string(), true),
            ("Unable to encode source".to_string(), true),
            ("stop".to_string(), false)
        ]
    );
}

// parity: VoiceConnection.play:defaults, VoiceConnection.play:state, VoiceConnection.play:options-default, VoiceConnection._send:packet, VoiceConnection._send:send, VoiceConnection._send:schedule, VoiceConnection._send:finished, VoiceConnection.stopPlaying:timer, VoiceConnection.stopPlaying:piper, VoiceConnection.stopPlaying:silence, VoiceConnection.stopPlaying:end, VoiceConnection.sendAudioFrame:counters, VoiceConnection._sendAudioFrame:header, VoiceConnection._sendAudioFrame:nonce, VoiceConnection._sendAudioFrame:packet, VoiceConnection._sendAudioFrame:send, VoiceConnection.resume:playing, VoiceConnection.sendUDPPacket:send
#[tokio::test]
async fn plays_a_stream() {
    let Connected {
        server,
        vc,
        mut socket,
        mut events,
        ..
    } = connected().await;
    frames(&server, EncryptionMode::Aes256GcmRtpsize, 1).await;
    drain(&mut events);
    let started = std::time::Instant::now();
    vc.play(ogg(5), ogg_options()).unwrap();
    assert!(vc.playing() && !vc.ended());
    let current = vc.current().expect("a playback");
    // Eris's defaults, from the connection.
    assert_eq!(current.options.frame_duration, Some(20));
    assert_eq!(current.options.frame_size, Some(960));
    assert_eq!(current.options.pcm_size, Some(3840));
    assert_eq!(current.options.voice_data_timeout, Some(2000));
    assert_eq!(current.options.sampling_rate, Some(48000));
    until(&mut events, |e| matches!(e, VoiceConnectionEvent::Start).then_some(())).await;
    // The playback resumes on READY: speaking 1 comes with the first frame.
    let got = frames(&server, EncryptionMode::Aes256GcmRtpsize, 10).await;
    let payloads: Vec<Vec<u8>> = got.iter().map(|f| f.2.clone()).collect();
    let expected: Vec<Vec<u8>> = (0..5).map(|i| format!("packet-{i}").into_bytes()).collect();
    assert_eq!(&payloads[..5], &expected[..]);
    // Then 5 silence frames.
    assert!(payloads[5..].iter().all(|p| p == &[0xF8, 0xFF, 0xFE]));
    // Sequence +1 per frame (the silence frame of READY was sequence 1), timestamp +960 per
    // frame once frames flow (a buffering tick before the first one adds 3 frames).
    for (i, (seq, _, _)) in got.iter().enumerate() {
        assert_eq!(*seq, u16::try_from(i + 2).unwrap());
    }
    assert_eq!((got[0].1 - 960 * 2) % 2880, 0);
    for pair in got.windows(2) {
        assert_eq!(pair[1].1 - pair[0].1, 960);
    }
    // Frames are paced at 20 ms.
    assert!(
        started.elapsed() >= Duration::from_millis(70),
        "{:?}",
        started.elapsed()
    );
    until(&mut events, |e| matches!(e, VoiceConnectionEvent::End).then_some(())).await;
    assert!(!vc.playing() && vc.ended() && vc.current().is_none());
    assert_eq!(vc.piper().unwrap().data_packet_count(), 0);
    // Speaking while frames flow, not speaking at the end.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let flags: Vec<_> = speakings(&mut socket).iter().map(|d| d["speaking"].clone()).collect();
    assert!(flags.contains(&json!(1)), "{flags:?}");
    assert_eq!(flags.last(), Some(&json!(0)));
}

// parity: VoiceConnection.play:shared, VoiceConnection.play:not-ready, VoiceConnection.play:encode-failure, VoiceConnection.setVolume:piper, VoiceConnection.setVolume:shared, VoiceConnection.stopPlaying:ended, VoiceConnection.stopPlaying:never-played
#[tokio::test]
async fn refused_playbacks() {
    let shared = connection(VoiceConnectionOptions {
        shared: true,
        ..Default::default()
    });
    assert_eq!(
        shared.play(ogg(1), ogg_options()).unwrap_err().to_string(),
        "Cannot play stream on shared voice connection"
    );
    assert_eq!(
        shared.set_volume(1.0).unwrap_err().to_string(),
        "Cannot set volume on shared voice connection"
    );
    let idle = connection(VoiceConnectionOptions::default());
    assert_eq!(
        idle.play(ogg(1), ogg_options()).unwrap_err().to_string(),
        "Not ready yet"
    );
    // Stopping before any playback emits nothing (Eris emits end).
    let mut events = idle.subscribe();
    idle.stop_playing();
    assert!(drain(&mut events).is_empty());
    idle.set_volume(0.5).unwrap();
    assert_eq!(idle.volume(), Some(0.5));
    let Connected {
        vc,
        mut events,
        socket: _socket,
        ..
    } = connected().await;
    vc.play(
        AudioSource::from("x.mp3"),
        PlayOptions {
            format: Some(AudioFormat::Unknown("mp3".into())),
            ..PlayOptions::default()
        },
    )
    .unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(
        errors(&drain(&mut events)),
        vec!["Unrecognized format", "Unable to encode source"]
    );
    assert!(!vc.playing());
    // While playing, another source is refused.
    let (_tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
    let packets = PlayOptions {
        format: Some(AudioFormat::OpusPackets),
        ..PlayOptions::default()
    };
    vc.play(AudioSource::Packets(rx), packets.clone()).unwrap();
    vc.play(ogg(1), ogg_options()).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(
        errors(&drain(&mut events)),
        vec!["Already encoding", "Unable to encode source"]
    );
    vc.stop_playing();
    let ended: Vec<_> = drain(&mut events);
    assert_eq!(
        ended
            .iter()
            .filter(|e| matches!(***e, VoiceConnectionEvent::End))
            .count(),
        1
    );
    // Ended: a second stop does nothing.
    vc.stop_playing();
    assert!(drain(&mut events).is_empty());
}

// parity: VoiceConnection._send:buffering, VoiceConnection._send:buffering-limit, VoiceConnection.pause:paused, VoiceConnection.pause:timer, VoiceConnection.resume:paused, VoiceConnection.resume:idle, VoiceConnection.setSpeaking:value, VoiceConnection.setSpeaking:payload, VoiceConnection.setSpeaking:delay-default
#[tokio::test]
async fn buffering_pause_and_resume() {
    let Connected {
        server,
        vc,
        mut socket,
        mut events,
        ..
    } = connected().await;
    frames(&server, EncryptionMode::Aes256GcmRtpsize, 1).await;
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let options = PlayOptions {
        format: Some(AudioFormat::OpusPackets),
        voice_data_timeout: Some(400),
        ..PlayOptions::default()
    };
    vc.play(AudioSource::Packets(rx), options).unwrap();
    // No data: each tick waits 4 frames, counted as paused time; the timestamp advances by 3
    // frames per tick, the sequence does not.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (current, sequence, timestamp) =
        vc.run(|ctx| (ctx.st.current.clone().unwrap(), ctx.st.sequence, ctx.st.timestamp));
    assert!(current.buffering_ticks >= 1);
    assert_eq!(current.paused_time, 80 * current.buffering_ticks);
    assert_eq!(sequence, 1);
    assert_eq!(timestamp, 960 + 2880 * u32::try_from(current.buffering_ticks).unwrap());
    // Data again: the frame goes out.
    tx.send(b"late".to_vec()).await.unwrap();
    let got = frames(&server, EncryptionMode::Aes256GcmRtpsize, 1).await;
    assert_eq!(got[0].2, b"late");
    // Paused: no frame; resumed: frames again, the pause counted.
    vc.pause();
    assert!(vc.paused());
    let paused_at = vc.current().unwrap().paused_timestamp;
    assert!(paused_at > 0);
    vc.pause();
    assert_eq!(
        vc.current().unwrap().paused_timestamp,
        paused_at,
        "only the first pause is recorded"
    );
    let before = vc.current().unwrap().paused_time;
    tx.send(b"after".to_vec()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(vc.sequence(), got[0].0, "nothing sent while paused");
    vc.resume();
    assert!(!vc.paused());
    let got = frames(&server, EncryptionMode::Aes256GcmRtpsize, 1).await;
    assert_eq!(got[0].2, b"after");
    assert!(vc.current().unwrap().paused_time >= before + 100);
    // Waiting longer than voiceDataTimeout stops the playback.
    until(&mut events, |e| matches!(e, VoiceConnectionEvent::End).then_some(())).await;
    // Without playback, resume sends speaking 0; flags and delay pass as given.
    tokio::time::sleep(Duration::from_millis(50)).await;
    speakings(&mut socket);
    vc.resume();
    vc.set_speaking(5, 7);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let flags = speakings(&mut socket);
    assert_eq!(
        flags,
        vec![
            json!({ "speaking": 0, "delay": 0, "ssrc": SSRC }),
            json!({ "speaking": 5, "delay": 7, "ssrc": SSRC })
        ]
    );
    assert_eq!(vc.speaking(), 5);
    drop(tx);
}

// parity: VoiceConnection.sendAudioFrame:frame-size-default, VoiceConnection.sendAudioFrame:send, VoiceConnection._sendAudioFrame:no-key, VoiceConnection.sendUDPPacket:error, VoiceConnection.heartbeat:payload, VoiceConnection.heartbeat:keep-alive, VoiceConnection.sendWS:open, VoiceConnection.sendWS:payload, VoiceConnection.sendWS:debug, VoiceConnection.sendWSBinary:open, VoiceConnection.sendWSBinary:payload, VoiceConnection.sendWSBinary:debug
#[tokio::test]
async fn sending() {
    // Without session key or socket, nothing is sent.
    let idle = connection(VoiceConnectionOptions::default());
    idle.send_audio_frame(b"x", None);
    assert_eq!((idle.sequence(), idle.timestamp()), (1, 960));
    idle.send_ws(crate::constants::VoiceOpcode::Speaking, json!({}));
    idle.send_ws_binary(crate::constants::VoiceOpcode::DaveMlsKeyPackage, b"kp");
    let Connected {
        server,
        vc,
        mut socket,
        mut events,
        ..
    } = connected_with(
        VoiceConnectionOptions::default(),
        EncryptionMode::XChaCha20Poly1305Rtpsize,
        0,
    )
    .await;
    frames(&server, EncryptionMode::XChaCha20Poly1305Rtpsize, 1).await;
    drain(&mut events);
    vc.send_audio_frame(b"frame", Some(480));
    let got = frames(&server, EncryptionMode::XChaCha20Poly1305Rtpsize, 1).await;
    assert_eq!(got[0], (2, 960 + 480, b"frame".to_vec()));
    // The connection's own header carries the counters of the last frame (Eris's sendHeader).
    let header = vc.send_header();
    assert_eq!(
        (&header[2..4], &header[4..8]),
        (&2u16.to_be_bytes()[..], &(960u32 + 480).to_be_bytes()[..])
    );
    // The heartbeat acknowledges the sequence and keeps the NAT mapping alive.
    vc.heartbeat();
    let beat = socket.recv_op(3).await;
    assert_eq!(beat["d"]["seq_ack"], 3);
    let (keep_alive, _) = server.recv_udp().await;
    assert_eq!(keep_alive, [0x80, 0xC8, 0x00, 0x00]);
    vc.send_ws(crate::constants::VoiceOpcode::Resume, json!({ "token": "t", "x": 1 }));
    assert_eq!(socket.recv_op(7).await["d"], json!({ "token": "t", "x": 1 }));
    vc.send_ws_binary(crate::constants::VoiceOpcode::DaveMlsKeyPackage, b"kp");
    let binary = socket.recv().await;
    assert_eq!(binary["binary"], "1a6b70");
    let all = drain(&mut events);
    let debug: Vec<String> = all
        .iter()
        .filter_map(|e| match &**e {
            VoiceConnectionEvent::Debug(d) => Some(d.clone()),
            _ => None,
        })
        .collect();
    assert!(
        debug.contains(&"{\"op\":7,\"d\":{\"token\":\"[REDACTED]\",\"x\":1}}".to_string()),
        "{debug:?}"
    );
    assert!(debug.contains(&"Sent binary opcode 26 (2 bytes)".to_string()));
    // A failed send (here an oversized datagram) is dropped, as Node's dgram without callback.
    vc.send_udp_packet(&vec![0u8; 70_000]);
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(errors(&drain(&mut events)).is_empty());
    // An invalid target (an IPv6 address for the IPv4 socket) is reported, as Node emits a failed
    // lookup on the socket; a failed delivery would not be.
    vc.run(|ctx| ctx.st.udp.as_mut().unwrap().target = "[::1]:9".parse().unwrap());
    vc.send_udp_packet(b"x");
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(errors(&drain(&mut events)).len(), 1);
}

// parity: VoiceConnection.switchChannel:same, VoiceConnection.switchChannel:channel, VoiceConnection.switchChannel:reactive, VoiceConnection.switchChannel:requested, VoiceConnection._closeUDP:close, VoiceConnection._closeUDP:error, VoiceConnection._closeUDP:none, VoiceConnection._destroy:decoders, VoiceConnection._destroy:piper, VoiceConnection._destroy:receive
#[tokio::test]
async fn channels_sockets_and_destroy() {
    let (_client, shard, _shard_events) = crate::gateway::test_support::test_shard();
    let mut shard_sent = crate::gateway::test_support::attach(&shard);
    let vc = connection(VoiceConnectionOptions {
        shard: Some(shard.clone()),
        ..Default::default()
    });
    vc.switch_channel(Some(ChannelId::new(5)), false);
    vc.switch_channel(Some(ChannelId::new(5)), false);
    vc.switch_channel(Some(ChannelId::new(6)), true);
    assert_eq!(vc.channel_id(), Some(ChannelId::new(6)));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let packets = crate::gateway::test_support::sent(&mut shard_sent);
    assert_eq!(packets.len(), 1, "only the requested change is sent: {packets:?}");
    assert_eq!(packets[0]["d"]["channel_id"], "5");
    // Reported without channel while reconnecting: the connection ends.
    let mut events = vc.subscribe();
    vc.run(|ctx| ctx.st.reconnecting = true);
    vc.switch_channel(None, true);
    assert!(
        drain(&mut events)
            .iter()
            .any(|e| matches!(**e, VoiceConnectionEvent::Disconnect(None)))
    );
    // Closing the UDP socket forgets it; without socket nothing happens.
    let Connected { vc, .. } = connected().await;
    vc.run(|ctx| ctx.close_udp());
    assert!(!vc.has_udp_socket());
    vc.run(|ctx| ctx.close_udp());
    // Destroying frees the decoders, the player and the receive streams.
    let stream = vc.receive(VoiceDataType::Pcm);
    vc.run(|ctx| {
        ctx.st.decoders.insert(
            Some(UserId::new(9)),
            crate::util::opus::create_opus(48000, 2, 64000).unwrap(),
        )
    });
    vc.destroy();
    assert!(vc.piper().is_none() && vc.decoder_users().is_empty());
    assert!(vc.receive_stream_pcm().is_none());
    drop(stream);
}

/// Receives one packet through a ready connection listening to PCM and Opus.
// parity: VoiceConnection.receive:pcm, VoiceConnection.receive:opus, VoiceConnection.receive:returns, VoiceConnection.receive:unsupported, VoiceConnection.registerReceiveEventHandler:no-socket, VoiceConnection.registerReceiveEventHandler:listen, VoiceConnection._onUDPMessage:user, VoiceConnection._onUDPMessage:opus, VoiceConnection._onUDPMessage:pcm, VoiceConnection._onUDPMessage:unknown-user-decoder, VoiceConnection._onUDPMessage:pcm-no-decoders, VoiceConnection._decryptPacket:aes, VoiceConnection._decryptPacket:nonce
#[tokio::test]
async fn receives_voice() {
    // Before the socket exists, a stream waits for it.
    let early = connection(VoiceConnectionOptions {
        opus_only: true,
        ..Default::default()
    });
    let pcm = early.receive(VoiceDataType::Pcm);
    assert_eq!(early.receive(VoiceDataType::Pcm), pcm);
    assert_eq!(pcm.kind(), VoiceDataType::Pcm);
    let Connected {
        server,
        vc,
        socket,
        client,
        ..
    } = connected_with(
        VoiceConnectionOptions {
            opus_only: true,
            ..Default::default()
        },
        EncryptionMode::Aes256GcmRtpsize,
        0,
    )
    .await;
    let opus_stream = vc.receive(VoiceDataType::Opus);
    let pcm_stream = vc.receive(VoiceDataType::Pcm);
    assert_eq!(vc.receive(VoiceDataType::Opus), opus_stream);
    let mut opus_rx = opus_stream.subscribe();
    let mut pcm_rx = pcm_stream.subscribe();
    // A packet of an unknown user, then one after SPEAKING mapped its SSRC.
    let mut encoder = crate::util::opus::create_opus(48000, 2, 64000).unwrap();
    let frame = encoder.encode(&crate::voice::piper::tests::tone(960), 960).unwrap();
    server
        .send_rtp(
            client,
            EncryptionMode::Aes256GcmRtpsize,
            &RtpPacket::new(10, 77, &frame),
        )
        .await;
    let first = tokio::time::timeout(Duration::from_secs(5), opus_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.data, frame);
    assert_eq!((first.user_id, first.sequence, first.timestamp), (None, 10, 9600));
    let decoded = tokio::time::timeout(Duration::from_secs(5), pcm_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(decoded.data.len(), 3840);
    socket.send(json!({ "op": 5, "d": { "ssrc": 77, "user_id": "12", "speaking": 1 } }));
    tokio::time::sleep(Duration::from_millis(50)).await;
    server
        .send_rtp(
            client,
            EncryptionMode::Aes256GcmRtpsize,
            &RtpPacket::new(11, 77, &frame),
        )
        .await;
    let second = tokio::time::timeout(Duration::from_secs(5), opus_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.user_id, Some(UserId::new(12)));
    tokio::time::timeout(Duration::from_secs(5), pcm_rx.recv())
        .await
        .unwrap()
        .unwrap();
    // A decoder per user (unknown users share one), even on an opus-only connection.
    let mut users = vc.decoder_users();
    users.sort();
    assert_eq!(users, vec![None, Some(UserId::new(12))]);
}

// parity: VoiceConnection._onUDPMessage:filter, VoiceConnection._onUDPMessage:header-size, VoiceConnection._onUDPMessage:decrypt-failure, VoiceConnection._onUDPMessage:padding, VoiceConnection._onUDPMessage:extension, VoiceConnection._onUDPMessage:empty, VoiceConnection._decryptPacket:too-short, VoiceConnection._decryptPacket:xchacha, VoiceConnection._decryptPacket:failure
#[tokio::test]
async fn packet_shapes() {
    let Connected {
        server,
        vc,
        client,
        mut events,
        ..
    } = connected_with(
        VoiceConnectionOptions::default(),
        EncryptionMode::XChaCha20Poly1305Rtpsize,
        0,
    )
    .await;
    let stream = vc.receive(VoiceDataType::Opus);
    let mut rx = stream.subscribe();
    let mode = EncryptionMode::XChaCha20Poly1305Rtpsize;
    let send = |p: RtpPacket| {
        let bytes = p.seal(mode);
        let udp = Arc::clone(&server.udp);
        async move {
            udp.send_to(&bytes, client).await.unwrap();
        }
    };
    // CSRCs, an extension and padding are removed around the audio.
    let mut p = RtpPacket::new(1, 5, b"audio");
    p.csrcs = vec![1, 2];
    p.extension = Some(vec![9; 8]);
    p.padding = 3;
    send(p).await;
    let got = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got.data, b"audio");
    // Filtered: another payload type, another RTP version, too short.
    let mut wrong_type = RtpPacket::new(2, 5, b"x").seal(mode);
    wrong_type[1] = 0x79;
    server.udp.send_to(&wrong_type, client).await.unwrap();
    let mut wrong_version = RtpPacket::new(3, 5, b"x").seal(mode);
    wrong_version[0] = 0x40;
    server.udp.send_to(&wrong_version, client).await.unwrap();
    server.udp.send_to(&[0x80, 0x78, 0, 1], client).await.unwrap();
    // Not authentic: a warning.
    let mut forged = RtpPacket::new(4, 5, b"audio").seal(mode);
    let last = forged.len() - 6;
    forged[last] ^= 1;
    server.udp.send_to(&forged, client).await.unwrap();
    // Encrypted part shorter than the tag (the header grew with CSRCs): nothing.
    let mut short = RtpPacket::new(5, 5, b"").seal(mode);
    short[0] |= 0x02;
    server.udp.send_to(&short, client).await.unwrap();
    // Empty audio is ignored.
    send(RtpPacket::new(6, 5, b"")).await;
    send(RtpPacket::new(7, 5, b"last")).await;
    let got = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got.data, b"last");
    assert_eq!(got.sequence, 7);
    let warnings = warns(&drain(&mut events));
    assert_eq!(
        warnings
            .iter()
            .filter(|w| *w == "Failed to decrypt received packet")
            .count(),
        2,
        "{warnings:?}"
    );
}
