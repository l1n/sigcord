//! For the tests of a screen's words: in the made-up language, each is one
//! phrase in its brackets, so nothing among them is bare or glued.

use crate::lang;
use serde_json::Value;

/// How many there are in what `words` gives.
pub fn all_whole(words: impl FnOnce() -> Value) -> usize {
    fn look(v: &Value) -> usize {
        match v {
            Value::Object(o) => o.values().map(look).sum(),
            Value::Array(a) => a.iter().map(look).sum(),
            Value::String(s) => {
                assert!(s.starts_with('[') && s.ends_with(']') && s.matches('[').count() == 1, "{s}");
                1
            }
            _ => 0,
        }
    }
    lang::with(lang::MADE_UP, || look(&words()))
}
