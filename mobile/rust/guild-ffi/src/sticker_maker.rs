//! Making sticker packs (guild_core::sticker_maker; DESIGN.md, Making
//! sticker packs): the phone draws the drafts core keeps and sends back
//! changes; core makes every picture and runs Remove background's model,
//! so the phone's stickers are the desktop's to the byte. The model ships
//! as an asset the app copies to a file once (lib/sticker_maker.dart).
//!
//! ```text
//! maker_drafts → {heading, note, new_label, empty,
//!   drafts: [{id, heading, line, cover?, published, updated_ms}]}
//! maker_new → DraftView              (core's DraftView, as JSON)
//! maker_open {draft} → DraftView
//! maker_delete {draft} → null
//! maker_add {draft, paths: [path]} → {view: DraftView, failed: [{path, text}]}
//!   (each picked picture read once into the draft; a picture that can't
//!   be read is named with why, the rest still added)
//! maker_change {draft, change: {change: "title" | "author" | "emoji" |
//!   "toggle_emoji" | "frame" | "padding" | "outline" | "cutout" | "move" |
//!   "cover" | "remove", ...}} → DraftView
//! maker_cutout {draft, sticker, model} → DraftView
//!   (Remove background with the model file at `model`, loaded on first
//!   use; seconds of work, so the app calls it on an isolate of its own)
//! maker_cutout_ready {model} → bool   (loaded already: no wait to start)
//! maker_preview {draft, sticker, px?, edit?} → base64 PNG
//!   (the first frame at px (320), as kept or with `edit` instead)
//! maker_picture {draft, sticker} → base64 PNG   (the picture, cut out if it
//!   is, at most 1024 px: to choose a square of; the square is in shares)
//! maker_sticker {draft, sticker} → base64   (the file Signal will get)
//! maker_publish {draft} → DraftView   (uploaded, installed; `published` has the link)
//! maker_servers {draft} → [{id, name, has_it, label}]   (servers whose emoji we manage)
//! maker_add_to_server {draft, server} → null
//! ```

use crate::refusal::{bad_request, panicked};
use super::{refusal, Session, B64};
use base64::Engine as _;
use guild_core::sticker_maker::{Change, DraftList, StickerEdit};
use guild_core::ServerId;
use serde::Deserialize;
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum MakerReq {
    MakerDrafts,
    MakerNew,
    MakerOpen { draft: String },
    MakerDelete { draft: String },
    MakerAdd { draft: String, paths: Vec<String> },
    MakerChange { draft: String, change: Change },
    MakerCutout { draft: String, sticker: String, model: String },
    MakerCutoutReady { model: String },
    MakerPreview { draft: String, sticker: String, #[serde(default)] px: Option<u32>, #[serde(default)] edit: Option<StickerEdit> },
    MakerPicture { draft: String, sticker: String },
    MakerSticker { draft: String, sticker: String },
    MakerPublish { draft: String },
    MakerServers { draft: String },
    MakerAddToServer { draft: String, server: String },
}

/// A sticker maker request, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !head.get("method")?.as_str()?.starts_with("maker_") {
        return None;
    }
    let out = catch_unwind(AssertUnwindSafe(|| serde_json::from_value::<MakerReq>(head).map_err(bad_request).and_then(|r| handle(s, r))))
        .unwrap_or_else(|_| Err(panicked()));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => refusal::err_json(&e),
    })
}

fn handle(s: &Arc<Session>, r: MakerReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    let drafts = c.sticker_drafts();
    let view = |d: guild_core::sticker_maker::Draft| serde_json::to_value(d.view());
    Ok(match r {
        MakerReq::MakerDrafts => serde_json::to_value(DraftList::new(drafts.list()))?,
        MakerReq::MakerNew => serde_json::to_value(c.new_sticker_draft()?)?,
        MakerReq::MakerOpen { draft } => view(drafts.load(&draft)?)?,
        MakerReq::MakerDelete { draft } => {
            drafts.delete(&draft)?;
            Value::Null
        }
        MakerReq::MakerAdd { draft, paths } => {
            let mut failed = vec![];
            for p in paths {
                let added = super::my_profile::read_picture(&p).and_then(|b| Ok(drafts.add_picture(&draft, &b)?));
                if let Err(e) = added {
                    failed.push(json!({"path": p, "text": crate::refusal::words(&e)}));
                }
            }
            json!({"view": view(drafts.load(&draft)?)?, "failed": failed})
        }
        MakerReq::MakerChange { draft, change } => view(drafts.change(&draft, change)?)?,
        MakerReq::MakerCutout { draft, sticker, model } => {
            let model = std::path::PathBuf::from(model);
            // Not translated: the app's own mistake.
            anyhow::ensure!(guild_core::files::is_absolute(&model), "the model's path must be absolute");
            let t = std::time::Instant::now();
            let d = drafts.cut_out(&draft, &sticker, &model)?;
            tracing::info!(ms = t.elapsed().as_millis() as u64, "sticker cut-out");
            view(d)?
        }
        MakerReq::MakerCutoutReady { model } => json!(guild_core::sticker_maker::cutout::is_loaded(std::path::Path::new(&model))),
        MakerReq::MakerPreview { draft, sticker, px, edit } => json!(B64.encode(drafts.preview(&draft, &sticker, px.unwrap_or(320), edit)?)),
        MakerReq::MakerPicture { draft, sticker } => json!(B64.encode(drafts.picture(&draft, &sticker)?)),
        MakerReq::MakerSticker { draft, sticker } => json!(B64.encode(drafts.render(&draft, &sticker)?)),
        MakerReq::MakerPublish { draft } => serde_json::to_value(s.rt.block_on(c.publish_sticker_draft(&draft))?)?,
        MakerReq::MakerServers { draft } => serde_json::to_value(c.sticker_pack_servers(&draft)?)?,
        MakerReq::MakerAddToServer { draft, server } => {
            s.rt.block_on(c.add_sticker_draft_to_server(&draft, &ServerId(server)))?;
            Value::Null
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop, B64};
    use base64::Engine as _;
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    fn err(h: u64, req: Value) -> String {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        out["err"].as_str().unwrap_or_else(|| panic!("{req} should fail: {out}")).to_string()
    }

    /// The whole maker through the C door, on the demo: a draft, pictures
    /// from files, emoji, a cover, previews and the final files, refusals
    /// in words, then publishing to the demo's network, our stickers and
    /// the server's.
    #[test]
    fn a_pack_is_made_and_published_through_the_ffi() {
        let dir = std::env::temp_dir().join(format!("sg-ffi-maker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let h = start_session(&json!({"mode": "demo", "live": false, "data_dir": dir.join("app")}).to_string()).unwrap();
        let t = std::time::Instant::now();
        while t.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let owl = dir.join("owl.png");
        std::fs::write(&owl, guild_core::png::draw_emoji(300, 0x8E6E53, guild_core::png::Face::Eyes)).unwrap();
        let junk = dir.join("notes.txt");
        std::fs::write(&junk, b"not a picture").unwrap();

        let v = ok(h, json!({"method": "maker_new"}));
        let id = v["id"].as_str().unwrap().to_string();
        assert_eq!((v["heading"].as_str(), v["can_publish"].as_bool(), v["count"].as_str()), (Some("Untitled pack"), Some(false), Some("0 of 200 stickers")));
        let added = ok(h, json!({"method": "maker_add", "draft": id, "paths": [owl, owl, junk]}));
        assert_eq!(added["view"]["stickers"].as_array().unwrap().len(), 2);
        assert_eq!(added["failed"][0]["text"], "That picture isn't a JPEG, PNG, WebP or GIF.");
        let (a, b) = (added["view"]["stickers"][0]["id"].as_str().unwrap().to_string(), added["view"]["stickers"][1]["id"].as_str().unwrap().to_string());

        let change = |c: Value| ok(h, json!({"method": "maker_change", "draft": id, "change": c}));
        change(json!({"change": "title", "title": "Night Birds"}));
        change(json!({"change": "toggle_emoji", "sticker": a, "emoji": "🦉"}));
        let v = change(json!({"change": "outline", "sticker": a, "on": true}));
        assert_eq!(v["problems"], json!(["Sticker 2 needs an emoji."]));
        assert_eq!(err(h, json!({"method": "maker_change", "draft": id, "change": {"change": "toggle_emoji", "sticker": b, "emoji": "owl"}})), "“owl” isn't an emoji.");
        assert_eq!(err(h, json!({"method": "maker_change", "draft": id, "change": {"change": "cutout", "sticker": b, "on": true}})), "Remove the background first.");
        change(json!({"change": "toggle_emoji", "sticker": b, "emoji": "⭐"}));
        let v = change(json!({"change": "cover", "sticker": b}));
        assert!(v["can_publish"].as_bool().unwrap() && v["stickers"][1]["cover"] == true);

        // Remove background: the model's file must be there (core's own
        // and the desktop's tests run the shipped model).
        let missing = dir.join("no-model.onnx");
        assert_eq!(ok(h, json!({"method": "maker_cutout_ready", "model": missing})), json!(false));
        assert!(err(h, json!({"method": "maker_cutout", "draft": id, "sticker": b, "model": missing})).starts_with("The background remover couldn't start"));
        assert!(err(h, json!({"method": "maker_cutout", "draft": id, "sticker": b, "model": "relative.onnx"})).contains("absolute"));
        // The picture a square is chosen from: the picture itself.
        let pic = guild_core::sticker_maker::art::first_frame(&B64.decode(ok(h, json!({"method": "maker_picture", "draft": id, "sticker": b})).as_str().unwrap()).unwrap()).unwrap();
        assert_eq!((pic.width(), pic.height()), (300, 300));

        let png = |r: Value| guild_core::sticker_maker::art::first_frame(&B64.decode(r.as_str().unwrap()).unwrap()).unwrap();
        let p = png(ok(h, json!({"method": "maker_preview", "draft": id, "sticker": a, "px": 160})));
        assert_eq!((p.width(), p.height()), (160, 160));
        let p = png(ok(h, json!({"method": "maker_preview", "draft": id, "sticker": a, "edit": {"frame": {"kind": "square", "crop": {"x": 0, "y": 0, "size": 0.5}}, "padding": 0.2}})));
        assert_eq!(p.width(), 320, "a preview of a choice not yet made");
        let file = B64.decode(ok(h, json!({"method": "maker_sticker", "draft": id, "sticker": a})).as_str().unwrap()).unwrap();
        let info = guild_core::sticker_maker::art::check_sticker(&file).unwrap();
        assert_eq!((info.width, info.format), (512, guild_core::emoji::ImageFormat::Webp));

        // Published on the demo's network, into our stickers and a server.
        let v = ok(h, json!({"method": "maker_publish", "draft": id}));
        let link = v["published"]["link"].as_str().unwrap().to_string();
        assert!(link.starts_with("https://signal.art/addstickers/#pack_id=") && v["locked"] == true, "{v}");
        let pack_id = v["published"]["pack"]["pack_id"].clone();
        let mine = ok(h, json!({"method": "installed_sticker_packs"}));
        assert!(mine.as_array().unwrap().iter().any(|p| p["pack"]["pack_id"] == pack_id), "{mine}");
        let info = ok(h, json!({"method": "sticker_pack", "pack_id": pack_id, "pack_key": v["published"]["pack"]["pack_key"]}));
        assert_eq!((info["title"].as_str(), info["cover"].as_u64()), (Some("Night Birds"), Some(1)));
        let servers = ok(h, json!({"method": "maker_servers", "draft": id}));
        let server = servers[0]["id"].as_str().expect("the demo's server, which we own").to_string();
        assert_eq!((servers[0]["has_it"].as_bool(), servers[0]["label"].as_str()), (Some(false), Some("Add to Night Owls")));
        ok(h, json!({"method": "maker_add_to_server", "draft": id, "server": server}));
        assert_eq!(ok(h, json!({"method": "maker_servers", "draft": id}))[0]["has_it"], true);
        assert_eq!(err(h, json!({"method": "maker_change", "draft": id, "change": {"change": "title", "title": "x"}})), "This pack is published: Signal's packs can't change.");

        // Listed (kept beside the data; the demo's world is made anew each run).
        let list = ok(h, json!({"method": "maker_drafts"}));
        assert_eq!((list["drafts"][0]["heading"].as_str(), list["drafts"][0]["line"].as_str()), (Some("Night Birds"), Some("2 stickers · published")));
        assert_eq!(list["model_file"], guild_core::sticker_maker::MODEL_FILE);
        assert_eq!(ok(h, json!({"method": "maker_open", "draft": id}))["published"]["link"], json!(link));
        ok(h, json!({"method": "maker_delete", "draft": id}));
        assert_eq!(ok(h, json!({"method": "maker_drafts"}))["drafts"], json!([]));
        assert_eq!(err(h, json!({"method": "maker_open", "draft": "../etc"})), "That pack draft is gone.");
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
