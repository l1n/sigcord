//! Why core refused, in the words both apps show the person who tried:
//! the apps show `user_text` (the phone gets it as the error's `text`)
//! instead of each working out its own from core's English.

use crate::automod::{Reason, Spam};
use crate::backend::BackendError;
use crate::fmt::short_duration;
use crate::manifest::Rejection;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error(transparent)]
    Backend(#[from] BackendError),
    #[error("not allowed: {0}")]
    Rejected(#[from] Rejection),
    #[error("{0}")]
    Invalid(String),
    #[error("unknown server")]
    NoServer,
    #[error("local storage: {0}")]
    Io(String),
    #[error("you're timed out in this server")]
    TimedOut { until: u64 },
    #[error("slowmode: wait {wait} s")]
    Slowmode { wait: u32 },
    #[error("agree to the server's rules first")]
    RulesFirst,
    #[error("answer the server's onboarding questions first")]
    OnboardFirst,
    #[error("you can't post in this channel")]
    NoSend,
    #[error("blocked by AutoMod: {reason}")]
    AutoMod { reason: crate::automod::Reason },
    /// Not in the chat's Signal group: not yet (a server channel), or no
    /// longer (a plain group). See client/send_rules.rs for these.
    #[error("you're not in this chat's Signal group")]
    NotJoined { server: bool },
    /// Only its Signal admins post here: an announcement channel, or a
    /// group set to "Only admins" may send.
    #[error("only admins can send messages here")]
    AdminsOnly { server: bool },
    /// Age-restricted, and we haven't said we're old enough.
    #[error("this channel is age-restricted")]
    AgeGate,
    /// In (or replying into) an archived thread: read-only.
    #[error("this thread is archived")]
    ThreadArchived,
    /// A forum's or media channel's messages, and files, go in posts.
    #[error("a forum takes posts (create_post), not messages")]
    PostsOnly { files: bool },
    #[error("you can't react in this channel")]
    NoReact,
    /// A file that waits to be asked for: too big, not chosen for this
    /// connection, deleted here… (client/data_settings.rs).
    #[error("not downloaded")]
    NotDownloaded,
    /// Signal refused a send (`what`: a message, a pin, a delete…) for a
    /// reason the chat, as we have it, doesn't show; `cause` is the
    /// backend's (for the log).
    #[error("{}", .what.refused())]
    SendRefused {
        what: Attempt,
        #[source]
        cause: BackendError,
    },
    /// A Signal group change failed: `text` is core's words for it
    /// (`client/group_failed.rs`), `cause` what the backend said.
    #[error("{text}")]
    Group {
        text: String,
        #[source]
        cause: BackendError,
    },
}
pub type CResult<T> = Result<T, ClientError>;

/// What Signal refused ([`ClientError::SendRefused`]): its words say what
/// didn't go, the same on both apps. A pin or a delete once said
/// "Couldn't send", which isn't what anyone did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    Send,
    Edit,
    Delete,
    Pin,
    Unpin,
    Vote,
    EndPoll,
    React,
}

impl Attempt {
    /// "Couldn't pin it: Signal didn't allow it."
    pub fn refused(self) -> &'static str {
        match self {
            Attempt::Send => "Couldn't send: Signal didn't allow it.",
            Attempt::Edit => "Couldn't edit it: Signal didn't allow it.",
            Attempt::Delete => "Couldn't delete it: Signal didn't allow it.",
            Attempt::Pin => "Couldn't pin it: Signal didn't allow it.",
            Attempt::Unpin => "Couldn't unpin it: Signal didn't allow it.",
            Attempt::Vote => "Couldn't vote: Signal didn't allow it.",
            Attempt::EndPoll => "Couldn't end the poll: Signal didn't allow it.",
            Attempt::React => "Couldn't react: Signal didn't allow it.",
        }
    }
}

impl ClientError {
    /// What to tell the person, `now_ms` being now. A timeout says how
    /// long is left rather than a time of day, so the words need no time
    /// zone and are the same on every device.
    pub fn user_text(&self, now_ms: u64) -> String {
        match self {
            ClientError::TimedOut { until } => {
                let left = until.saturating_sub(now_ms).div_ceil(1000);
                format!("You're timed out for another {}. You can read, but not send messages or react.", short_duration(left.max(1)))
            }
            ClientError::Slowmode { wait } => format!("Slowmode is on: you can send another message in {}.", short_duration(u64::from(*wait).max(1))),
            ClientError::AutoMod { reason } => match reason {
                // `*` is the list's wildcard, not part of the word.
                Reason::Word { word } => format!("Your message was blocked by AutoMod: it contains “{}”.", word.trim_matches('*')),
                Reason::Mentions { count } => format!("Blocked by AutoMod: too many mentions ({count})."),
                Reason::Spam { spam } => format!(
                    "Blocked by AutoMod: {}.",
                    match spam {
                        Spam::Flooding => "too many messages at once".to_string(),
                        s => s.to_string(),
                    }
                ),
            },
            ClientError::RulesFirst => "Read and agree to the server's rules before you post.".into(),
            ClientError::OnboardFirst => "Answer the server's onboarding questions before you post.".into(),
            ClientError::NoSend => "You don't have permission to send messages in this channel.".into(),
            ClientError::NotJoined { server: true } => "You're not in this channel yet.".into(),
            ClientError::NotJoined { server: false } => "You're not a member of this group.".into(),
            ClientError::AdminsOnly { server: true } => "Only admins can post in this announcement channel.".into(),
            ClientError::AdminsOnly { server: false } => "Only admins can send messages in this group.".into(),
            ClientError::AgeGate => crate::paste::AGE_GATED.into(),
            ClientError::ThreadArchived => crate::paste::ARCHIVED.into(),
            ClientError::PostsOnly { files: true } => crate::paste::FILES_IN_POSTS.into(),
            ClientError::PostsOnly { files: false } => "Messages go in a post here: start one with New Post.".into(),
            ClientError::NoReact => "You don't have permission to add reactions in this channel.".into(),
            e => e.to_string(),
        }
    }

    /// A short name for a refusal the apps act on beyond showing it
    /// ("slowmode" holds the composer; "timed_out", "no_send",
    /// "rules_first" and "onboard_first" reload the channel list), and
    /// for Signal's file servers not answering ("unreachable"). The
    /// other sends core refuses have one too, so the phone gets their
    /// words (`text`), as the desktop shows them.
    pub fn code(&self) -> Option<&'static str> {
        Some(match self {
            ClientError::TimedOut { .. } => "timed_out",
            ClientError::Slowmode { .. } => "slowmode",
            ClientError::AutoMod { .. } => "automod",
            ClientError::RulesFirst => "rules_first",
            ClientError::OnboardFirst => "onboard_first",
            ClientError::NoSend => "no_send",
            ClientError::NotJoined { .. } => "not_joined",
            ClientError::AdminsOnly { .. } => "admins_only",
            ClientError::AgeGate => "age_gate",
            ClientError::ThreadArchived => "thread_archived",
            ClientError::PostsOnly { .. } => "posts_only",
            ClientError::NoReact => "no_react",
            ClientError::SendRefused { .. } => "send_refused",
            ClientError::NotDownloaded => "not_downloaded",
            ClientError::Backend(crate::backend::BackendError::Unreachable) => "unreachable",
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        let now = 1_000_000;
        let said = |e: ClientError| e.user_text(now);
        assert_eq!(
            said(ClientError::TimedOut { until: now + 7_139_500 }),
            "You're timed out for another 1h 59m. You can read, but not send messages or react."
        );
        assert!(said(ClientError::TimedOut { until: now + 500 }).contains("another 1s"), "rounded up");
        assert!(said(ClientError::TimedOut { until: now - 5 }).contains("another 1s"), "never 0s");
        assert_eq!(said(ClientError::Slowmode { wait: 90 }), "Slowmode is on: you can send another message in 1m 30s.");
        assert_eq!(said(ClientError::AutoMod { reason: Reason::Word { word: "*darn*".into() } }), "Your message was blocked by AutoMod: it contains “darn”.");
        assert_eq!(said(ClientError::AutoMod { reason: Reason::Mentions { count: 6 } }), "Blocked by AutoMod: too many mentions (6).");
        assert_eq!(said(ClientError::AutoMod { reason: Reason::Spam { spam: Spam::Flooding } }), "Blocked by AutoMod: too many messages at once.");
        assert_eq!(
            said(ClientError::AutoMod { reason: Reason::Spam { spam: Spam::SameInChannels { channels: 3 } } }),
            "Blocked by AutoMod: the same message in 3 channels."
        );
        assert_eq!(said(ClientError::NoServer), "unknown server");
        assert_eq!(ClientError::AutoMod { reason: Reason::Word { word: "darn".into() } }.to_string(), "blocked by AutoMod: darn", "the error's own words stay");
        assert_eq!(ClientError::Slowmode { wait: 3 }.code(), Some("slowmode"));
        assert_eq!(ClientError::Invalid("x".into()).code(), None);
    }

    /// The sends refused for what a chat's view already says (see
    /// send_rules.rs): their words match the composer's for a file
    /// (`paste::upload_refusal`), and none is the backend's.
    #[test]
    fn the_views_refusals_in_the_composers_words() {
        use crate::backend::BackendError;
        use crate::paste::{upload_refusal, Chat, Composer, Thread};
        let said = |e: ClientError| e.user_text(0);
        let gated = Chat { kind: "text".into(), can_send: true, age_gate: true };
        assert_eq!(said(ClientError::AgeGate), upload_refusal(Some(&gated), Composer::Chat).unwrap());
        let forum = Chat { kind: "forum".into(), can_send: true, age_gate: false };
        assert_eq!(said(ClientError::PostsOnly { files: true }), upload_refusal(Some(&forum), Composer::Chat).unwrap());
        let archived = Composer::Thread(Some(Thread { archived: true, sending: false }));
        assert_eq!(said(ClientError::ThreadArchived), upload_refusal(Some(&Chat { can_send: true, ..forum }), archived).unwrap());
        assert_eq!(said(ClientError::AdminsOnly { server: true }), "Only admins can post in this announcement channel.");
        assert_eq!(said(ClientError::AdminsOnly { server: false }), "Only admins can send messages in this group.");
        let refused = ClientError::SendRefused { what: Attempt::Send, cause: BackendError::Forbidden("only admins can send to this group".into()) };
        assert_eq!((said(refused), ClientError::SendRefused { what: Attempt::Send, cause: BackendError::Other(String::new()) }.to_string()), ("Couldn't send: Signal didn't allow it.".to_string(), "Couldn't send: Signal didn't allow it.".to_string()));
        let pin = ClientError::SendRefused { what: Attempt::Pin, cause: BackendError::Forbidden("x".into()) };
        assert_eq!((pin.code(), said(pin)), (Some("send_refused"), "Couldn't pin it: Signal didn't allow it.".to_string()));
        for e in [
            ClientError::NotJoined { server: true },
            ClientError::NotJoined { server: false },
            ClientError::AdminsOnly { server: true },
            ClientError::AgeGate,
            ClientError::ThreadArchived,
            ClientError::PostsOnly { files: false },
            ClientError::NoReact,
            ClientError::SendRefused { what: Attempt::Delete, cause: BackendError::Forbidden("x".into()) },
        ] {
            assert!(e.code().is_some(), "{e:?}: the phone gets its words");
            assert!(!said(e).contains("not allowed:"));
        }
    }
}
