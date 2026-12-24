//! Search's options and filters (`guild_core::search`), for the phone's
//! help and chips, as the computer's popup lists them.
//!
//! ```text
//! search_options                     → {options: [{key, example}], filters: ["from:", "has:file", …]}
//! ```

use guild_core::search;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    SearchOptions,
}

pub(crate) const METHODS: [&str; 1] = ["search_options"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::SearchOptions => json!({"options": search::options(), "filters": search::FILTERS}),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    #[test]
    fn through_the_pure_door() {
        let o: Value = serde_json::from_str(&crate::pure::pure(&json!({"method": "search_options"}).to_string())).unwrap();
        assert_eq!(o["ok"]["options"][0], json!({"key": "from:", "example": "name"}), "{o}");
        assert_eq!(o["ok"]["filters"][2], "has:file");
    }
}
