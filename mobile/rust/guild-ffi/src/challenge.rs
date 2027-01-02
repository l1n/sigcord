//! Signal's spam check for the phones (see DESIGN.md, Spam checks). A
//! message held up by it shows `sending.verify`; Verify asks for the
//! challenge, opens its page in the app's web view (Captcha.kt,
//! Captcha.swift), and hands back the `signalcaptcha://` link the page
//! opens at the end.
//!
//! ```text
//! challenge → {token, options, url} | null
//!   (the demo: {token, options, html}, a made-up page of our own, never
//!   Signal's)
//! answer_challenge {token, captcha} → int (messages sent again)
//! demo_demand_challenge → null
//!   (the demo only: your messages meet the check until it's answered)
//! ```

use crate::Session;
use crate::refusal::{err_json, panicked};
use guild_core::challenge::{CAPTCHA_URL, DEMO_PAGE};
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

/// `sg_call`'s way here, before its own requests (lib.rs).
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    let method = head.get("method")?.as_str()?;
    if !matches!(method, "challenge" | "answer_challenge" | "demo_demand_challenge") {
        return None;
    }
    let out = catch_unwind(AssertUnwindSafe(|| handle(s, method, &head))).unwrap_or_else(|_| Err(panicked()));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => err_json(&e),
    })
}

fn handle(s: &Arc<Session>, method: &str, req: &Value) -> anyhow::Result<Value> {
    let c = s.client()?;
    let demo = s.demo.lock().unwrap().as_ref().map(|d| (d.network.clone(), d.you.me()));
    Ok(match method {
        "challenge" => match c.challenge() {
            None => Value::Null,
            // The demo never opens Signal's page: its token is the mock's.
            Some(ch) if demo.is_some() => json!({"token": ch.token, "options": ch.options, "html": DEMO_PAGE}),
            Some(ch) => json!({"token": ch.token, "options": ch.options, "url": CAPTCHA_URL}),
        },
        "answer_challenge" => {
            let token = req["token"].as_str().unwrap_or("");
            let captcha = req["captcha"].as_str().unwrap_or("");
            json!(s.rt.block_on(c.answer_challenge(token, captcha))?)
        }
        _ => {
            // Not translated: the demo.
            let (net, me) = demo.ok_or_else(|| anyhow::anyhow!("only the demo can ask for a check"))?;
            net.demand_challenge(&me);
            Value::Null
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ask(h: u64, req: Value) -> Value {
        serde_json::from_str(&call(h, &req.to_string())).unwrap()
    }

    fn ok(h: u64, req: Value) -> Value {
        let out = ask(h, req.clone());
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        while !f() {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The demo's #general.
    fn demo() -> (u64, Value) {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let general = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "general").unwrap();
        (h, general["group"].clone())
    }

    fn row(h: u64, g: &Value, at: &Value) -> Option<Value> {
        let msgs = ok(h, json!({"method": "messages", "group": g, "limit": 50}));
        msgs.as_array().unwrap().iter().find(|m| m["sent_at"] == *at && m["is_me"] == true).cloned()
    }

    /// Held up with Verify; the demo's challenge comes with our own page,
    /// never Signal's; its link answers it, and the text goes under the
    /// same timestamp.
    #[test]
    fn verify_answers_the_check_and_the_text_goes() {
        let (h, g) = demo();
        assert_eq!(ok(h, json!({"method": "challenge"})), Value::Null, "nothing asked yet");
        ok(h, json!({"method": "demo_demand_challenge"}));
        let at = ok(h, json!({"method": "start_text", "group": g, "text": "hoo?"}));
        wait_for("held up", || row(h, &g, &at).is_some_and(|m| m["sending"]["verify"] == true));
        let m = row(h, &g, &at).unwrap();
        assert_eq!(m["sending"]["stage"], "failed");
        assert_eq!(m["sending"]["error"], "Signal wants to check you're human");

        let ch = ok(h, json!({"method": "challenge"}));
        assert!(ch.get("url").is_none(), "the demo never opens Signal's page: {ch}");
        let page = ch["html"].as_str().unwrap();
        assert!(!page.contains("signalcaptchas.org"));
        let link = page.split("href=\"").nth(1).and_then(|r| r.split('"').next()).unwrap();
        assert!(link.starts_with("signalcaptcha://"));

        let bad = ask(h, json!({"method": "answer_challenge", "token": ch["token"], "captcha": "not a link"}));
        assert!(bad.get("err").is_some(), "{bad}");
        let resent = ok(h, json!({"method": "answer_challenge", "token": ch["token"], "captcha": link}));
        assert_eq!(resent, 1);
        assert_eq!(ok(h, json!({"method": "challenge"})), Value::Null);
        wait_for("sent under the same timestamp", || row(h, &g, &at).is_some_and(|m| m.get("sending").is_none()));
        stop(h);
    }
}
