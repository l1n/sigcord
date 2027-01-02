//! The words of a server's own screens (`guild_core::server_words`) for
//! the phone, through `sg_pure` as pure.rs's are.
//!
//! ```text
//! server_words {page}        → a page's words, by name ("invites" → {copy_link, let_in, …})
//! server_line {line, …}      → one with a name or a number in it ("let_in" …):
//!   core's `server_words::Line` has them, and what each takes
//! ```

use guild_core::server_words::{page, Line};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ServerWords {
        page: String,
    },
    ServerLine {
        #[serde(flatten)]
        line: Line,
    },
}

pub(crate) const METHODS: [&str; 2] = ["server_words", "server_line"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ServerWords { page: key } => json!(page(&key)),
        Req::ServerLine { line } => line.said(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        assert_eq!(ask(json!({"method": "server_words", "page": "discovery"}))["ok"]["ask_to_join"], "Ask to Join");
        assert_eq!(ask(json!({"method": "server_words", "page": "invites"}))["ok"]["link_heading"], "INVITE LINK");
        assert_eq!(ask(json!({"method": "server_words", "page": "nowhere"}))["ok"], Value::Null);
        assert_eq!(ask(json!({"method": "server_line", "line": "listed", "server": "Night Owls", "channel": "servers"}))["ok"], "Listed in Night Owls #servers");
        assert!(ask(json!({"method": "server_line", "line": "listed"}))["err"].as_str().unwrap().starts_with("bad request"));
    }
}
