//! New Message's username search, for the phone: whom it found, or what
//! to say about it, in core's words (`Client::find_person`), as the
//! computer's dialog says it.
//!
//! ```text
//! find_person {query} → {aci, notice} (aci: whom it found, or null;
//!   notice: why not, or null)
//! ```

use crate::refusal::bad_request;
use super::Session;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    FindPerson { query: String },
}

/// A find_person request, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    if !request.contains("find_person") {
        return None;
    }
    let head: Value = serde_json::from_str(request).ok()?;
    if head.get("method")?.as_str()? != "find_person" {
        return None;
    }
    let out = serde_json::from_value::<Req>(head).map_err(bad_request).and_then(|Req::FindPerson { query }| {
        let c = s.client()?;
        Ok(serde_json::to_value(s.rt.block_on(c.find_person(&query)))?)
    });
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => crate::refusal::err_json(&e),
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, start_session, stop};
    use serde_json::{json, Value};

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    #[test]
    fn whom_it_found_or_why_not() {
        let h = start_session(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let found = ok(h, json!({"method": "find_person", "query": "@Linus.42"}));
        assert!(found["aci"].is_string() && found["notice"].is_null(), "{found}");
        let none = ok(h, json!({"method": "find_person", "query": "nobody.11"}));
        assert_eq!(none, json!({"aci": null, "notice": "No one on Signal has the username nobody.11."}));
        let bad = ok(h, json!({"method": "find_person", "query": "linus"}));
        assert!(bad["notice"].as_str().unwrap().contains("like name.42"), "{bad}");
        stop(h);
    }
}
