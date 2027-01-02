//! Chat colours and wallpapers for the phone (docs/design/chat-colours.md):
//! what a chat looks like, the page where that's chosen, and the photos.
//! `{"type":"chat_style"}` says any of it changed: ask for the open chat's
//! look again.
//!
//! `place` is "" (all chats), "server:<id>" or "chat:<base64>"; `theme` the
//! theme's colours (guild_core::chat_style::ink::Theme); every colour is
//! 0xRRGGBB, a scrim and the skin's 0xAARRGGBB.
//!
//! ```text
//! chat_look {group, theme} → Look (guild_core::chat_style::ink)
//! chat_style_page {place, theme} → Page (guild_core::chat_style::page)
//! set_chat_color {place, color} → null
//! set_wallpaper {place, paper} → null (a preset or none)
//! set_wallpaper_photo {place, path, width, height} → null
//!   (our own copy of it, for a screen of so many pixels)
//! set_wallpaper_switch {place, which: "blur" | "dim", on} → null
//! reset_chat_style {place, what} → null
//! wallpaper {id, blur, depth?} → the photo, or its blurred copy, as deep as
//!   the look's paper says, base64; or null
//! color_draft {id?} → Draft (guild_core::chat_style::custom)
//! save_color_ask {draft} → Confirm, or null: nothing to ask
//! save_color {place, draft} → null
//! duplicate_color {id} → null
//! delete_color_ask {id} → Confirm, or null: no chat has it
//! delete_color {id} → null
//! ```
//!
//! and through `sg_pure`:
//!
//! ```text
//! chat_style_words          → Words (guild_core::chat_style::page)
//! color_editor {draft}      → Editor (guild_core::chat_style::custom)
//! readable_ink {ink, ground} → ink, as it's readable there (a role's
//!                             colour on a wallpaper)
//! mark_ink {ink, ground | theme} → ink, as a service's mark stands out in it
//!                             on a wallpaper, or the theme's own pane
//! ```

use crate::Session;
use base64::Engine as _;
use guild_core::chat_style::custom::{editor, Draft};
use guild_core::chat_style::deep::Depth;
use guild_core::chat_style::ink::{mark_ink, plain_ground, readable, Ground, Theme};
use guild_core::chat_style::page::{self, SwitchId};
use guild_core::chat_style::{Color, Paper, Place, Reset};
use guild_core::client::group_id;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum StyleReq {
    ChatLook { group: String, theme: Theme },
    ChatStylePage { place: Place, theme: Theme },
    SetChatColor { place: Place, color: Color },
    SetWallpaper { place: Place, paper: Paper },
    SetWallpaperPhoto { place: Place, path: String, width: u32, height: u32 },
    SetWallpaperSwitch { place: Place, which: SwitchId, on: bool },
    ResetChatStyle { place: Place, what: Reset },
    Wallpaper {
        id: String,
        blur: bool,
        #[serde(default)]
        depth: Option<Depth>,
    },
    ColorDraft {
        #[serde(default)]
        id: Option<String>,
    },
    SaveColorAsk { draft: Draft },
    SaveColor { place: Place, draft: Draft },
    DuplicateColor { id: String },
    DeleteColorAsk { id: String },
    DeleteColor { id: String },
}

const SESSION: [&str; 14] = [
    "chat_look",
    "chat_style_page",
    "set_chat_color",
    "set_wallpaper",
    "set_wallpaper_photo",
    "set_wallpaper_switch",
    "reset_chat_style",
    "wallpaper",
    "color_draft",
    "save_color_ask",
    "save_color",
    "duplicate_color",
    "delete_color_ask",
    "delete_color",
];

/// One of these requests, answered; None for every other method.
pub(crate) fn session_route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !SESSION.contains(&head.get("method")?.as_str()?) {
        return None;
    }
    Some(match serde_json::from_value(head).map_err(anyhow::Error::from).and_then(|r| handle(s, r)) {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => crate::refusal::err_json(&e),
    })
}

fn handle(s: &Arc<Session>, req: StyleReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match req {
        StyleReq::ChatLook { group, theme } => json!(c.chat_look(&group_id(&group)?, &theme)),
        StyleReq::ChatStylePage { place, theme } => json!(c.chat_style_page(&place, &theme)),
        StyleReq::SetChatColor { place, color } => json!(c.set_chat_color(&place, color)),
        StyleReq::SetWallpaper { place, paper } => json!(c.set_wallpaper(&place, paper)),
        StyleReq::SetWallpaperPhoto { place, path, width, height } => json!(s.rt.block_on(c.set_wallpaper_file(&place, std::path::Path::new(&path), (width, height)))?),
        StyleReq::SetWallpaperSwitch { place, which, on } => json!(c.set_wallpaper_switch(&place, which, on)),
        StyleReq::ResetChatStyle { place, what } => json!(c.reset_chat_style(&place, what)),
        StyleReq::Wallpaper { id, blur, depth } => json!(c.wallpaper(&id, blur, depth).map(|b| base64::engine::general_purpose::STANDARD.encode(b))),
        StyleReq::ColorDraft { id } => json!(c.color_draft(id.as_deref())),
        StyleReq::SaveColorAsk { draft } => json!(c.save_color_ask(&draft)),
        StyleReq::SaveColor { place, draft } => json!(c.save_color(&place, &draft)),
        StyleReq::DuplicateColor { id } => json!(c.duplicate_color(&id)),
        StyleReq::DeleteColorAsk { id } => json!(c.delete_color_ask(&id)),
        StyleReq::DeleteColor { id } => json!(c.delete_color(&id)),
    })
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ChatStyleWords,
    ColorEditor { draft: Draft },
    ReadableInk { ink: u32, ground: Ground },
    MarkInk {
        ink: u32,
        #[serde(flatten)]
        on: On,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum On {
    Ground(Ground),
    Theme(Theme),
}

pub(crate) const METHODS: [&str; 4] = ["chat_style_words", "color_editor", "readable_ink", "mark_ink"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ChatStyleWords => json!(page::words()),
        Req::ColorEditor { draft } => json!(editor(&draft)),
        Req::ReadableInk { ink, ground } => json!(readable(ink, ground)),
        Req::MarkInk { ink, on: On::Ground(g) } => json!(mark_ink(ink, g)),
        Req::MarkInk { ink, on: On::Theme(t) } => json!(mark_ink(ink, plain_ground(&t))),
    })
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use serde_json::{json, Value};

    /// A small PNG, nearly white.
    const PALE: &str = "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEUlEQVR4nGP48OEXVsQwtCQATHG2gZm3cQQAAAAASUVORK5CYII=";

    /// Discord's Dark, as theme.dart has it.
    fn theme() -> Value {
        json!({"dark": true, "high": false, "chat": 0x1a1a1e, "hover": 0x29292d, "mention_bar": 0xf0b232, "accent": 0x5865f2, "text": 0xefeff1, "text_strong": 0xfbfbfb, "muted": 0x96979e,
            "faint": 0x81828a, "link": 0x4d96ee, "mention_text": 0xc9cdfb, "danger_text": 0xf87e7a, "green": 0x23a55a, "warning": 0xf0b232, "unread": 0xfbfbfb, "border": 0x29292d, "spoiler": 0x666770})
    }

    /// The whole of it from the phone, on the demo.
    #[test]
    fn from_the_phone() {
        let dir = std::env::temp_dir().join(format!("sg-ffi-style-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let h = crate::start(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let ask = |req: Value| -> Value { serde_json::from_str(&crate::call(h, &req.to_string())).unwrap() };
        let ok = |req: Value| {
            let out = ask(req.clone());
            assert!(out.get("err").is_none(), "{req} -> {out}");
            out["ok"].clone()
        };
        let sid = ok(json!({"method": "servers"}))[1]["id"].as_str().unwrap().to_string();
        let tree = ok(json!({"method": "channels", "server": sid}));
        let g = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap()).find(|c| c["kind"] == "text").expect("a channel")["group"].as_str().unwrap().to_string();
        let look = || ok(json!({"method": "chat_look", "group": g, "theme": theme()}));
        assert_eq!(look(), json!({"paper": null, "inks": null, "ground": null, "mine": null, "skin": null}));

        ok(json!({"method": "set_wallpaper", "place": format!("server:{sid}"), "paper": {"kind": "preset", "id": "navy"}}));
        let l = look();
        assert_eq!((&l["paper"]["kind"], &l["skin"]["card"]), (&json!("colors"), &Value::Null));
        assert!(l["mine"]["send"]["to"].is_u64() && l["skin"]["over"]["chip"].is_u64(), "{l}");
        let here = format!("chat:{g}");
        ok(json!({"method": "set_chat_color", "place": here, "color": {"kind": "preset", "id": "teal"}}));
        assert_ne!(look()["mine"]["send"], l["mine"]["send"]);

        // A photo from the phone's picker.
        let png = dir.join("picked.png");
        std::fs::write(&png, base64::engine::general_purpose::STANDARD.decode(PALE).unwrap()).unwrap();
        ok(json!({"method": "set_wallpaper_photo", "place": here, "path": png, "width": 1080, "height": 2400}));
        ok(json!({"method": "set_wallpaper_switch", "place": here, "which": "blur", "on": true}));
        let l = look();
        assert_eq!((&l["paper"]["kind"], &l["paper"]["blur"]), (&json!("photo"), &json!(true)));
        // As its own chat asks for it, and as it was chosen.
        let photo = |depth: &Value| ok(json!({"method": "wallpaper", "id": l["paper"]["id"], "blur": true, "depth": depth}));
        let (deep, pale) = (photo(&l["paper"]["depth"]), photo(&Value::Null));
        assert!(l["paper"]["depth"].is_object() && deep != pale, "a white one in a dark theme: {l}");
        for jpeg in [&deep, &pale] {
            assert!(base64::engine::general_purpose::STANDARD.decode(jpeg.as_str().unwrap()).unwrap().starts_with(&[0xff, 0xd8]));
        }
        ok(json!({"method": "set_wallpaper_switch", "place": here, "which": "dim", "on": false}));
        assert!(look()["skin"]["card"].is_u64(), "on cards");
        assert_eq!(ok(json!({"method": "wallpaper", "id": "none", "blur": false})), Value::Null);
        std::fs::write(&png, b"not one").unwrap();
        assert!(ask(json!({"method": "set_wallpaper_photo", "place": here, "path": png, "width": 1, "height": 1}))["err"].as_str().unwrap().contains("JPEG"));

        let page = ok(json!({"method": "chat_style_page", "place": here, "theme": theme()}));
        assert_eq!((&page["place"], &page["color"]["value"], &page["wallpaper"]["value"]), (&json!(here), &json!("Teal"), &json!("Photo")));
        ok(json!({"method": "reset_chat_style", "place": here, "what": "wallpaper"}));
        assert_eq!(look()["paper"]["kind"], "colors", "the server's again");

        let mut draft = ok(json!({"method": "color_draft"}));
        draft["gradient"] = json!(true);
        assert_eq!(ok(json!({"method": "save_color_ask", "draft": draft})), Value::Null);
        ok(json!({"method": "save_color", "place": "", "draft": draft}));
        let mine = |p: &Value| p["colors"].as_array().unwrap().iter().filter(|c| c["pick"]["kind"] == "custom").map(|c| c["pick"]["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let page = || ok(json!({"method": "chat_style_page", "place": "", "theme": theme()}));
        let ids = mine(&page());
        assert_eq!(ids.len(), 1);
        assert_eq!(ok(json!({"method": "color_draft", "id": ids[0]}))["gradient"], true);
        ok(json!({"method": "duplicate_color", "id": ids[0]}));
        assert_eq!(ok(json!({"method": "delete_color_ask", "id": ids[0]}))["danger"], true);
        ok(json!({"method": "delete_color", "id": ids[0]}));
        assert_eq!(mine(&page()).len(), 1);
        assert_eq!(page()["color"]["value"], "Auto");
        crate::sg_stop(h);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn through_the_pure_door() {
        let ask = |req: Value| -> Value { serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap() };
        assert_eq!(ask(json!({"method": "chat_style_words"}))["ok"]["title"], "Chat color & wallpaper");
        assert_eq!(ask(json!({"method": "readable_ink", "ink": 0xffffff, "ground": {"worst": 0x303030, "dark": true, "high": false}}))["ok"], 0xffffff);
        let dir = format!("{}/../../../crates/guild-core/tests/vectors", std::env::var("CARGO_MANIFEST_DIR").unwrap());
        for m in super::METHODS {
            assert!(std::path::Path::new(&dir).join(format!("{m}.json")).exists(), "{m} has no vectors");
        }
    }
}
