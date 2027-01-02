//! The bridge's own servers through the dev bot's socket, as Fletcher's
//! `!sigcord-demolish` would use them: the real daemon (`--bridge
//! --devbot`) on guild-signalcli's fake signal-cli, a guild mirrored
//! through its stdin as Fletcher does, then `guild-admind ctl`
//! `own-servers` and `delete-own-server` while the bridge runs (see
//! DESIGN.md, Deleting a server).

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::WAIT;

const BIN: &str = env!("CARGO_BIN_EXE_guild-admind");
struct Daemon {
    child: Child,
    stdin: ChildStdin,
    out: mpsc::Receiver<String>,
    err: Arc<Mutex<String>>,
    dir: PathBuf,
    next: u64,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Daemon {
    fn data(&self) -> PathBuf {
        self.dir.join("data")
    }

    fn log(&self) -> String {
        self.err.lock().unwrap().clone()
    }

    /// One of Fletcher's requests, and its answer (events on the way are
    /// skipped).
    fn fletcher(&mut self, op: &str, data: Value) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        writeln!(self.stdin, "{}", json!({"id": id, "op": op, "data": data})).unwrap();
        self.stdin.flush().unwrap();
        let start = Instant::now();
        loop {
            let left = WAIT.saturating_sub(start.elapsed());
            let line = self.out.recv_timeout(left).unwrap_or_else(|e| panic!("no answer to {op} ({e:?}):\n{}", self.log()));
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["re"] == id {
                return match v.get("err") {
                    Some(e) => Err(e.as_str().unwrap_or_default().to_string()),
                    None => Ok(v["ok"].clone()),
                };
            }
        }
    }
}

/// A folder with a short path: the dev bot's socket must fit in about 100
/// bytes.
fn tmp() -> PathBuf {
    let base = std::env::temp_dir();
    let base = if base.as_os_str().len() > 40 { PathBuf::from("/tmp") } else { base };
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let d = base.join(format!("sgown-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// As Fletcher starts it, on the fake signal-cli, once the bridge is up.
fn start() -> Daemon {
    let dir = tmp();
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let sc = dir.join("signal-cli");
    std::fs::write(&sc, format!("#!/bin/sh\nexec python3 -I '{fake}' \"$@\"\n")).unwrap();
    std::fs::set_permissions(&sc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut child = Command::new(BIN)
        .args(["--bridge", "--devbot", "--account", "+15550000001", "--config"])
        .arg(dir.join("signal-cli-config"))
        .arg("--data")
        .arg(dir.join("data"))
        .env("SIGNAL_CLI", &sc)
        .env("RUST_LOG", "info")
        .env("FAKE_SIGNAL_SENT", dir.join("sent.jsonl"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let (tx, out) = mpsc::channel();
    let so = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for l in BufReader::new(so).lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    let err = Arc::new(Mutex::new(String::new()));
    let (e, se) = (err.clone(), child.stderr.take().unwrap());
    std::thread::spawn(move || {
        for l in BufReader::new(se).lines().map_while(Result::ok) {
            let mut e = e.lock().unwrap();
            e.push_str(&l);
            e.push('\n');
        }
    });
    let d = Daemon { child, stdin, out, err, dir, next: 0 };
    let ready: Value = serde_json::from_str(&d.out.recv_timeout(WAIT).unwrap_or_else(|e| panic!("no ready ({e:?}):\n{}", d.log()))).unwrap();
    assert_eq!(ready["op"], "ready", "{ready}");
    d
}

/// `guild-admind ctl --data DATA REQUEST`: its `ok`, or its error.
fn ctl(data: &Path, req: Value) -> Result<Value, String> {
    let o = Command::new(BIN).args(["ctl", "--data"]).arg(data).arg(req.to_string()).output().unwrap();
    let (out, err) = (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap());
    match o.status.code() {
        Some(0) => Ok(serde_json::from_str(&out).unwrap()),
        Some(1) => Err(err),
        c => panic!("ctl exited {c:?}: {err}"),
    }
}

/// The fake's view of a group (its members and who's asking to join).
fn group(data: &Path, g: &str) -> Value {
    ctl(data, json!({"op": "group", "group": g})).unwrap()[0].clone()
}

#[test]
fn deletes_a_server_it_made_once_nothing_bridges_into_it() {
    let mut d = start();
    let data = d.data();
    assert_eq!(ctl(&data, json!({"op": "own-servers"})).unwrap(), json!({"servers": []}));

    let m = d.fletcher("mirror", json!({"guild": {"id": "41", "name": "Guild"}, "channels": [{"id": "410", "name": "general"}], "invite": true})).unwrap();
    let sid = m["server"].as_str().unwrap().to_string();
    let general = m["channels"]["410"]["group"].as_str().unwrap().to_string();
    let listed = ctl(&data, json!({"op": "own-servers"})).unwrap();
    let e = &listed["servers"][0];
    assert_eq!((e["server"].as_str(), e["name"].as_str(), e["guilds"].clone(), e["made"].as_bool(), e["live"].as_u64()), (Some(sid.as_str()), Some("Guild"), json!(["41"]), Some(true), Some(1)), "{listed}");
    // Carol asks to join by its link as it's made. The link is open, so the
    // bridge lets her in when it next looks, which may be any time from now:
    // nothing here says whether she's in yet.

    // Still bridged: refused, force or not; nothing changed.
    for force in [false, true] {
        let why = ctl(&data, json!({"op": "delete-own-server", "server": sid, "force": force})).unwrap_err();
        assert!(why.contains("still bridges 1 channel into Guild"), "{why}");
    }
    for (req, why) in [
        (json!({"op": "delete-own-server"}), "no server"),
        (json!({"op": "delete-own-server", "server": sid, "force": "yes"}), "force: true or false"),
        (json!({"op": "delete-own-server", "server": "nope"}), "isn't in a server with that id"),
    ] {
        let e = ctl(&data, req.clone()).unwrap_err();
        assert!(e.contains(why), "{req}: {e}");
    }

    // Unbridged, with Carol in it or asking to be: deleted, with force.
    d.fletcher("unmirror", json!({"guild": "41"})).unwrap();
    let done = ctl(&data, json!({"op": "delete-own-server", "server": sid, "force": true})).unwrap();
    assert_eq!(done, json!({"deleted": sid, "name": "Guild", "finished": true, "forgot": ["41"]}), "{}", d.log());
    assert_eq!(ctl(&data, json!({"op": "own-servers"})).unwrap(), json!({"servers": []}));
    // Its groups emptied and left.
    let g = group(&data, &general);
    assert_eq!((g["isMember"].as_bool(), g["groupInviteLink"].clone(), g["requestingMembers"].clone()), (Some(false), Value::Null, json!([])), "{g}");
    assert_eq!(g["members"].as_array().map(Vec::len), Some(0), "{g}");
    assert!(ctl(&data, json!({"op": "delete-own-server", "server": sid})).unwrap_err().contains("deleted already"));

    // The guild bridged again gets a new server.
    let again = d.fletcher("mirror", json!({"guild": {"id": "41", "name": "Guild"}, "channels": [{"id": "410", "name": "general"}]})).unwrap();
    let second = again["server"].as_str().unwrap().to_string();
    assert_ne!(second, sid);

    // With no link nobody comes: alone in it, it's deleted without force.
    let listed = ctl(&data, json!({"op": "own-servers"})).unwrap();
    assert_eq!((&listed["servers"][0]["server"], &listed["servers"][0]["members"]), (&json!(second), &json!(0)), "{listed}");
    d.fletcher("unmirror", json!({"guild": "41"})).unwrap();
    let done = ctl(&data, json!({"op": "delete-own-server", "server": second})).unwrap();
    assert_eq!(done, json!({"deleted": second, "name": "Guild", "finished": true, "forgot": ["41"]}), "{}", d.log());
}

/// The daemon as it really runs hears a code written to its account 1:1,
/// and answers there: here that Bob doesn't manage the server.
#[test]
fn hears_a_code_written_to_it() {
    let mut d = start();
    let mirror = |id: &str, name: &str| json!({"guild": {"id": id, "name": name}, "channels": [{"id": format!("{id}0"), "name": "general"}]});
    d.fletcher("mirror", mirror("41", "Lantern")).unwrap();
    d.fletcher("unmirror", json!({"guild": "41"})).unwrap();
    d.fletcher("mirror", mirror("42", "Elsewhere")).unwrap();
    // Unbridged, a guild may ask for a server by name: here its old one.
    let mut ask = mirror("41", "Guild");
    ask["attach"] = json!("Lantern");
    let code = d.fletcher("mirror", ask).unwrap()["pending"]["code"].as_str().unwrap().to_string();
    d.fletcher("post", json!({"channel": "420", "id": "900", "author": {"name": "Dee"}, "content": format!("dm-say:{code}")})).unwrap();
    let start = Instant::now();
    loop {
        let sent = std::fs::read_to_string(d.dir.join("sent.jsonl")).unwrap_or_default();
        let to_bob = |l: &str| l.contains("\"to\": \"00000000-0000-4000-8000-00000000000b\"") && l.contains("Only someone who can manage Lantern");
        if sent.lines().any(to_bob) {
            break;
        }
        assert!(start.elapsed() < WAIT, "Bob has no answer:\n{sent}\n{}", d.log());
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
