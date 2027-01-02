//! The words of a chat's own screens (`guild_core::chat_pages`) for the
//! phone, through `sg_pure` as pure.rs's are.
//!
//! ```text
//! chat_page {page}      → a page's words, by name ("gifs" → {send, load_more, …})
//! chat_line {line, …}   → one with a name or a number in it ("nth" …): core's
//!   `chat_pages::Line` has them, and what each takes. "replying" → [{text, bold}]
//! ```

use guild_core::chat_pages::{page, Line};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ChatPage {
        page: String,
    },
    ChatLine {
        #[serde(flatten)]
        line: Line,
    },
}

pub(crate) const METHODS: [&str; 2] = ["chat_page", "chat_line"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ChatPage { page: key } => json!(page(&key)),
        Req::ChatLine { line } => line.said(),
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
        assert_eq!(ask(json!({"method": "chat_page", "page": "gifs"}))["ok"]["load_more"], "Load more");
        assert_eq!(ask(json!({"method": "chat_page", "page": "nowhere"}))["ok"], Value::Null);
        assert_eq!(ask(json!({"method": "chat_line", "line": "nth", "at": 2, "of": 5}))["ok"], "2 of 5");
        assert_eq!(ask(json!({"method": "chat_line", "line": "replying", "name": "Ada"}))["ok"], json!([{"text": "Replying to ", "bold": false}, {"text": "Ada", "bold": true}]));
        assert!(ask(json!({"method": "chat_line", "line": "nth"}))["err"].as_str().unwrap().starts_with("bad request"));
    }
}
