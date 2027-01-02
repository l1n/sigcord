//! What signal-cli receives, deleted once nobody needs it
//! (`guild_signalcli::received`), against a fake signal-cli with a folder.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use guild_core::backend::{Backend as _, BackendError, BackendEvent};
use guild_core::ids::GroupId;
use guild_signalcli::received::Received;
use guild_signalcli::{SignalCliBackend, SignalCliOptions};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::{until, WAIT};

const BOB: &str = "00000000-0000-4000-8000-00000000000b";

fn there(dir: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(dir.join("attachments")).map_or(vec![], |d| d.map(|f| f.unwrap().file_name().into_string().unwrap()).collect());
    all.sort();
    all
}

async fn start(tidy: bool) -> (SignalCliBackend, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sg-cli-received-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/accounts.json"), json!({"accounts": [{"path": "1", "environment": "LIVE", "number": "+15550000001"}]}).to_string()).unwrap();
    let script = format!("{}/tests/fake_signal_cli.py", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let o = SignalCliOptions {
        binary: "python3".into(),
        prefix_args: vec!["-I".into(), script],
        config_dir: Some(dir.clone()),
        received: if tidy { Some(Arc::new(Received::new(Some(&dir)).await.unwrap())) } else { None },
        also_read: Some(|env| env["dataMessage"]["message"].as_str().is_some_and(|m| m.starts_with("sigcord debug log"))),
        timeout: WAIT,
        ..Default::default()
    };
    (SignalCliBackend::start(o).await.unwrap(), dir)
}

/// What the client reads of a control message, and the dev bot of a debug
/// log, is there until it's read. Nobody reads Carol's 1:1 picture: it's gone
/// before the bot hears of it. Without the keeper all of it stays, and
/// signal-cli fetches what it always does.
#[tokio::test]
async fn files_go_as_theyre_read() {
    for tidy in [true, false] {
        let (cli, dir) = start(tidy).await;
        let args = cli.call("fakeArgs", Value::Null, WAIT).await.unwrap();
        let ignored: Vec<&str> = args.as_array().unwrap().iter().filter_map(Value::as_str).filter(|a| a.starts_with("--ignore")).collect();
        assert_eq!(ignored, if tidy { vec!["--ignore-stories", "--ignore-avatars", "--ignore-stickers"] } else { vec![] });

        let mut envelopes = cli.envelopes();
        let g = cli.create_group("owls", "", &[]).await.unwrap().id;
        cli.call("send", json!({"groupId": g.to_base64(), "message": "dm-log:hoot"}), WAIT).await.unwrap();
        for stays in ["LOG1", "PIC1"] {
            let env = tokio::time::timeout(WAIT, envelopes.recv()).await.unwrap().unwrap();
            assert_eq!(env["dataMessage"]["attachments"][0]["id"], stays);
        }
        assert_eq!(there(&dir), if tidy { vec!["LOG1"] } else { vec!["LOG1", "PIC1"] });
        let log = cli.call("getAttachment", json!({"id": "LOG1", "recipient": BOB}), WAIT).await.unwrap();
        assert!(String::from_utf8(STANDARD.decode(log["data"].as_str().unwrap()).unwrap()).unwrap().contains("hoot"));
        assert_eq!(there(&dir).len(), if tidy { 0 } else { 2 });

        let page = guild_core::control::encode(&guild_core::control::ControlEvent::HistoryRequest { groups: vec![], id: "x".into(), key: String::new(), before: 1 }).remove(0);
        for (at, body, id) in [(5, page.as_str(), "page.bin"), (6, "a barn", "barn.jpg")] {
            let env = json!({"sourceUuid": BOB, "timestamp": at, "dataMessage": {"timestamp": at, "message": body, "groupInfo": {"groupId": g.to_base64(), "groupName": "owls", "revision": 1, "type": "DELIVER"},
                "attachments": [{"contentType": "image/jpeg", "filename": null, "id": id, "size": 2}]}});
            cli.call("fakeReceive", json!({"envelopes": [env], "files": {id: STANDARD.encode(b"hi")}}), WAIT).await.unwrap();
        }
        let mut came = 0;
        while came < 2 {
            let ev = tokio::time::timeout(WAIT, cli.next_event()).await.unwrap().unwrap();
            came += usize::from(matches!(ev, BackendEvent::Message { group: GroupId(at), .. } if at == g.0));
        }
        let before = if tidy { vec!["barn.jpg", "page.bin"] } else { vec!["LOG1", "PIC1", "barn.jpg", "page.bin"] };
        assert_eq!(there(&dir), before, "the barn is held for who takes the events");
        for id in ["page.bin", "barn.jpg"] {
            assert_eq!(cli.attachment(id).await.unwrap(), b"hi");
        }
        until("the page is gone", || there(&dir).contains(&"page.bin".into()) != tidy).await;
        assert!(there(&dir).contains(&"barn.jpg".into()));
        assert_eq!(matches!(cli.attachment("page.bin").await, Err(BackendError::NotFound(_))), tidy);
        drop(cli);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
