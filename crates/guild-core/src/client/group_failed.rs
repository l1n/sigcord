//! A Signal group change that failed, in plain words from core, the same
//! on every app: never the transport's ("Unexpected response: HTTP 409
//! Conflict:"). The backend's own words go to the log. A change that met
//! someone else's is tried again first (`group_retry.rs`); only one that
//! kept meeting them, or failed some other way, gets here.

use super::{Client, ClientError};
use crate::backend::BackendError;
use crate::control::ControlEvent;
use crate::engine::Command;
use crate::ids::{GroupId, ServerId};

/// "Couldn't {doing}: why." and what next. `by_itself`: the app's own
/// doing (reconciling, or finishing a server's deletion), which tries
/// again unless Signal refused; else the person asked, and may ask again.
pub fn group_change_words(doing: &str, e: &BackendError, by_itself: bool) -> String {
    let why = match e {
        BackendError::Conflict => "it was being changed from somewhere else at the same moment",
        BackendError::Forbidden(_) => "Signal didn't allow it",
        BackendError::NotFound(_) => "Signal couldn't find the group",
        BackendError::Unsupported(_) => "this app can't change Signal groups",
        BackendError::Challenge(c) => c.text(),
        BackendError::RateLimited { .. } => "Signal is limiting how fast this device sends",
        BackendError::Unreachable | BackendError::Cancelled | BackendError::Other(_) => "Signal didn't take the change",
    };
    let next = match e {
        BackendError::Conflict | BackendError::RateLimited { .. } | BackendError::Challenge(_) if by_itself => " sigcord will try again.",
        BackendError::Unreachable | BackendError::Cancelled | BackendError::Other(_) if by_itself => " sigcord will try again. The debug log has the details.",
        BackendError::Conflict => " Try again in a moment.",
        BackendError::Unreachable | BackendError::Cancelled | BackendError::Other(_) => " The debug log has the details.",
        _ => "",
    };
    format!("Couldn't {doing}: {why}.{next}")
}

/// What the app says to other apps by itself. Nobody asked for it, and
/// whoever misses it asks again, so a failure is only for the log: while
/// offline each one was a notice, in the transport's words.
pub(super) fn is_chore(cmd: &Command) -> bool {
    match cmd {
        Command::SendSnapshot { .. } => true,
        Command::SendControl { event, .. } => matches!(event, ControlEvent::Hello { .. } | ControlEvent::SyncRequest { .. } | ControlEvent::Presence { .. } | ControlEvent::HistoryRequest { .. }),
        _ => false,
    }
}

/// Something else that didn't go out, in plain words.
pub(super) fn send_words(e: &ClientError) -> String {
    match e {
        ClientError::Backend(e) => group_change_words("send that", e, false),
        e => e.to_string(),
    }
}

impl Client {
    /// A group change the person asked for failed: core's words, the
    /// backend's in the log.
    pub(crate) fn group_failed(&self, doing: &str, e: BackendError) -> ClientError {
        tracing::warn!("couldn't {doing}: {e}");
        ClientError::Group { text: group_change_words(doing, &e, false), cause: e }
    }

    /// The notice when reconciling couldn't change some of a server's
    /// groups: which one, by its channel's name or the server's, or how
    /// many.
    pub(crate) fn group_change_notice(&self, server: &ServerId, groups: &[GroupId], e: &BackendError) -> String {
        let place = {
            let e = self.inner.engine.lock().unwrap();
            match (e.manifest(server), groups) {
                (Some(m), [group]) => match m.channels.iter().find(|c| &c.group.id == group) {
                    Some(c) => format!("the Signal group for #{}", c.name),
                    None => format!("the Signal group for “{}”", m.name),
                },
                (Some(m), many) => format!("{} Signal groups of “{}”", many.len(), m.name),
                (None, _) => "a server’s Signal groups".into(),
            }
        };
        group_change_words(&format!("update {place}"), e, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_whatever_signal_said() {
        let raw = BackendError::Other("Unexpected response: HTTP 409 Conflict: ".into());
        let said = group_change_words("update the Signal group for #general", &raw, true);
        assert_eq!(said, "Couldn't update the Signal group for #general: Signal didn't take the change. sigcord will try again. The debug log has the details.");
        assert_eq!(
            group_change_words("update the Signal group for #general", &BackendError::Conflict, true),
            "Couldn't update the Signal group for #general: it was being changed from somewhere else at the same moment. sigcord will try again."
        );
        assert_eq!(
            group_change_words("reset the invite link", &BackendError::Conflict, false),
            "Couldn't reset the invite link: it was being changed from somewhere else at the same moment. Try again in a moment."
        );
        assert_eq!(
            group_change_words("turn the request down", &BackendError::Forbidden("the group server refused the change: {}".into()), false),
            "Couldn't turn the request down: Signal didn't allow it."
        );
        for e in [
            BackendError::Other("Websocket error: closed".into()),
            BackendError::Forbidden("server said 403 Forbidden".into()),
            BackendError::NotFound("group".into()),
            BackendError::Unsupported("group admin"),
        ] {
            let s = group_change_words("make the channel's Signal group", &e, false);
            for raw in ["HTTP", "403", "Websocket", "group admin", "not found:"] {
                assert!(!s.contains(raw), "{s}");
            }
        }
        // The error's words are the notice's.
        let c = ClientError::Group { text: "Couldn't x: y.".into(), cause: BackendError::Conflict };
        assert_eq!(c.to_string(), "Couldn't x: y.");
    }
}
