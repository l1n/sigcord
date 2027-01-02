//! Data and storage for the phone (docs/design/storage-and-downloads.md):
//! which files come by themselves, the room everything takes, deleting
//! files here, the chat limits and how big photos go.
//! `{"type":"downloads"}` says that what may come by itself, or what's
//! here, changed: ask `file_comes` again. `{"type":"file","id"}` says the
//! same of `file_again` and one file that Signal has deleted: it's found
//! gone, asked for, or here at last.
//!
//! ```text
//! set_connection {on: "wifi" | "mobile" | "roaming"} → null
//!   (what the phone's on, before the first file's asked about and whenever
//!   it changes)
//! file_comes {attachment, group?} → bool (it may be fetched now with nobody
//!   asking, or it's here; otherwise it waits for a tap, which fetches it by
//!   `attachment` or `play_file` as ever)
//! fetch_ahead {attachment, group?} → null (a file shown by its name alone:
//!   fetched if file_comes says so)
//! data_settings → Page (guild_core::data_settings)
//! set_auto_download {connection, kind, on} → null
//! set_data_switch {which, on} → null (one of the page's `switches`)
//! file_again {id} → AgainView (guild_core::files_again): what the box of a
//!   file that Signal has deleted says, and its button; null for any other
//! ask_for_file {id} → null (that button)
//! set_photo_quality {quality} → null
//! chat_limits_ask {limits} → Confirm, or null: it deletes nothing more
//! set_chat_limits {limits} → null
//! storage_use → Use (guild_core::storage_use)
//! storage_files {which, from?} → FilePage: some of what storage_use found
//! delete_files_ask {which} → Confirm, or null: there are none
//! delete_files {which} → [the ids of the files that went]
//! ```
//!
//! and through `sg_pure`:
//!
//! ```text
//! data_words                       → {title, storage: {title, kinds, chats, …}}
//! download_label {size}            → "Download · 2.5 MB"
//! quality_choice {files, picked}   → Pick, or null: no photo among them (files: as stage_files')
//! ```

use crate::{Config, Session};
use guild_core::auto_download::{self, Connection, Kind};
use guild_core::client::data_settings::Elsewhere;
use guild_core::client::group_id;
use guild_core::data_settings::{self, Device, Switch};
use guild_core::keep_messages::Limits;
use guild_core::photo_quality::Quality;
use guild_core::storage_use::Which;
use guild_core::Attachment;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

const DEVICE: Device = if cfg!(target_os = "ios") { Device::Iphone } else { Device::Android };

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum DataReq {
    SetConnection { on: Connection },
    FileComes {
        attachment: Attachment,
        #[serde(default)]
        group: Option<String>,
    },
    FetchAhead {
        attachment: Attachment,
        #[serde(default)]
        group: Option<String>,
    },
    DataSettings,
    SetAutoDownload { connection: Connection, kind: Kind, on: bool },
    SetDataSwitch { which: Switch, on: bool },
    FileAgain { id: String },
    AskForFile { id: String },
    /// The demo's: files that Signal has deleted, in a chat (guild_core::
    /// demo::deleted). `quick`: nobody has them after a moment.
    DemoDeletedFiles {
        group: String,
        #[serde(default)]
        quick: bool,
    },
    SetPhotoQuality { quality: Quality },
    ChatLimitsAsk { limits: Limits },
    SetChatLimits { limits: Limits },
    StorageUse,
    StorageFiles {
        which: Which,
        #[serde(default)]
        from: usize,
    },
    DeleteFilesAsk { which: Which },
    DeleteFiles { which: Which },
}

const SESSION: [&str; 16] = [
    "set_connection",
    "file_comes",
    "fetch_ahead",
    "data_settings",
    "set_auto_download",
    "set_data_switch",
    "file_again",
    "ask_for_file",
    "demo_deleted_files",
    "set_photo_quality",
    "chat_limits_ask",
    "set_chat_limits",
    "storage_use",
    "storage_files",
    "delete_files_ask",
    "delete_files",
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

fn handle(s: &Arc<Session>, req: DataReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    let chat = |g: Option<String>| g.as_deref().map(group_id).transpose();
    Ok(match req {
        DataReq::SetConnection { on } => json!(c.set_connection(on)),
        DataReq::FileComes { attachment, group } => json!(c.comes_by_itself(&attachment, chat(group)?.as_ref())),
        DataReq::FetchAhead { attachment, group } => json!(s.rt.block_on(c.fetch_ahead(&attachment, chat(group)?.as_ref()))?),
        DataReq::DataSettings => json!(c.data_page(DEVICE)),
        DataReq::SetAutoDownload { connection, kind, on } => json!(c.set_auto_download(connection, kind, on)),
        DataReq::SetDataSwitch { which, on } => json!(c.set_data_switch(which, on)),
        DataReq::FileAgain { id } => json!(c.file_again(&id)),
        DataReq::AskForFile { id } => json!(c.ask_for_file(&id)),
        DataReq::DemoDeletedFiles { group, quick } => {
            let demo = s.demo.lock().unwrap();
            // Not translated: the demo.
            let d = demo.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
            let nobody = if quick { 1_500 } else { 600_000 };
            c.set_file_limits(guild_core::files_again::Limits { gather: 100, between: 100, nobody, phone: nobody, phone_first: 50, ..Default::default() });
            json!(guild_core::demo::deleted::post(&d.network, &d.bots[0].me(), &group_id(&group)?))
        }
        DataReq::SetPhotoQuality { quality } => json!(c.set_photo_quality(quality)),
        DataReq::ChatLimitsAsk { limits } => json!(c.chat_limits_ask(&limits)),
        DataReq::SetChatLimits { limits } => json!(c.set_chat_limits(limits)),
        DataReq::StorageUse => json!(c.storage_use(&elsewhere(&s.config))?),
        DataReq::StorageFiles { which, from } => json!(c.storage_files(&which, from)),
        DataReq::DeleteFilesAsk { which } => json!(c.delete_files_ask(&which)),
        DataReq::DeleteFiles { which } => json!(c.delete_files(&which)?),
    })
}

/// What's beside core's folder: the map's tiles (map.rs), and the Signal
/// library's own files.
fn elsewhere(config: &Config) -> Elsewhere {
    let Config::Presage { db_path, .. } = config else { return Elsewhere::default() };
    let Some(dir) = std::path::Path::new(db_path).parent() else { return Elsewhere::default() };
    let other = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_name() != "guild" && e.file_name() != "map-tiles").map(|e| e.path()).collect();
    Elsewhere { maps: Some(dir.join("map-tiles")), other }
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    DataWords,
    DownloadLabel { size: u64 },
    QualityChoice { files: Vec<guild_core::staging::File>, picked: Quality },
}

pub(crate) const METHODS: [&str; 3] = ["data_words", "download_label", "quality_choice"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::DataWords => json!(data_settings::words()),
        Req::DownloadLabel { size } => json!(auto_download::download_label(size)),
        Req::QualityChoice { files, picked } => json!(data_settings::quality_choice(&files, picked)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    /// The settings, a file that waits and then comes, and the storage page,
    /// from the phone, on the demo.
    #[test]
    fn from_the_phone() {
        let dir = std::env::temp_dir().join(format!("sg-ffi-data-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let h = crate::start(&json!({"mode": "demo", "live": false, "data_dir": dir}).to_string()).unwrap();
        let ask = |req: Value| -> Value { serde_json::from_str(&crate::call(h, &req.to_string())).unwrap() };
        let ok = |req: Value| {
            let out = ask(req.clone());
            assert!(out.get("err").is_none(), "{req} -> {out}");
            out["ok"].clone()
        };
        let page = ok(json!({"method": "data_settings"}));
        assert_eq!(page["downloads"].as_array().unwrap().len(), 3, "the phone's connections");
        assert_eq!((&page["photos"]["value"], &page["keep"]["value"]), (&json!("Standard"), &json!("Forever")));

        // A file the demo's bots post, on mobile data and then on Wi-Fi.
        let sid = ok(json!({"method": "servers"}))[1]["id"].clone();
        let tree = ok(json!({"method": "channels", "server": sid}));
        let g = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap()).find(|c| c["can_send"] == true && c["kind"] == "text").expect("a channel")["group"].clone();
        let notes = dir.join("notes.pdf");
        std::fs::write(&notes, vec![7; 4_000]).unwrap();
        ok(json!({"method": "send_attachments", "group": g, "paths": [notes], "photos": "high"}));
        let sent = || ok(json!({"method": "messages", "group": g, "limit": 50})).as_array().unwrap().iter().find(|m| m["sending"].is_null() && m["attachments"][0]["file_name"] == "notes.pdf").map(|m| m["attachments"][0].clone());
        crate::test_wait::until_blocking("it's sent", || sent().is_some());
        let mine = sent().unwrap();
        assert_eq!(ok(json!({"method": "file_comes", "attachment": mine, "group": g})), true, "ours is here");
        let theirs = json!({"id": "never-here", "content_type": "video/mp4", "size": 1000});
        let comes = || ok(json!({"method": "file_comes", "attachment": theirs, "group": g}));
        ok(json!({"method": "set_connection", "on": "mobile"}));
        assert_eq!(comes(), false);
        assert_eq!(ask(json!({"method": "fetch_ahead", "attachment": theirs, "group": g}))["code"], "not_downloaded");
        ok(json!({"method": "set_auto_download", "connection": "mobile", "kind": "videos", "on": true}));
        assert_eq!(comes(), true);

        // The switches: a phone has one, and it's off once it's put off.
        let share = || ok(json!({"method": "data_settings"}))["switches"].clone();
        assert_eq!((share().as_array().unwrap().len(), &share()[0]["id"], &share()[0]["on"]), (1, &json!("share_files"), &json!(true)));
        ok(json!({"method": "set_data_switch", "which": "share_files", "on": false}));
        assert_eq!(share()[0]["on"], false);

        // One that Signal has deleted: nothing is said of any other file;
        // then it's asked for, nobody has it, and it can be asked for again.
        assert_eq!(ok(json!({"method": "file_again", "id": mine["id"]})), Value::Null);
        let gone = ok(json!({"method": "demo_deleted_files", "group": g, "quick": true}))[3]["id"].clone();
        let stands = || ok(json!({"method": "file_again", "id": gone}));
        crate::test_wait::until_blocking("its message is here", || ok(json!({"method": "messages", "group": g, "limit": 50})).as_array().unwrap().iter().any(|m| m["attachments"][0]["id"] == gone));
        assert_eq!(ask(json!({"method": "attachment", "id": gone}))["code"], "gone");
        crate::test_wait::until_blocking("nobody has it", || stands()["button"] == "Ask Again");
        ok(json!({"method": "ask_for_file", "id": gone}));
        assert_eq!(stands()["asking"], true, "{}", stands());

        let u = ok(json!({"method": "storage_use"}));
        assert!(u["kinds"].as_array().unwrap().iter().any(|k| k["id"] == "files" && k["bytes"] == 4_000 && k["opens"] == true), "{u}");
        let which = json!({"group": g, "kind": "files"});
        let list = ok(json!({"method": "storage_files", "which": which}));
        assert_eq!((&list["items"][0]["name"], &list["items"][0]["attachment"]["id"]), (&json!("notes.pdf"), &mine["id"]));
        assert_eq!(ok(json!({"method": "delete_files_ask", "which": which}))["title"], "Delete this file?");
        ok(json!({"method": "delete_files", "which": which}));
        assert_eq!(ok(json!({"method": "delete_files_ask", "which": which})), Value::Null);
        assert_eq!(ok(json!({"method": "file_comes", "attachment": mine, "group": g})), false, "deleted here: only when it's asked for");

        let year = json!({"keep": "year", "length": null});
        assert_eq!(ok(json!({"method": "chat_limits_ask", "limits": year}))["danger"], true);
        ok(json!({"method": "set_chat_limits", "limits": year}));
        ok(json!({"method": "set_photo_quality", "quality": "high"}));
        let page = ok(json!({"method": "data_settings"}));
        assert_eq!((&page["photos"]["value"], &page["keep"]["value"]), (&json!("High"), &json!("1 year")));
        crate::sg_stop(h);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn through_the_pure_door() {
        let ask = |req: Value| -> Value { serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap() };
        assert_eq!(ask(json!({"method": "data_words"}))["ok"]["storage"]["title"], "Manage storage");
        assert_eq!(ask(json!({"method": "download_label", "size": 2_000}))["ok"], "Download · 2 KB");
        assert_eq!(ask(json!({"method": "quality_choice", "files": [{"path": "/a.jpg"}], "picked": "high"}))["ok"]["value"], "High");
        assert_eq!(ask(json!({"method": "quality_choice", "files": [{"path": "/a.pdf"}], "picked": "high"}))["ok"], Value::Null);
        let dir = format!("{}/../../../crates/guild-core/tests/vectors", std::env::var("CARGO_MANIFEST_DIR").unwrap());
        for m in super::METHODS {
            assert!(std::path::Path::new(&dir).join(format!("{m}.json")).exists(), "{m} has no vectors");
        }
    }
}
