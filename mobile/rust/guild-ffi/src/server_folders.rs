//! Our servers' order and folders (`guild_core::server_folders`), for the
//! phone's rail. `{"type":"servers"}` says to read it again.
//!
//! ```text
//! rail → [{type: "server", id} | {type: "folder", id, name, title, color, open,
//!          servers: [id], unread, badge?, spoken}]   (below Home, top to bottom)
//! arrange {op} → the folder it made, or null         (op: a menu row's, or
//!          {op: "drop", item, side, target}, or {op: "style", folder, name, color?})
//! folder_settings {id} → {title, name_label, name, hint, max_name, color_label,
//!          color?, colors, save}, or null when it's gone
//! open_folder {id, open} → null                      (on this device)
//! mark_folder_read {id} → how many channels were
//! ```
//!
//! and through `sg_pure`, from the rail as it is on screen
//! (item: {server: id} or {folder: id}):
//!
//! ```text
//! rail_menu {rail, item} → [{kind: "op" | "mark_read" | "settings" | "into", label, op?, rows?, danger?}]
//! drop_side {rail, item, target, y} → "before" | "after" | "on", or null: not there
//!          (y: how far down the target, 0 to 1)
//! ```

use crate::Session;
use guild_core::server_folders::{self as folders, Item, Op, RailItem};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum FoldersReq {
    Rail,
    Arrange { op: Op },
    FolderSettings { id: String },
    OpenFolder { id: String, open: bool },
    MarkFolderRead { id: String },
}

/// One of these requests, answered; None for every other method.
pub(crate) fn session_route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !matches!(head.get("method")?.as_str()?, "rail" | "arrange" | "folder_settings" | "open_folder" | "mark_folder_read") {
        return None;
    }
    Some(match serde_json::from_str(request).map_err(anyhow::Error::from).and_then(|r| handle(s, r)) {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => crate::refusal::err_json(&e),
    })
}

fn handle(s: &Arc<Session>, req: FoldersReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match req {
        FoldersReq::Rail => json!(c.rail()),
        FoldersReq::Arrange { op } => json!(c.arrange(&op)?),
        FoldersReq::FolderSettings { id } => json!(c.folder_settings(&id)),
        FoldersReq::OpenFolder { id, open } => {
            c.open_folder(&id, open);
            Value::Null
        }
        FoldersReq::MarkFolderRead { id } => json!(c.mark_folder_read(&id)),
    })
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    RailMenu { rail: Vec<RailItem>, item: Item },
    DropSide { rail: Vec<RailItem>, item: Item, target: Item, y: f32 },
}

pub(crate) const METHODS: [&str; 2] = ["rail_menu", "drop_side"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::RailMenu { rail, item } => json!(folders::menu(&rail, &item)),
        Req::DropSide { rail, item, target, y } => json!(folders::side(&rail, &item, &target, y)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(h: u64, req: Value) -> Value {
        serde_json::from_str(&crate::call(h, &req.to_string())).unwrap()
    }

    /// The phone's way through it on the demo: drop one server on another,
    /// name the folder, open it, and take it apart by the menu.
    #[test]
    fn a_folder_from_the_phone() {
        let h = crate::start(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let ok = |req: Value| {
            let out = ask(h, req.clone());
            assert!(out.get("err").is_none(), "{req} -> {out}");
            out["ok"].clone()
        };
        ok(json!({"method": "create_server", "name": "Owl Annex"}));
        let rail = ok(json!({"method": "rail"}));
        let ids: Vec<Value> = rail.as_array().unwrap().iter().map(|r| r["id"].clone()).collect();
        assert!(ids.len() >= 2 && rail.as_array().unwrap().iter().all(|r| r["type"] == "server"), "{rail}");
        let (a, b) = (json!({"server": ids[0]}), json!({"server": ids[1]}));
        assert_eq!(ok(json!({"method": "drop_side", "rail": rail, "item": b, "target": a, "y": 0.5})), "on");
        let id = ok(json!({"method": "arrange", "op": {"op": "drop", "item": b, "side": "on", "target": a}}));
        ok(json!({"method": "arrange", "op": {"op": "style", "folder": id, "name": "Birds", "color": 0x2ECC71}}));
        ok(json!({"method": "open_folder", "id": id, "open": true}));
        let rail = ok(json!({"method": "rail"}));
        let f = rail[0].clone();
        assert_eq!((&f["type"], &f["title"], &f["color"], &f["open"], &f["servers"]), (&json!("folder"), &json!("Birds"), &json!(0x2ECC71), &json!(true), &json!([ids[0], ids[1]])));
        assert_eq!(ok(json!({"method": "folder_settings", "id": id}))["name"], "Birds");
        ok(json!({"method": "mark_folder_read", "id": id}));
        assert_eq!(ok(json!({"method": "rail"}))[0]["unread"], false);
        // `servers` comes in the same order.
        let order: Vec<Value> = ok(json!({"method": "servers"})).as_array().unwrap().iter().skip(1).map(|s| s["id"].clone()).collect();
        assert_eq!(order[..2], ids[..2]);
        let menu = ok(json!({"method": "rail_menu", "rail": rail, "item": {"folder": id}}));
        let remove = menu.as_array().unwrap().last().unwrap().clone();
        assert_eq!((&remove["label"], &remove["danger"]), (&json!("Remove Folder"), &json!(true)));
        ok(json!({"method": "arrange", "op": remove["op"]}));
        assert_eq!(ok(json!({"method": "rail"})).as_array().unwrap().iter().map(|r| r["id"].clone()).collect::<Vec<_>>(), ids);
        assert_eq!(ok(json!({"method": "folder_settings", "id": id})), Value::Null);
        assert!(ask(h, json!({"method": "arrange", "op": remove["op"]}))["err"].as_str().unwrap().contains("isn't there any more"));
        crate::sg_stop(h);
    }
}
