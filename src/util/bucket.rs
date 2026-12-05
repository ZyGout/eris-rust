//! A token bucket (Eris's `Bucket`), used by the gateway send queues: at most `token_limit`
//! callbacks per `interval`, spaced by the latency, with tokens reserved for priority callbacks.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::util::latency::{LatencyRef, now_ms};
use crate::util::serial::Serial;

/// A queued callback.
pub type Callback = Box<dyn FnOnce() + Send + 'static>;

struct Item {
    func: Callback,
    priority: bool,
}

struct State {
    last_reset: i64,
    tokens: u64,
    last_send: i64,
    timeout: Option<tokio::task::JoinHandle<()>>,
    queue: VecDeque<Item>,
}

/// Options of a [`Bucket`].
#[derive(Debug, Clone, Default)]
pub struct BucketOptions {
    /// The latency that spaces two callbacks (a reference with latency 0 when absent).
    pub latency_ref: Option<Arc<Mutex<LatencyRef>>>,
    /// Tokens kept for priority callbacks.
    pub reserved_tokens: u64,
}

/// A token bucket.
///
/// Its timers are Tokio tasks: a bucket that has to wait needs a Tokio runtime (the client's
/// methods run inside one). A callback must not panic: the panic goes up through the call that
/// ran it, and the callbacks taken in the same round do not run.
pub struct Bucket {
    /// The maximum number of callbacks per interval.
    pub token_limit: u64,
    /// The interval in milliseconds.
    pub interval: u64,
    /// Tokens kept for priority callbacks.
    pub reserved_tokens: u64,
    latency_ref: Arc<Mutex<LatencyRef>>,
    state: Mutex<State>,
    /// Eris runs the callbacks in queue order on its one thread, so two checks on two threads
    /// must not interleave theirs: a check that finds another running asks it for one more round.
    checks: Serial,
}

impl fmt::Debug for Bucket {
    /// The public fields, without the queue (Eris's debug view hides `_queue`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.lock();
        f.debug_struct("Bucket")
            .field("token_limit", &self.token_limit)
            .field("interval", &self.interval)
            .field("reserved_tokens", &self.reserved_tokens)
            .field("last_reset", &s.last_reset)
            .field("tokens", &s.tokens)
            .field("last_send", &s.last_send)
            .field("latency", &self.latency())
            .finish()
    }
}

impl Bucket {
    /// A bucket of `token_limit` callbacks per `interval` milliseconds.
    pub fn new(token_limit: u64, interval: u64, options: BucketOptions) -> Arc<Self> {
        Arc::new(Self {
            token_limit,
            interval,
            reserved_tokens: options.reserved_tokens,
            latency_ref: options
                .latency_ref
                .unwrap_or_else(|| Arc::new(Mutex::new(LatencyRef::with_latency(0)))),
            state: Mutex::new(State {
                last_reset: 0,
                tokens: 0,
                last_send: 0,
                timeout: None,
                queue: VecDeque::new(),
            }),
            checks: Serial::default(),
        })
    }

    /// The latency reference (Eris's `latencyRef`).
    pub fn latency_ref(&self) -> Arc<Mutex<LatencyRef>> {
        Arc::clone(&self.latency_ref)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn latency(&self) -> i64 {
        self.latency_ref.lock().unwrap_or_else(PoisonError::into_inner).latency
    }

    /// Tokens used in the current interval.
    pub fn tokens(&self) -> u64 {
        self.lock().tokens
    }

    /// When the tokens were last refunded (Unix milliseconds).
    pub fn last_reset(&self) -> i64 {
        self.lock().last_reset
    }

    /// When a callback last ran or is planned to run (Unix milliseconds).
    pub fn last_send(&self) -> i64 {
        self.lock().last_send
    }

    /// Queues a callback; a priority one goes to the head of the queue and may use the reserved
    /// tokens. Callbacks that can run now run before this returns.
    pub fn queue(self: &Arc<Self>, func: Callback, priority: bool) {
        {
            let mut s = self.lock();
            let item = Item { func, priority };
            if priority {
                s.queue.push_front(item);
            } else {
                s.queue.push_back(item);
            }
        }
        self.check();
    }

    /// Runs the callbacks the tokens allow, then re-arms a timer when callbacks remain. The
    /// callbacks run in queue order, one check at a time.
    pub fn check(self: &Arc<Self>) {
        self.checks.run(|| self.check_once());
    }

    fn check_once(self: &Arc<Self>) {
        let latency = self.latency();
        let mut run_now = Vec::new();
        {
            let mut s = self.lock();
            if s.timeout.is_some() || s.queue.is_empty() {
                return;
            }
            let limit = self.token_limit;
            // Saturating: an interval or limit too large for an i64 means "never refill", not a
            // negative window.
            let window = i64::try_from(self.interval)
                .unwrap_or(i64::MAX)
                .saturating_add(i64::try_from(limit).unwrap_or(i64::MAX).saturating_mul(latency));
            if s.last_reset.saturating_add(window) < now_ms() {
                s.last_reset = now_ms();
                s.tokens = s.tokens.saturating_sub(limit);
            }
            let unreserved = limit.saturating_sub(self.reserved_tokens);
            loop {
                let tokens_available = s.tokens < limit;
                let unreserved_available = s.tokens < unreserved;
                let head_priority = s.queue.front().is_some_and(|i| i.priority);
                if s.queue.is_empty() || !(unreserved_available || (tokens_available && head_priority)) {
                    break;
                }
                s.tokens += 1;
                let Some(item) = s.queue.pop_front() else { break };
                let now = now_ms();
                let val = latency - now + s.last_send;
                if latency == 0 || val <= 0 {
                    run_now.push(item.func);
                    s.last_send = now;
                } else {
                    let func = item.func;
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(val as u64)).await;
                        func();
                    });
                    s.last_send = now + val;
                }
            }
            if !s.queue.is_empty() {
                let delay = if s.tokens < limit {
                    latency
                } else {
                    (s.last_reset + window - now_ms()).max(0)
                };
                let me = Arc::clone(self);
                s.timeout = Some(tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(delay.max(0) as u64)).await;
                    me.lock().timeout = None;
                    me.check();
                }));
            }
        }
        for func in run_now {
            func();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log_job(log: &Arc<Mutex<Vec<u32>>>, n: u32) -> Callback {
        let log = Arc::clone(log);
        Box::new(move || log.lock().unwrap().push(n))
    }

    // parity: Bucket.constructor:latency-ref-default, Bucket.constructor:reserved-default, Bucket.constructor:counters-start-at-zero, Bucket.[util.inspect.custom]:inspect-like-base
    #[tokio::test]
    async fn starts_empty() {
        let b = Bucket::new(5, 1000, BucketOptions::default());
        assert_eq!(
            (b.token_limit, b.interval, b.reserved_tokens, b.latency()),
            (5, 1000, 0, 0)
        );
        assert_eq!((b.tokens(), b.last_reset(), b.last_send()), (0, 0, 0));
        assert_eq!(
            format!("{b:?}"),
            "Bucket { token_limit: 5, interval: 1000, reserved_tokens: 0, last_reset: 0, tokens: 0, last_send: 0, latency: 0 }"
        );
    }

    // parity: Bucket.queue:normal-push, Bucket.queue:check-after-queue, Bucket.check:noop-when-timer-or-empty, Bucket.check:rearm-delay, Bucket.check:reset-window
    #[tokio::test]
    async fn runs_up_to_the_limit_then_waits_for_the_window() {
        let b = Bucket::new(2, 80, BucketOptions::default());
        let log = Arc::new(Mutex::new(Vec::new()));
        for n in 1..=3 {
            b.queue(log_job(&log, n), false);
        }
        assert_eq!(*log.lock().unwrap(), vec![1, 2], "ran before queue() returned");
        assert_eq!(b.tokens(), 2);
        assert!(b.lock().timeout.is_some(), "a timer waits for the window");
        b.check();
        assert_eq!(log.lock().unwrap().len(), 2, "no-op while the timer is armed");
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(*log.lock().unwrap(), vec![1, 2, 3]);
        assert_eq!(b.tokens(), 1, "one window refunded (2 - 2), then one used");
    }

    // parity: Bucket.queue:priority-unshift, Bucket.check:reserved-tokens-for-priority, Bucket.check:priority-only-at-head
    #[tokio::test]
    async fn reserved_tokens_serve_priority_callbacks() {
        let b = Bucket::new(
            3,
            60_000,
            BucketOptions {
                latency_ref: None,
                reserved_tokens: 1,
            },
        );
        let log = Arc::new(Mutex::new(Vec::new()));
        for n in 1..=3 {
            b.queue(log_job(&log, n), false);
        }
        assert_eq!(*log.lock().unwrap(), vec![1, 2], "the last token is reserved");
        if let Some(t) = b.lock().timeout.take() {
            t.abort();
        }
        b.queue(log_job(&log, 9), true);
        assert_eq!(
            *log.lock().unwrap(),
            vec![1, 2, 9],
            "a priority callback uses the reserved token"
        );
        assert_eq!(b.lock().queue.len(), 1);
    }

    // parity: Bucket.check:latency-spacing
    #[tokio::test]
    async fn latency_spaces_callbacks() {
        let latency = Arc::new(Mutex::new(LatencyRef::with_latency(40)));
        let b = Bucket::new(
            5,
            60_000,
            BucketOptions {
                latency_ref: Some(latency),
                reserved_tokens: 0,
            },
        );
        let log = Arc::new(Mutex::new(Vec::new()));
        b.queue(log_job(&log, 1), false);
        b.queue(log_job(&log, 2), false);
        assert_eq!(*log.lock().unwrap(), vec![1], "the second waits for the spacing");
        assert!(b.last_send() > now_ms());
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(*log.lock().unwrap(), vec![1, 2]);
    }
}

#[cfg(test)]
mod ordering_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn a_callback_that_queues_again_neither_deadlocks_nor_loses_it() {
        // Callbacks run one check at a time; a callback queueing another (a check from inside)
        // asks the running check for another round instead of waiting for itself.
        let b = Bucket::new(10, 1000, BucketOptions::default());
        let order = Arc::new(Mutex::new(Vec::new()));
        let ran = Arc::new(AtomicUsize::new(0));
        let (inner_b, inner_order, inner_ran) = (Arc::clone(&b), Arc::clone(&order), Arc::clone(&ran));
        b.queue(
            Box::new(move || {
                inner_order.lock().unwrap().push(1);
                inner_ran.fetch_add(1, Ordering::SeqCst);
                let (o, r) = (Arc::clone(&inner_order), Arc::clone(&inner_ran));
                inner_b.queue(
                    Box::new(move || {
                        o.lock().unwrap().push(2);
                        r.fetch_add(1, Ordering::SeqCst);
                    }),
                    false,
                );
            }),
            false,
        );
        assert_eq!(ran.load(Ordering::SeqCst), 2);
        assert_eq!(*order.lock().unwrap(), vec![1, 2]);
    }
}

#[cfg(test)]
mod saturation_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn an_interval_too_large_for_an_i64_never_refills() {
        // u64::MAX as "never refill": one token, then the bucket waits, instead of a negative
        // window that refills at every check.
        let b = Bucket::new(1, u64::MAX, BucketOptions::default());
        let ran = Arc::new(AtomicUsize::new(0));
        for _ in 0..3 {
            let ran = Arc::clone(&ran);
            b.queue(
                Box::new(move || {
                    ran.fetch_add(1, Ordering::SeqCst);
                }),
                false,
            );
        }
        assert_eq!(ran.load(Ordering::SeqCst), 1);
    }
}
