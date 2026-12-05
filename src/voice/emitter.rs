//! The event delivery of the voice objects: subscribers that receive every event in order, as
//! the client's (`subscribe`), plus hooks called synchronously when an event is emitted, as the
//! listeners Eris attaches between its own objects.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// A hook; it returns `true` once it is done, and is then removed.
type Hook<E> = Arc<dyn Fn(&E) -> bool + Send + Sync>;

/// Subscribers and hooks of one object.
pub struct Emitter<E> {
    inner: Mutex<EmitterState<E>>,
}

struct EmitterState<E> {
    subscribers: Vec<UnboundedSender<Arc<E>>>,
    hooks: Vec<(u64, Hook<E>)>,
    next_hook: u64,
}

impl<E> Default for Emitter<E> {
    fn default() -> Self {
        Self {
            inner: Mutex::new(EmitterState {
                subscribers: Vec::new(),
                hooks: Vec::new(),
                next_hook: 0,
            }),
        }
    }
}

impl<E> fmt::Debug for Emitter<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Emitter")
    }
}

impl<E> Emitter<E> {
    fn state(&self) -> std::sync::MutexGuard<'_, EmitterState<E>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A stream of the events; dropping the receiver unsubscribes.
    pub fn subscribe(&self) -> UnboundedReceiver<Arc<E>> {
        let (tx, rx) = unbounded_channel();
        self.state().subscribers.push(tx);
        rx
    }

    /// Calls `hook` for each event, synchronously; returns its number for [`Emitter::off`].
    pub fn on(&self, hook: impl Fn(&E) + Send + Sync + 'static) -> u64 {
        self.add(Arc::new(move |event| {
            hook(event);
            false
        }))
    }

    fn add(&self, hook: Hook<E>) -> u64 {
        let mut state = self.state();
        state.next_hook += 1;
        let id = state.next_hook;
        state.hooks.push((id, hook));
        id
    }

    /// Calls `hook` for each event until it returns `true`, then never again, and removes it
    /// (Eris's `once`; the hook picks the event it waits for); returns its number for
    /// [`Emitter::off`]. An event emitted from another thread while the hook runs waits for it
    /// (it is never dropped); one the hook emits itself, on its own thread, does not re-enter it.
    pub fn once(&self, hook: impl FnMut(&E) -> bool + Send + 'static) -> u64 {
        let slot = Mutex::new(Some(hook));
        let running_on = Mutex::new(None::<std::thread::ThreadId>);
        self.add(Arc::new(move |event| {
            let me = std::thread::current().id();
            if *running_on.lock().unwrap_or_else(PoisonError::into_inner) == Some(me) {
                return false;
            }
            let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(hook) = slot.as_mut() else {
                return true;
            };
            *running_on.lock().unwrap_or_else(PoisonError::into_inner) = Some(me);
            // Cleared even if the hook panics, so this thread may run it again.
            struct Clear<'a>(&'a Mutex<Option<std::thread::ThreadId>>);
            impl Drop for Clear<'_> {
                fn drop(&mut self) {
                    *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
                }
            }
            let clear = Clear(&running_on);
            let done = hook(event);
            drop(clear);
            if done {
                *slot = None;
            }
            done
        }))
    }

    /// Removes a hook.
    pub fn off(&self, id: u64) {
        self.state().hooks.retain(|(n, _)| *n != id);
    }

    /// Whether anyone listens (Eris checks for debug listeners before building some messages).
    pub fn has_listeners(&self) -> bool {
        let state = self.state();
        !state.hooks.is_empty() || state.subscribers.iter().any(|s| !s.is_closed())
    }

    /// Delivers an event to the hooks (outside the lock, so a hook may emit again), then to the
    /// subscribers.
    pub fn emit(&self, event: E) {
        let event = Arc::new(event);
        let hooks: Vec<(u64, Hook<E>)> = self.state().hooks.iter().map(|(id, h)| (*id, Arc::clone(h))).collect();
        let done: Vec<u64> = hooks
            .into_iter()
            .filter(|(_, hook)| hook(&event))
            .map(|(id, _)| id)
            .collect();
        let mut state = self.state();
        if !done.is_empty() {
            state.hooks.retain(|(id, _)| !done.contains(id));
        }
        state.subscribers.retain(|s| s.send(Arc::clone(&event)).is_ok());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_and_subscribers() {
        let emitter = Emitter::<u32>::default();
        assert!(!emitter.has_listeners());
        let mut rx = emitter.subscribe();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s = Arc::clone(&seen);
        let id = emitter.on(move |e| s.lock().unwrap().push(*e));
        emitter.emit(1);
        emitter.off(id);
        emitter.emit(2);
        assert_eq!(*seen.lock().unwrap(), vec![1]);
        assert_eq!(*rx.try_recv().unwrap(), 1);
        assert_eq!(*rx.try_recv().unwrap(), 2);
        drop(rx);
        emitter.emit(3);
        assert!(!emitter.has_listeners());
        // A hook that runs once, for the event it waits for.
        let s = Arc::clone(&seen);
        emitter.once(move |e| {
            if *e % 2 == 0 {
                s.lock().unwrap().push(*e);
            }
            *e % 2 == 0
        });
        for e in 3..7 {
            emitter.emit(e);
        }
        assert_eq!(*seen.lock().unwrap(), vec![1, 4]);
        // Once done, the hook is gone from the emitter.
        assert!(!emitter.has_listeners());
    }

    #[test]
    fn a_once_hook_sees_events_from_other_threads_while_it_runs() {
        // Thread A's call holds the hook; thread B's event waits for it instead of being dropped.
        let emitter = Arc::new(Emitter::<u32>::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (s, started) = (Arc::clone(&seen), Arc::new(std::sync::Barrier::new(2)));
        let gate = Arc::clone(&started);
        emitter.once(move |e| {
            if *e == 1 {
                gate.wait();
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            s.lock().unwrap().push(*e);
            *e == 2
        });
        let first = {
            let emitter = Arc::clone(&emitter);
            std::thread::spawn(move || emitter.emit(1))
        };
        started.wait();
        emitter.emit(2);
        first.join().unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![1, 2]);
        assert!(!emitter.has_listeners());
    }

    #[test]
    fn a_once_hook_is_not_reentered_by_its_own_emit() {
        let emitter = Arc::new(Emitter::<u32>::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (s, inner) = (Arc::clone(&seen), Arc::downgrade(&emitter));
        emitter.once(move |e| {
            s.lock().unwrap().push(*e);
            if *e == 1
                && let Some(emitter) = inner.upgrade()
            {
                emitter.emit(9);
            }
            *e == 3
        });
        emitter.emit(1);
        emitter.emit(3);
        assert_eq!(*seen.lock().unwrap(), vec![1, 3]);
    }
}
