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
use crate::{lang, tr, tr_n};

/// "Couldn't remove Ada: why." and what next. `couldnt`: what, as a whole
/// phrase ("Couldn't remove Ada"). `by_itself`: the app's own doing
/// (reconciling, or finishing a server's deletion), which tries again
/// unless Signal refused; else the person asked, and may ask again.
pub fn group_change_words(couldnt: &str, e: &BackendError, by_itself: bool) -> String {
    let why = match e {
        BackendError::Full => return lang::sentences([lang::ended(couldnt), e.user_text()]),
        BackendError::Conflict => tr!("it was being changed from somewhere else at the same moment", in "why a Signal group couldn't be changed, after a colon"),
        BackendError::Forbidden(_) => tr!("Signal didn't allow it", in "why a Signal group couldn't be changed, after a colon"),
        BackendError::NotFound(_) => tr!("Signal couldn't find the group", in "why a Signal group couldn't be changed, after a colon"),
        BackendError::Unsupported(_) => tr!("this app can't change Signal groups", in "why a Signal group couldn't be changed, after a colon"),
        BackendError::Challenge(c) => c.text(),
        BackendError::RateLimited { .. } => tr!("Signal is limiting how fast this device sends", in "why a Signal group couldn't be changed, after a colon"),
        BackendError::Unreachable | BackendError::Cancelled | BackendError::WrongFile | BackendError::Other(_) => tr!("Signal didn't take the change", in "why a Signal group couldn't be changed, after a colon"),
    };
    let next = match e {
        BackendError::Conflict | BackendError::RateLimited { .. } | BackendError::Challenge(_) if by_itself => tr!("sigcord will try again."),
        BackendError::Unreachable | BackendError::Cancelled | BackendError::WrongFile | BackendError::Other(_) if by_itself => tr!("sigcord will try again. The debug log has the details."),
        BackendError::Conflict => tr!("Try again in a moment."),
        BackendError::Unreachable | BackendError::Cancelled | BackendError::WrongFile | BackendError::Other(_) => tr!("The debug log has the details."),
        _ => "",
    };
    lang::sentences([lang::ended(&lang::because(couldnt, why)).as_str(), next])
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
        ClientError::Backend(e) => group_change_words(tr!("Couldn't send that"), e, false),
        e => e.user_text(crate::now_ms()),
    }
}

impl Client {
    /// A group change the person asked for failed: core's words, the
    /// backend's in the log, which is in English.
    pub(crate) fn group_failed<S: Into<String>>(&self, couldnt: impl Fn() -> S, e: BackendError) -> ClientError {
        tracing::warn!("{}: {e}", lang::english(|| couldnt().into()));
        ClientError::Group { text: group_change_words(&couldnt().into(), &e, false), cause: e }
    }

    /// The notice when reconciling couldn't change some of a server's
    /// groups: which one, by its channel's name or the server's, or how
    /// many.
    pub(crate) fn group_change_notice(&self, server: &ServerId, groups: &[GroupId], e: &BackendError) -> String {
        let couldnt = {
            let e = self.inner.engine.lock().unwrap();
            match (e.manifest(server), groups) {
                (Some(m), [group]) => match m.channels.iter().find(|c| &c.group.id == group) {
                    Some(c) => tr!("Couldn't update the Signal group for #{channel}", channel = c.name),
                    None => tr!("Couldn't update the Signal group for “{server}”", server = m.name),
                },
                (Some(m), many) => tr_n!(n = many.len(), "Couldn't update 1 Signal group of “{server}”", "Couldn't update {n} Signal groups of “{server}”", server = m.name),
                (None, _) => tr!("Couldn't update a server’s Signal groups").into(),
            }
        };
        group_change_words(&couldnt, e, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_whatever_signal_said() {
        let raw = BackendError::Other("Unexpected response: HTTP 409 Conflict: ".into());
        let said = group_change_words("Couldn't update the Signal group for #general", &raw, true);
        assert_eq!(said, "Couldn't update the Signal group for #general: Signal didn't take the change. sigcord will try again. The debug log has the details.");
        assert_eq!(
            group_change_words("Couldn't update the Signal group for #general", &BackendError::Conflict, true),
            "Couldn't update the Signal group for #general: it was being changed from somewhere else at the same moment. sigcord will try again."
        );
        assert_eq!(
            group_change_words("Couldn't reset the invite link", &BackendError::Conflict, false),
            "Couldn't reset the invite link: it was being changed from somewhere else at the same moment. Try again in a moment."
        );
        assert_eq!(
            group_change_words("Couldn't turn the request down", &BackendError::Forbidden("the group server refused the change: {}".into()), false),
            "Couldn't turn the request down: Signal didn't allow it."
        );
        // Nothing to do with Signal, or the group.
        let full = group_change_words("Couldn't turn the request down", &BackendError::Full, false);
        assert!(full.starts_with("Couldn't turn the request down. This ") && full.contains("storage is full"), "{full}");
        for e in [
            BackendError::Other("Websocket error: closed".into()),
            BackendError::Forbidden("server said 403 Forbidden".into()),
            BackendError::NotFound("group".into()),
            BackendError::Unsupported("group admin"),
        ] {
            let s = group_change_words("Couldn't make the channel's Signal group", &e, false);
            for raw in ["HTTP", "403", "Websocket", "group admin", "not found:"] {
                assert!(!s.contains(raw), "{s}");
            }
        }
        // The error's words are the notice's.
        let c = ClientError::Group { text: "Couldn't x: y.".into(), cause: BackendError::Conflict };
        assert_eq!(c.to_string(), "Couldn't x: y.");
    }
}
