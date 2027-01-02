//! A pure door of its own for one area's helpers (poll_words.rs,
//! thread_words.rs, …), answered through `sg_pure` as pure.rs's are, so an
//! area's methods stay in its own file instead of pure.rs's long enum.
//! Each area gives its methods' names, its request enum and its answers.

use crate::refusal::bad_request;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

/// `request` answered by `answer` if its method is one of `methods`; None
/// for every other method (pure.rs's, or sg_call's). One of ours with the
/// wrong parameters is refused, in words.
pub(crate) fn route<R: DeserializeOwned>(request: &str, methods: &[&str], answer: impl FnOnce(R) -> Value) -> Option<String> {
    // Most pure calls aren't ours: don't read them twice.
    if !methods.iter().any(|m| request.contains(m)) {
        return None;
    }
    let head: Value = serde_json::from_str(request).ok()?;
    let m = head.get("method")?.as_str()?;
    if !methods.contains(&m) {
        return None;
    }
    let out = match serde_json::from_value::<R>(head) {
        Ok(r) => json!({"ok": answer(r)}),
        Err(e) => json!({"err": bad_request(e).to_string()}),
    };
    Some(out.to_string())
}
