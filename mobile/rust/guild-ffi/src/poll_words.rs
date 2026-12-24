//! Create Poll's words and lengths (`guild_core::poll_words`) for the
//! phone's form. The card's words come on the poll's view.
//!
//! ```text
//! poll_form {answers, kind?, name?} → PollForm {title, note, question_hint, answer_hint,
//!   add (null: no room for another), count, multiple, send, question_max, option_max,
//!   min_options, max_options}
//! ```

use guild_core::poll_words;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    PollForm {
        answers: usize,
        #[serde(default)]
        kind: String,
        #[serde(default)]
        name: String,
    },
}

pub(crate) const METHODS: [&str; 1] = ["poll_form"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::PollForm { answers, kind, name } => json!(poll_words::form(answers, &kind, &name)),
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
        let f = ask(json!({"method": "poll_form", "answers": 2, "kind": "text", "name": "general"}));
        assert_eq!(f["ok"]["title"], "Create a Poll in #general", "{f}");
        assert_eq!(f["ok"]["question_max"], 100);
        assert_eq!(ask(json!({"method": "poll_form", "answers": 10}))["ok"]["add"], Value::Null);
        assert!(ask(json!({"method": "poll_form", "answers": "two"}))["err"].as_str().unwrap().starts_with("bad request"));
        assert!(super::route(r#"{"method":"size_text","bytes":1}"#).is_none());
        assert!(super::route(r#"{"method":"servers","note":"poll_form"}"#).is_none());
    }
}
