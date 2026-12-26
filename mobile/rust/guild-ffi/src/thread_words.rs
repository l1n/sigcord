//! A thread's words (`guild_core::thread_words`) for the phone: Create and
//! Rename Thread's dialogs, its message count, and its threads-list line.
//!
//! ```text
//! thread_create_form {body}          → NameForm {title, note, hint, name (suggested), max, action}
//! thread_rename_form {name}          → NameForm
//! thread_name {typed}                → the name as it's saved, or null (it can't be)
//! thread_count {count}               → "No messages yet", "3 messages"
//! thread_line {count, at?, now, clock24, by} → "3 messages · Today at 2:05 PM · started by Ada"
//!   (at, now: {ms, offset}, as pure.rs's times)
//! thread_words                       → {threads, rename, archive, …} (the menus' words, empty list's)
//! thread_panel_line {count}          → "No replies yet. Start the conversation.", "3 messages"
//! thread_sections {archived: [bool]} → [{title, rows}] ("ACTIVE — 2": places in the list)
//! thread_gate {archived, sending?, must_agree, can_manage} → {text, action?: {id, label}}, or null
//!   (sending: whether a post of ours not yet made a thread has gone)
//! ```

use guild_core::thread_words as t;
use guild_core::when::Local;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ThreadCreateForm {
        #[serde(default)]
        body: String,
    },
    ThreadRenameForm {
        name: String,
    },
    ThreadName {
        typed: String,
    },
    ThreadCount {
        count: u32,
    },
    ThreadLine {
        count: u32,
        #[serde(default)]
        at: Option<Local>,
        now: Local,
        #[serde(default)]
        clock24: bool,
        by: String,
    },
    ThreadWords,
    ThreadPanelLine {
        count: u32,
    },
    ThreadSections {
        archived: Vec<bool>,
    },
    ThreadGate {
        #[serde(default)]
        archived: bool,
        #[serde(default)]
        sending: Option<bool>,
        #[serde(default)]
        must_agree: bool,
        #[serde(default)]
        can_manage: bool,
    },
}

pub(crate) const METHODS: [&str; 9] = ["thread_create_form", "thread_rename_form", "thread_name", "thread_count", "thread_line", "thread_words", "thread_panel_line", "thread_sections", "thread_gate"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ThreadCreateForm { body } => json!(t::create_form(&body)),
        Req::ThreadRenameForm { name } => json!(t::rename_form(&name)),
        Req::ThreadName { typed } => json!(t::name_of(&typed).ok()),
        Req::ThreadCount { count } => json!(t::count_label(count)),
        Req::ThreadLine { count, at, now, clock24, by } => json!(t::list_line(count, at, now, clock24, &by)),
        Req::ThreadWords => json!(t::words()),
        Req::ThreadPanelLine { count } => json!(t::panel_line(count)),
        Req::ThreadSections { archived } => json!(t::sections(&archived)),
        Req::ThreadGate { archived, sending, must_agree, can_manage } => json!(t::gate(archived, sending, must_agree, can_manage)),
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
        assert_eq!(ask(json!({"method": "thread_create_form", "body": "Picnic\nSaturday"}))["ok"]["name"], "Picnic Saturday");
        assert_eq!(ask(json!({"method": "thread_rename_form", "name": "Plans"}))["ok"]["action"], "Save");
        assert_eq!(ask(json!({"method": "thread_count", "count": 0}))["ok"], "No messages yet");
        let line = ask(json!({"method": "thread_line", "count": 2, "now": {"ms": 1_000_000, "offset": 0}, "by": "Ada"}));
        assert_eq!(line["ok"], "2 messages · started by Ada", "{line}");
        assert!(ask(json!({"method": "thread_count"}))["err"].as_str().unwrap().starts_with("bad request"));
        assert_eq!(ask(json!({"method": "thread_words"}))["ok"]["rename"], "Rename Thread");
        assert_eq!(ask(json!({"method": "thread_gate", "archived": true}))["ok"]["action"], Value::Null);
        assert_eq!(ask(json!({"method": "thread_gate"}))["ok"], Value::Null);
    }
}
