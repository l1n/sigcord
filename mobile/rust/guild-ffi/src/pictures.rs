//! How much of the pictures a phone keeps (`guild_core::pictures`):
//! `picture_budget` → bytes of decoded pictures that aren't on the screen.

use guild_core::pictures;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    PictureBudget,
}

pub(crate) const METHODS: [&str; 1] = ["picture_budget"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::PictureBudget => json!(pictures::KEPT_ON_A_PHONE),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn through_the_pure_door() {
        assert_eq!(crate::pure::pure(r#"{"method":"picture_budget"}"#), r#"{"ok":50331648}"#);
    }
}
