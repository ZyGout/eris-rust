//! The latency reference shared by the REST handler and its buckets (Eris's `latencyRef`), and
//! the wall clock in milliseconds.

use std::collections::VecDeque;

use serde::Serialize;

/// Unix time in milliseconds (JavaScript's `Date.now()`).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Measured latency and clock offset (Eris's `LatencyRef`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LatencyRef {
    /// Average request latency in milliseconds, used to shift rate limit resets.
    pub latency: i64,
    /// The last 10 latencies.
    pub raw: VecDeque<i64>,
    /// Average offset between Discord's clock and this one, in milliseconds.
    #[serde(rename = "timeOffset")]
    pub time_offset: i64,
    /// The last 10 clock offsets.
    #[serde(rename = "timeOffsets")]
    pub time_offsets: VecDeque<i64>,
    /// When the clock offset was last measured (Unix milliseconds).
    #[serde(rename = "lastTimeOffsetCheck")]
    pub last_time_offset_check: i64,
}

impl LatencyRef {
    /// A reference whose latency and 10 samples all start at `latency`, with no clock offset.
    pub fn with_latency(latency: i64) -> Self {
        Self {
            latency,
            raw: std::iter::repeat_n(latency, 10).collect(),
            time_offset: 0,
            time_offsets: std::iter::repeat_n(0, 10).collect(),
            last_time_offset_check: 0,
        }
    }
}
