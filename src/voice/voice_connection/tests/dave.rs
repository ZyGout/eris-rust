//! End-to-end encryption (DAVE): the MLS group with the voice server's external sender and a
//! second member, transitions, encrypted audio both ways, and the failures.

use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;

use davey::{DaveSession, MediaType, ProposalsOperationType};
use serde_json::json;

use crate::gateway::test_support::MockAction;
use crate::id::UserId;
use crate::voice::VoiceDataType;
use crate::voice::test_support::{
    BOT, CHANNEL, Connected, ExternalSender, RtpPacket, VoiceServer, binary, connected_with, drain, recv_binary,
    split_commit_welcome, until,
};
use crate::voice::voice_connection::{EncryptionMode, VoiceConnection, VoiceConnectionEvent, VoiceConnectionOptions};

/// The second member of the call.
const PEER: u64 = 12;

/// An MLS message that decodes far enough to fail cleanly: version 1, an unknown wire format.
const BAD_MLS: [u8; 4] = [0, 1, 0, 9];

/// Proposals that fail: one bad message.
fn bad_proposals() -> Vec<u8> {
    let mut p = vec![0u8, 4];
    p.extend_from_slice(&BAD_MLS);
    p
}

fn texts(events: &[Arc<VoiceConnectionEvent>], debug: bool) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &**e {
            VoiceConnectionEvent::Debug(m) if debug => Some(m.clone()),
            VoiceConnectionEvent::Warn(m) if !debug => Some(m.clone()),
            _ => None,
        })
        .collect()
}

/// A call where the bot, the peer and the external sender formed an MLS group and executed
/// transition `TRANSITION`.
struct Call {
    c: Connected,
    peer: DaveSession,
    seen: Vec<Arc<VoiceConnectionEvent>>,
    es: ExternalSender,
}

const TRANSITION: u16 = 7;

async fn e2ee_call(options: VoiceConnectionOptions) -> Call {
    let mut c = connected_with(options, EncryptionMode::Aes256GcmRtpsize, 1).await;
    let mut seen = std::mem::take(&mut c.seen);
    seen.extend(drain(&mut c.events));
    let es = ExternalSender::new(CHANNEL);
    // The session sent its key package when SESSION_DESCRIPTION gave version 1.
    let key_package = recv_binary(&mut c.socket).await;
    assert_eq!(key_package[0], 26);
    c.socket.act(MockAction::Binary(binary(4, 25, &es.marshalled())));
    // The peer joins: it is announced, then proposed by the external sender.
    c.socket
        .send(json!({ "op": 11, "d": { "user_ids": [PEER.to_string()] } }));
    let v1 = NonZeroU16::new(1).unwrap();
    let mut peer = DaveSession::new(v1, PEER, CHANNEL, None).unwrap();
    peer.set_external_sender(&es.marshalled()).unwrap();
    let peer_kp = peer.create_key_package().unwrap();
    let mut proposals = vec![0u8];
    proposals.extend(es.propose_add(0, &peer_kp));
    c.socket.act(MockAction::Binary(binary(5, 27, &proposals)));
    // The bot commits and welcomes the peer.
    let commit_welcome = recv_binary(&mut c.socket).await;
    assert_eq!(commit_welcome[0], 28);
    let (commit, welcome) = split_commit_welcome(&commit_welcome[1..]);
    let welcome = welcome.expect("a welcome for the peer");
    // The server announces the commit; the bot prepares the transition and says it is ready.
    let mut announce = TRANSITION.to_be_bytes().to_vec();
    announce.extend(&commit);
    c.socket.act(MockAction::Binary(binary(6, 29, &announce)));
    let ready = c.socket.recv_op(23).await;
    assert_eq!(ready["d"], json!({ "transition_id": TRANSITION }));
    peer.process_welcome(&welcome, Some(&[BOT, PEER])).unwrap();
    peer.prepare_transition(TRANSITION, 1).unwrap();
    assert!(peer.execute_transition(TRANSITION).unwrap());
    c.socket.send(json!({ "op": 22, "d": { "transition_id": TRANSITION } }));
    let transition = until(&mut c.events, |e| {
        seen.push(Arc::new(e.clone()));
        match e {
            VoiceConnectionEvent::DaveTransition {
                transition_id,
                protocol_version,
            } => Some((*transition_id, *protocol_version)),
            _ => None,
        }
    })
    .await;
    assert_eq!(transition, (TRANSITION, 1));
    seen.extend(drain(&mut c.events));
    Call { c, peer, seen, es }
}

/// The DAVE frames the server receives (transport decrypted).
async fn audio(server: &VoiceServer) -> Vec<u8> {
    loop {
        let (packet, _) = server.recv_udp().await;
        if packet.len() > 4 {
            let (_, payload) = VoiceServer::open_rtp(EncryptionMode::Aes256GcmRtpsize, &packet).unwrap();
            if payload != [0xF8, 0xFF, 0xFE] {
                return payload;
            }
        }
    }
}

async fn verification(vc: &VoiceConnection) -> String {
    vc.get_verification_code(UserId::new(PEER)).await.unwrap()
}

// parity: VoiceConnection.connect:session-dave, VoiceConnection._reinitDaveSession:create, VoiceConnection._reinitDaveSession:key-package, VoiceConnection._handleBinaryMessage:header, VoiceConnection._handleBinaryMessage:external-sender, VoiceConnection._handleBinaryMessage:proposals, VoiceConnection._handleBinaryMessage:commit-welcome, VoiceConnection._handleBinaryMessage:commit-prepare, VoiceConnection.connect:dave-execute-transition, VoiceConnection._executeDaveTransition:execute, VoiceConnection._executeDaveTransition:version, VoiceConnection._executeDaveTransition:done, VoiceConnection._recognizedUsers:users, VoiceConnection._isDaveActive:active, VoiceConnection._sendAudioFrame:dave, VoiceConnection._onUDPMessage:dave, VoiceConnection._daveDecrypt:decrypt, VoiceConnection.getVerificationCode:code, VoiceConnection.get:voicePrivacyCode:code
#[tokio::test]
async fn encrypted_call() {
    let Call { c, mut peer, seen, .. } = e2ee_call(VoiceConnectionOptions::default()).await;
    let debug = texts(&seen, true);
    assert!(
        debug.contains(&"DAVE session initialized (protocol version 1)".to_string()),
        "{debug:?}"
    );
    assert!(debug.contains(&"Set DAVE MLS external sender".to_string()));
    assert!(debug.iter().any(|d| d.starts_with("Rec binary opcode 25 (")));
    assert!(debug.contains(&format!(
        "DAVE transition {TRANSITION} executed (protocol version 1 -> 1)"
    )));
    assert_eq!(c.vc.ws_sequence(), 6);
    assert!(c.vc.run(|ctx| ctx.dave_active()));
    assert_eq!(
        c.vc.run(|ctx| crate::voice::voice_connection::recognized_users(&ctx.st)),
        vec![PEER, BOT]
    );
    // Audio the bot sends is end-to-end encrypted: the peer decrypts it.
    c.vc.send_audio_frame(b"bot audio", None);
    let frame = audio(&c.server).await;
    assert_ne!(frame, b"bot audio");
    assert_eq!(&frame[frame.len() - 2..], &[0xFA, 0xFA]);
    assert_eq!(peer.decrypt(BOT, MediaType::AUDIO, &frame).unwrap(), b"bot audio");
    // Audio of the peer is decrypted on receive.
    let stream = c.vc.receive(VoiceDataType::Opus);
    let mut rx = stream.subscribe();
    c.socket
        .send(json!({ "op": 5, "d": { "ssrc": 99, "user_id": PEER.to_string(), "speaking": 1 } }));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let encrypted = peer.encrypt_opus(b"peer audio").unwrap().into_owned();
    c.server
        .send_rtp(
            c.client,
            EncryptionMode::Aes256GcmRtpsize,
            &RtpPacket::new(3, 99, &encrypted),
        )
        .await;
    let got = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got.data, b"peer audio");
    // Verification codes and the privacy code match the other member's.
    assert_eq!(verification(&c.vc).await, peer.get_verification_code(BOT).unwrap());
    let state = c.vc.dave_session().expect("a DAVE session");
    assert!(state.ready && state.can_encrypt && state.protocol_version == 1);
    assert_eq!(state.voice_privacy_code, c.vc.voice_privacy_code());
    assert_eq!(c.vc.voice_privacy_code().as_deref(), peer.voice_privacy_code());
    assert!(c.vc.voice_privacy_code().is_some());
}

// parity: VoiceConnection._daveDecrypt:unknown-user, VoiceConnection._daveDecrypt:failure-counted, VoiceConnection._daveDecrypt:recovery, VoiceConnection._daveDecrypt:failure-drop, VoiceConnection._daveDecrypt:success-tracking, VoiceConnection._recoverFromInvalidTransition:warn, VoiceConnection._recoverFromInvalidTransition:state, VoiceConnection._recoverFromInvalidTransition:send, VoiceConnection._recoverFromInvalidTransition:reinit, VoiceConnection._reinitDaveSession:external-sender
#[tokio::test]
async fn decryption_failures_recover() {
    let Call { mut c, mut peer, .. } = e2ee_call(VoiceConnectionOptions {
        decryption_failure_tolerance: Some(2),
        ..Default::default()
    })
    .await;
    let peer_id = Some(UserId::new(PEER));
    // An unknown sender is dropped.
    assert!(c.vc.run(|ctx| ctx.dave_decrypt(None, vec![1, 2, 0xFA, 0xFA])).is_none());
    // Failures are counted per user; past the tolerance, the session recovers.
    for _ in 0..2 {
        assert!(c.vc.run(|ctx| ctx.dave_decrypt(peer_id, vec![9; 40])).is_none());
    }
    let good = peer.encrypt_opus(b"fine").unwrap().into_owned();
    // A success clears the user's count while failures are tracked.
    assert_eq!(c.vc.run(|ctx| ctx.dave_decrypt(peer_id, good)).unwrap(), b"fine");
    assert!(c.vc.run(|ctx| ctx.st.dave_decryption_failures.is_empty()));
    for _ in 0..3 {
        c.vc.run(|ctx| ctx.dave_decrypt(peer_id, vec![9; 40]));
    }
    let events = drain(&mut c.events);
    let debug = texts(&events, true);
    assert!(debug.iter().any(|d| d.starts_with(&format!(
        "Failed to decrypt end-to-end encrypted packet from {PEER} (1 consecutive failures): "
    ))));
    let warnings = texts(&events, false);
    assert!(warnings.iter().any(|w| w.starts_with(&format!(
        "Failed to decrypt 3 consecutive end-to-end encrypted packets from {PEER}: "
    ))));
    assert!(warnings.contains(&format!("Invalidating DAVE transition {TRANSITION}")));
    assert!(debug.contains(&"DAVE session reinitialized (protocol version 1)".to_string()));
    let invalid = c.socket.recv_op(31).await;
    assert_eq!(invalid["d"], json!({ "transition_id": TRANSITION }));
    let key_package = recv_binary(&mut c.socket).await;
    assert_eq!(key_package[0], 26);
    assert!(c.vc.run(|ctx| ctx.st.dave_reinitializing && ctx.st.dave_decryption_failures.is_empty()));
    // While reinitialising, failures are not counted.
    c.vc.run(|ctx| ctx.dave_decrypt(peer_id, vec![9; 40]));
    let debug = texts(&drain(&mut c.events), true);
    assert!(
        debug.contains(&format!(
            "Failed to decrypt end-to-end encrypted packet from {PEER} (session transitioning)"
        )),
        "{debug:?}"
    );
}

// parity: VoiceConnection.connect:dave-prepare-transition, VoiceConnection.connect:dave-prepare-epoch, VoiceConnection._reinitDaveSession:pending, VoiceConnection.connect:dave-transition-zero, VoiceConnection._executeDaveTransition:downgrade, VoiceConnection._executeDaveTransition:upgrade, VoiceConnection._executeDaveTransition:not-prepared, VoiceConnection._daveDecrypt:failure-downgraded, VoiceConnection._daveDecrypt:encrypted-not-active, VoiceConnection._reinitDaveSession:passthrough, VoiceConnection._sendAudioFrame:no-session
#[tokio::test]
async fn downgrade_and_upgrade() {
    let Call { mut c, mut peer, .. } = e2ee_call(VoiceConnectionOptions::default()).await;
    // A transition to version 0: prepared (passthrough), acknowledged, executed.
    c.socket
        .send(json!({ "op": 21, "d": { "transition_id": 9, "protocol_version": 0 } }));
    assert_eq!(c.socket.recv_op(23).await["d"], json!({ "transition_id": 9 }));
    c.socket.send(json!({ "op": 22, "d": { "transition_id": 9 } }));
    until(&mut c.events, |e| {
        matches!(
            e,
            VoiceConnectionEvent::DaveTransition {
                transition_id: 9,
                protocol_version: 0
            }
        )
        .then_some(())
    })
    .await;
    let events = drain(&mut c.events);
    let _ = events;
    assert_eq!(c.vc.dave_protocol_version(), 0);
    assert!(c.vc.run(|ctx| ctx.st.dave_downgraded && !ctx.dave_active()));
    // Downgraded: plain frames pass, DAVE frames of users that may not pass through are dropped.
    let peer_id = Some(UserId::new(PEER));
    assert_eq!(
        c.vc.run(|ctx| ctx.dave_decrypt(peer_id, b"plain".to_vec())).unwrap(),
        b"plain"
    );
    let encrypted = peer.encrypt_opus(b"x").unwrap().into_owned();
    c.vc.run(|ctx| ctx.dave_decrypt(peer_id, encrypted));
    // Unprepared transitions are refused.
    c.socket.send(json!({ "op": 22, "d": { "transition_id": 77 } }));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let all = drain(&mut c.events);
    let warnings = texts(&all, false);
    assert!(warnings.contains(&"Received DAVE execute transition 77, but it was not prepared".to_string()));
    // Transition 0 runs at once (a reinitialisation).
    c.socket
        .send(json!({ "op": 21, "d": { "transition_id": 0, "protocol_version": 0 } }));
    until(&mut c.events, |e| {
        matches!(e, VoiceConnectionEvent::DaveTransition { transition_id: 0, .. }).then_some(())
    })
    .await;
    // Upgrade: epoch 1 creates a new group; the session lets plain frames through until a
    // transition other than 0 runs.
    c.vc.run(|ctx| ctx.st.dave_pending_transitions.insert(99, 1));
    c.socket
        .send(json!({ "op": 24, "d": { "epoch": 1, "protocol_version": 1 } }));
    let key_package = recv_binary(&mut c.socket).await;
    assert_eq!(key_package[0], 26);
    assert!(
        c.vc.run(|ctx| ctx.st.dave_pending_transitions.is_empty()),
        "the reinitialised session forgets the prepared transitions"
    );
    let debug = texts(&drain(&mut c.events), true);
    assert!(
        debug.contains(&"Preparing DAVE epoch 1 (protocol version 1)".to_string()),
        "{debug:?}"
    );
    assert!(c.vc.run(|ctx| ctx.st.dave_downgraded));
    c.socket
        .send(json!({ "op": 21, "d": { "transition_id": 12, "protocol_version": 1 } }));
    c.socket.recv_op(23).await;
    // Executing a transition other than 0 out of the downgrade upgrades.
    c.socket.send(json!({ "op": 22, "d": { "transition_id": 12 } }));
    let mut seen = Vec::new();
    until(&mut c.events, |e| {
        seen.push(Arc::new(e.clone()));
        matches!(e, VoiceConnectionEvent::DaveTransition { transition_id: 12, .. }).then_some(())
    })
    .await;
    assert!(c.vc.run(|ctx| !ctx.st.dave_downgraded));
    // A transition the session does not know is not executed, and is forgotten.
    let executed = c.vc.run(|ctx| {
        ctx.st.dave_pending_transitions.insert(14, 1);
        ctx.execute_dave_transition(14)
    });
    assert!(!executed);
    assert!(c.vc.run(|ctx| !ctx.st.dave_pending_transitions.contains_key(&14)));
    let debug = texts(&seen, true);
    assert!(debug.contains(&"DAVE protocol upgraded".to_string()), "{debug:?}");
    // End-to-end encrypted without a session: audio is not sent.
    c.vc.run(|ctx| ctx.st.dave_session = None);
    let mut buf = [0u8; 2048];
    while tokio::time::timeout(Duration::from_millis(30), c.server.udp.recv_from(&mut buf))
        .await
        .is_ok()
    {}
    c.vc.send_audio_frame(b"secret", None);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut buf = [0u8; 64];
    let nothing = tokio::time::timeout(Duration::from_millis(100), c.server.udp.recv_from(&mut buf)).await;
    assert!(nothing.is_err() || buf.starts_with(&[0x80, 0xC8]));
}

// parity: VoiceConnection._handleBinaryMessage:short, VoiceConnection._handleBinaryMessage:no-session, VoiceConnection._handleBinaryMessage:other-ops, VoiceConnection._handleBinaryMessage:proposals-failure, VoiceConnection._handleBinaryMessage:commit-failure, VoiceConnection._handleBinaryMessage:commit-ignored, VoiceConnection._reinitDaveSession:reset, VoiceConnection._daveDecrypt:not-ready-e2ee, VoiceConnection._daveDecrypt:not-ready-plain, VoiceConnection._daveDecrypt:failure-transitioning, VoiceConnection._onUDPMessage:dave-no-session
#[tokio::test]
async fn binary_failures() {
    // Without session, every binary op but the external sender is ignored; short ones too.
    let c = connected_with(VoiceConnectionOptions::default(), EncryptionMode::Aes256GcmRtpsize, 0).await;
    c.socket.act(MockAction::Binary(vec![0, 1]));
    c.socket.act(MockAction::Binary(binary(2, 27, &[0, 1, 2])));
    c.socket.act(MockAction::Binary(binary(3, 25, b"sender")));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(c.vc.ws_sequence(), 3);
    assert!(!c.vc.has_dave_session());
    // A call expecting DAVE without session: DAVE frames are not readable.
    c.vc.run(|ctx| {
        ctx.st.dave_protocol_version = 1;
        ctx.st.dave_downgraded = false;
    });
    let stream = c.vc.receive(VoiceDataType::Opus);
    let mut rx = stream.subscribe();
    c.server
        .send_rtp(
            c.client,
            EncryptionMode::Aes256GcmRtpsize,
            &RtpPacket::new(4, 5, &[1, 2, 0xFA, 0xFA]),
        )
        .await;
    c.server
        .send_rtp(
            c.client,
            EncryptionMode::Aes256GcmRtpsize,
            &RtpPacket::new(5, 5, b"plain"),
        )
        .await;
    let got = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got.data, b"plain");
    c.vc.run(|ctx| ctx.st.dave_protocol_version = 0);
    // A call with DAVE before the group exists.
    let mut c = connected_with(VoiceConnectionOptions::default(), EncryptionMode::Aes256GcmRtpsize, 1).await;
    recv_binary(&mut c.socket).await;
    let peer_id = Some(UserId::new(PEER));
    // Not ready and end-to-end expected: dropped; downgraded: passed.
    assert!(c.vc.run(|ctx| ctx.dave_decrypt(peer_id, b"x".to_vec())).is_none());
    c.vc.run(|ctx| ctx.st.dave_downgraded = true);
    assert_eq!(c.vc.run(|ctx| ctx.dave_decrypt(peer_id, b"x".to_vec())).unwrap(), b"x");
    c.vc.run(|ctx| ctx.st.dave_downgraded = false);
    // A commit without group is ignored.
    let mut ignored = 21u16.to_be_bytes().to_vec();
    ignored.extend_from_slice(&BAD_MLS);
    c.socket.act(MockAction::Binary(binary(4, 29, &ignored)));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let early = drain(&mut c.events);
    assert!(texts(&early, true).contains(&"DAVE MLS commit ignored (transition 21)".to_string()));
    // Garbage proposals before any transition disconnect.
    c.socket.act(MockAction::Binary(binary(5, 27, &bad_proposals())));
    let error = until(&mut c.events, |e| match e {
        VoiceConnectionEvent::Disconnect(err) => Some(err.as_ref().map(|e| e.to_string())),
        _ => None,
    })
    .await;
    assert_eq!(error.as_deref(), Some("Failed to process DAVE MLS proposals"));
    // In an established group, a commit the session cannot use invalidates its transition.
    let Call { mut c, .. } = e2ee_call(VoiceConnectionOptions::default()).await;
    drain(&mut c.events);
    // An external sender once in a group is refused with a warning.
    let es = ExternalSender::new(CHANNEL);
    c.socket.act(MockAction::Binary(binary(7, 25, &es.marshalled())));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let refused = texts(&drain(&mut c.events), false);
    assert!(
        refused
            .iter()
            .any(|w| w.starts_with("Failed to set DAVE MLS external sender: ")),
        "{refused:?}"
    );
    let mut bad = 21u16.to_be_bytes().to_vec();
    bad.extend_from_slice(&BAD_MLS);
    c.socket.act(MockAction::Binary(binary(7, 29, &bad)));
    assert_eq!(c.socket.recv_op(31).await["d"], json!({ "transition_id": 21 }));
    recv_binary(&mut c.socket).await;
    // After a transition, proposals that fail invalidate it, unless already reinitialising.
    let Call { mut c, .. } = e2ee_call(VoiceConnectionOptions::default()).await;
    let mut warnings = Vec::new();
    warnings.extend(texts(&drain(&mut c.events), false));
    c.socket.act(MockAction::Binary(binary(7, 27, &bad_proposals())));
    assert_eq!(c.socket.recv_op(31).await["d"], json!({ "transition_id": TRANSITION }));
    recv_binary(&mut c.socket).await;
    c.socket.act(MockAction::Binary(binary(8, 27, &bad_proposals())));
    // A welcome that fails invalidates its transition.
    let mut bad = 22u16.to_be_bytes().to_vec();
    bad.extend_from_slice(&BAD_MLS);
    c.socket.act(MockAction::Binary(binary(9, 30, &bad)));
    assert_eq!(
        c.socket.recv_op(31).await["d"],
        json!({ "transition_id": 22 }),
        "only one invalidation per failure"
    );
    recv_binary(&mut c.socket).await;
    // Another op is ignored.
    c.socket.act(MockAction::Binary(binary(10, 26, b"x")));
    tokio::time::sleep(Duration::from_millis(50)).await;
    warnings.extend(texts(&drain(&mut c.events), false));
    assert_eq!(
        warnings
            .iter()
            .filter(|w| w.starts_with("Failed to process DAVE MLS proposals: "))
            .count(),
        2,
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.starts_with("Failed to process DAVE MLS welcome (transition 22): "))
    );
    // Version 0 with a session: the session is reset to passthrough.
    c.vc.run(|ctx| {
        ctx.st.dave_protocol_version = 0;
        ctx.reinit_dave_session();
    });
    let debug = texts(&drain(&mut c.events), true);
    assert!(debug.contains(&"DAVE session reset".to_string()));
}

/// The server announces a commit with a transition; the bot says it is ready, then executes the
/// transition when told to. Returns the commit the bot sent.
async fn commit_round(c: &mut Connected, seq: u16, transition: u16) -> (Vec<u8>, Option<Vec<u8>>) {
    let commit_welcome = recv_binary(&mut c.socket).await;
    assert_eq!(commit_welcome[0], 28);
    let (commit, welcome) = split_commit_welcome(&commit_welcome[1..]);
    let mut announce = transition.to_be_bytes().to_vec();
    announce.extend(&commit);
    c.socket.act(MockAction::Binary(binary(seq, 29, &announce)));
    let ready = c.socket.recv_op(23).await;
    assert_eq!(ready["d"], json!({ "transition_id": transition }));
    (commit, welcome)
}

async fn execute(c: &mut Connected, transition: u16) {
    c.socket.send(json!({ "op": 22, "d": { "transition_id": transition } }));
    until(&mut c.events, |e| {
        matches!(e, VoiceConnectionEvent::DaveTransition { transition_id, .. } if *transition_id == transition)
            .then_some(())
    })
    .await;
}

/// A third member joins the group, then the second one leaves: the bot commits each change, and
/// its audio is readable by the members only.
// parity: VoiceConnection._handleBinaryMessage:proposals, VoiceConnection._handleBinaryMessage:commit-welcome, VoiceConnection._handleBinaryMessage:commit-prepare, VoiceConnection._recognizedUsers:users
#[tokio::test]
async fn members_join_and_leave() {
    const THIRD: u64 = 13;
    let Call {
        mut c, mut peer, es, ..
    } = e2ee_call(VoiceConnectionOptions::default()).await;
    let v1 = NonZeroU16::new(1).unwrap();
    // Epoch 1 -> 2: the third member is announced, then proposed to every member.
    c.socket
        .send(json!({ "op": 11, "d": { "user_ids": [THIRD.to_string()] } }));
    let mut third = DaveSession::new(v1, THIRD, CHANNEL, None).unwrap();
    third.set_external_sender(&es.marshalled()).unwrap();
    let add = es.propose_add(1, &third.create_key_package().unwrap());
    let mut proposals = vec![0u8];
    proposals.extend(&add);
    c.socket.act(MockAction::Binary(binary(7, 27, &proposals)));
    peer.process_proposals(ProposalsOperationType::APPEND, &add, Some(&[BOT, PEER, THIRD]))
        .unwrap();
    let (commit, welcome) = commit_round(&mut c, 8, 8).await;
    assert!(peer.process_commit(&commit).unwrap());
    third
        .process_welcome(
            &welcome.expect("a welcome for the third member"),
            Some(&[BOT, PEER, THIRD]),
        )
        .unwrap();
    for member in [&mut peer, &mut third] {
        member.prepare_transition(8, 1).unwrap();
        assert!(member.execute_transition(8).unwrap());
    }
    execute(&mut c, 8).await;
    c.vc.send_audio_frame(b"to both", None);
    let frame = audio(&c.server).await;
    assert_eq!(peer.decrypt(BOT, MediaType::AUDIO, &frame).unwrap(), b"to both");
    assert_eq!(third.decrypt(BOT, MediaType::AUDIO, &frame).unwrap(), b"to both");
    // Epoch 2 -> 3: the peer disconnects and is revoked (leaf 1: the bot created the group).
    c.socket.send(json!({ "op": 13, "d": { "user_id": PEER.to_string() } }));
    let remove = es.propose_remove(2, 1);
    let mut proposals = vec![0u8];
    proposals.extend(&remove);
    c.socket.act(MockAction::Binary(binary(9, 27, &proposals)));
    third
        .process_proposals(ProposalsOperationType::APPEND, &remove, None)
        .unwrap();
    let (commit, welcome) = commit_round(&mut c, 10, 9).await;
    assert!(welcome.is_none(), "nobody to welcome");
    assert!(third.process_commit(&commit).unwrap());
    third.prepare_transition(9, 1).unwrap();
    assert!(third.execute_transition(9).unwrap());
    execute(&mut c, 9).await;
    assert_eq!(
        c.vc.run(|ctx| crate::voice::voice_connection::recognized_users(&ctx.st)),
        vec![THIRD, BOT]
    );
    c.vc.send_audio_frame(b"to the third", None);
    let frame = audio(&c.server).await;
    assert_eq!(third.decrypt(BOT, MediaType::AUDIO, &frame).unwrap(), b"to the third");
    assert!(
        peer.decrypt(BOT, MediaType::AUDIO, &frame).is_err(),
        "the revoked member cannot read the new epoch"
    );
    // Verification codes: the third member's matches, the revoked peer has none.
    assert_eq!(
        c.vc.get_verification_code(UserId::new(THIRD)).await.unwrap(),
        third.get_verification_code(BOT).unwrap()
    );
    assert!(c.vc.get_verification_code(UserId::new(PEER)).await.is_err());
}
