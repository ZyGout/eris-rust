//! `NewsChannel`: an announcement channel.

use serde_json::Value;

use crate::client::Client;
use crate::structures::text_channel::TextChannel;
use crate::util::collection::ToJson;
use crate::util::json::JsonOut;

structure! {
    /// An announcement channel (Eris's `NewsChannel`). Dereferences to [`TextChannel`].
    pub struct NewsChannel {
        /// The text channel fields.
        pub base: TextChannel,
    }
}

inherits!(NewsChannel => TextChannel);
display_id!(NewsChannel);

impl NewsChannel {
    /// An announcement channel from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self {
            base: TextChannel::new(data, client),
        }
    }

    /// Applies a partial payload (as a text channel).
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
    }
}

impl ToJson for NewsChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.base.json_fields(&mut out);
        out.build()
    }
}
