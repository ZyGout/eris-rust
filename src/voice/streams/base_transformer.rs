//! `BaseTransformer`: what every audio transformer shares (Eris's `BaseTransformer`), and the
//! [`Transformer`] trait the demuxers, the volume transformer and the PCM encoder implement.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use crate::error::Result;

/// Node stream options of a transformer (`allowHalfOpen`, `highWaterMark`). They are kept for
/// Eris's defaults; the Rust pipeline does not buffer between transformers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransformerOptions {
    /// Whether the readable side stays open after the writable side ends (default `true`).
    pub allow_half_open: Option<bool>,
    /// How much the stream buffers ahead (default 0, no read-ahead).
    pub high_water_mark: Option<usize>,
}

type HeldCallback = Box<dyn FnOnce() + Send>;

struct BaseState {
    allow_half_open: bool,
    high_water_mark: usize,
    manual_cb: bool,
    held: Option<HeldCallback>,
}

/// The state every transformer shares: its stream options and the transform callback the voice
/// player can hold back (Eris's `manualCB`, `setTransformCB` and `transformCB`). Cloning gives a
/// handle to the same state, so the player keeps one for the last transformer of its pipeline.
#[derive(Clone)]
pub struct BaseTransformer(Arc<Mutex<BaseState>>);

impl fmt::Debug for BaseTransformer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.state();
        f.debug_struct("BaseTransformer")
            .field("allow_half_open", &s.allow_half_open)
            .field("high_water_mark", &s.high_water_mark)
            .field("manual_cb", &s.manual_cb)
            .field("held", &s.held.is_some())
            .finish()
    }
}

impl Default for BaseTransformer {
    fn default() -> Self {
        Self::new(TransformerOptions::default())
    }
}

impl BaseTransformer {
    /// A transformer state with Eris's defaults: half-open, no buffering, no held callback.
    pub fn new(options: TransformerOptions) -> Self {
        Self(Arc::new(Mutex::new(BaseState {
            allow_half_open: options.allow_half_open.unwrap_or(true),
            high_water_mark: options.high_water_mark.unwrap_or(0),
            manual_cb: false,
            held: None,
        })))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, BaseState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the readable side stays open after the writable side ends.
    pub fn allow_half_open(&self) -> bool {
        self.state().allow_half_open
    }

    /// The read-ahead buffering.
    pub fn high_water_mark(&self) -> usize {
        self.state().high_water_mark
    }

    /// Whether the transform callbacks are held until the consumer asks for more (Eris's
    /// `manualCB`).
    pub fn manual_cb(&self) -> bool {
        self.state().manual_cb
    }

    /// Makes the transform callbacks held (or not).
    pub fn set_manual_cb(&self, manual: bool) {
        self.state().manual_cb = manual;
    }

    /// Completes a transform step (Eris's `setTransformCB`): at once without `manual_cb`;
    /// with it, a callback still held is released first, then this one is held.
    pub fn set_transform_cb(&self, cb: impl FnOnce() + Send + 'static) {
        if self.manual_cb() {
            self.transform_cb();
            self.state().held = Some(Box::new(cb));
        } else {
            cb();
        }
    }

    /// Releases the held transform callback, if any (Eris's `transformCB`).
    pub fn transform_cb(&self) {
        let held = self.state().held.take();
        if let Some(cb) = held {
            cb();
        }
    }

    /// Whether a callback is held.
    pub fn holding(&self) -> bool {
        self.state().held.is_some()
    }
}

/// How a transform step ended: completed at once (the transformer needs more data), or through
/// [`BaseTransformer::set_transform_cb`] (a fully consumed chunk, which a held callback delays).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The step completed at once (Eris's direct `cb()`).
    Next,
    /// The step completes through `setTransformCB`.
    Held,
}

/// What a transform step produced: the pushed data and the debug messages.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TransformOutput {
    /// The data pushed, one item per push (an Opus packet for the demuxers and the encoder).
    pub packets: Vec<Vec<u8>>,
    /// The `debug` events.
    pub debug: Vec<String>,
}

/// An audio transformer (one of Eris's transform streams): it gets the input chunk by chunk and
/// pushes its output. An error fails the stream (Eris emits it as `error`).
pub trait Transformer: Send + fmt::Debug {
    /// The shared transformer state.
    fn base(&self) -> &BaseTransformer;

    /// Transforms one chunk (Eris's `_transform`).
    fn transform(&mut self, chunk: &[u8], out: &mut TransformOutput) -> Result<Step>;

    /// Ends the input (Eris's `_flush` or `_final`).
    fn finish(&mut self, out: &mut TransformOutput) -> Result<()> {
        let _ = out;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    // parity: BaseTransformer.constructor:half-open-default, BaseTransformer.constructor:high-water-mark-default, BaseTransformer.constructor:manual-cb, BaseTransformer.constructor:options-default
    #[test]
    fn defaults() {
        let t = BaseTransformer::default();
        assert!(t.allow_half_open());
        assert_eq!(t.high_water_mark(), 0);
        assert!(!t.manual_cb());
        let t = BaseTransformer::new(TransformerOptions {
            allow_half_open: Some(false),
            high_water_mark: Some(16),
        });
        assert!(!t.allow_half_open());
        assert_eq!(t.high_water_mark(), 16);
    }

    // parity: BaseTransformer.setTransformCB:immediate, BaseTransformer.setTransformCB:held, BaseTransformer.transformCB:release, BaseTransformer.transformCB:none
    #[test]
    fn held_callbacks() {
        let calls = Arc::new(AtomicU32::new(0));
        let t = BaseTransformer::default();
        let c = Arc::clone(&calls);
        t.set_transform_cb(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1, "called at once without manual_cb");
        t.set_manual_cb(true);
        let (c1, c2) = (Arc::clone(&calls), Arc::clone(&calls));
        t.set_transform_cb(move || {
            c1.fetch_add(10, Ordering::SeqCst);
        });
        assert!(t.holding());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // A new one releases the held one first.
        t.set_transform_cb(move || {
            c2.fetch_add(100, Ordering::SeqCst);
        });
        assert_eq!(calls.load(Ordering::SeqCst), 11);
        t.transform_cb();
        assert_eq!(calls.load(Ordering::SeqCst), 111);
        assert!(!t.holding());
        // Nothing held: nothing happens.
        t.transform_cb();
        assert_eq!(calls.load(Ordering::SeqCst), 111);
    }

    // parity: BaseTransformer.[util.inspect.custom]:debug
    #[test]
    fn debug_form() {
        let t = BaseTransformer::default();
        assert_eq!(
            format!("{t:?}"),
            "BaseTransformer { allow_half_open: true, high_water_mark: 0, manual_cb: false, held: false }"
        );
    }
}
