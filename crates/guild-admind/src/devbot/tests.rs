//! The dev bot's socket and debug-log keeper, against a stand-in signal-cli
//! that records each call. tests/devbot.rs runs the real daemon and `ctl`
//! against the fake signal-cli process.

use super::*;
use std::sync::Mutex;

const G: &str = "RkFLRS1VUERBVEUtR1JPVVAtSUQtRk9SLVRFU1RTMDA=";
const TESTER: &str = "aaaaaaaa-1111-4111-8111-111111111111";
const OTHER: &str = "bbbbbbbb-2222-4222-8222-222222222222";

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<(String, Value)>>,
    /// getAttachment's answers, by id.
    files: Mutex<std::collections::HashMap<String, Vec<u8>>>,
}

#[async_trait]
impl Rpc for Fake {
    async fn call(&self, method: &str, params: Value, _: Duration) -> Result<Value, String> {
        self.calls.lock().unwrap().push((method.into(), params.clone()));
        match method {
            "getAttachment" => {
                let id = params["id"].as_str().unwrap();
                let b = self.files.lock().unwrap().get(id).cloned().ok_or("no such attachment")?;
                Ok(json!({"data": base64::engine::general_purpose::STANDARD.encode(b)}))
            }
            "listDevices" => Ok(json!([{"id": 1, "name": null}])),
            _ => Ok(json!({"timestamp": 3})),
        }
    }
}

impl Fake {
    fn calls(&self) -> Vec<(String, Value)> {
        self.calls.lock().unwrap().clone()
    }
}

use base64::Engine as _;

/// A folder with a short path: a socket's must fit in about 100 bytes.
fn tmp() -> PathBuf {
    let base = std::env::temp_dir();
    let base = if base.as_os_str().len() > 40 { PathBuf::from("/tmp") } else { base };
    let d = base.join(format!("sgdb-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[tokio::test]
async fn each_op_is_one_signal_cli_call() {
    let f = Fake::default();
    let file = tmp().join("sigcord-release.apk");
    std::fs::write(&file, b"apk").unwrap();
    let file = file.to_str().unwrap();

    assert_eq!(handle(&f, &json!({"op": "ping"})).await.unwrap(), json!({"devbot": true}));
    handle(&f, &json!({"op": "devices"})).await.unwrap();
    handle(&f, &json!({"op": "group", "group": G})).await.unwrap();
    handle(&f, &json!({"op": "send", "group": G, "message": "sigcord update 1.0 (2001)", "attachment": file})).await.unwrap();
    handle(&f, &json!({"op": "send", "group": G, "message": "-n hello"})).await.unwrap();
    handle(&f, &json!({"op": "approve", "group": G, "members": [TESTER, OTHER]})).await.unwrap();
    handle(&f, &json!({"op": "refuse", "group": G, "members": [OTHER]})).await.unwrap();
    handle(&f, &json!({"op": "create-group", "name": "sigcord updates", "description": "Test builds"})).await.unwrap();
    handle(&f, &json!({"op": "expire-off", "group": G})).await.unwrap();
    assert_eq!(
        f.calls(),
        vec![
            ("listDevices".into(), json!({})),
            ("listGroups".into(), json!({"groupId": [G], "detailed": true})),
            ("send".into(), json!({"groupId": G, "message": "sigcord update 1.0 (2001)", "attachments": [file]})),
            ("send".into(), json!({"groupId": G, "message": "-n hello"})),
            ("updateGroup".into(), json!({"groupId": G, "members": [TESTER, OTHER]})),
            ("updateGroup".into(), json!({"groupId": G, "removeMembers": [OTHER]})),
            (
                "updateGroup".into(),
                json!({"name": "sigcord updates", "description": "Test builds", "link": "enabled-with-approval",
                       "setPermissionAddMember": "only-admins", "setPermissionEditDetails": "only-admins",
                       "setPermissionSendMessages": "only-admins"})
            ),
            ("updateGroup".into(), json!({"groupId": G, "expiration": 0})),
        ]
    );
}

#[tokio::test]
async fn anything_else_is_refused_before_signal_cli() {
    let f = Fake::default();
    for (req, why) in [
        (json!({"op": "receive"}), "not an op here"),
        (json!({"op": "updateGroup", "groupId": G, "admins": [TESTER]}), "not an op here"),
        (json!({"op": "sendMessage"}), "not an op here"),
        (json!({"method": "send"}), "no op"),
        (json!({"op": "send", "group": "not-a-group", "message": "x"}), "group id"),
        (json!({"op": "send", "group": G}), "nothing to send"),
        (json!({"op": "send", "group": G, "message": "x", "attachment": "relative.apk"}), "absolute path"),
        (json!({"op": "send", "group": G, "message": "x", "attachment": "/no/such/file.apk"}), "absolute path"),
        (json!({"op": "send", "group": G, "message": "x", "attachment": "/tmp"}), "absolute path"),
        (json!({"op": "approve", "group": G, "members": ["+15550000042"]}), "each an ACI"),
        (json!({"op": "approve", "group": G, "members": []}), "1 to 100"),
        (json!({"op": "refuse", "group": G}), "no members"),
        (json!({"op": "create-group", "description": "x"}), "no name"),
    ] {
        let e = handle(&f, &req).await.unwrap_err();
        assert!(e.contains(why), "{req}: {e}");
    }
    assert!(f.calls().is_empty(), "{:?}", f.calls());
}

#[tokio::test]
async fn the_socket_is_private_and_answers_lines() {
    let dir = tmp();
    let f = Arc::new(Fake::default());
    let listener = bind(&dir).unwrap();
    let sock = dir.join(SOCKET);
    assert_eq!(mode(&sock), 0o600);
    // Nothing left of the private folder it was bound in.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    use std::os::unix::fs::MetadataExt;
    tokio::spawn(serve(listener, f.clone(), std::fs::metadata(&sock).unwrap().uid(), None, Late::default()));

    let d = dir.clone();
    let (ping, sent, refused, bad) = tokio::task::spawn_blocking(move || {
        (
            request(&d, &json!({"op": "ping"})),
            request(&d, &json!({"op": "approve", "group": G, "members": [TESTER]})),
            request(&d, &json!({"op": "listContacts"})),
            request(&d, &json!({"op": "send", "group": G})),
        )
    })
    .await
    .unwrap();
    assert_eq!(ping.unwrap(), json!({"devbot": true}));
    assert_eq!(sent.unwrap(), json!({"timestamp": 3}));
    assert!(matches!(refused, Err(CtlError::Refused(e)) if e.contains("not an op here")));
    assert!(matches!(bad, Err(CtlError::Refused(e)) if e == "nothing to send"));
    assert_eq!(f.calls().len(), 1);

    // Several on one connection, and a line that isn't JSON.
    let mut s = tokio::net::UnixStream::connect(&sock).await.unwrap();
    s.write_all(b"{\"op\":\"ping\"}\nnot json\n{\"op\":\"devices\"}\n").await.unwrap();
    s.shutdown().await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let lines: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["ok"], json!({"devbot": true}));
    assert!(lines[1]["err"].as_str().unwrap().starts_with("not JSON"));
    assert_eq!(lines[2]["ok"][0]["id"], 1);

    // A new daemon's socket takes the old one's place.
    drop(bind(&dir).unwrap());
    assert_eq!(mode(&sock), 0o600);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_daemon_is_its_own_error() {
    let dir = tmp();
    assert!(matches!(request(&dir, &json!({"op": "ping"})), Err(CtlError::NoDaemon(_))));
    std::fs::write(dir.join(SOCKET), b"").unwrap();
    assert!(matches!(request(&dir, &json!({"op": "ping"})), Err(CtlError::NoDaemon(_))));
    std::fs::remove_dir_all(&dir).unwrap();
}

mod debug_logs {
    use super::super::logs::*;
    use super::*;
    use tokio::sync::broadcast;

    fn dm(sender: &str, text: &str, atts: Value) -> Value {
        json!({"source": "+15550000011", "sourceUuid": sender, "timestamp": 1765800000000u64,
               "dataMessage": {"timestamp": 1765800000000u64, "message": text, "attachments": atts}})
    }

    #[test]
    fn only_1to1_messages_with_the_caption_and_a_file() {
        let log = json!([{"contentType": "text/plain", "filename": "sigcord-debug-2026-12-15.txt", "id": "AAA.txt", "size": 16}]);
        let found = debug_log(&dm(TESTER, "sigcord debug log 1.0.0 (1001) Android", log.clone())).unwrap();
        assert_eq!(found.sender, TESTER);
        assert_eq!(found.sent_at, 1765800000000);
        assert_eq!(found.files, vec![("AAA.txt".into(), Some("sigcord-debug-2026-12-15.txt".into()), 16)]);

        // Not a log: no caption, no file, in a group, our own sent copy.
        assert!(debug_log(&dm(TESTER, "here's a picture", log.clone())).is_none());
        assert!(debug_log(&dm(TESTER, "sigcord debug log, nothing attached", json!([]))).is_none());
        let mut group = dm(TESTER, "sigcord debug log", log.clone());
        group["dataMessage"]["groupInfo"] = json!({"groupId": "R1JPVVA=", "type": "DELIVER"});
        assert!(debug_log(&group).is_none());
        let sync = json!({"sourceUuid": TESTER, "timestamp": 1, "syncMessage": {"sentMessage": {
            "message": "sigcord debug log", "attachments": log}}});
        assert!(debug_log(&sync).is_none());
        assert!(debug_log(&json!({"sourceUuid": TESTER, "timestamp": 1, "receiptMessage": {}})).is_none());
    }

    #[test]
    fn names_are_rebuilt_from_safe_characters() {
        assert_eq!(base_name(Some("../../sigcord log\u{1b}[31m.txt")), "sigcord_log_31m");
        assert_eq!(base_name(Some("more.logs.command")), "more.logs_command");
        assert_eq!(base_name(Some("sigcord-debug-2026-12-15.txt")), "sigcord-debug-2026-12-15");
        assert_eq!(base_name(Some("x.LOG")), "x");
        assert_eq!(base_name(Some("...")), "log");
        assert_eq!(base_name(Some("日本語.txt")), "log");
        assert_eq!(base_name(None), "log");
        assert_eq!(base_name(Some(&"a".repeat(99))).len(), 40);
        assert_eq!(short(TESTER), "aaaaaaaa");
        assert_eq!(short("../--"), "unknown");
        assert_eq!(stamp(0), "19700101-000000");
        assert_eq!(stamp(1765800000000), "20251215-120000");
        assert_eq!(stamp(1_709_210_096_000), "20240229-123456");
    }

    #[tokio::test]
    async fn kept_privately_and_nothing_else() {
        let dir = tmp().join(DIR);
        let f = Arc::new(Fake::default());
        f.files.lock().unwrap().extend([
            ("AAA.txt".to_string(), b"sigcord debug log\nApp: 1.0.0\n".to_vec()),
            ("BBB.jpg".to_string(), b"a picture".to_vec()),
            ("CCC.zip".to_string(), b"zip".to_vec()),
            ("DDD.txt".to_string(), b"second".to_vec()),
        ]);
        let (tx, rx) = broadcast::channel(16);
        let task = tokio::spawn(keep(f.clone(), rx, dir.clone()));
        tx.send(dm(OTHER, "look at my cat", json!([{"id": "BBB.jpg", "filename": "cat.jpg", "size": 9}]))).unwrap();
        tx.send(dm(TESTER, "sigcord debug log 1.0.0 (1001) Android\nmore", json!([
            {"id": "AAA.txt", "filename": "../../sigcord log\u{1b}[31m.txt", "size": 30},
            {"id": "CCC.zip", "filename": "more.logs.command", "size": 3},
            {"id": "HUGE", "filename": "big.txt", "size": 1u64 << 30}]))).unwrap();
        tx.send(dm(TESTER, "sigcord debug log", json!([{"id": "DDD.txt", "filename": "sigcord log\u{1b}[31m.txt", "size": 6}]))).unwrap();
        drop(tx);
        task.await.unwrap();

        let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(
            names,
            ["20251215-120000-aaaaaaaa-more.logs_command.txt", "20251215-120000-aaaaaaaa-sigcord_log_31m-2.txt", "20251215-120000-aaaaaaaa-sigcord_log_31m.txt"]
        );
        assert_eq!(std::fs::read(dir.join(&names[2])).unwrap(), b"sigcord debug log\nApp: 1.0.0\n");
        assert_eq!(std::fs::read(dir.join(&names[1])).unwrap(), b"second");
        assert_eq!(mode(&dir), 0o700);
        for n in &names {
            assert_eq!(mode(&dir.join(n)), 0o600);
        }
        // Only the logs were fetched, each from its sender; nothing too big.
        let fetched: Vec<_> = f.calls().into_iter().map(|(m, p)| (m, p["id"].as_str().unwrap().to_string(), p["recipient"].clone())).collect();
        assert_eq!(
            fetched,
            vec![
                ("getAttachment".into(), "AAA.txt".into(), json!(TESTER)),
                ("getAttachment".into(), "CCC.zip".into(), json!(TESTER)),
                ("getAttachment".into(), "DDD.txt".into(), json!(TESTER)),
            ]
        );
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}
