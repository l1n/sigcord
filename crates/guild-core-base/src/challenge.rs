//! Signal's spam check (see DESIGN.md, Spam checks). When Signal limits an
//! account's sends, it answers a send with a challenge ("proof required",
//! HTTP 428) instead of taking it: a token, and what it will take as
//! proof. Signal's apps then show a captcha page, whose last step opens a
//! `signalcaptcha://<answer>` link; the app sends the token and the answer
//! back, and sends what was held up again. So do we.

use crate::lang::Word;
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};

/// Signal's captcha page for a challenge (Signal Desktop's `challengeUrl`;
/// the phones load the same page in a web view). Never opened by the demo
/// or the tests: they use [`DEMO_PAGE`] or a dialog.
pub const CAPTCHA_URL: &str = "https://signalcaptchas.org/challenge/generate.html";

/// The scheme the captcha page's last step opens, with the answer after it.
pub const SCHEME: &str = "signalcaptcha";

/// A challenge from Signal: answer it with [`crate::Client::answer_challenge`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Challenge {
    /// Signal's token for this challenge, sent back with the answer. Kept
    /// out of logs and error text.
    pub token: String,
    /// What Signal will take as proof: "captcha", "pushChallenge".
    pub options: Vec<String>,
}

impl Challenge {
    /// A captcha would answer it. Without one (a push challenge only, which
    /// needs a phone's push token, or nothing at all while Signal's own
    /// limit on checks lasts) all we can do is wait.
    pub fn captcha(&self) -> bool {
        self.options.iter().any(|o| o == "captcha")
    }

    /// Why the send didn't go, as people read it.
    pub fn text(&self) -> &'static str {
        if self.captcha() {
            tr!("Signal wants to check you're human", in "why a message wasn't sent")
        } else {
            tr!("Signal is limiting how fast this device sends. Try again in a while.", in "why a message wasn't sent")
        }
    }
}

/// Verify's explanation, before the check, on both apps.
pub const VERIFY_TEXT: Word =
    word!("Signal wants to check that a person is sending from this device before it takes more messages. Answer its captcha, and the messages it held up go again.");

/// Its title, and its buttons before the check.
pub const VERIFY_TITLE: Word = word!("Verify You're Human", in "a question's title: Signal checks it before it takes more messages");
pub const CONTINUE: Word = word!("Continue", in "a button: shows Signal's check that you're human");
pub const NOT_NOW: Word = word!("Not Now", in "a button: leaves Signal's check that you're human for later");

/// A phone's, in the demo, under the explanation.
pub const VERIFY_DEMO: Word = word!("This is the demo: its check is made up, and nothing leaves this device.");

/// Everything Verify says that takes nothing, for the phone (`sg_pure`'s
/// `verify_words`).
#[derive(Serialize)]
pub struct Words {
    pub text: Word,
    pub not_asking: Word,
    pub title: Word,
    #[serde(rename = "continue")]
    pub go: Word,
    pub not_now: Word,
    pub demo: Word,
}

pub const WORDS: Words = Words { text: VERIFY_TEXT, not_asking: NOT_ASKING, title: VERIFY_TITLE, go: CONTINUE, not_now: NOT_NOW, demo: VERIFY_DEMO };

/// A phone couldn't show Signal's page.
pub fn not_shown(why: &str) -> String {
    tr!("Couldn’t show the check: {why}", in "Signal's, that you're human", why = crate::lang::ended(why.trim()))
}

/// Verify pressed when Signal has no check waiting.
pub const NOT_ASKING: Word = word!("Signal isn't asking for a check now. Retry the message.");

/// What a check Signal took says, `sent` being how many held-up messages
/// went again ([`crate::Client::answer_challenge`]'s answer). Each app
/// once said it its own way ("Done." here, "Thanks:" on the phone).
pub fn answered(sent: usize) -> String {
    match sent {
        0 => tr!("Done. Signal will take your messages again.").into(),
        n => tr_n!(n, "Done. Your message is going again.", "Done. Your {n} messages are going again."),
    }
}

/// A check that didn't go through, and why (the error's words, ended with
/// one full stop). The computer showed only the reason in its dialog; the
/// phone said what failed too, which reads the same in either place.
pub fn not_verified(why: &str) -> String {
    tr!("Couldn't verify: {why}", why = crate::lang::ended(why.trim()))
}

/// The token stays out of debug output (logs, panics).
// Not translated: for us.
impl std::fmt::Debug for Challenge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Challenge").field("token", &"…").field("options", &self.options).finish()
    }
}

/// The captcha's answer from what the page opened: `signalcaptcha://<answer>`
/// (the part Signal's iOS and Desktop apps take as the URL's host, and
/// Android as what follows the scheme), or the answer pasted alone. None
/// if there's no answer in it.
pub fn parse_captcha(s: &str) -> Option<String> {
    let s = s.trim();
    let rest = match s.split_once(':') {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case(SCHEME) => rest.trim_start_matches('/'),
        // Some other link (a web page's, say): not an answer.
        Some((scheme, _)) if !scheme.contains('.') => return None,
        _ => s,
    };
    // A browser may add a slash, a query or a fragment.
    let answer = rest.split(['/', '?', '#']).next().unwrap_or("");
    let fine = |c: char| c.is_ascii_alphanumeric() || "._-~:+=".contains(c);
    (!answer.is_empty() && answer.len() <= 16 * 1024 && answer.chars().all(fine)).then(|| answer.to_string())
}

/// What the demo's check opens: [`DEMO_PAGE`]'s link, and the desktop's
/// in-dialog check.
pub const DEMO_ANSWER: &str = "signalcaptcha://signal-demo.sigcord.challenge.made-up-answer";

/// The demo's stand-in for Signal's captcha page, shown in the phones'
/// web view as the real one would be: a button that opens a
/// `signalcaptcha://` link, so the same path takes the answer. Nothing on
/// it reaches the network.
// Not translated: only the demo's, where Signal's own page would be.
pub const DEMO_PAGE: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Demo check</title>
<style>
  body { margin: 0; min-height: 100vh; display: flex; align-items: center; justify-content: center;
         background: #17181C; color: #E8E8EA; font: 16px -apple-system, Roboto, sans-serif; }
  main { max-width: 22rem; padding: 1.5rem; text-align: center; }
  h1 { font-size: 1.3rem; margin: 0 0 .5rem; }
  p { color: #A9AAB0; line-height: 1.4; }
  a { display: flex; align-items: center; gap: .8rem; margin: 1.5rem auto 0; padding: 1rem 1.2rem; max-width: 15rem;
      border: 1px solid #3A3B42; border-radius: .6rem; background: #23242A; color: #E8E8EA; text-decoration: none; font-weight: 600; }
  a span { width: 1.4rem; height: 1.4rem; border: 2px solid #A9AAB0; border-radius: .3rem; }
</style></head>
<body><main>
  <h1>Demo check</h1>
  <p>On real Signal, Signal's own captcha shows here. This one is made up for the demo, and nothing leaves this device.</p>
  <a id="human" href="signalcaptcha://signal-demo.sigcord.challenge.made-up-answer"><span></span>I'm human</a>
</main></body></html>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_comes_from_the_link_the_page_opens() {
        let real = "signal-hcaptcha.5fad97ac-7d06-4e44-b18a-b950b20148ff.challenge.P1_eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.e30.abc_DEF-123";
        assert_eq!(parse_captcha(&format!("signalcaptcha://{real}")).as_deref(), Some(real));
        // As browsers hand it on: a trailing slash, any case of scheme, spaces around a paste.
        assert_eq!(parse_captcha(&format!("  signalcaptcha://{real}/\n")).as_deref(), Some(real));
        assert_eq!(parse_captcha(&format!("SignalCaptcha://{real}")).as_deref(), Some(real));
        assert_eq!(parse_captcha(&format!("signalcaptcha://{real}?x=1#y")).as_deref(), Some(real));
        // Pasted alone.
        assert_eq!(parse_captcha(real).as_deref(), Some(real));
        // The demo page's.
        assert_eq!(parse_captcha("signalcaptcha://signal-demo.sigcord.challenge.made-up-answer").as_deref(), Some("signal-demo.sigcord.challenge.made-up-answer"));
    }

    #[test]
    fn anything_else_is_no_answer() {
        for not in ["", "   ", "signalcaptcha://", "signalcaptcha:///", "https://signalcaptchas.org/challenge/generate.html", "sgnl://signal.group/#abc", "two words", "signalcaptcha://a b", "signalcaptcha://ünïcode"] {
            assert_eq!(parse_captcha(not), None, "{not:?}");
        }
        assert_eq!(parse_captcha(&"a".repeat(20_000)), None, "too long to be one");
    }

    #[test]
    fn a_challenge_says_what_to_do_and_keeps_its_token_to_itself() {
        let c = Challenge { token: "secret-token".into(), options: vec!["pushChallenge".into(), "captcha".into()] };
        assert!(c.captcha());
        assert_eq!(c.text(), "Signal wants to check you're human");
        assert!(!format!("{c:?}").contains("secret"));
        let push_only = Challenge { token: "t".into(), options: vec!["pushChallenge".into()] };
        assert!(!push_only.captcha());
        assert!(push_only.text().contains("limiting"));
    }

    #[test]
    fn what_a_check_says_after() {
        assert_eq!(answered(0), "Done. Signal will take your messages again.");
        assert_eq!(answered(1), "Done. Your message is going again.");
        assert_eq!(answered(3), "Done. Your 3 messages are going again.");
        assert_eq!(not_verified("Signal didn't take the answer"), "Couldn't verify: Signal didn't take the answer.");
        assert_eq!(not_verified(" connection lost. "), "Couldn't verify: connection lost.", "one full stop");
    }

    #[test]
    fn the_demo_page_only_links_to_its_answer() {
        assert!(!DEMO_PAGE.contains("http://") && !DEMO_PAGE.contains("https://") && !DEMO_PAGE.contains("<script"));
        let link = DEMO_PAGE.split("href=\"").nth(1).and_then(|r| r.split('"').next()).unwrap();
        assert_eq!(link, DEMO_ANSWER);
        assert!(parse_captcha(link).is_some(), "{link}");
    }
}
