//! Tests of the voice pipeline: direct formats, packets, inline volume, the FFmpeg converters,
//! backpressure and the errors.

use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, ReadBuf};
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::util::opus::create_opus;
use crate::voice::streams::ogg_opus::tests::{opus_head, packets_page};

pub(crate) fn factory() -> OpusFactory {
    Arc::new(|| create_opus(48000, 2, 64000))
}

/// The FFmpeg of the machine (the tests of the converter need it; CI installs it).
pub(crate) fn ffmpeg() -> Option<String> {
    let ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success());
    ok.then(|| "ffmpeg".to_string())
}

/// A reader that gives one chunk per read, then fails or ends.
pub(crate) struct ChunkReader {
    chunks: VecDeque<Vec<u8>>,
    fail: bool,
}

impl ChunkReader {
    pub(crate) fn new(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            chunks: chunks.into(),
            fail: false,
        }
    }
}

impl AsyncRead for ChunkReader {
    fn poll_read(mut self: Pin<&mut Self>, _cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        match self.chunks.pop_front() {
            Some(chunk) => {
                buf.put_slice(&chunk);
                Poll::Ready(Ok(()))
            }
            None if self.fail => Poll::Ready(Err(io::Error::other("source broke"))),
            None => Poll::Ready(Ok(())),
        }
    }
}

/// An Ogg Opus stream of `n` packets, one page per packet, as separate chunks.
pub(crate) fn ogg_pages(n: usize) -> Vec<Vec<u8>> {
    let mut pages = vec![packets_page(7, &[&opus_head()])];
    for i in 0..n {
        pages.push(packets_page(7, &[format!("packet-{i}").as_bytes()]));
    }
    pages
}

/// 16-bit stereo PCM of a 440 Hz tone.
pub(crate) fn tone(samples: usize) -> Vec<u8> {
    (0..samples)
        .flat_map(|i| {
            #[allow(clippy::cast_possible_truncation)]
            let v = ((i as f64 * 440.0 * std::f64::consts::TAU / 48000.0).sin() * 8000.0) as i16;
            [v.to_le_bytes(), v.to_le_bytes()].concat()
        })
        .collect()
}

/// A WAV file of PCM (48 kHz stereo 16-bit).
pub(crate) fn wav(pcm: &[u8]) -> Vec<u8> {
    let mut w = b"RIFF".to_vec();
    w.extend_from_slice(&(36 + u32::try_from(pcm.len()).unwrap()).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&48000u32.to_le_bytes());
    w.extend_from_slice(&(48000u32 * 4).to_le_bytes());
    w.extend_from_slice(&4u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&u32::try_from(pcm.len()).unwrap().to_le_bytes());
    w.extend_from_slice(pcm);
    w
}

fn reader(chunks: Vec<Vec<u8>>) -> AudioSource {
    AudioSource::Reader(Box::new(ChunkReader::new(chunks)))
}

fn opts(format: Option<AudioFormat>) -> PlayOptions {
    PlayOptions {
        format,
        ..PlayOptions::default()
    }
    .resolved(48000, 20, 2)
}

/// Waits for the stop event; returns the errors seen before it.
async fn until_stop(rx: &mut UnboundedReceiver<Arc<PiperEvent>>) -> Vec<String> {
    let mut errors = Vec::new();
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            match &*rx.recv().await.expect("the piper is alive") {
                PiperEvent::Stop => return,
                PiperEvent::Error(e) => errors.push(e.to_string()),
                PiperEvent::Start => {}
            }
        }
    })
    .await
    .expect("the pipeline stops");
    errors
}

fn errors(rx: &mut UnboundedReceiver<Arc<PiperEvent>>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let PiperEvent::Error(e) = &*e {
            out.push(e.to_string());
        }
    }
    out
}

fn drain(piper: &Piper) -> Vec<Vec<u8>> {
    std::iter::from_fn(|| piper.get_data_packet()).collect()
}

/// Takes packets as playback does (a held step is released only when packets are asked for),
/// until the pipeline stopped and the queue is empty.
async fn play_all(piper: &Piper) -> Vec<Vec<u8>> {
    let mut packets = Vec::new();
    tokio::time::timeout(Duration::from_secs(30), async {
        while piper.encoding() || piper.data_packet_count() > 0 {
            if let Some(p) = piper.get_data_packet() {
                packets.push(p);
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("the pipeline ends");
    packets
}

async fn settle() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    tokio::time::sleep(Duration::from_millis(20)).await;
}

// parity: Piper.constructor:reset, Piper.constructor:queue, Piper.constructor:state, Piper.constructor:converter, Piper.get:dataPacketCount:count, Piper.[util.inspect.custom]:debug
#[test]
fn constructor() {
    let piper = Piper::new(Some("ffmpeg".into()), factory());
    assert_eq!(piper.converter_command(), Some("ffmpeg"));
    assert!(piper.opus_factory()().is_ok());
    assert_eq!(piper.data_packet_count(), 0);
    assert_eq!(piper.data_packet_marks(), (30, 15));
    assert!(!piper.encoding() && piper.libopus() && !piper.has_opus());
    assert_eq!(piper.volume_level(), 1.0);
    assert!(piper.state().pipeline.is_none());
    assert!(format!("{piper:?}").starts_with("Piper { converter_command: Some(\"ffmpeg\"), data_packet_count: 0"));
}

// parity: Piper.encode:ogg, Piper.encode:start, Piper.encode:end-stream, Piper.encode:end, Piper.getDataPacket:shift, Piper.getDataPacket:retransform-dead, Piper.addDataPacket:queue, Piper.stop:stop, Piper.stop:stop-event
#[tokio::test]
async fn plays_ogg() {
    let piper = Piper::new(None, factory());
    let mut events = piper.events().subscribe();
    assert!(piper.encode(reader(ogg_pages(5)), &opts(Some(AudioFormat::Ogg))));
    assert!(piper.encoding());
    assert!(matches!(*events.recv().await.unwrap(), PiperEvent::Start));
    // The last transformer holds its steps.
    let end = piper.state().pipeline.as_ref().unwrap().end_stream.clone().unwrap();
    assert!(end.manual_cb());
    let packets = play_all(&piper).await;
    assert!(until_stop(&mut events).await.is_empty());
    assert!(!piper.encoding());
    assert_eq!(
        packets,
        (0..5).map(|i| format!("packet-{i}").into_bytes()).collect::<Vec<_>>()
    );
    assert_eq!(piper.get_data_packet(), None);
}

// parity: Piper.encode:dca, Piper.encode:webm, Piper.encode:opus-packets
#[tokio::test]
async fn plays_dca_webm_and_packets() {
    let piper = Piper::new(None, factory());
    let mut events = piper.events().subscribe();
    // A zero-length frame comes out of the demuxer empty: Node drops that push, so does the
    // pipeline.
    let mut dca = 0i16.to_le_bytes().to_vec();
    dca.extend_from_slice(&3i16.to_le_bytes());
    dca.extend_from_slice(b"abc");
    assert!(piper.encode(reader(vec![dca]), &opts(Some(AudioFormat::Dca))));
    until_stop(&mut events).await;
    assert_eq!(drain(&piper), vec![b"abc".to_vec()]);
    // WebM: the tracks with an audio track, then a block.
    let mut webm = vec![0x16, 0x54, 0xAE, 0x6B, 0x40, 8];
    webm.extend_from_slice(&[0xAE, 0x80 | 6, 0xD7, 0x81, 1, 0x83, 0x81, 2]);
    webm.extend_from_slice(&[0xA3, 0x80 | 6, 0x81, 0, 0, 0x80, b'o', b'k']);
    assert!(piper.encode(reader(vec![webm.clone()]), &opts(Some(AudioFormat::Webm))));
    until_stop(&mut events).await;
    assert_eq!(drain(&piper), vec![b"ok".to_vec()]);
    // A bad byte after the block, in the same chunk: the block read before it is still played,
    // then the error stops the playback.
    webm.push(0x00);
    assert!(piper.encode(reader(vec![webm]), &opts(Some(AudioFormat::Webm))));
    let errors = until_stop(&mut events).await;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(drain(&piper), vec![b"ok".to_vec()]);
    // Opus packets: each item is a packet; no transformer holds anything.
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    assert!(piper.encode(AudioSource::Packets(rx), &opts(Some(AudioFormat::OpusPackets))));
    assert!(piper.state().pipeline.as_ref().unwrap().end_stream.is_none());
    tx.send(b"p1".to_vec()).await.unwrap();
    tx.send(b"p2".to_vec()).await.unwrap();
    drop(tx);
    until_stop(&mut events).await;
    assert_eq!(drain(&piper), vec![b"p1".to_vec(), b"p2".to_vec()]);
}

// parity: Piper.addDataPacket:pull, Piper.getDataPacket:pull
#[tokio::test]
async fn backpressure() {
    let piper = Piper::new(None, factory());
    assert!(piper.encode(reader(ogg_pages(60)), &opts(Some(AudioFormat::Ogg))));
    settle().await;
    // The head page gives no packet: the step stays held until packets are asked for.
    assert_eq!(piper.data_packet_count(), 0);
    assert_eq!(piper.get_data_packet(), None);
    settle().await;
    // The queue fills up to the high mark, then the pipeline waits.
    assert_eq!(piper.data_packet_count(), 30);
    for _ in 0..16 {
        piper.get_data_packet().unwrap();
    }
    settle().await;
    assert_eq!(piper.data_packet_count(), 14, "15 is not below the low mark");
    // Below the low mark, the held step is released and the queue refills.
    piper.get_data_packet().unwrap();
    settle().await;
    assert_eq!(piper.data_packet_count(), 30);
    let mut all = 17;
    while piper.encoding() || piper.data_packet_count() > 0 {
        if piper.get_data_packet().is_some() {
            all += 1;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(all, 60);
}

// parity: Piper.encode:inline-volume, Piper.setVolume:store, Piper.setVolume:apply, Piper.setVolume:validation
#[tokio::test]
async fn inline_volume() {
    let piper = Piper::new(None, factory());
    piper.set_volume(0.5).unwrap();
    assert_eq!(piper.volume_level(), 0.5);
    let mut events = piper.events().subscribe();
    let options = PlayOptions {
        inline_volume: true,
        ..opts(Some(AudioFormat::Pcm))
    };
    let pcm = tone(960 * 10);
    assert!(piper.encode(reader(pcm.chunks(3840).map(<[u8]>::to_vec).collect()), &options));
    assert_eq!(piper.data_packet_marks(), (1, 4));
    let volume = piper.state().volume.clone().unwrap();
    assert_eq!(volume.lock().unwrap().volume(), 0.5);
    piper.set_volume(2.0).unwrap();
    assert_eq!(volume.lock().unwrap().volume(), 2.0);
    assert_eq!(
        piper.set_volume(-1.0).unwrap_err().to_string(),
        "Invalid volume level: -1"
    );
    // Frames of 960 samples come out as Opus packets.
    let mut packets = Vec::new();
    while piper.encoding() || piper.data_packet_count() > 0 {
        if let Some(p) = piper.get_data_packet() {
            packets.push(p);
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(packets.len(), 10);
    assert!(errors(&mut events).is_empty());
    let mut decoder = create_opus(48000, 2, 64000).unwrap();
    assert_eq!(decoder.decode(&packets[0]).unwrap().len(), 3840);
}

// parity: Piper.encode:already-encoding, Piper.encode:invalid-source, Piper.encode:opus-packets-string, Piper.encode:unrecognized, Piper.encode:file-source, Piper.encode:inline-volume-no-converter, Piper.encode:missing-converter
#[tokio::test]
async fn refused_sources() {
    let piper = Piper::new(None, factory());
    let mut events = piper.events().subscribe();
    let refuse = |source: AudioSource, options: PlayOptions| {
        assert!(!piper.encode(source, &options));
        assert!(!piper.encoding());
    };
    refuse(AudioSource::from("song.ogg"), opts(Some(AudioFormat::OpusPackets)));
    let (_tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
    refuse(AudioSource::Packets(rx), opts(Some(AudioFormat::Ogg)));
    refuse(reader(vec![]), opts(Some(AudioFormat::OpusPackets)));
    refuse(reader(vec![]), opts(Some(AudioFormat::Unknown("mp3".into()))));
    refuse(AudioSource::from("no/such/file.ogg"), opts(Some(AudioFormat::Ogg)));
    refuse(AudioSource::from("bad\0path.ogg"), opts(Some(AudioFormat::Ogg)));
    refuse(
        AudioSource::from("x.mp3"),
        PlayOptions {
            inline_volume: true,
            ..opts(None)
        },
    );
    refuse(AudioSource::from("x.mp3"), opts(None));
    assert_eq!(
        errors(&mut events),
        vec![
            "Invalid source type",
            "Invalid source type",
            "Invalid source type",
            "Unrecognized format",
            "That file does not exist.",
            "An error occured trying to access that file.",
            "FFmpeg/avconv was not found on this system. Playback of this audio format is impossible",
            "FFmpeg/avconv was not found on this system. Playback of this audio format is impossible",
        ]
    );
    // Already encoding.
    let (_tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
    assert!(piper.encode(AudioSource::Packets(rx), &opts(Some(AudioFormat::OpusPackets))));
    assert!(!piper.encode(reader(vec![]), &opts(Some(AudioFormat::Ogg))));
    assert_eq!(errors(&mut events), vec!["Already encoding"]);
}

// parity: Piper.encode:source-errors, Piper.stop:error
#[tokio::test]
async fn stream_errors_stop_the_pipeline() {
    let piper = Piper::new(None, factory());
    let mut events = piper.events().subscribe();
    let mut broken = ChunkReader::new(ogg_pages(1));
    broken.fail = true;
    assert!(piper.encode(AudioSource::Reader(Box::new(broken)), &opts(Some(AudioFormat::Ogg))));
    play_all(&piper).await;
    assert_eq!(until_stop(&mut events).await, vec!["I/O error: source broke"]);
    assert!(piper.encode(
        reader(vec![b"not an ogg stream at all, really not".to_vec()]),
        &opts(Some(AudioFormat::Ogg))
    ));
    play_all(&piper).await;
    assert_eq!(until_stop(&mut events).await, vec!["Invalid OGG magic string: not "]);
}

// parity: Piper.encode:url-source
#[tokio::test]
async fn url_sources() {
    let server = crate::test_util::MockServer::start().await;
    server.respond(crate::test_util::MockResponse {
        status: 200,
        headers: vec![],
        body: ogg_pages(3).concat(),
    });
    let piper = Piper::new(None, factory());
    let mut events = piper.events().subscribe();
    let url = format!("{}/song.ogg", server.domain());
    assert!(piper.encode(AudioSource::from(url.as_str()), &opts(Some(AudioFormat::Ogg))));
    assert!(until_stop(&mut events).await.is_empty());
    assert_eq!(drain(&piper).len(), 3);
    assert_eq!(server.single().route(), "/song.ogg");
    // A request error stops the pipeline with it.
    drop(server);
    assert!(piper.encode(
        AudioSource::from("http://127.0.0.1:1/x.ogg"),
        &opts(Some(AudioFormat::Ogg))
    ));
    let errors = until_stop(&mut events).await;
    assert!(
        errors[0].starts_with("Request to http://127.0.0.1:1/x.ogg failed"),
        "{errors:?}"
    );
}

// parity: Piper.stop:stale, Piper.stop:no-streams, Piper.stop:throttle-dead, Piper.reset:destroy, Piper.reset:clear, Piper.resetPackets:opus, Piper.resetPackets:queue, Piper.addDataPacket:not-encoding
#[tokio::test]
async fn stop_and_reset() {
    let piper = Piper::new(None, factory());
    let mut events = piper.events().subscribe();
    // Without streams, stop does nothing but report its error.
    piper.stop(Some(Error::Voice("nothing".into())), None);
    assert_eq!(errors(&mut events), vec!["nothing"]);
    // Packets arriving when not encoding are dropped.
    piper.add_data_packet(b"late".to_vec());
    assert_eq!(piper.data_packet_count(), 0);
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    assert!(piper.encode(AudioSource::Packets(rx), &opts(Some(AudioFormat::OpusPackets))));
    tx.send(b"a".to_vec()).await.unwrap();
    settle().await;
    let generation = piper.state().pipeline.as_ref().unwrap().generation;
    // The end of an older pipeline is ignored.
    piper.stop(None, Some(generation - 1));
    assert!(piper.encoding());
    piper.stop(None, Some(generation));
    assert!(!piper.encoding() && piper.state().pipeline.is_none() && piper.state().volume.is_none());
    // The task is gone: the channel is closed.
    settle().await;
    assert!(tx.send(b"b".to_vec()).await.is_err());
    assert_eq!(piper.data_packet_count(), 1);
    piper.reset_packets();
    assert_eq!(piper.data_packet_count(), 0);
    assert!(!piper.has_opus());
    assert_eq!(until_stop(&mut events).await, Vec::<String>::new());
}

// parity: Piper.encode:libopus, Piper.encode:input-args
#[tokio::test]
async fn converter_to_ogg() {
    let Some(ffmpeg) = ffmpeg() else {
        panic!("FFmpeg is needed for this test");
    };
    let piper = Piper::new(Some(ffmpeg), factory());
    let mut events = piper.events().subscribe();
    // A WAV stream through FFmpeg to Ogg Opus; -t 0.5 before -i keeps half a second.
    let options = PlayOptions {
        input_args: vec!["-t".into(), "0.5".into()],
        frame_duration: Some(20),
        ..opts(None)
    };
    let data = wav(&tone(48000));
    assert!(piper.encode(reader(data.chunks(8192).map(<[u8]>::to_vec).collect()), &options));
    let packets = play_all(&piper).await;
    assert!(errors(&mut events).is_empty());
    assert!((24..=27).contains(&packets.len()), "{} packets of 20 ms", packets.len());
}

// parity: Piper.encode:no-libopus, Piper.encode:converter-input, Piper.encode:pcm-no-libopus
#[tokio::test]
async fn converter_to_pcm() {
    let Some(ffmpeg) = ffmpeg() else {
        panic!("FFmpeg is needed for this test");
    };
    // A file path is handed to FFmpeg as its input.
    let dir = std::env::temp_dir().join(format!("eris-piper-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tone.wav");
    std::fs::write(&path, wav(&tone(960 * 8))).unwrap();
    let piper = Piper::new(Some(ffmpeg), factory());
    piper.set_libopus(false);
    let mut events = piper.events().subscribe();
    assert!(piper.encode(AudioSource::from(path.to_string_lossy().as_ref()), &opts(None)));
    let packets = play_all(&piper).await;
    assert!(errors(&mut events).is_empty());
    assert_eq!(packets.len(), 8);
    // Raw PCM without libopus is encoded directly, even without converter.
    let piper = Piper::new(None, factory());
    piper.set_libopus(false);
    assert!(piper.encode(reader(vec![tone(960 * 3)]), &opts(Some(AudioFormat::Pcm))));
    let mut n = 0;
    while piper.encoding() || piper.data_packet_count() > 0 {
        if piper.get_data_packet().is_some() {
            n += 1;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(n, 3);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn an_absurd_frame_size_is_refused() {
    // The sizes saturate instead of overflowing, and a frame too large for a buffer fails the
    // encode, as Eris's allocation throws.
    let options = PlayOptions {
        frame_size: Some(usize::MAX / 2),
        ..PlayOptions::default()
    }
    .resolved(48000, 20, 2);
    assert_eq!(options.pcm_size, Some(usize::MAX));
    let piper = Piper::new(None, factory());
    let mut events = piper.events().subscribe();
    assert!(!piper.encode(reader(ogg_pages(1)), &options));
    let event = events.recv().await.unwrap();
    assert!(
        matches!(&*event, PiperEvent::Error(e) if e.to_string().contains("Invalid frame size")),
        "{event:?}"
    );
    assert!(!piper.encoding());
}

#[tokio::test]
async fn a_failing_source_stops_the_converter_at_once_with_its_own_error() {
    // Eris's source `error` stops the piper with it at once, killing FFmpeg: neither FFmpeg's
    // buffered output nor its failure on the cut input comes first.
    let Some(ffmpeg) = ffmpeg() else {
        panic!("FFmpeg is needed for this test");
    };
    let piper = Piper::new(Some(ffmpeg), factory());
    let mut events = piper.events().subscribe();
    let data = wav(&tone(48000 * 10));
    let mut source = ChunkReader::new(data.chunks(8192).take(3).map(<[u8]>::to_vec).collect());
    source.fail = true;
    let started = tokio::time::Instant::now();
    assert!(piper.encode(AudioSource::Reader(Box::new(source)), &opts(None)));
    let errors = until_stop(&mut events).await;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("source broke"), "{errors:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn urls_are_encoded_as_node_sends_them() {
    // Node's URL parser percent-encodes these characters; a strict URI parser refuses them.
    assert_eq!(
        super::node_url(" http://x/my song <1>.ogg "),
        "http://x/my%20song%20%3C1%3E.ogg"
    );
    assert!("http://x/my%20song%20%3C1%3E.ogg".parse::<hyper::Uri>().is_ok());
}
