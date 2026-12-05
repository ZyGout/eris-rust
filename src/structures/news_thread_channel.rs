//! `NewsThreadChannel`: a thread of an announcement channel.

use serde_json::Value;

use crate::client::Client;
use crate::structures::thread_channel::ThreadChannel;
use crate::util::collection::ToJson;
use crate::util::json::JsonOut;

structure! {
    /// A thread of an announcement channel (Eris's `NewsThreadChannel`). Dereferences to
    /// [`ThreadChannel`].
    pub struct NewsThreadChannel {
        /// The thread fields.
        pub base: ThreadChannel,
    }
}

inherits!(NewsThreadChannel => ThreadChannel);
display_id!(NewsThreadChannel);

impl NewsThreadChannel {
    /// A thread of an announcement channel from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self {
            base: ThreadChannel::new(data, client),
        }
    }

    /// Applies a partial payload (as a thread).
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
    }
}

impl ToJson for NewsThreadChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.base.json_fields(&mut out);
        out.build()
    }
}
