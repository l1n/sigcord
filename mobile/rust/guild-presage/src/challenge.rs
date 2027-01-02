//! Signal's spam check on presage (see DESIGN.md, Spam checks).
//!
//! A send Signal holds up comes back from libsignal-service as
//! `MessageSenderError::ProofRequired { token, options }` (or, from a
//! lower layer, `ServiceError::ProofRequiredError`): we hand core the token
//! and options as `BackendError::Challenge`. The answer goes with presage's
//! own `Manager::submit_recaptcha_challenge`, which libsignal-service sends
//! as `PUT /v1/challenge` with `{"type":"captcha","token":…,"captcha":…}`
//! over HTTP, with this device's credentials. It opens nothing new: the
//! websocket it asks for is the one already open, as for a send.
//!
//! Logs say what happened, never the token or the answer.

use crate::group_send::{explain, Why};
use crate::Mgr;
use guild_core::tr;
use guild_core::backend::{BResult, BackendError};
use guild_core::challenge::Challenge;
use presage::libsignal_service::push_service::ServiceError;
use presage::libsignal_service::sender::MessageSenderError;

/// The challenge in a failed send, if Signal held it up for a check.
pub(crate) fn proof<E: std::error::Error>(e: &presage::Error<E>) -> Option<Challenge> {
    let from_service = |se: &ServiceError| match se {
        ServiceError::ProofRequiredError(p) => Some(Challenge { token: p.token.clone(), options: p.options.clone() }),
        _ => None,
    };
    match e {
        presage::Error::MessageSenderError(s) => match s.as_ref() {
            MessageSenderError::ProofRequired { token, options } => Some(Challenge { token: token.clone(), options: options.clone() }),
            MessageSenderError::ServiceError(se) => from_service(se),
            _ => None,
        },
        presage::Error::ServiceError(se) => from_service(se),
        _ => None,
    }
}

/// What a failed send becomes for core: the challenge itself when it was
/// the check (core offers Verify), else the words `why` has for it.
pub(crate) fn send_error<E: std::error::Error>(e: &presage::Error<E>, why: Why) -> BackendError {
    match proof(e) {
        Some(c) => BackendError::Challenge(c),
        None => BackendError::Other(why.text),
    }
}

/// Words for an answer Signal didn't take.
pub(crate) fn answer_why<E: std::error::Error>(e: &presage::Error<E>) -> Why {
    match e {
        presage::Error::ServiceError(ServiceError::ChallengeNotAccepted) => Why {
            kind: "not_accepted",
            text: tr!("Signal didn't accept the check (it may have expired). Try it again.").into(),
            // Not translated: for the log.
            detail: "challenge not accepted".into(),
        },
        _ => explain(e),
    }
}

/// Send Signal the check's answer.
pub(crate) async fn answer(m: &Mgr, token: &str, captcha: &str) -> BResult<()> {
    tracing::info!("spam check: sending the answer");
    match m.submit_recaptcha_challenge(token, captcha).await {
        Ok(()) => {
            tracing::info!("spam check: accepted");
            Ok(())
        }
        Err(e) => {
            let why = answer_why(&e);
            tracing::warn!(kind = why.kind, "spam check: not accepted: {}", why.detail);
            Err(BackendError::Other(why.text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::libsignal_service::push_service::ProofRequired;
    use presage::libsignal_service::websocket::registration::CaptchaAttributes;

    type E = presage::Error<std::io::Error>;

    fn sender(s: MessageSenderError) -> E {
        presage::Error::MessageSenderError(Box::new(s))
    }

    #[test]
    fn the_challenge_comes_out_of_either_error() {
        let options = vec!["pushChallenge".to_string(), "captcha".to_string()];
        let cases: Vec<E> = vec![
            sender(MessageSenderError::ProofRequired { token: "tok".into(), options: options.clone() }),
            sender(MessageSenderError::ServiceError(ServiceError::ProofRequiredError(ProofRequired { token: "tok".into(), options: options.clone() }))),
            presage::Error::ServiceError(ServiceError::ProofRequiredError(ProofRequired { token: "tok".into(), options: options.clone() })),
        ];
        for e in cases {
            let c = proof(&e).unwrap_or_else(|| panic!("{e}"));
            assert_eq!((c.token.as_str(), &c.options), ("tok", &options));
            match send_error(&e, explain(&e)) {
                BackendError::Challenge(c) => assert!(c.captcha()),
                other => panic!("{other}"),
            }
        }
        let other = presage::Error::<std::io::Error>::ServiceError(ServiceError::Unauthorized);
        assert!(proof(&other).is_none());
        assert!(matches!(send_error(&other, explain(&other)), BackendError::Other(t) if t.contains("refused this device")));
    }

    #[test]
    fn a_held_up_send_says_so_without_its_token() {
        let e = sender(MessageSenderError::ProofRequired { token: "secret-token".into(), options: vec!["captcha".into()] });
        let text = send_error(&e, explain(&e)).to_string();
        assert_eq!(text, "Signal wants to check you're human");
        assert!(!format!("{:?}", send_error(&e, explain(&e))).contains("secret-token"));
        // Only a push challenge (which a linked device can't answer): wait.
        let push = sender(MessageSenderError::ProofRequired { token: "t".into(), options: vec!["pushChallenge".into()] });
        assert!(send_error(&push, explain(&push)).to_string().contains("limiting"));
    }

    #[test]
    fn an_answer_turned_down_says_try_again() {
        let e: E = presage::Error::ServiceError(ServiceError::ChallengeNotAccepted);
        let why = answer_why(&e);
        assert_eq!(why.kind, "not_accepted");
        assert!(why.text.contains("Try it again"));
        let offline: E = presage::Error::ServiceError(ServiceError::WsClosing { reason: "gone" });
        assert_eq!(answer_why(&offline).kind, "network");
    }

    /// What goes to Signal: libsignal-service's body for PUT /v1/challenge,
    /// with the answer as core takes it from the captcha page's link (no
    /// scheme, no slash). Built here offline; nothing is sent.
    #[test]
    fn the_answer_goes_as_signals_apps_send_it() {
        let answer = guild_core::challenge::parse_captcha("signalcaptcha://signal-hcaptcha.site.challenge.response/").unwrap();
        let body = CaptchaAttributes { challenge_type: "captcha", token: "the-token", captcha: &answer };
        assert_eq!(
            serde_json::to_value(&body).unwrap(),
            serde_json::json!({"type": "captcha", "token": "the-token", "captcha": "signal-hcaptcha.site.challenge.response"})
        );
    }
}
