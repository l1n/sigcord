//! `guild-admind --devbot` as the developer bot uses it: the real daemon on
//! guild-signalcli's fake signal-cli (a Python stand-in speaking its
//! JSON-RPC), asked through `guild-admind ctl` as `./dev bot` does over SSH.

use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::WAIT;

const BIN: &str = env!("CARGO_BIN_EXE_guild-admind");
const CAROL: &str = "00000000-0000-4000-8000-00000000000c";

/// A folder with a short path: a socket's must fit in about 100 bytes.
fn tmp() -> PathBuf {
    let base = std::env::temp_dir();
    let base = if base.as_os_str().len() > 40 { PathBuf::from("/tmp") } else { base };
    let d = base.join(format!("sgdt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `guild-admind ctl --data DATA REQUEST`: its exit code, stdout, stderr.
fn ctl(data: &Path, req: Value) -> (i32, String, String) {
    let o = Command::new(BIN).args(["ctl", "--data"]).arg(data).arg(req.to_string()).output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

fn ok(data: &Path, req: Value) -> Value {
    let (code, out, err) = ctl(data, req.clone());
    assert_eq!(code, 0, "{req}: {err}");
    assert_eq!(out.lines().count(), 1, "one line of JSON: {out}");
    serde_json::from_str(&out).unwrap()
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Daemon(std::process::Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn ctl_drives_the_daemon_and_logs_are_kept() {
    let dir = tmp();
    let data = dir.join("data");
    // signal-cli for the daemon: the fake, by way of a script.
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let sc = dir.join("signal-cli");
    std::fs::write(&sc, format!("#!/bin/sh\nexec python3 -I '{fake}' \"$@\"\n")).unwrap();
    std::fs::set_permissions(&sc, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Nothing running: ctl says so, with its own exit code.
    let (code, out, err) = ctl(&data, json!({"op": "ping"}));
    assert_eq!((code, out.as_str()), (2, ""), "{err}");
    assert!(err.contains("no guild-admind --devbot"), "{err}");

    let _d = Daemon(
        Command::new(BIN)
            .args(["--devbot", "--data"])
            .arg(&data)
            .env("SIGNAL_CLI", &sc)
            .env("RUST_LOG", "info")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let sock = data.join("devbot.sock");
    until("the socket", || sock.exists() && ctl(&data, json!({"op": "ping"})).0 == 0);
    assert_eq!(std::fs::metadata(&sock).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(ok(&data, json!({"op": "ping"})), json!({"devbot": true}));

    // What ./dev bot does: devices, the group made, its join requests let in.
    let devs = ok(&data, json!({"op": "devices"}));
    assert_eq!(devs.as_array().unwrap().len(), 2);
    let made = ok(&data, json!({"op": "create-group", "name": "sigcord updates", "description": "Test builds"}));
    let g = made["groupId"].as_str().unwrap().to_string();
    let info = ok(&data, json!({"op": "group", "group": g}));
    assert_eq!(info[0]["name"], "sigcord updates");
    assert_eq!(info[0]["permissionSendMessage"], "ONLY_ADMINS");
    assert!(info[0]["groupInviteLink"].as_str().unwrap().starts_with("https://signal.group/#"));
    assert_eq!(info[0]["requestingMembers"][0]["uuid"], CAROL);
    ok(&data, json!({"op": "approve", "group": g, "members": [CAROL]}));
    let info = ok(&data, json!({"op": "group", "group": g}));
    assert!(info[0]["requestingMembers"].as_array().unwrap().is_empty());
    assert!(info[0]["members"].as_array().unwrap().iter().any(|m| m["uuid"] == CAROL));
    ok(&data, json!({"op": "expire-off", "group": g}));

    // A post with a file on this machine; one that isn't here is refused.
    let apk = dir.join("sigcord-release.apk");
    std::fs::write(&apk, b"apk").unwrap();
    let sent = ok(&data, json!({"op": "send", "group": g, "message": "sigcord update 1.0 (2001)", "attachment": apk}));
    assert!(sent["timestamp"].as_u64().is_some());
    let (code, _, err) = ctl(&data, json!({"op": "send", "group": g, "message": "x", "attachment": dir.join("gone.apk")}));
    assert_eq!(code, 1, "{err}");
    // Anything but the dev bot's ops is refused.
    let (code, out, err) = ctl(&data, json!({"op": "listContacts"}));
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("not an op here"), "{err}");

    // A tester sends a debug log 1:1 (the fake's "dm-log:" sends one back,
    // and someone else a picture): the log is kept, the picture isn't.
    ok(&data, json!({"op": "send", "group": g, "message": "dm-log:SECRET-LINE"}));
    let logs = data.join("debug-logs");
    let names = || -> Vec<String> {
        std::fs::read_dir(&logs).map(|r| r.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()).unwrap_or_default()
    };
    // Finished: it's written under a dot name first, then renamed, and
    // under load that takes a while (devbot/logs.rs, save).
    until("the debug log", || names().iter().any(|n| !n.starts_with('.')));
    std::thread::sleep(Duration::from_millis(300));
    let names = names();
    assert_eq!(names.len(), 1, "{names:?}");
    let n = &names[0];
    assert!(n.ends_with("-00000000-sigcord-debug-2026-12-15.txt") && n.len() == "YYYYMMDD-HHMMSS".len() + 38, "{n}");
    let text = std::fs::read_to_string(logs.join(n)).unwrap();
    assert!(text.starts_with("sigcord debug log\n") && text.contains("SECRET-LINE"));
    assert_eq!(std::fs::metadata(logs.join(n)).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(&logs).unwrap().permissions().mode() & 0o777, 0o700);

    drop(_d);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctl_needs_data_and_json() {
    let (code, _, err) = ctl(Path::new("/nonexistent"), json!({"op": "ping"}));
    assert_eq!(code, 2, "{err}");
    let o = Command::new(BIN).args(["ctl", "--data", "/nonexistent", "{not json"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("isn't JSON"));
    let o = Command::new(BIN).args(["ctl"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("usage"));
}
