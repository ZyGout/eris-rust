//! `PrivateThreadChannel`: a private thread.

use serde_json::Value;

use crate::client::Client;
use crate::structures::thread_channel::ThreadChannel;
use crate::util::collection::ToJson;
use crate::util::json::JsonOut;

structure! {
    /// A private thread (Eris's `PrivateThreadChannel`); its metadata also has `invitable`.
    /// Dereferences to [`ThreadChannel`].
    pub struct PrivateThreadChannel {
        /// The thread fields.
        pub base: ThreadChannel,
    }
}

inherits!(PrivateThreadChannel => ThreadChannel);
display_id!(PrivateThreadChannel);

impl PrivateThreadChannel {
    /// A private thread from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut thread = Self {
            base: ThreadChannel::new(data, client),
        };
        thread.update_own(data);
        thread
    }

    /// Applies a partial payload; `thread_metadata.invitable` is kept in the metadata.
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        self.update_own(data);
    }

    fn update_own(&mut self, data: &Value) {
        if let Some(meta) = data.get("thread_metadata")
            && let Some(m) = self.base.thread_metadata.as_mut()
        {
            m.invitable = meta.get("invitable").and_then(Value::as_bool);
        }
    }
}

impl ToJson for PrivateThreadChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.base.json_fields(&mut out);
        out.build()
    }
}
