//! Why core refused, in the words both apps show the person who tried:
//! the apps show `user_text` (the phone gets it as the error's `text`)
//! instead of each working out its own from core's English.

use super::ClientError;
use crate::automod::{Reason, Spam};
use crate::fmt::short_duration;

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
            e => e.to_string(),
        }
    }

    /// A short name for a refusal the apps act on beyond showing it
    /// ("slowmode" holds the composer; "timed_out", "no_send",
    /// "rules_first" and "onboard_first" reload the channel list), and
    /// for Signal's file servers not answering ("unreachable").
    pub fn code(&self) -> Option<&'static str> {
        Some(match self {
            ClientError::TimedOut { .. } => "timed_out",
            ClientError::Slowmode { .. } => "slowmode",
            ClientError::AutoMod { .. } => "automod",
            ClientError::RulesFirst => "rules_first",
            ClientError::OnboardFirst => "onboard_first",
            ClientError::NoSend => "no_send",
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
}
