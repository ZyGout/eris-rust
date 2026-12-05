//! Rounds of work that run one at a time, as on Eris's single thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, TryLockError};

/// Runs a round of work one call at a time, without losing a call. A call that arrives while a
/// round runs, from another thread or from inside the round itself, does not wait: the call
/// running rounds takes one more.
#[derive(Debug, Default)]
pub(crate) struct Serial {
    running: Mutex<()>,
    again: AtomicBool,
}

impl Serial {
    /// Runs `round` now, or has the call already running rounds run it once more.
    pub(crate) fn run(&self, mut round: impl FnMut()) {
        // The request is written before the lock is tried, and the call holding the lock reads it
        // after each round and once more after letting go: one of the two calls always sees it.
        self.again.store(true, Ordering::SeqCst);
        loop {
            let guard = match self.running.try_lock() {
                Ok(guard) => guard,
                // A round that panicked leaves nothing half done behind this lock (it guards no
                // data), so the next call goes on instead of stopping for good.
                Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                Err(TryLockError::WouldBlock) => return,
            };
            while self.again.swap(false, Ordering::SeqCst) {
                round();
            }
            drop(guard);
            if !self.again.load(Ordering::SeqCst) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn a_call_from_inside_a_round_runs_after_it() {
        let serial = Serial::default();
        let rounds = AtomicUsize::new(0);
        serial.run(|| {
            if rounds.fetch_add(1, Ordering::SeqCst) == 0 {
                serial.run(|| unreachable!("the inner call only asks for one more round"));
            }
        });
        assert_eq!(rounds.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_round_that_panicked_does_not_stop_the_next_calls() {
        let serial = Serial::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            serial.run(|| panic!("a callback panics"));
        }));
        assert!(result.is_err());
        let rounds = AtomicUsize::new(0);
        serial.run(|| {
            rounds.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(rounds.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn no_call_is_lost_between_threads() {
        // Each call adds to `asked`; a round moves everything asked so far to `done`. Once all
        // calls returned, nothing may be left asked: a lost call would leave its count behind.
        for _ in 0..200 {
            let serial = Arc::new(Serial::default());
            let asked = Arc::new(AtomicUsize::new(0));
            let done = Arc::new(AtomicUsize::new(0));
            let threads: Vec<_> = (0..4)
                .map(|_| {
                    let (serial, asked, done) = (Arc::clone(&serial), Arc::clone(&asked), Arc::clone(&done));
                    std::thread::spawn(move || {
                        for _ in 0..50 {
                            asked.fetch_add(1, Ordering::SeqCst);
                            serial.run(|| {
                                done.fetch_add(asked.swap(0, Ordering::SeqCst), Ordering::SeqCst);
                            });
                        }
                    })
                })
                .collect();
            for t in threads {
                t.join().unwrap();
            }
            assert_eq!(asked.load(Ordering::SeqCst), 0);
            assert_eq!(done.load(Ordering::SeqCst), 200);
        }
    }
}
