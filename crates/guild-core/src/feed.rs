//! Events to whoever listens, each hearing every one. For what mustn't be
//! lost: a call's phases, call signaling. A `tokio::sync::broadcast` holds
//! so many and then drops the oldest, so a listener that's held up for a
//! moment (reading keys, a busy runtime) would miss a call's end, or that it
//! ever rang. Here they wait for it instead.

use std::sync::{Arc, Mutex};

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

/// Clones send to the same listeners, whose `recv` says None once all are
/// gone.
pub struct Feed<T>(Arc<Mutex<Vec<UnboundedSender<T>>>>);

impl<T> Clone for Feed<T> {
    fn clone(&self) -> Self {
        Feed(self.0.clone())
    }
}

impl<T> Default for Feed<T> {
    fn default() -> Self {
        Feed(Arc::default())
    }
}

impl<T: Clone> Feed<T> {
    /// To everyone listening, in the same order for each; those who
    /// stopped are forgotten.
    pub fn send(&self, event: T) {
        self.0.lock().unwrap().retain(|to| to.send(event.clone()).is_ok());
    }

    /// Everything sent from now on.
    pub fn subscribe(&self) -> UnboundedReceiver<T> {
        let (tx, rx) = unbounded_channel();
        self.0.lock().unwrap().push(tx);
        rx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listener_held_up_misses_nothing() {
        let feed = Feed::default();
        feed.send(0);
        let (mut a, b) = (feed.subscribe(), feed.subscribe());
        drop(b);
        for i in 1..=5000 {
            feed.send(i);
        }
        assert_eq!(feed.0.lock().unwrap().len(), 1, "one who stopped listening is forgotten");
        drop(feed);
        let heard: Vec<i32> = std::iter::from_fn(|| a.blocking_recv()).collect();
        assert_eq!(heard, (1..=5000).collect::<Vec<_>>());
    }
}
