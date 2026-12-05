//! A rate limit bucket that releases one request at a time (Eris's `SequentialBucket`), used
//! for each REST route.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

use crate::util::latency::{LatencyRef, now_ms};
use crate::util::serial::Serial;

/// A queued job: called with the [`Done`] handle it must call when its request is over.
pub type Job = Box<dyn FnOnce(Done) + Send + 'static>;

/// What the bucket is doing (Eris's `processing`: `false`, `true` or a timer).
enum Processing {
    Idle,
    Running,
    /// Waiting for the reset; `id` tells the current timer from a replaced one.
    Waiting {
        id: u64,
        timer: tokio::task::JoinHandle<()>,
    },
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
    next_timer: u64,
}

impl State {
    /// Replaces what the bucket is doing, stopping the reset timer it replaces.
    fn set_processing(&mut self, next: Processing) {
        if let Processing::Waiting { timer, .. } = std::mem::replace(&mut self.processing, next) {
            timer.abort();
        }
    }
}

/// A per-route REST rate limit bucket: requests run one after the other, each waiting for the
/// previous one to call its [`Done`], and wait for the reset time once the tokens are used.
///
/// Its timers are Tokio tasks: a bucket that has to wait needs a Tokio runtime. A job must not
/// panic.
pub struct SequentialBucket {
    state: Mutex<State>,
    latency_ref: Arc<Mutex<LatencyRef>>,
    /// Releases run one at a time: a job whose `Done` is dropped at once (a task dropped as the
    /// runtime shuts down) releases from inside the release that started it, and asks it for
    /// one more round instead of nesting a call per queued job.
    releases: Serial,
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
            .field(
                "latency_ref",
                &*self.latency_ref.lock().unwrap_or_else(PoisonError::into_inner),
            )
            .finish()
    }
}

/// The handle a job calls when its request is over, so the bucket goes on. Dropping it without
/// calling it (a request future cancelled, or a panic while it ran) lets the bucket go on too, so
/// a route is never blocked for good.
pub struct Done(Option<Arc<SequentialBucket>>);

impl Done {
    /// Lets the bucket run its next request (Eris's callback given to queued functions).
    pub fn call(mut self) {
        if let Some(bucket) = self.0.take() {
            Self::release(&bucket);
        }
    }

    fn release(bucket: &Arc<SequentialBucket>) {
        bucket.releases.run(|| {
            let more = {
                let mut s = bucket.lock();
                if s.queue.is_empty() {
                    s.set_processing(Processing::Idle);
                    false
                } else {
                    true
                }
            };
            if more {
                bucket.check(true);
            }
        });
    }
}

impl Drop for Done {
    fn drop(&mut self) {
        if let Some(bucket) = self.0.take() {
            Self::release(&bucket);
        }
    }
}

impl SequentialBucket {
    /// The latency reference (Eris's `latencyRef`).
    pub fn latency_ref(&self) -> Arc<Mutex<LatencyRef>> {
        Arc::clone(&self.latency_ref)
    }

    /// The JSON form of the bucket as Eris's handler writes it: its counters, whether it is
    /// processing, and its latency reference.
    pub fn to_json(&self) -> serde_json::Value {
        let (counters, processing) = {
            let s = self.lock();
            (s.counters, !matches!(s.processing, Processing::Idle))
        };
        let latency_ref = self.latency_ref.lock().unwrap_or_else(PoisonError::into_inner).clone();
        serde_json::json!({
            "limit": counters.limit,
            "remaining": counters.remaining,
            "reset": counters.reset,
            "processing": processing,
            "latencyRef": latency_ref,
            "last": counters.last,
        })
    }

    /// A bucket with `limit` requests per interval, spaced by the latency of `latency_ref`
    /// (Eris's default reference has a latency of 0).
    pub fn new(limit: u64, latency_ref: Option<Arc<Mutex<LatencyRef>>>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                counters: BucketState {
                    limit,
                    remaining: i64::try_from(limit).unwrap_or(i64::MAX),
                    reset: 0,
                    last: 0,
                },
                processing: Processing::Idle,
                queue: VecDeque::new(),
                next_timer: 0,
            }),
            latency_ref: latency_ref.unwrap_or_else(|| Arc::new(Mutex::new(LatencyRef::with_latency(0)))),
            releases: Serial::default(),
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
            self.next_job(&mut s, override_, offset)
        };
        if let Some(job) = job {
            job(Done(Some(Arc::clone(self))));
        }
    }

    /// The check, under the state lock: the job to run now, if any. The reset timer runs the
    /// same check under the same lock section as its reset, so no other check can come between.
    fn next_job(self: &Arc<Self>, s: &mut State, override_: bool, offset: i64) -> Option<Job> {
        if s.queue.is_empty() {
            s.set_processing(Processing::Idle);
            return None;
        }
        if !matches!(s.processing, Processing::Idle) && !override_ {
            return None;
        }
        let now = now_ms();
        if s.counters.reset == 0 || s.counters.reset < now - offset {
            s.counters.reset = now - offset;
            s.counters.remaining = i64::try_from(s.counters.limit).unwrap_or(i64::MAX);
        }
        s.counters.last = now;
        if s.counters.remaining <= 0 {
            let delay = (s.counters.reset - now + offset).max(0) + 1;
            let id = s.next_timer;
            s.next_timer += 1;
            let me = Arc::clone(self);
            let timer = tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(delay as u64)).await;
                let offset = me.latency();
                let job = {
                    let mut s = me.lock();
                    if !matches!(s.processing, Processing::Waiting { id: current, .. } if current == id) {
                        return;
                    }
                    // This timer's own handle: dropped, not aborted.
                    s.processing = Processing::Idle;
                    me.next_job(&mut s, true, offset)
                };
                if let Some(job) = job {
                    job(Done(Some(Arc::clone(&me))));
                }
            });
            s.set_processing(Processing::Waiting { id, timer });
            return None;
        }
        s.counters.remaining -= 1;
        s.set_processing(Processing::Running);
        s.queue.pop_front()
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
        // A reset in the future: the window does not restart between the two jobs, whatever the
        // clock does meanwhile.
        b.lock().counters.reset = now_ms() + 60_000;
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
        // A job that drops its handle (its request cancelled or panicked) does not block the
        // bucket: the next job runs.
        for _ in 0..2 {
            let ran = Arc::clone(&ran);
            b.queue(
                Box::new(move |done: Done| {
                    ran.fetch_add(1, Ordering::SeqCst);
                    drop(done);
                }),
                false,
            );
        }
        assert_eq!((ran.load(Ordering::SeqCst), b.queued(), b.processing()), (4, 0, false));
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
        // Eris's latencyRef is a public property, shown too.
        assert!(
            format!("{b:?}").starts_with(
                "SequentialBucket { limit: 2, remaining: 2, reset: 0, processing: false, last: 0, latency_ref: LatencyRef { latency: 0,"
            ),
            "{b:?}"
        );
        assert_eq!(b.latency_ref().lock().unwrap().latency, 0);
        let json = b.to_json();
        assert_eq!(
            (json["processing"].clone(), json["latencyRef"]["latency"].clone()),
            (false.into(), 0.into())
        );
        // A limit too large for remaining saturates instead of going negative (which would hang
        // the route): the refill gives i64::MAX, and the job runs.
        b.update(|s| {
            s.limit = u64::MAX;
            s.remaining = 0;
            s.reset = 0;
        });
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = Arc::clone(&ran);
        b.queue(
            Box::new(move |done: Done| {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
                done.call();
            }),
            false,
        );
        assert!(ran.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(b.state().remaining, i64::MAX - 1);
    }

    /// Jobs queued from other threads while reset timers fire never run two at a time, and
    /// every job runs once.
    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn one_job_at_a_time_while_resets_fire() {
        let bucket = SequentialBucket::new(1, None);
        let running = Arc::new(AtomicUsize::new(0));
        let overlaps = Arc::new(AtomicUsize::new(0));
        let finished = Arc::new(AtomicUsize::new(0));
        let mut queuers = Vec::new();
        for n in 0..600u64 {
            let (b, running, overlaps, finished) = (
                Arc::clone(&bucket),
                Arc::clone(&running),
                Arc::clone(&overlaps),
                Arc::clone(&finished),
            );
            queuers.push(tokio::spawn(async move {
                tokio::time::sleep(Duration::from_micros(n * 97 % 30_000)).await;
                b.queue(
                    Box::new(move |done: Done| {
                        if running.fetch_add(1, Ordering::SeqCst) > 0 {
                            overlaps.fetch_add(1, Ordering::SeqCst);
                        }
                        tokio::spawn(async move {
                            tokio::task::yield_now().await;
                            running.fetch_sub(1, Ordering::SeqCst);
                            finished.fetch_add(1, Ordering::SeqCst);
                            done.call();
                        });
                    }),
                    false,
                );
            }));
        }
        for q in queuers {
            q.await.unwrap();
        }
        for _ in 0..2000 {
            if finished.load(Ordering::SeqCst) == 600 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(finished.load(Ordering::SeqCst), 600, "every job ran");
        assert_eq!(overlaps.load(Ordering::SeqCst), 0, "never two jobs at once");
    }
}

#[cfg(test)]
mod release_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn jobs_that_end_at_once_are_released_without_nesting() {
        // As the runtime shuts down, each queued job's task is dropped at once with its Done:
        // the releases follow one another instead of nesting one call per queued job.
        let bucket = SequentialBucket::new(u64::MAX, None);
        let held = Arc::new(Mutex::new(None));
        let keep = Arc::clone(&held);
        bucket.queue(Box::new(move |done| *keep.lock().unwrap() = Some(done)), false);
        let ran = Arc::new(AtomicUsize::new(0));
        for _ in 0..50_000 {
            let ran = Arc::clone(&ran);
            bucket.queue(
                Box::new(move |done| {
                    ran.fetch_add(1, Ordering::SeqCst);
                    drop(done);
                }),
                false,
            );
        }
        drop(held.lock().unwrap().take());
        assert_eq!(ran.load(Ordering::SeqCst), 50_000);
        assert_eq!(bucket.queued(), 0);
    }
}
