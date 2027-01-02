//! People whose profile Signal says isn't there: asked again only after a
//! while, not each time a screen shows them (on a slow link each ask costs
//! a round trip, and the answer won't change soon). Someone we have no
//! profile key for isn't one of them: nothing is asked then, and the key
//! may come any moment, with their first message or their group.

use guild_core::backend::{BResult, BackendError};
use guild_core::ids::Aci;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const KEEP: Duration = Duration::from_secs(6 * 3600);

#[derive(Default)]
pub(crate) struct Misses(RefCell<HashMap<Aci, Instant>>);

impl Misses {
    /// The answer to give at once, if this was asked recently and wasn't there.
    pub(crate) fn recent<T>(&self, who: &Aci) -> Option<BResult<T>> {
        let at = *self.0.borrow().get(who)?;
        // Not translated: ours, or Signal's, and nothing a person can mend.
        (at.elapsed() < KEEP).then(|| Err(BackendError::NotFound("their profile (asked recently)".into())))
    }

    /// Remember how asking went.
    pub(crate) fn note<T>(&self, who: &Aci, r: &BResult<T>) {
        let mut m = self.0.borrow_mut();
        match r {
            Err(e) if missing(e) => {
                if m.len() > 2000 {
                    m.retain(|_, at| at.elapsed() < KEEP);
                }
                m.insert(who.clone(), Instant::now());
            }
            Ok(_) => {
                m.remove(who);
            }
            Err(_) => {}
        }
    }

    /// Their profile key is new: what was said of the old one doesn't count.
    pub(crate) fn forget(&self, who: &Aci) {
        self.0.borrow_mut().remove(who);
    }
}

fn missing(e: &BackendError) -> bool {
    match e {
        // Signal's 404, as libsignal-service words it.
        BackendError::Other(s) => s.to_lowercase().contains("not found"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_profile_isnt_asked_again_for_a_while() {
        let m = Misses::default();
        let who = Aci("a".into());
        assert!(m.recent::<()>(&who).is_none());
        m.note::<()>(&who, &Err(BackendError::Other("Service error: Not found.".into())));
        assert!(matches!(m.recent::<()>(&who), Some(Err(BackendError::NotFound(_)))));
        m.note(&who, &Ok(()));
        assert!(m.recent::<()>(&who).is_none(), "found after all");
        m.note::<()>(&who, &Err(BackendError::Other("connection reset".into())));
        assert!(m.recent::<()>(&who).is_none(), "a network failure is asked again");
        m.note::<()>(&who, &Err(BackendError::NotFound("their profile key".into())));
        assert!(m.recent::<()>(&who).is_none(), "nothing was asked, and the key may come any moment");
        m.note::<()>(&who, &Err(BackendError::Other("Service error: Not found.".into())));
        m.forget(&who);
        assert!(m.recent::<()>(&who).is_none(), "asked again with a new key");
    }
}
