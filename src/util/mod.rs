//! Helpers shared by the library: [`collection::Collection`], the rate limit buckets, multipart
//! bodies and payload readers.

pub mod bucket;
pub mod collection;
pub(crate) mod json;
pub mod latency;
pub mod multipart_data;
#[cfg(feature = "voice")]
pub mod opus;
pub mod sequential_bucket;
pub(crate) mod serde;
pub(crate) mod serial;
pub(crate) mod time;
pub(crate) mod uri;
