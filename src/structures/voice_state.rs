//! `VoiceState`: the voice state of a guild member.

use serde_json::Value;

use crate::error::Result;
use crate::id::{ChannelId, UserId};
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// The voice state of a member (Eris's `VoiceState`); its id is the user id.
    pub struct VoiceState {
        /// The user (Discord's `user_id`).
        pub id: UserId,
        /// The voice channel, `None` when not connected.
        pub channel_id: Option<ChannelId>,
        /// The voice session, `None` when not connected.
        pub session_id: Option<String>,
        /// Whether the member is server-muted.
        pub mute: bool,
        /// Whether the member is server-deafened.
        pub deaf: bool,
        /// When the member asked to speak in a stage (Unix milliseconds).
        pub request_to_speak_timestamp: Option<u64>,
        /// Whether the member muted themselves.
        pub self_mute: bool,
        /// Whether the member deafened themselves.
        pub self_deaf: bool,
        /// Whether the member streams.
        pub self_stream: bool,
        /// Whether the member's camera is on.
        pub self_video: bool,
        /// Whether the member is suppressed (stage audience).
        pub suppress: bool,
    }
}

display_id!(VoiceState);

impl VoiceState {
    /// A voice state from a payload; the id is `user_id` (or `id` when given).
    pub fn new(data: &Value) -> Self {
        let mut state = Self {
            id: json::id(data, "user_id")
                .or_else(|| json::id(data, "id"))
                .unwrap_or_default(),
            channel_id: None,
            session_id: None,
            mute: false,
            deaf: false,
            request_to_speak_timestamp: None,
            self_mute: false,
            self_deaf: false,
            self_stream: false,
            self_video: false,
            suppress: false,
        };
        state.update(data);
        state
    }

    /// Applies a partial payload. A present `channel_id` sets the channel and the session (none
    /// when the channel is `null`); without it the current values are kept.
    pub fn update(&mut self, data: &Value) {
        if json::has(data, "channel_id") {
            self.channel_id = json::id(data, "channel_id");
            self.session_id = if self.channel_id.is_some() {
                json::string(data, "session_id")
            } else {
                None
            };
        }
        let flag = |key: &str| data.get(key).and_then(Value::as_bool);
        if let Some(v) = flag("mute") {
            self.mute = v;
        }
        if let Some(v) = flag("deaf") {
            self.deaf = v;
        }
        if json::has(data, "request_to_speak_timestamp") {
            self.request_to_speak_timestamp = json::timestamp(data, "request_to_speak_timestamp");
        }
        if let Some(v) = flag("self_mute") {
            self.self_mute = v;
        }
        if let Some(v) = flag("self_deaf") {
            self.self_deaf = v;
        }
        if let Some(v) = flag("self_video") {
            self.self_video = v;
        }
        if let Some(v) = flag("self_stream") {
            self.self_stream = v;
        }
        if let Some(v) = flag("suppress") {
            self.suppress = v;
        }
    }
}

impl ToJson for VoiceState {
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get())
            .put("channelID", &self.channel_id)
            .put("deaf", &self.deaf)
            .put("mute", &self.mute)
            .put("requestToSpeakTimestamp", &self.request_to_speak_timestamp)
            .put("selfDeaf", &self.self_deaf)
            .put("selfMute", &self.self_mute)
            .put("selfStream", &self.self_stream)
            .put("selfVideo", &self.self_video)
            .put("sessionID", &self.session_id)
            .put("suppress", &self.suppress)
            .build()
    }
}

impl Cached for VoiceState {
    type Key = UserId;
    const NAME: &'static str = "VoiceState";
    fn key(&self) -> UserId {
        self.id
    }
}

impl FromPayload for VoiceState {
    type Ctx<'a> = ();
    fn key_of(data: &Value) -> Option<UserId> {
        json::id(data, "id").or_else(|| json::id(data, "user_id"))
    }
    fn build(data: &Value, _: ()) -> Result<Self> {
        Ok(Self::new(data))
    }
    fn apply(&mut self, data: &Value, _: ()) {
        self.update(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data() -> Value {
        json!({
            "guild_id": "41771983423143937", "channel_id": "157733188964188161", "user_id": "80351110224678912",
            "session_id": "90326bd25d71d39b9ef95b299e3872ff", "deaf": false, "mute": true, "self_deaf": true, "self_mute": true,
            "self_stream": true, "self_video": true, "suppress": true, "request_to_speak_timestamp": "2021-03-31T18:45:31.297561+00:00",
            "unknown_new_field": 1
        })
    }

    // parity: VoiceState.constructor:id-from-user-id, VoiceState.constructor:defaults, VoiceState.update:channel-session, VoiceState.update:mute-partial, VoiceState.update:deaf-partial, VoiceState.update:request-to-speak, VoiceState.update:self-mute-partial, VoiceState.update:self-deaf-partial, VoiceState.update:self-video-partial, VoiceState.update:self-stream-partial, VoiceState.update:suppress-partial
    #[test]
    fn reads_every_field() {
        let s = VoiceState::new(&data());
        assert_eq!(s.id, UserId::new(80351110224678912));
        assert_eq!(s.channel_id, Some(ChannelId::new(157733188964188161)));
        assert_eq!(s.session_id.as_deref(), Some("90326bd25d71d39b9ef95b299e3872ff"));
        assert!(s.mute && !s.deaf && s.self_mute && s.self_deaf && s.self_stream && s.self_video && s.suppress);
        assert_eq!(s.request_to_speak_timestamp, Some(1617216331297));
        let d = VoiceState::new(&json!({ "user_id": "1" }));
        assert!(!d.mute && !d.deaf && !d.self_mute && !d.self_deaf && !d.self_stream && !d.self_video && !d.suppress);
        assert_eq!(
            (d.request_to_speak_timestamp, d.channel_id, d.session_id.clone()),
            (None, None, None)
        );
        let mut s = s;
        s.update(&json!({ "mute": false, "deaf": true, "self_mute": false, "self_deaf": false, "self_video": false, "self_stream": false, "suppress": false, "request_to_speak_timestamp": null }));
        assert!(!s.mute && s.deaf && !s.self_mute && !s.self_deaf && !s.self_video && !s.self_stream && !s.suppress);
        assert_eq!(s.request_to_speak_timestamp, None);
        s.update(&json!({ "channel_id": null, "session_id": "ignored" }));
        assert_eq!((s.channel_id, s.session_id.clone()), (None, None));
    }

    // parity: VoiceState.update:channel-initial-null, VoiceState.update:channel-absent-keeps
    #[test]
    fn channel_is_kept_without_channel_id() {
        let mut s = VoiceState::new(&json!({ "user_id": "1", "mute": true }));
        assert_eq!((s.channel_id, s.session_id.clone()), (None, None));
        s.update(&json!({ "channel_id": "2", "session_id": "abc" }));
        s.update(&json!({ "self_mute": true }));
        assert_eq!(s.channel_id, Some(ChannelId::new(2)));
        assert_eq!(s.session_id.as_deref(), Some("abc"));
    }

    // parity: VoiceState.toJSON:props
    #[test]
    fn json_form() {
        let j = VoiceState::new(&data()).to_json();
        assert_eq!(j["channelID"], "157733188964188161");
        assert_eq!(j["sessionID"], "90326bd25d71d39b9ef95b299e3872ff");
        assert_eq!(j["requestToSpeakTimestamp"], 1617216331297u64);
        for key in [
            "deaf",
            "mute",
            "selfDeaf",
            "selfMute",
            "selfStream",
            "selfVideo",
            "suppress",
            "id",
            "createdAt",
        ] {
            assert!(j.get(key).is_some(), "{key}");
        }
        let empty = VoiceState::new(&json!({ "user_id": "1" })).to_json();
        assert_eq!(empty["channelID"], Value::Null);
        assert_eq!(empty["requestToSpeakTimestamp"], Value::Null);
    }
}
