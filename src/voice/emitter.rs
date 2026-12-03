//! The event delivery of the voice objects: subscribers that receive every event in order, as
//! the client's (`subscribe`), plus hooks called synchronously when an event is emitted, as the
//! listeners Eris attaches between its own objects.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

type Hook<E> = Arc<dyn Fn(&E) + Send + Sync>;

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
        let mut state = self.state();
        state.next_hook += 1;
        let id = state.next_hook;
        state.hooks.push((id, Arc::new(hook)));
        id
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
        let hooks: Vec<Hook<E>> = self.state().hooks.iter().map(|(_, h)| Arc::clone(h)).collect();
        for hook in hooks {
            hook(&event);
        }
        self.state().subscribers.retain(|s| s.send(Arc::clone(&event)).is_ok());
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
    }
}
