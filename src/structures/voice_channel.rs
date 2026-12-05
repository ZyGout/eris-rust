//! `VoiceChannel`: a guild voice channel.

use serde_json::Value;

use crate::client::Client;
use crate::constants::VideoQualityMode;
use crate::structures::guild_channel::read_overwrites;
use crate::structures::guild_textable_channel::GuildTextableChannel;
use crate::structures::member::Member;
use crate::structures::permission_overwrite::PermissionOverwrite;
use crate::util::collection::{Collection, ToJson};
use crate::util::json::{self, JsonOut};

structure! {
    /// A guild voice channel (Eris's `VoiceChannel`). Dereferences to [`GuildTextableChannel`].
    pub struct VoiceChannel {
        /// The textable channel fields.
        pub base: GuildTextableChannel,
        /// Members connected to the channel.
        pub voice_members: Collection<Member>,
        /// Position in the channel list.
        pub position: Option<i64>,
        /// Permission overwrites.
        pub permission_overwrites: Option<Collection<PermissionOverwrite>>,
        /// Whether the channel is age-restricted.
        pub nsfw: Option<bool>,
        /// Bitrate, in bits per second.
        pub bitrate: Option<u64>,
        /// Maximum number of members (0 for no limit).
        pub user_limit: Option<u64>,
        /// Voice region (`None` for automatic).
        pub rtc_region: Option<String>,
        /// Video quality.
        pub video_quality_mode: Option<VideoQualityMode>,
        /// Voice channel status.
        pub status: Option<String>,
        /// When the current voice session started (Unix milliseconds).
        pub voice_start_time: Option<u64>,
        /// When the last message of the text chat was pinned (Unix milliseconds): `None` until a
        /// pin update, `Some(None)` when the last pin was removed. Eris sets `lastPinTimestamp`
        /// only on a pin update for these channels.
        pub last_pin_timestamp: Option<Option<u64>>,
    }
}

inherits!(VoiceChannel => GuildTextableChannel);
display_id!(VoiceChannel);

impl VoiceChannel {
    /// A voice channel from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut channel = Self {
            base: GuildTextableChannel::new(data, client, None),
            voice_members: Collection::new(None),
            position: None,
            permission_overwrites: None,
            nsfw: None,
            bitrate: None,
            user_limit: None,
            rtc_region: None,
            video_quality_mode: None,
            status: None,
            voice_start_time: None,
            last_pin_timestamp: None,
        };
        channel.update(data);
        channel
    }

    /// Applies a partial payload. `voice_start_time` is in seconds in the payload.
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        // `data.position !== undefined`: a null is stored too.
        if json::has(data, "position") {
            self.position = data.get("position").and_then(Value::as_i64);
        }
        if let Some(overwrites) = read_overwrites(data) {
            self.permission_overwrites = Some(overwrites);
        }
        if json::has(data, "nsfw") {
            self.nsfw = data.get("nsfw").and_then(Value::as_bool);
        }
        if json::has(data, "bitrate") {
            self.bitrate = json::uint(data, "bitrate");
        }
        if json::has(data, "user_limit") {
            self.user_limit = json::uint(data, "user_limit");
        }
        if json::has(data, "rtc_region") {
            self.rtc_region = json::string(data, "rtc_region");
        }
        if json::has(data, "video_quality_mode") {
            self.video_quality_mode = json::uint(data, "video_quality_mode").map(VideoQualityMode::from_value);
        }
        if json::has(data, "status") {
            self.status = json::string(data, "status");
        }
        if json::has(data, "voice_start_time") {
            // Saturating: a value too large for milliseconds in a u64 must not panic.
            self.voice_start_time = json::uint(data, "voice_start_time")
                .filter(|s| *s != 0)
                .map(|s| s.saturating_mul(1000));
        }
    }

    pub(crate) fn json_fields(&self, out: &mut JsonOut) {
        self.base.json_fields(out, self.last_pin_timestamp);
        out.seen("bitrate", self.bitrate.as_ref(), self.received("bitrate"))
            .seen("nsfw", self.nsfw.as_ref(), self.received("nsfw"))
            .seen(
                "permissionOverwrites",
                self.permission_overwrites.as_ref().map(ToJson::to_json).as_ref(),
                self.received("permissionOverwrites"),
            )
            .seen("position", self.position.as_ref(), self.received("position"))
            .seen("rtcRegion", self.rtc_region.as_ref(), self.received("rtcRegion"))
            .seen("status", self.status.as_ref(), self.received("status"))
            .seen("userLimit", self.user_limit.as_ref(), self.received("userLimit"))
            .seen(
                "videoQualityMode",
                self.video_quality_mode.as_ref(),
                self.received("videoQualityMode"),
            )
            .put_json("voiceMembers", self.voice_members.to_json())
            .seen(
                "voiceStartTime",
                self.voice_start_time.as_ref(),
                self.received("voiceStartTime"),
            );
    }
}

impl ToJson for VoiceChannel {
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.json_fields(&mut out);
        out.build()
    }
}
