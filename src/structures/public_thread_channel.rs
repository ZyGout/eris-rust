//! `PublicThreadChannel`: a public thread.

use serde_json::Value;

use crate::client::Client;
use crate::id::Snowflake;
use crate::structures::thread_channel::ThreadChannel;
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

structure! {
    /// A public thread (Eris's `PublicThreadChannel`). Dereferences to [`ThreadChannel`].
    pub struct PublicThreadChannel {
        /// The thread fields.
        pub base: ThreadChannel,
        /// Forum or media tags applied to the post.
        pub applied_tags: Option<Vec<Snowflake>>,
    }
}

inherits!(PublicThreadChannel => ThreadChannel);
display_id!(PublicThreadChannel);

impl PublicThreadChannel {
    /// A public thread from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut thread = Self {
            base: ThreadChannel::new(data, client),
            applied_tags: None,
        };
        thread.update_own(data);
        thread
    }

    /// Applies a partial payload.
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        self.update_own(data);
    }

    fn update_own(&mut self, data: &Value) {
        if json::has(data, "applied_tags") {
            self.applied_tags = json::typed(data, "applied_tags");
        }
    }
}

impl ToJson for PublicThreadChannel {
    /// The thread form plus `appliedTags` (Eris forgets to return it and gives `undefined`).
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.base.json_fields(&mut out);
        out.opt("appliedTags", self.applied_tags.as_ref()).build()
    }
}
