//! sigcord: what an earlier run of the app took in and didn't save, handed on
//! again before anything new (`store/journal.rs`).
//!
//! One of them may be what ended the app. The first time, they all go at
//! once. If the app ended again before it saved them, they go one at a time,
//! each only once the app has saved the one before: then the one it never
//! gets to save is the one at fault, and after two such tries it's left out,
//! and the ones after it go on.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use libsignal_service::prelude::Content;
use tracing::{error, warn};

use crate::store::{Journal, Journaled, TRIES};

/// How long the one before is waited for: an app that can't save (a full
/// disk) still gets its messages.
const SAVES_WITHIN: Duration = Duration::from_secs(10);
const LOOK_EVERY: Duration = Duration::from_millis(10);

#[derive(Default)]
pub(super) struct Again {
    rows: VecDeque<i64>,
    one_by_one: bool,
    before: Option<i64>,
}

impl Again {
    pub(super) async fn new<S: Journal>(store: &S) -> Self {
        let mut rows = match store.unsaved().await {
            Ok(rows) => rows,
            Err(error) => {
                error!(%error, "couldn't read what the app hadn't saved");
                return Self::default();
            }
        };
        for (id, tries) in &rows {
            if *tries >= TRIES {
                error!(id, tries, "the app ended each time it got this message: leaving it out");
                if let Err(error) = store.set_aside(*id).await {
                    error!(%error, "couldn't set it aside");
                }
            }
        }
        rows.retain(|(_, tries)| *tries < TRIES);
        let one_by_one = rows.iter().any(|(_, tries)| *tries > 0);
        if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
            warn!(count = rows.len(), one_by_one, "the app ended before it saved these: handing them on again");
            if !one_by_one {
                if let Err(error) = store.trying(first.0, last.0).await {
                    error!(%error, "couldn't note that they're tried again");
                }
            }
        }
        Self { rows: rows.into_iter().map(|(id, _)| id).collect(), one_by_one, before: None }
    }

    /// The next of them. None once there's no more.
    pub(super) async fn next<S: Journal>(&mut self, store: &S) -> Option<(Content, Journaled)> {
        if let Some(before) = self.before.take() {
            let since = Instant::now();
            while matches!(store.journaled(before).await, Ok(Some(_))) && since.elapsed() < SAVES_WITHIN {
                tokio::time::sleep(LOOK_EVERY).await;
            }
        }
        while let Some(id) = self.rows.pop_front() {
            if self.one_by_one {
                if let Err(error) = store.trying(id, id).await {
                    error!(%error, "couldn't note that it's tried again");
                }
            }
            match store.journaled(id).await {
                Ok(Some((content, told))) => {
                    self.before = self.one_by_one.then_some(id);
                    return Some((content, Journaled { id, again: true, told }));
                }
                Ok(None) => {}
                Err(error) => error!(%error, id, "couldn't read a message the app hadn't saved"),
            }
        }
        None
    }
}
