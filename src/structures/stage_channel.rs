//! `StageChannel`: a stage channel.

use serde_json::Value;

use crate::client::Client;
use crate::structures::voice_channel::VoiceChannel;
use crate::util::collection::ToJson;
use crate::util::json::JsonOut;

structure! {
    /// A stage channel (Eris's `StageChannel`). Dereferences to [`VoiceChannel`].
    pub struct StageChannel {
        /// The voice channel fields.
        pub base: VoiceChannel,
    }
}

inherits!(StageChannel => VoiceChannel);
display_id!(StageChannel);

impl StageChannel {
    /// A stage channel from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self {
            base: VoiceChannel::new(data, client),
        }
    }

    /// Applies a partial payload (as a voice channel).
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
    }
}

impl ToJson for StageChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.base.json_fields(&mut out);
        out.build()
    }
}
