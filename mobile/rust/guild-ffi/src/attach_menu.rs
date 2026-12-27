//! The attach menu (`guild_core::attach_menu`) for the phone.
//!
//! ```text
//! attach_menu {thread, now, photos} → Menu {tip, title, rows: [{id, label, note, off}]}
//! no_reply {what, who}              → what's said of a poll ("poll") or view-once media
//!   ("view_once") sent while replying to `who`
//! ```

use guild_core::attach_menu::{self, Alone};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    AttachMenu { thread: bool, now: bool, photos: bool },
    NoReply { what: Alone, who: String },
}

pub(crate) const METHODS: [&str; 2] = ["attach_menu", "no_reply"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::AttachMenu { thread, now, photos } => json!(attach_menu::menu(thread, now, photos)),
        Req::NoReply { what, who } => json!(attach_menu::no_reply(what, &who)),
    })
}
