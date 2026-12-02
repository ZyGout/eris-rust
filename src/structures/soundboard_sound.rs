//! `SoundboardSound`: a soundboard sound.

use std::sync::Arc;

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::id::{EmojiId, GuildId, SoundId};
use crate::structures::user::User;
use crate::util::collection::{Cached, FromPayload, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A soundboard sound, of a guild or a default one (Eris's `SoundboardSound`).
    pub struct SoundboardSound {
        /// The id (Discord's `sound_id`).
        pub id: SoundId,
        /// The guild, `None` for a default sound (Eris keeps the guild object).
        pub guild_id: Option<GuildId>,
        /// Name.
        pub name: Option<String>,
        /// Volume, from 0 to 1.
        pub volume: Option<f64>,
        /// Custom emoji of the sound.
        pub emoji_id: Option<EmojiId>,
        /// Unicode emoji of the sound.
        pub emoji_name: Option<String>,
        /// Whether the sound can be used (it may not after a boost loss).
        pub available: Option<bool>,
        /// The user who uploaded the sound.
        pub user: Option<Arc<User>>,
    }
    client;
}

display_id!(SoundboardSound);

impl SoundboardSound {
    /// A sound from a payload; its id is `sound_id`, and every field is read at creation.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut sound = Self {
            id: json::id(data, "sound_id")
                .or_else(|| json::id(data, "id"))
                .unwrap_or_default(),
            guild_id: json::id(data, "guild_id"),
            name: None,
            volume: None,
            emoji_id: None,
            emoji_name: None,
            available: None,
            user: None,
            client: client.handle(),
        };
        sound.update(data, client);
        sound
    }

    /// Applies a partial payload; a `user` object is merged into the client user cache.
    pub fn update(&mut self, data: &Value, client: &Client) {
        if json::has(data, "name") {
            self.name = json::string(data, "name");
        }
        if json::has(data, "volume") {
            self.volume = data.get("volume").and_then(Value::as_f64);
        }
        if json::has(data, "emoji_id") {
            self.emoji_id = json::id(data, "emoji_id");
        }
        if json::has(data, "emoji_name") {
            self.emoji_name = json::string(data, "emoji_name");
        }
        if json::has(data, "available") {
            self.available = data.get("available").and_then(Value::as_bool);
        }
        if let Some(user) = json::non_null(data, "user") {
            self.user = client.users().update(user, client).ok();
        }
    }
}

impl ToJson for SoundboardSound {
    /// `{ id, createdAt }` (Eris's `SoundboardSound` lists no other property).
    fn to_json(&self) -> Value {
        JsonOut::with_id(self.id.get()).build()
    }
}

impl Cached for SoundboardSound {
    type Key = SoundId;
    const NAME: &'static str = "SoundboardSound";
    fn key(&self) -> SoundId {
        self.id
    }
}

impl FromPayload for SoundboardSound {
    type Ctx<'a> = &'a Client;
    fn key_of(data: &Value) -> Option<SoundId> {
        json::id(data, "sound_id").or_else(|| json::id(data, "id"))
    }
    fn build(data: &Value, client: &Client) -> Result<Self> {
        Ok(Self::new(data, client))
    }
    fn apply(&mut self, data: &Value, client: &Client) {
        self.update(data, client);
    }
}
