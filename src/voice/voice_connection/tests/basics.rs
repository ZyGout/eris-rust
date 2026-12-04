//! What does not need a voice server: the libraries, the modes, the frame checks, the converter
//! command, the constructor and the getters.

use crate::id::{ChannelId, GuildId};
use crate::voice::test_support::{GUILD, connection};
use crate::voice::voice_connection::transport::{is_dave_frame, is_silence_frame};
use crate::voice::voice_connection::{
    ConverterCommand, EncryptionMode, SILENCE_FRAME, VoiceConnection, VoiceConnectionOptions,
};

// parity: loadLibraries:once, loadLibraries:aes, loadLibraries:xchacha, loadLibraries:dave, loadLibraries:rust, getAvailableEncryptionModes:order, getAvailableEncryptionModes:rust
#[test]
fn libraries_and_modes() {
    // Everything is compiled in: both modes, in order of preference, and DAVE.
    assert_eq!(
        EncryptionMode::AVAILABLE,
        [
            EncryptionMode::Aes256GcmRtpsize,
            EncryptionMode::XChaCha20Poly1305Rtpsize
        ]
    );
    assert_eq!(EncryptionMode::Aes256GcmRtpsize.as_str(), "aead_aes256_gcm_rtpsize");
    assert_eq!(
        EncryptionMode::from_name("aead_xchacha20_poly1305_rtpsize"),
        Some(EncryptionMode::XChaCha20Poly1305Rtpsize)
    );
    assert_eq!(EncryptionMode::from_name("xsalsa20_poly1305"), None);
    assert_eq!(davey::DAVE_PROTOCOL_VERSION, 1);
    // Both modes round-trip with the header as additional data.
    for mode in EncryptionMode::AVAILABLE {
        let key = [3u8; 32];
        let nonce = vec![1u8; mode.nonce_size()];
        let sealed = mode.seal(&key, &nonce, b"header", b"opus").unwrap();
        assert_eq!(sealed.len(), 4 + 16);
        assert_eq!(mode.open(&key, &nonce, b"header", &sealed).unwrap(), b"opus");
        assert!(mode.open(&key, &nonce, b"other", &sealed).is_none());
    }
}

// parity: isDaveFrame:marker, isSilenceFrame:silence
#[test]
fn frame_checks() {
    assert!(is_dave_frame(&[1, 0xFA, 0xFA]));
    assert!(!is_dave_frame(&[0xFA, 0xFA]));
    assert!(!is_dave_frame(&[1, 0xFA, 0xFB]));
    assert!(is_silence_frame(&SILENCE_FRAME));
    assert!(!is_silence_frame(&[0xF8, 0xFF]));
    assert!(!is_silence_frame(&[0xF8, 0xFF, 0xFE, 0]));
}

// parity: converterCommand.pickCommand:candidates, converterCommand.pickCommand:libopus, converterCommand.pickCommand:fallback, converterCommand.pickCommand:none
#[test]
fn pick_command() {
    assert_eq!(
        ConverterCommand::pick(&["eris-no-such-ffmpeg", "eris-no-such-avconv"]),
        ConverterCommand::default()
    );
    // A program that runs without listing libopus is the fallback.
    let lister = if cfg!(windows) { "whoami" } else { "true" };
    assert_eq!(
        ConverterCommand::pick(&["eris-no-such-ffmpeg", lister]),
        ConverterCommand {
            cmd: Some(lister.into()),
            libopus: false
        }
    );
    // The FFmpeg of the machine lists libopus.
    let picked = ConverterCommand::pick(&["eris-no-such-ffmpeg", lister, "ffmpeg"]);
    assert_eq!(picked.cmd.as_deref(), Some("ffmpeg"));
    assert!(picked.libopus);
}

// parity: VoiceConnection.constructor:audio-defaults, VoiceConnection.constructor:options, VoiceConnection.constructor:dave-enabled, VoiceConnection.constructor:failure-tolerance, VoiceConnection.constructor:decoders, VoiceConnection.constructor:state, VoiceConnection.constructor:rtp-header, VoiceConnection.constructor:piper, VoiceConnection.constructor:libopus, VoiceConnection.constructor:options-default, VoiceConnection.constructor:no-encryption, VoiceConnection.constructor:browser
#[tokio::test]
async fn constructor() {
    let vc = VoiceConnection::new(GuildId::new(GUILD), VoiceConnectionOptions::default());
    assert_eq!(vc.id(), GuildId::new(GUILD));
    assert_eq!((vc.sampling_rate(), vc.channels(), vc.frame_duration()), (48000, 2, 20));
    assert_eq!((vc.frame_size(), vc.pcm_size(), vc.bitrate()), (960, 3840, 64000));
    assert!(!vc.shared() && !vc.opus_only() && vc.shard().is_none());
    assert!(vc.dave_enabled());
    assert_eq!(vc.decryption_failure_tolerance(), 36);
    assert!(vc.decoder_users().is_empty());
    assert_eq!(vc.channel_id(), None);
    assert!(vc.paused() && vc.speaking() == 0 && vc.sequence() == 0 && vc.timestamp() == 0);
    assert!(vc.ssrc_user_map().is_empty());
    assert!(!vc.connecting() && !vc.reconnecting() && !vc.resuming() && !vc.ready());
    assert!(vc.session_id().is_none() && !vc.has_token());
    assert_eq!(vc.ws_sequence(), -1);
    assert_eq!(vc.dave_protocol_version(), 0);
    assert!(!vc.has_dave_session());
    let header = vc.send_header();
    assert_eq!((header[0], header[1]), (0x80, 0x78));
    // The player uses the converter of the machine; its errors are the connection's.
    let piper = vc.piper().expect("an unshared connection has a player");
    let converter = ConverterCommand::get();
    assert_eq!(piper.converter_command(), converter.cmd.as_deref());
    assert_eq!(piper.libopus(), converter.libopus);
    let mut events = vc.subscribe();
    piper.stop(Some(crate::error::Error::Voice("player failed".into())), None);
    let e = events.try_recv().unwrap();
    assert!(matches!(&*e, crate::voice::VoiceConnectionEvent::Error(err) if err.to_string() == "player failed"));
    let opus = piper.opus_factory()().unwrap();
    assert_eq!(opus.bitrate(), 64000);
    // Options.
    let vc = VoiceConnection::new(
        GuildId::new(GUILD),
        VoiceConnectionOptions {
            shared: true,
            opus_only: true,
            dave_encryption: Some(false),
            decryption_failure_tolerance: Some(0),
            shard: None,
        },
    );
    assert!(vc.shared() && vc.opus_only() && !vc.dave_enabled());
    assert_eq!(vc.decryption_failure_tolerance(), 0);
    assert!(vc.piper().is_none(), "a shared connection has no player");
}

// parity: VoiceConnection.toString:format, VoiceConnection.toJSON:props, VoiceConnection.toJSON:secret-hidden, VoiceConnection.[util.inspect.custom]:debug, VoiceConnection.get:volume:piper, VoiceConnection.get:volume:shared, VoiceConnection.get:voicePrivacyCode:code, VoiceConnection.getVerificationCode:not-e2ee
#[tokio::test]
async fn forms() {
    let vc = connection(VoiceConnectionOptions::default());
    assert_eq!(vc.to_string(), "[VoiceConnection null]");
    vc.switch_channel(Some(ChannelId::new(5)), true);
    assert_eq!(vc.to_string(), "[VoiceConnection 5]");
    let json = vc.to_json();
    assert_eq!(json["channelID"], "5");
    assert_eq!(json["id"], "100");
    assert_eq!(json["volume"], 1.0);
    assert_eq!(json["paused"], true);
    assert!(json.get("secret").is_none() && json.get("token").is_none() && json.get("sessionID").is_none());
    assert!(format!("{vc:?}").starts_with("VoiceConnection { id: GuildId(100)"));
    assert_eq!(vc.volume(), Some(1.0));
    assert_eq!(vc.voice_privacy_code(), None);
    assert!(vc.dave_session().is_none());
    assert_eq!(
        vc.get_verification_code(crate::id::UserId::new(2))
            .await
            .unwrap_err()
            .to_string(),
        "The call is not end-to-end encrypted"
    );
    let shared = connection(VoiceConnectionOptions {
        shared: true,
        ..Default::default()
    });
    assert_eq!(shared.volume(), None);
}
