//! The story composer's choices and words (`guild_core::story_compose`)
//! for the phone.
//!
//! ```text
//! story_compose_words           → {styles: [{style, label}], colors, text_bgs: [{mode, label}],
//!                                  max_text, text_hint, caption_hint, too_long, video_note}
//! story_video {ms}              → {length: "0:12", too_long}
//! story_text_count {chars}      → "650 / 700", or null before it nears the end
//! story_file_label {video, ms?}  → what the composer calls the picked file: "Video · 0:04", "Video", "Photo"
//! ```

use guild_core::story_compose as s;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    StoryComposeWords,
    StoryVideo { ms: u64 },
    StoryTextCount { chars: usize },
    StoryFileLabel { video: bool, #[serde(default)] ms: Option<u64> },
}

pub(crate) const METHODS: [&str; 4] = ["story_compose_words", "story_video", "story_text_count", "story_file_label"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::StoryComposeWords => json!(s::words()),
        Req::StoryVideo { ms } => json!({"length": s::video_length(ms), "too_long": s::too_long(ms)}),
        Req::StoryTextCount { chars } => json!(s::text_count(chars)),
        Req::StoryFileLabel { video, ms } => json!(s::file_label(video, ms)),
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
        assert_eq!(ask(json!({"method": "story_compose_words"}))["ok"]["styles"][1]["style"], "bold");
        assert_eq!(ask(json!({"method": "story_video", "ms": 45_000}))["ok"], json!({"length": "0:45", "too_long": true}));
        assert_eq!(ask(json!({"method": "story_text_count", "chars": 3}))["ok"], Value::Null);
        assert_eq!(ask(json!({"method": "story_file_label", "video": true, "ms": 4000}))["ok"], "Video · 0:04");
        assert_eq!(ask(json!({"method": "story_file_label", "video": true, "ms": null}))["ok"], "Video");
    }
}
