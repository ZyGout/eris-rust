//! End-to-end encryption (DAVE) of a voice connection: the session, its transitions and the
//! binary MLS messages of the voice gateway (Eris's `_reinitDaveSession`,
//! `_executeDaveTransition`, `_handleBinaryMessage`...), on top of the `davey` crate.

use std::num::NonZeroU16;

use davey::{DaveSession, ProposalsOperationType};
use serde_json::json;

use super::{Ctx, VoiceConnectionEvent, recognized_users};

/// Runs a DAVE call on data from the voice server: a panic of the MLS decoder on malformed data
/// (its debug assertions) becomes an error instead of ending the socket task.
pub(crate) fn guarded<T, E: std::fmt::Display>(f: impl FnOnce() -> Result<T, E>) -> Result<T, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => Err("malformed MLS message".to_string()),
    }
}
use crate::constants::VoiceOpcode;
use crate::error::Error;

impl Ctx<'_> {
    /// Eris's `_isDaveActive`: a protocol version, not downgraded, and a ready session.
    pub(crate) fn dave_active(&self) -> bool {
        self.st.dave_protocol_version != 0
            && !self.st.dave_downgraded
            && self.st.dave_session.as_ref().is_some_and(DaveSession::is_ready)
    }

    /// Eris's `_reinitDaveSession`.
    pub(crate) fn reinit_dave_session(&mut self) {
        // Resetting the session drops its prepared transitions.
        self.st.dave_pending_transitions.clear();
        let version = self.st.dave_protocol_version;
        if let (Some(v), true) = (NonZeroU16::new(version), self.vc.dave_enabled) {
            let user = self.st.user_id.map_or(0, |u| u.get());
            let channel = self.st.channel_id.map_or(0, |c| c.get());
            match self.st.dave_session.as_mut() {
                Some(session) => {
                    if let Err(e) = session.reinit(v, user, channel, None) {
                        self.warn(format!("Failed to reinitialize the DAVE session: {e}"));
                        return;
                    }
                    self.debug(format!("DAVE session reinitialized (protocol version {version})"));
                }
                None => match DaveSession::new(v, user, channel, None) {
                    Ok(session) => {
                        self.st.dave_session = Some(session);
                        self.debug(format!("DAVE session initialized (protocol version {version})"));
                    }
                    Err(e) => {
                        self.warn(format!("Failed to create the DAVE session: {e}"));
                        return;
                    }
                },
            }
            let external = self.st.dave_external_sender.clone();
            let downgraded = self.st.dave_downgraded;
            let Some(session) = self.st.dave_session.as_mut() else {
                return;
            };
            // `try { setExternalSender } catch {}`: the stored bytes came from the voice server,
            // so a decoder panic on them is caught too.
            if let Some(external) = external {
                let _ = guarded(|| session.set_external_sender(&external));
            }
            // When upgrading, unencrypted frames are still received until the transition runs.
            if downgraded {
                session.set_passthrough_mode(true, None);
            }
            match session.create_key_package() {
                Ok(key_package) => self.send_ws_binary(VoiceOpcode::DaveMlsKeyPackage, &key_package),
                Err(e) => self.warn(format!("Failed to create the DAVE key package: {e}")),
            }
        } else if let Some(session) = self.st.dave_session.as_mut() {
            let _ = session.reset();
            session.set_passthrough_mode(true, None);
            self.debug("DAVE session reset");
        }
    }

    /// Eris's `_recoverFromInvalidTransition`.
    pub(crate) fn recover_from_invalid_transition(&mut self, transition_id: u16) {
        self.warn(format!("Invalidating DAVE transition {transition_id}"));
        self.st.dave_reinitializing = true;
        self.st.dave_decryption_failures.clear();
        self.send_ws(
            VoiceOpcode::DaveMlsInvalidCommitWelcome,
            json!({ "transition_id": transition_id }),
        );
        self.reinit_dave_session();
    }

    /// Eris's `_executeDaveTransition`.
    pub(crate) fn execute_dave_transition(&mut self, transition_id: u16) -> bool {
        let Some(&version) = self.st.dave_pending_transitions.get(&transition_id) else {
            self.warn(format!(
                "Received DAVE execute transition {transition_id}, but it was not prepared"
            ));
            return false;
        };
        // Transition 0 is executed by the DAVE session itself.
        if transition_id != 0
            && let Some(session) = self.st.dave_session.as_mut()
        {
            let executed = match session.execute_transition(transition_id) {
                Ok(executed) => executed,
                Err(e) => {
                    let message = format!("Failed to execute DAVE transition {transition_id}: {e}");
                    self.warn(message);
                    false
                }
            };
            if !executed {
                self.st.dave_pending_transitions.remove(&transition_id);
                return false;
            }
        }
        let old = self.st.dave_protocol_version;
        self.st.dave_protocol_version = version;
        self.st.dave_pending_transitions.remove(&transition_id);
        if old != version && version == 0 {
            self.st.dave_downgraded = true;
            self.debug("DAVE protocol downgraded");
        } else if transition_id > 0 && self.st.dave_downgraded {
            self.st.dave_downgraded = false;
            if let Some(session) = self.st.dave_session.as_mut() {
                session.set_passthrough_mode(false, Some(10));
            }
            self.debug("DAVE protocol upgraded");
        }
        self.st.dave_reinitializing = false;
        self.st.last_transition_id = Some(transition_id);
        self.debug(format!(
            "DAVE transition {transition_id} executed (protocol version {old} -> {version})"
        ));
        self.emit(VoiceConnectionEvent::DaveTransition {
            transition_id,
            protocol_version: version,
        });
        true
    }

    /// Prepares a transition announced by the gateway or by a commit, then executes transition 0
    /// at once or acknowledges another one.
    fn prepare_and_acknowledge(&mut self, transition_id: u16) {
        if transition_id == 0 {
            self.execute_dave_transition(0);
        } else {
            self.send_ws(
                VoiceOpcode::DaveTransitionReady,
                json!({ "transition_id": transition_id }),
            );
        }
    }

    /// DAVE_PREPARE_TRANSITION (op 21).
    pub(crate) fn dave_prepare_transition(&mut self, transition_id: u16, version: u16) {
        self.debug(format!(
            "Preparing DAVE transition {transition_id} (protocol version {version})"
        ));
        self.st.dave_pending_transitions.insert(transition_id, version);
        if let Some(session) = self.st.dave_session.as_mut() {
            let _ = session.prepare_transition(transition_id, version);
            // Downgrading to transport-only encryption: unencrypted frames can come at once.
            if version == 0 {
                session.set_passthrough_mode(true, None);
            }
        }
        self.prepare_and_acknowledge(transition_id);
    }

    /// DAVE_PREPARE_EPOCH (op 24): epoch 1 is a new MLS group.
    pub(crate) fn dave_prepare_epoch(&mut self, epoch: u64, version: u16) {
        self.debug(format!("Preparing DAVE epoch {epoch} (protocol version {version})"));
        if epoch == 1 {
            self.st.dave_protocol_version = version;
            self.reinit_dave_session();
        }
    }

    /// Eris's `_handleBinaryMessage`: sequence (2 bytes), opcode (1 byte), payload.
    pub(crate) fn handle_binary(&mut self, message: &[u8]) {
        if message.len() < 3 {
            return;
        }
        self.st.ws_sequence = i64::from(u16::from_be_bytes([message[0], message[1]]));
        let op = VoiceOpcode::from_value(u64::from(message[2]));
        if self.vc.events.has_listeners() {
            self.debug(format!(
                "Rec binary opcode {} ({} bytes)",
                message[2],
                message.len() - 3
            ));
        }
        if op == VoiceOpcode::DaveMlsExternalSender {
            let external = message[3..].to_vec();
            self.st.dave_external_sender = Some(external.clone());
            if let Some(session) = self.st.dave_session.as_mut() {
                match guarded(|| session.set_external_sender(&external)) {
                    Ok(()) => self.debug("Set DAVE MLS external sender"),
                    Err(e) => self.warn(format!("Failed to set DAVE MLS external sender: {e}")),
                }
            }
            return;
        }
        if self.st.dave_session.is_none() {
            return;
        }
        match op {
            VoiceOpcode::DaveMlsProposals => {
                if message.len() < 4 {
                    return;
                }
                let recognized = recognized_users(&self.st);
                let operation = if message[3] == 1 {
                    ProposalsOperationType::REVOKE
                } else {
                    ProposalsOperationType::APPEND
                };
                let session = self.st.dave_session.as_mut().expect("checked");
                match guarded(|| session.process_proposals(operation, &message[4..], Some(&recognized))) {
                    Ok(Some(result)) => {
                        let mut data = result.commit;
                        if let Some(welcome) = result.welcome {
                            data.extend_from_slice(&welcome);
                        }
                        self.send_ws_binary(VoiceOpcode::DaveMlsCommitWelcome, &data);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        self.warn(format!("Failed to process DAVE MLS proposals: {e}"));
                        match self.st.last_transition_id {
                            Some(last) => {
                                if !self.st.dave_reinitializing {
                                    self.recover_from_invalid_transition(last);
                                }
                            }
                            None => self
                                .disconnect(Some(Error::Voice("Failed to process DAVE MLS proposals".into())), false),
                        }
                    }
                }
            }
            VoiceOpcode::DaveMlsAnnounceCommitTransition | VoiceOpcode::DaveMlsWelcome => {
                if message.len() < 5 {
                    return;
                }
                let transition_id = u16::from_be_bytes([message[3], message[4]]);
                let welcome = op == VoiceOpcode::DaveMlsWelcome;
                let recognized = recognized_users(&self.st);
                let session = self.st.dave_session.as_mut().expect("checked");
                let processed = if welcome {
                    guarded(|| session.process_welcome(&message[5..], Some(&recognized))).map(|()| true)
                } else {
                    guarded(|| session.process_commit(&message[5..]))
                };
                match processed {
                    Ok(false) => {
                        self.debug(format!("DAVE MLS commit ignored (transition {transition_id})"));
                    }
                    Ok(true) => {
                        let session = self.st.dave_session.as_mut().expect("checked");
                        let version = session.protocol_version().get();
                        if let Err(e) = session.prepare_transition(transition_id, version) {
                            self.warn(format!(
                                "Failed to process DAVE MLS {} (transition {transition_id}): {e}",
                                if welcome { "welcome" } else { "commit" }
                            ));
                            self.recover_from_invalid_transition(transition_id);
                            return;
                        }
                        self.st.dave_pending_transitions.insert(transition_id, version);
                        self.prepare_and_acknowledge(transition_id);
                    }
                    Err(e) => {
                        self.warn(format!(
                            "Failed to process DAVE MLS {} (transition {transition_id}): {e}",
                            if welcome { "welcome" } else { "commit" }
                        ));
                        self.recover_from_invalid_transition(transition_id);
                    }
                }
            }
            _ => {}
        }
    }
}
