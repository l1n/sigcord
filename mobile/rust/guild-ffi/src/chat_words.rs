//! A chat's words both apps draw (`guild_core::chat_words`, `gif_words`,
//! and search's), for the phone.
//!
//! ```text
//! chat_words                         → {add_reaction, reply, …, gifs: {save, remove, …}}
//! mention_header {query}             → "MEMBERS AND ROLES", "MATCHING @AD"
//! chat_welcome {kind, name, note_to_self?, locked?} → {title, body}
//! reaction_tip {users, burst_users, label, fallback?} → "Ada and Bo reacted with 🔥"
//!   (fallback: what official Signal shows, for a custom emoji)
//! people_list {of: {reactions: […]} | {poll} | {viewed}} → {title, tabs: [{label, reaction?, count,
//!   spoken, rows: [{person: {aci, name, me}, reaction?, burst}]}]}: who reacted, voted, played it
//! waiting_placeholder {view_once}    → "Add a caption"
//! open_waiting {name}                → "Open owl.png" (a waiting file's thumbnail, said aloud)
//! waiting_line {sizes, view_once, caption} → "2.1 MB · add a caption below, or just send"
//! search_placeholder {server?}       → "Search Night Owls", "Search Signal"
//! search_scope_note {server?}        → "Searches Night Owls."
//! gif_save_label {n, of}             → "Save to Favourites", "Save GIF 2 to Favourites"
//! gifs_none_yet_note {touch}         → how to fill an empty favourites tab
//! ```

use guild_core::{chat_words, gif_words, search};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ChatWords,
    MentionHeader {
        query: String,
    },
    ChatWelcome {
        kind: String,
        name: String,
        #[serde(default)]
        note_to_self: bool,
        #[serde(default)]
        locked: bool,
    },
    ReactionTip {
        #[serde(default)]
        users: Vec<String>,
        #[serde(default)]
        burst_users: Vec<String>,
        label: String,
        #[serde(default)]
        fallback: Option<String>,
    },
    PeopleList {
        of: guild_core::views::people::PeopleOf,
    },
    WaitingPlaceholder {
        view_once: bool,
    },
    OpenWaiting {
        name: String,
    },
    WaitingLine {
        sizes: Vec<u64>,
        view_once: bool,
        caption: bool,
    },
    SearchPlaceholder {
        #[serde(default)]
        server: Option<String>,
    },
    SearchScopeNote {
        #[serde(default)]
        server: Option<String>,
    },
    GifSaveLabel {
        n: usize,
        of: usize,
    },
    GifsNoneYetNote {
        touch: bool,
    },
}

pub(crate) const METHODS: [&str; 12] = [
    "chat_words",
    "mention_header",
    "chat_welcome",
    "reaction_tip",
    "people_list",
    "waiting_placeholder",
    "open_waiting",
    "waiting_line",
    "search_placeholder",
    "search_scope_note",
    "gif_save_label",
    "gifs_none_yet_note",
];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ChatWords => json!(chat_words::words()),
        Req::MentionHeader { query } => json!(chat_words::mention_header(&query)),
        Req::ChatWelcome { kind, name, note_to_self, locked } => json!(chat_words::welcome(&kind, &name, note_to_self, locked)),
        Req::ReactionTip { users, burst_users, label, fallback } => json!(chat_words::reaction_tip(&users, &burst_users, &label, fallback.as_deref())),
        Req::PeopleList { of } => json!(guild_core::views::people::list(&of)),
        Req::WaitingPlaceholder { view_once } => json!(chat_words::waiting_placeholder(view_once)),
        Req::OpenWaiting { name } => json!(chat_words::open_waiting(&name)),
        Req::WaitingLine { sizes, view_once, caption } => json!(chat_words::waiting_line(&sizes, view_once, caption)),
        Req::SearchPlaceholder { server } => json!(search::placeholder(server.as_deref())),
        Req::SearchScopeNote { server } => json!(search::scope_note(server.as_deref())),
        Req::GifSaveLabel { n, of } => json!(gif_words::save_label(n, of)),
        Req::GifsNoneYetNote { touch } => json!(gif_words::none_yet_note(touch)),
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
        assert_eq!(ask(json!({"method": "chat_words"}))["ok"]["delete_message"], "Delete Message");
        assert_eq!(ask(json!({"method": "chat_words"}))["ok"]["gifs"]["save"], "Save to Favourites");
        assert_eq!(ask(json!({"method": "mention_header", "query": "ad"}))["ok"], "MATCHING @AD");
        assert_eq!(ask(json!({"method": "chat_welcome", "kind": "voice", "name": "Lounge"}))["ok"]["title"], "Welcome to Lounge!");
        assert_eq!(ask(json!({"method": "reaction_tip", "users": ["Ada"], "label": "🔥"}))["ok"], "Ada reacted with 🔥");
        assert_eq!(ask(json!({"method": "search_placeholder"}))["ok"], "Search Signal");
        assert!(ask(json!({"method": "waiting_line", "sizes": [1]}))["err"].as_str().unwrap().starts_with("bad request"));
        // Every method here answers something (each has vectors, below).
        for m in super::METHODS {
            assert!(!ask(json!({"method": m}))["err"].as_str().is_some_and(|e| e.starts_with("no such")), "{m}");
        }
    }

    /// pure.rs's test runs every vector file through sg_pure, but checks
    /// only its own enum's methods have them: these must too.
    #[test]
    fn each_method_has_vectors() {
        let dir = format!("{}/../../../crates/guild-core/tests/vectors", std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let vectored: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|f| serde_json::from_str::<Value>(&std::fs::read_to_string(f.unwrap().path()).ok()?).ok())
            .filter_map(|v| v["pure"].as_str().map(str::to_string))
            .collect();
        for m in super::METHODS {
            assert!(vectored.iter().any(|v| v == m), "{m} has no vectors in crates/guild-core/tests/vectors/");
        }
    }
}
