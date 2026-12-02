//! A rate limit bucket that releases one request at a time (Eris's `SequentialBucket`), used
//! for each REST route.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

use crate::util::latency::{LatencyRef, now_ms};

/// A queued job: called with the [`Done`] handle it must call when its request is over.
pub type Job = Box<dyn FnOnce(Done) + Send + 'static>;

/// What the bucket is doing (Eris's `processing`: `false`, `true` or a timer).
enum Processing {
    Idle,
    Running,
    Waiting(tokio::task::JoinHandle<()>),
}

/// The counters of a bucket, as Eris exposes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct BucketState {
    /// How many requests the bucket allows per interval.
    pub limit: u64,
    /// How many remain in the current interval.
    pub remaining: i64,
    /// When the interval ends (Unix milliseconds).
    pub reset: i64,
    /// When the bucket last tried to run a request (Unix milliseconds).
    pub last: i64,
}

struct State {
    counters: BucketState,
    processing: Processing,
    queue: VecDeque<Job>,
}

/// A per-route REST rate limit bucket: requests run one after the other, each waiting for the
/// previous one to call its [`Done`], and wait for the reset time once the tokens are used.
pub struct SequentialBucket {
    state: Mutex<State>,
    latency_ref: Arc<Mutex<LatencyRef>>,
}

impl fmt::Debug for SequentialBucket {
    /// The public fields, without the queue (Eris's debug view hides `_queue`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.lock();
        f.debug_struct("SequentialBucket")
            .field("limit", &s.counters.limit)
            .field("remaining", &s.counters.remaining)
            .field("reset", &s.counters.reset)
            .field("processing", &!matches!(s.processing, Processing::Idle))
            .field("last", &s.counters.last)
            .finish()
    }
}

/// The handle a job calls when its request is over, so the bucket goes on.
pub struct Done(Arc<SequentialBucket>);

impl Done {
    /// Lets the bucket run its next request (Eris's callback given to queued functions).
    pub fn call(self) {
        let more = {
            let mut s = self.0.lock();
            if s.queue.is_empty() {
                s.processing = Processing::Idle;
                false
            } else {
                true
            }
        };
        if more {
            self.0.check(true);
        }
    }
}

impl SequentialBucket {
    /// A bucket with `limit` requests per interval, spaced by the latency of `latency_ref`
    /// (Eris's default reference has a latency of 0).
    pub fn new(limit: u64, latency_ref: Option<Arc<Mutex<LatencyRef>>>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                counters: BucketState {
                    limit,
                    remaining: limit as i64,
                    reset: 0,
                    last: 0,
                },
                processing: Processing::Idle,
                queue: VecDeque::new(),
            }),
            latency_ref: latency_ref.unwrap_or_else(|| Arc::new(Mutex::new(LatencyRef::with_latency(0)))),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn latency(&self) -> i64 {
        self.latency_ref.lock().unwrap_or_else(PoisonError::into_inner).latency
    }

    /// The counters.
    pub fn state(&self) -> BucketState {
        self.lock().counters
    }

    /// Changes the counters (the request handler applies the rate limit headers through it).
    pub fn update(&self, f: impl FnOnce(&mut BucketState)) {
        f(&mut self.lock().counters);
    }

    /// Whether the bucket is running a request or waiting for its reset.
    pub fn processing(&self) -> bool {
        !matches!(self.lock().processing, Processing::Idle)
    }

    /// Number of queued jobs.
    pub fn queued(&self) -> usize {
        self.lock().queue.len()
    }

    /// Queues a job; a `short` one (a retry) goes to the head of the queue.
    pub fn queue(self: &Arc<Self>, job: Job, short: bool) {
        {
            let mut s = self.lock();
            if short {
                s.queue.push_front(job);
            } else {
                s.queue.push_back(job);
            }
        }
        self.check(false);
    }

    /// Runs the next job when a token remains, otherwise waits for the reset.
    pub fn check(self: &Arc<Self>, override_: bool) {
        let offset = self.latency();
        let job = {
            let mut s = self.lock();
            if s.queue.is_empty() {
                if let Processing::Waiting(timer) = std::mem::replace(&mut s.processing, Processing::Idle) {
                    timer.abort();
                }
                return;
            }
            if !matches!(s.processing, Processing::Idle) && !override_ {
                return;
            }
            let now = now_ms();
            if s.counters.reset == 0 || s.counters.reset < now - offset {
                s.counters.reset = now - offset;
                s.counters.remaining = s.counters.limit as i64;
            }
            s.counters.last = now;
            if s.counters.remaining <= 0 {
                let delay = (s.counters.reset - now + offset).max(0) + 1;
                let me = Arc::clone(self);
                let timer = tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(delay as u64)).await;
                    me.lock().processing = Processing::Idle;
                    me.check(true);
                });
                s.processing = Processing::Waiting(timer);
                return;
            }
            s.counters.remaining -= 1;
            s.processing = Processing::Running;
            s.queue.pop_front()
        };
        if let Some(job) = job {
            job(Done(Arc::clone(self)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn recorder() -> (Arc<Mutex<Vec<u32>>>, impl Fn(u32) -> Job) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = Arc::clone(&log);
        let make = move |n: u32| -> Job {
            let l = Arc::clone(&l);
            Box::new(move |done: Done| {
                l.lock().unwrap().push(n);
                done.call();
            })
        };
        (log, make)
    }

    // parity: SequentialBucket.constructor:limit-and-remaining, SequentialBucket.constructor:latency-ref-default, SequentialBucket.constructor:initial-state
    #[tokio::test]
    async fn starts_full_and_idle() {
        let b = SequentialBucket::new(3, None);
        assert_eq!(
            b.state(),
            BucketState {
                limit: 3,
                remaining: 3,
                reset: 0,
                last: 0
            }
        );
        assert!(!b.processing() && b.queued() == 0);
        assert_eq!(b.latency(), 0);
    }

    // parity: SequentialBucket.check:one-at-a-time, SequentialBucket.check:done-continues, SequentialBucket.check:busy-without-override, SequentialBucket.queue:normal-push, SequentialBucket.queue:check-after-queue
    #[tokio::test]
    async fn runs_one_job_at_a_time() {
        let b = SequentialBucket::new(5, None);
        let held: Arc<Mutex<Option<Done>>> = Arc::new(Mutex::new(None));
        let ran = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            let (held, ran) = (Arc::clone(&held), Arc::clone(&ran));
            b.queue(
                Box::new(move |done: Done| {
                    ran.fetch_add(1, Ordering::SeqCst);
                    *held.lock().unwrap() = Some(done);
                }),
                false,
            );
        }
        assert_eq!(
            (ran.load(Ordering::SeqCst), b.queued(), b.processing()),
            (1, 1, true),
            "the second waits"
        );
        b.check(false);
        assert_eq!(ran.load(Ordering::SeqCst), 1, "busy without override");
        let first = held.lock().unwrap().take().unwrap();
        first.call();
        assert_eq!((ran.load(Ordering::SeqCst), b.queued()), (2, 0));
        held.lock().unwrap().take().unwrap().call();
        assert!(!b.processing(), "idle once the queue is empty");
        assert_eq!(b.state().remaining, 3);
    }

    // parity: SequentialBucket.queue:short-unshift
    #[tokio::test]
    async fn short_jobs_go_first() {
        let b = SequentialBucket::new(5, None);
        let (log, make) = recorder();
        let gate: Arc<Mutex<Option<Done>>> = Arc::new(Mutex::new(None));
        let g = Arc::clone(&gate);
        b.queue(Box::new(move |d: Done| *g.lock().unwrap() = Some(d)), false);
        b.queue(make(1), false);
        b.queue(make(2), true);
        gate.lock().unwrap().take().unwrap().call();
        assert_eq!(*log.lock().unwrap(), vec![2, 1]);
    }

    // parity: SequentialBucket.check:refill-when-reset-passed, SequentialBucket.check:exhausted-waits, SequentialBucket.check:last-timestamp
    #[tokio::test]
    async fn waits_for_the_reset_when_exhausted() {
        let b = SequentialBucket::new(1, None);
        let (log, make) = recorder();
        let start = now_ms();
        b.queue(make(1), false);
        assert!(b.state().last >= start);
        b.update(|s| s.reset = now_ms() + 60);
        b.queue(make(2), false);
        assert_eq!(*log.lock().unwrap(), vec![1], "no token left until the reset");
        assert!(b.processing(), "a timer is armed");
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(*log.lock().unwrap(), vec![1, 2]);
        assert!(now_ms() - start >= 60);
        assert_eq!(b.state().remaining, 0, "refilled to the limit, then used");
    }

    // parity: SequentialBucket.check:empty-clears-timer
    #[tokio::test]
    async fn an_empty_queue_clears_the_timer() {
        let b = SequentialBucket::new(0, None);
        let (log, make) = recorder();
        b.queue(make(1), false);
        assert!(b.processing());
        b.lock().queue.clear();
        b.check(false);
        assert!(!b.processing());
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(log.lock().unwrap().is_empty());
    }

    // parity: SequentialBucket.[util.inspect.custom]:inspect-like-base
    #[tokio::test]
    async fn debug_shows_public_fields() {
        let b = SequentialBucket::new(2, None);
        assert_eq!(
            format!("{b:?}"),
            "SequentialBucket { limit: 2, remaining: 2, reset: 0, processing: false, last: 0 }"
        );
    }
}
