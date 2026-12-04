//! `ForumChannel`: a guild forum channel.

use serde_json::Value;

use crate::client::Client;
use crate::constants::ForumLayoutType;
use crate::structures::media_channel::MediaChannel;
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild forum channel (Eris's `ForumChannel`). Dereferences to [`MediaChannel`].
    pub struct ForumChannel {
        /// The media channel fields.
        pub base: MediaChannel,
        /// Default layout of the posts.
        pub default_forum_layout: Option<ForumLayoutType>,
    }
}

inherits!(ForumChannel => MediaChannel);
display_id!(ForumChannel);

impl ForumChannel {
    /// A forum channel from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self {
            base: MediaChannel::new(data, client),
            default_forum_layout: json::uint(data, "default_forum_layout").map(ForumLayoutType::from_value),
        }
    }

    /// Applies a partial payload (as a media channel); the default layout is also updated when
    /// present (Eris reads it at creation only).
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        if json::has(data, "default_forum_layout") {
            self.default_forum_layout = json::uint(data, "default_forum_layout").map(ForumLayoutType::from_value);
        }
    }
}

impl ToJson for ForumChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.base.json_fields(&mut out);
        out.seen(
            "defaultForumLayout",
            self.default_forum_layout.as_ref(),
            self.received("defaultForumLayout"),
        )
        .build()
    }
}
