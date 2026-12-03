//! Voice feasibility probe for the Rust port of Eris.
//! Every check runs for real and prints PASS or FAIL with its numbers.

use std::{
    io::{BufRead, BufReader, Write},
    num::NonZeroU16,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use aes_gcm::{
    Aes256Gcm,
    aead::{Aead, KeyInit, Payload},
};
use chacha20poly1305::XChaCha20Poly1305;
use davey::{DaveSession, MediaType, ProposalsOperationType};
use openmls::prelude::{tls_codec::Serialize, *};
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;
use opus_pure::{Application, MAX_PACKET_BYTES, OggOpusReader, OggOpusWriter, OpusDecoder, OpusEncoder, OpusHead};
use serde_json::{Value, json};

const RATE: i32 = 48_000;
const CHANNELS: usize = 2;
const FRAME: usize = 960;

static FAILURES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn check(name: &str, ok: bool, detail: String) {
    println!("{} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
    if !ok {
        FAILURES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

/// Small deterministic generator so the vectors are reproducible.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

/// Directory for the files the probe writes (vectors, Ogg files).
fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join("eris-voice-probe");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Directory holding the Node scripts (next to Cargo.toml).
fn scripts() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

// ---------------------------------------------------------------- transport encryption

/// Discord rtpsize packet: header || ciphertext || tag || 4-byte nonce suffix.
fn seal(mode: &str, key: &[u8], counter: u32, header: &[u8], plain: &[u8]) -> Vec<u8> {
    let mut nonce = vec![0u8; if mode == "aes" { 12 } else { 24 }];
    nonce[..4].copy_from_slice(&counter.to_be_bytes());
    let payload = Payload { msg: plain, aad: header };
    let sealed = if mode == "aes" {
        Aes256Gcm::new_from_slice(key).unwrap().encrypt(nonce.as_slice().into(), payload).unwrap()
    } else {
        XChaCha20Poly1305::new_from_slice(key).unwrap().encrypt(nonce.as_slice().into(), payload).unwrap()
    };
    let mut packet = header.to_vec();
    packet.extend_from_slice(&sealed);
    packet.extend_from_slice(&nonce[..4]);
    packet
}

fn open(mode: &str, key: &[u8], header_len: usize, packet: &[u8]) -> Option<Vec<u8>> {
    let (header, rest) = packet.split_at(header_len);
    let (sealed, suffix) = rest.split_at(rest.len() - 4);
    let mut nonce = vec![0u8; if mode == "aes" { 12 } else { 24 }];
    nonce[..4].copy_from_slice(suffix);
    let payload = Payload { msg: sealed, aad: header };
    if mode == "aes" {
        Aes256Gcm::new_from_slice(key).unwrap().decrypt(nonce.as_slice().into(), payload).ok()
    } else {
        XChaCha20Poly1305::new_from_slice(key).unwrap().decrypt(nonce.as_slice().into(), payload).ok()
    }
}

fn rtp_header(rng: &mut Rng, extension: bool) -> Vec<u8> {
    let mut h = vec![if extension { 0x90 } else { 0x80 }, 0x78];
    h.extend_from_slice(&rng.bytes(10));
    if extension {
        h.extend_from_slice(&[0xbe, 0xde, 0x00, 0x01]);
    }
    h
}

fn transport(node: &Path) {
    let dir = scratch();
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let mut vectors = vec![];
    for mode in ["aes", "xchacha"] {
        for i in 0..4u32 {
            let key = rng.bytes(32);
            let header = rtp_header(&mut rng, i % 2 == 1);
            let plain = rng.bytes(20 + (i as usize) * 37);
            let counter = if i == 3 { u32::MAX } else { i * 1000 + 7 };
            let packet = seal(mode, &key, counter, &header, &plain);
            vectors.push(json!({"mode": mode, "key": hex(&key), "headerLen": header.len(), "plain": hex(&plain), "packet": hex(&packet)}));
        }
    }
    let rust_file = dir.join("aead-rust.json");
    std::fs::write(&rust_file, serde_json::to_string(&vectors).unwrap()).unwrap();
    let node_file = dir.join("aead-node.json");
    let out = Command::new(node).arg(scripts().join("aead.js")).arg(&rust_file).arg(&node_file).output().unwrap();
    let report = String::from_utf8_lossy(&out.stdout);
    check("node opens Rust packets (aes256_gcm + xchacha20_poly1305 rtpsize)", out.status.success() && report.contains("opened 8/8"), report.trim().to_string());
    let theirs: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&node_file).unwrap()).unwrap();
    let mut opened = 0;
    let mut tampered_rejected = 0;
    for v in &theirs {
        let mode = v["mode"].as_str().unwrap();
        let key = unhex(v["key"].as_str().unwrap());
        let header_len = v["headerLen"].as_u64().unwrap() as usize;
        let mut packet = unhex(v["packet"].as_str().unwrap());
        if open(mode, &key, header_len, &packet).as_deref() == Some(unhex(v["plain"].as_str().unwrap()).as_slice()) {
            opened += 1;
        }
        packet[1] ^= 1; // header is authenticated
        if open(mode, &key, header_len, &packet).is_none() {
            tampered_rejected += 1;
        }
    }
    check("Rust opens Node packets", opened == theirs.len(), format!("opened {opened}/{}", theirs.len()));
    check("tampered header rejected", tampered_rejected == theirs.len(), format!("{tampered_rejected}/{}", theirs.len()));
}

// ---------------------------------------------------------------- Opus

fn sine(seconds: f32) -> Vec<f32> {
    let n = (RATE as f32 * seconds) as usize;
    let mut pcm = Vec::with_capacity(n * CHANNELS);
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        pcm.push(0.4 * (2.0 * std::f32::consts::PI * 440.0 * t).sin());
        pcm.push(0.4 * (2.0 * std::f32::consts::PI * 660.0 * t).sin());
    }
    pcm
}

/// Goertzel power ratio of a frequency against the total power of one channel.
fn tone_ratio(pcm: &[f32], channel: usize, freq: f32) -> f32 {
    let samples: Vec<f32> = pcm.iter().skip(channel).step_by(CHANNELS).copied().collect();
    let k = 2.0 * (2.0 * std::f32::consts::PI * freq / RATE as f32).cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &x in &samples {
        let s0 = x as f64 + k as f64 * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - k as f64 * s1 * s2;
    let total: f64 = samples.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() * samples.len() as f64 / 2.0;
    (power / total) as f32
}

fn encode_frames(pcm: &[f32]) -> Vec<Vec<u8>> {
    let mut encoder = OpusEncoder::new(RATE, CHANNELS, Application::Audio).unwrap();
    encoder.bitrate_bps = 64_000;
    let mut out = vec![0u8; MAX_PACKET_BYTES];
    pcm.chunks_exact(FRAME * CHANNELS)
        .map(|block| {
            let n = encoder.encode(block, FRAME, &mut out).unwrap();
            out[..n].to_vec()
        })
        .collect()
}

fn opus(ffmpeg: &Path) {
    let dir = scratch();
    let pcm = sine(2.0);
    let packets = encode_frames(&pcm);
    // Rust encoder -> Ogg -> libopus (ffmpeg) decoder.
    let mut encoder_for_head = OpusEncoder::new(RATE, CHANNELS, Application::Audio).unwrap();
    encoder_for_head.bitrate_bps = 64_000;
    let ogg_path = dir.join("rust.opus");
    {
        let head = OpusHead::for_encoder(&encoder_for_head, RATE as u32);
        let mut writer = OggOpusWriter::new(std::io::BufWriter::new(std::fs::File::create(&ogg_path).unwrap()), head).unwrap();
        for p in &packets {
            writer.write_packet(p).unwrap();
        }
        writer.finish().unwrap();
    }
    let out = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-c:a", "libopus", "-i"])
        .arg(&ogg_path)
        .args(["-f", "f32le", "-ar", "48000", "-ac", "2", "pipe:1"])
        .output()
        .unwrap();
    let decoded: Vec<f32> = out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    let (l, r) = (tone_ratio(&decoded, 0, 440.0), tone_ratio(&decoded, 1, 660.0));
    check(
        "libopus decodes the Rust encoder's stream",
        out.status.success() && decoded.len() > pcm.len() * 9 / 10 && l > 0.9 && r > 0.9,
        format!("{} packets, avg {} bytes, {} samples back, 440 Hz share L {l:.3}, 660 Hz share R {r:.3}", packets.len(), packets.iter().map(Vec::len).sum::<usize>() / packets.len(), decoded.len() / 2),
    );

    // libopus (ffmpeg) encoder -> Rust decoder.
    let lib_path = dir.join("libopus.ogg");
    let st = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=2", "-ac", "2", "-c:a", "libopus", "-b:a", "64k", "-frame_duration", "20"])
        .arg(&lib_path)
        .status()
        .unwrap();
    let mut reader = OggOpusReader::new(std::fs::File::open(&lib_path).unwrap()).unwrap();
    let mut decoder = OpusDecoder::new(RATE, CHANNELS).unwrap();
    let mut pcm_back = vec![];
    let mut frame = vec![0f32; 5760 * CHANNELS];
    let mut count = 0;
    while let Some(p) = reader.read_packet().unwrap() {
        let n = decoder.decode(&p.data, 5760, &mut frame).unwrap();
        pcm_back.extend_from_slice(&frame[..n * CHANNELS]);
        count += 1;
    }
    let ratio = tone_ratio(&pcm_back, 0, 440.0);
    check("Rust decodes libopus's stream", st.success() && ratio > 0.9, format!("{count} packets, {} samples, 440 Hz share {ratio:.3}", pcm_back.len() / 2));

    // Silence frame used by Eris (F8 FF FE) decodes to silence.
    let mut d = OpusDecoder::new(RATE, CHANNELS).unwrap();
    let mut s = vec![0i16; FRAME * CHANNELS];
    let n = d.decode_s16(&[0xf8, 0xff, 0xfe], FRAME, &mut s).unwrap();
    check("Eris silence frame F8 FF FE", n == FRAME && s.iter().all(|&x| x == 0), format!("{n} samples, all zero: {}", s.iter().all(|&x| x == 0)));

    // s16le path as Eris's PCMOpusTransformer uses it (3840-byte chunks).
    let mut enc = OpusEncoder::new(RATE, CHANNELS, Application::Audio).unwrap();
    enc.bitrate_bps = 64_000;
    let pcm16: Vec<i16> = pcm[..FRAME * CHANNELS].iter().map(|&x| (x * 32767.0) as i16).collect();
    let mut buf = vec![0u8; MAX_PACKET_BYTES];
    let n = enc.encode_s16(&pcm16, FRAME, &mut buf).unwrap();
    check("s16 encode of one 3840-byte PCM chunk", n > 0, format!("{n} bytes"));
}

// ---------------------------------------------------------------- DAVE

struct TestExternalSender {
    provider: OpenMlsRustCrypto,
    group_id: GroupId,
    signer: SignatureKeyPair,
    external_sender: ExternalSender,
}

impl TestExternalSender {
    fn new(group_id: u64) -> Self {
        let ciphersuite = Ciphersuite::MLS_128_DHKEMP256_AES128GCM_SHA256_P256;
        let signer = SignatureKeyPair::new(ciphersuite.signature_algorithm()).unwrap();
        let external_sender = ExternalSender::new(signer.public().into(), BasicCredential::new(vec![0x00, 0x01, 0x01, 0x00]).into());
        Self { provider: OpenMlsRustCrypto::default(), group_id: GroupId::from_slice(&group_id.to_be_bytes()), signer, external_sender }
    }

    fn marshalled(&self) -> Vec<u8> {
        self.external_sender.tls_serialize_detached().unwrap()
    }

    fn propose_add(&self, epoch: u64, key_package: &[u8]) -> Vec<u8> {
        let key_package = KeyPackageIn::tls_deserialize_exact_bytes(key_package).unwrap().validate(self.provider.crypto(), ProtocolVersion::Mls10).unwrap();
        let message = ExternalProposal::new_add::<OpenMlsRustCrypto>(key_package, self.group_id.clone(), GroupEpoch::from(epoch), &self.signer, SenderExtensionIndex::new(0)).unwrap();
        VLBytes::new(message.tls_serialize_detached().unwrap()).tls_serialize_detached().unwrap()
    }
}

struct NodePeer {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl NodePeer {
    fn call(&mut self, msg: Value) -> Value {
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("bad peer line: {line}"));
        if let Some(e) = v.get("error") {
            panic!("node peer error: {e}");
        }
        v
    }
}

fn dave(node: &Path) {
    const GROUP: u64 = 1_234_567_890_123;
    const BOT: u64 = 111_111_111_111_111_111;
    const PEER: u64 = 222_222_222_222_222_222;
    let v1 = NonZeroU16::new(davey::DAVE_PROTOCOL_VERSION).unwrap();
    let es = TestExternalSender::new(GROUP);

    let mut child = Command::new(node).arg(scripts().join("dave-peer.js")).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut peer = NodePeer { stdin: child.stdin.take().unwrap(), stdout: BufReader::new(child.stdout.take().unwrap()), _child: child };

    // Node (Eris's own davey binding) joins; the Rust session commits, like two clients in one call.
    let r = peer.call(json!({"cmd": "init", "user": PEER.to_string(), "group": GROUP.to_string(), "es": hex(&es.marshalled())}));
    let kp = unhex(r["kp"].as_str().unwrap());
    let mut bot = DaveSession::new(v1, BOT, GROUP, None).unwrap();
    bot.set_external_sender(&es.marshalled()).unwrap();
    let proposal = es.propose_add(0, &kp);
    let cw = bot.process_proposals(ProposalsOperationType::APPEND, &proposal, Some(&[BOT, PEER])).unwrap().expect("commit");
    let committed = bot.process_commit(&cw.commit).unwrap();
    bot.prepare_transition(0, 1).unwrap();
    let r = peer.call(json!({"cmd": "welcome", "welcome": hex(cw.welcome.as_deref().unwrap()), "recognized": [BOT.to_string(), PEER.to_string()]}));
    check("MLS group Rust (committer) + Node (welcome)", committed && bot.is_ready() && r["ready"] == true, format!("bot ready {} can_encrypt {} | node ready {} status {}", bot.is_ready(), bot.can_encrypt(), r["ready"], r["status"]));

    let frame = encode_frames(&sine(0.1)).remove(2);
    let enc = bot.encrypt_opus(&frame).unwrap().into_owned();
    let r = peer.call(json!({"cmd": "decrypt", "user": BOT.to_string(), "data": hex(&enc)}));
    check("Node decrypts Rust's DAVE frame", unhex(r["plain"].as_str().unwrap()) == frame, format!("{} -> {} bytes, marker {:02x}{:02x}", frame.len(), enc.len(), enc[enc.len() - 2], enc[enc.len() - 1]));

    let frame2 = encode_frames(&sine(0.1)).remove(3);
    let r = peer.call(json!({"cmd": "encrypt", "data": hex(&frame2)}));
    let theirs = unhex(r["enc"].as_str().unwrap());
    let plain = bot.decrypt(PEER, MediaType::AUDIO, &theirs);
    check("Rust decrypts Node's DAVE frame", plain.as_deref().ok() == Some(frame2.as_slice()), format!("{} bytes", theirs.len()));

    let silence = bot.encrypt_opus(&[0xf8, 0xff, 0xfe]).unwrap().into_owned();
    check("silence frame passes through unencrypted", silence == [0xf8, 0xff, 0xfe], format!("{:02x?}", silence));

    let r = peer.call(json!({"cmd": "codes", "user": BOT.to_string()}));
    let mine = bot.get_verification_code(PEER).unwrap();
    let privacy = bot.voice_privacy_code().unwrap_or_default().to_string();
    check("verification codes match", r["verification"].as_str() == Some(mine.as_str()), format!("{mine}"));
    check("voice privacy codes match", r["privacy"].as_str() == Some(privacy.as_str()), format!("{privacy}"));

    // Downgrade to protocol 0 then passthrough, as Eris does on a transition to version 0.
    bot.prepare_transition(7, 0).unwrap();
    let executed = bot.execute_transition(7).unwrap();
    bot.set_passthrough_mode(true, Some(10));
    check("transition to protocol 0 executes and allows passthrough", executed && bot.can_passthrough(PEER), format!("executed {executed}, passthrough {}", bot.can_passthrough(PEER)));
    peer.call(json!({"cmd": "exit"}));
}

// ---------------------------------------------------------------- end-to-end pipeline

async fn pipeline(ffmpeg: &Path) {
    use tokio::{io::AsyncReadExt, net::UdpSocket};
    // FFmpeg -> s16le PCM over a pipe, as Eris's FFmpegPCMTransformer does.
    let mut child = tokio::process::Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=1", "-f", "s16le", "-ar", "48000", "-ac", "2", "pipe:1"])
        .stdout(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let mut pcm_bytes = vec![];
    child.stdout.take().unwrap().read_to_end(&mut pcm_bytes).await.unwrap();
    let ok = child.wait().await.unwrap().success();
    check("tokio::process pipes FFmpeg PCM", ok && pcm_bytes.len() == 48_000 * 4, format!("{} bytes", pcm_bytes.len()));

    // Encode, encrypt, send over UDP, receive, decrypt, decode.
    let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    client.connect(server.local_addr().unwrap()).await.unwrap();
    let key = Rng(42).bytes(32);
    let mut enc = OpusEncoder::new(RATE, CHANNELS, Application::Audio).unwrap();
    enc.bitrate_bps = 64_000;
    let mut dec = OpusDecoder::new(RATE, CHANNELS).unwrap();
    let mut buf = vec![0u8; MAX_PACKET_BYTES];
    let mut recv = vec![0u8; 2048];
    let mut out = vec![0i16; FRAME * CHANNELS];
    let (mut seq, mut ts, mut nonce, mut frames_ok) = (0u16, 0u32, 0u32, 0);
    let chunks: Vec<&[u8]> = pcm_bytes.chunks_exact(FRAME * CHANNELS * 2).collect();
    for chunk in &chunks {
        let samples: Vec<i16> = chunk.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let n = enc.encode_s16(&samples, FRAME, &mut buf).unwrap();
        let mut header = vec![0x80, 0x78];
        header.extend_from_slice(&seq.to_be_bytes());
        header.extend_from_slice(&ts.to_be_bytes());
        header.extend_from_slice(&0x1234_5678u32.to_be_bytes());
        nonce = nonce.wrapping_add(1);
        client.send(&seal("aes", &key, nonce, &header, &buf[..n])).await.unwrap();
        let len = server.recv(&mut recv).await.unwrap();
        let opus = open("aes", &key, 12, &recv[..len]).unwrap();
        if dec.decode_s16(&opus, FRAME, &mut out).unwrap() == FRAME {
            frames_ok += 1;
        }
        seq = seq.wrapping_add(1);
        ts = ts.wrapping_add(FRAME as u32);
    }
    check("PCM -> Opus -> AES-GCM -> UDP -> decrypt -> decode", frames_ok == chunks.len(), format!("{frames_ok}/{} frames", chunks.len()));

    // IP discovery (74-byte request and answer) against a local stand-in for the voice server.
    let mut req = vec![0u8; 74];
    req[0..2].copy_from_slice(&1u16.to_be_bytes());
    req[2..4].copy_from_slice(&70u16.to_be_bytes());
    req[4..8].copy_from_slice(&0x1234_5678u32.to_be_bytes());
    client.send(&req).await.unwrap();
    let (len, from) = server.recv_from(&mut recv).await.unwrap();
    let mut answer = recv[..len].to_vec();
    answer[0..2].copy_from_slice(&2u16.to_be_bytes());
    let ip = from.ip().to_string();
    answer[8..8 + ip.len()].copy_from_slice(ip.as_bytes());
    answer[72..74].copy_from_slice(&from.port().to_be_bytes());
    server.send_to(&answer, from).await.unwrap();
    let len = client.recv(&mut recv).await.unwrap();
    let end = recv[8..len].iter().position(|&b| b == 0).map(|p| 8 + p);
    let got_ip = end.map(|e| String::from_utf8_lossy(&recv[8..e]).to_string());
    let got_port = u16::from_be_bytes([recv[len - 2], recv[len - 1]]);
    check("IP discovery round trip", got_ip.as_deref() == Some(ip.as_str()) && got_port == from.port(), format!("{got_ip:?}:{got_port}"));
}

// ---------------------------------------------------------------- TLS + zlib (gateway stack on Windows)

async fn tls_and_zlib() {
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let result = async {
        let tcp = tokio::net::TcpStream::connect("discord.com:443").await?;
        let mut tls = connector.connect("discord.com".try_into().unwrap(), tcp).await?;
        tls.write_all(b"GET /api/v10/gateway HTTP/1.1\r\nHost: discord.com\r\nUser-Agent: probe\r\nConnection: close\r\n\r\n").await?;
        let mut body = vec![];
        tls.read_to_end(&mut body).await.ok();
        let (_, conn) = tls.get_ref();
        Ok::<_, std::io::Error>((String::from_utf8_lossy(&body).to_string(), format!("{:?} {:?}", conn.protocol_version(), conn.negotiated_cipher_suite().map(|s| s.suite()))))
    }
    .await;
    match result {
        Ok((body, params)) => check("rustls (ring) TLS to discord.com", body.starts_with("HTTP/1.1 200") && body.contains("wss://gateway"), format!("{params}, {}", body.lines().last().unwrap_or(""))),
        Err(e) => check("rustls (ring) TLS to discord.com", false, e.to_string()),
    }

    // zlib-stream: one deflate context across messages, each ending with Z_SYNC_FLUSH (00 00 FF FF).
    use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress};
    let mut c = Compress::new(Compression::default(), true);
    let mut d = Decompress::new(true);
    let mut ok = true;
    for msg in [r#"{"op":10,"d":{"heartbeat_interval":41250}}"#, r#"{"op":11}"#, r#"{"op":0,"t":"READY","s":1,"d":{}}"#] {
        let mut z = Vec::with_capacity(256);
        c.compress_vec(msg.as_bytes(), &mut z, FlushCompress::Sync).unwrap();
        ok &= z.ends_with(&[0, 0, 0xff, 0xff]);
        let mut back = Vec::with_capacity(256);
        d.decompress_vec(&z, &mut back, FlushDecompress::Sync).unwrap();
        ok &= back == msg.as_bytes();
    }
    check("zlib-stream shared context with sync flush (flate2, pure Rust backend)", ok, "3 messages".into());
}

fn which(name: &str) -> PathBuf {
    let finder = if cfg!(windows) { "where" } else { "which" };
    let out = Command::new(finder).arg(name).output().unwrap();
    PathBuf::from(String::from_utf8_lossy(&out.stdout).lines().next().expect(name).trim())
}

#[tokio::main]
async fn main() {
    assert!(std::env::var_os("ERIS_NODE_MODULES").is_some(), "set ERIS_NODE_MODULES to the node_modules of the Eris checkout");
    let node = which("node");
    let ffmpeg = which("ffmpeg");
    println!("node: {}\nffmpeg: {}", node.display(), ffmpeg.display());
    transport(&node);
    opus(&ffmpeg);
    dave(&node);
    pipeline(&ffmpeg).await;
    tls_and_zlib().await;
    let failures = FAILURES.load(std::sync::atomic::Ordering::Relaxed);
    println!("{} failure(s)", failures);
    std::process::exit(if failures == 0 { 0 } else { 1 });
}
