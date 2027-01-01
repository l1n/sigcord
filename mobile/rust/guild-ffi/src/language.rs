//! The phones' language, and what Settings and Appearance say in it
//! (`guild_core::lang`, `guild_core::settings_words`), through `sg_pure` as
//! pure.rs's are. Each process on a phone starts its own: Dart's and the
//! service's are one on Android; iOS's extensions are others.
//!
//! ```text
//! language_start {dir?, system}      → "de" (before any words, and again as the system's
//!   languages change; dir: where the choice is kept, if it's known by now; system: its
//!   languages, the favourite first)
//! language_choose {dir, choice?, system} → "de" (Settings' choice; without one, the system's)
//! language {dir?}                    → {code, rtl, choice, choices: [{code, name}]}
//! settings_words                     → {title, appearance, about_themes, themes: [[key, label]],
//!                                       rows: {profile: {title, note}, …}, off, …}
//! theme_line {theme}                 → "Theme: Nested"
//! ```

use guild_core::{lang, settings_words};
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    LanguageStart {
        #[serde(default)]
        dir: Option<PathBuf>,
        system: Vec<String>,
    },
    LanguageChoose {
        dir: PathBuf,
        #[serde(default)]
        choice: Option<String>,
        system: Vec<String>,
    },
    Language {
        #[serde(default)]
        dir: Option<PathBuf>,
    },
    SettingsWords,
    ThemeLine {
        theme: String,
    },
}

pub(crate) const METHODS: [&str; 5] = ["language_start", "language_choose", "language", "settings_words", "theme_line"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::LanguageStart { dir, system } => json!(lang::start(dir.as_deref(), &system)),
        Req::LanguageChoose { dir, choice, system } => match lang::choose(&dir, choice.as_deref(), &system) {
            Ok(code) => json!(code),
            Err(e) => {
                tracing::warn!("couldn't keep the language: {e}");
                json!(lang::code())
            }
        },
        Req::Language { dir } => json!({
            "code": lang::code(),
            "rtl": lang::rtl(),
            "choice": dir.as_deref().and_then(lang::choice),
            "choices": lang::choices(),
        }),
        Req::SettingsWords => json!(settings_words::words()),
        Req::ThemeLine { theme } => json!(settings_words::theme_line(&theme)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    /// Starting another language is the whole process's, and other tests
    /// are running in it: English here, and another for this thread.
    #[test]
    fn through_the_pure_door() {
        assert_eq!(ask(json!({"method": "language_start", "system": ["en-GB", "xx"]}))["ok"], "en");
        let l = ask(json!({"method": "language"}))["ok"].clone();
        assert_eq!((&l["code"], &l["rtl"], &l["choice"], &l["choices"][0]["name"]), (&json!("en"), &json!(false), &Value::Null, &json!("English")));
        assert_eq!(ask(json!({"method": "theme_line", "theme": "nested"}))["ok"], "Theme: Nested");
        assert_eq!(ask(json!({"method": "settings_words"}))["ok"]["rows"]["gifs"]["title"], "GIF search");
        assert!(ask(json!({"method": "language_start"}))["err"].as_str().unwrap().starts_with("bad request"));
    }

    /// Every answer with words in it, made up, in a debug build: this one's
    /// core has the made-up language.
    #[test]
    fn made_up() {
        if !lang::choices().iter().any(|c| c.code == lang::MADE_UP) {
            return;
        }
        lang::with(lang::MADE_UP, || {
            assert_eq!(ask(json!({"method": "language"}))["ok"]["code"], lang::MADE_UP);
            for (method, more) in [("theme_line", json!({"theme": "dark"})), ("size_text", json!({"bytes": 2100})), ("countdown", json!({"secs": 300}))] {
                let mut req = more;
                req["method"] = json!(method);
                let out = ask(req);
                assert!(out["ok"].as_str().unwrap().starts_with('['), "{method}: {out}");
            }
        });
    }
}
