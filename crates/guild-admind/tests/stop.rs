//! Stopping `guild-admind` as Fletcher, systemd or a person does: the real
//! daemon on guild-signalcli's fake signal-cli, its stdin a pipe the test
//! holds open (as Fletcher does), then SIGINT or SIGTERM. It must stop
//! cleanly (saved, signal-cli gone, the dev bot's socket removed) and then
//! exit, promptly: Fletcher only sees it gone when the process ends and
//! stdout closes, and starts it again 10 s later.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::WAIT;

const BIN: &str = env!("CARGO_BIN_EXE_guild-admind");
/// Stopped and gone within this. Under the runtime's own 5 s grace
/// (main.rs, STOP_GRACE), so a read that holds the shutdown up fails here
/// rather than hiding behind the grace.
const PROMPT: Duration = Duration::from_secs(4);
/// What Fletcher passes, with `--data` and `--config` (the fake ignores the
/// account and the config).
const FLETCHER: &[&str] = &["--bridge", "--devbot", "--account", "+15550000001"];

struct Daemon {
    child: Child,
    /// Held open, as Fletcher holds it, until the test lets go.
    stdin: Option<ChildStdin>,
    /// Its stdout's lines; disconnected once stdout closes.
    out: mpsc::Receiver<String>,
    err: Arc<Mutex<String>>,
    /// Done once stderr closes.
    err_reader: std::thread::JoinHandle<()>,
    dir: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Daemon {
    fn log(&self) -> String {
        self.err.lock().unwrap().clone()
    }

    fn data(&self) -> PathBuf {
        self.dir.join("data")
    }

    fn logged(&mut self, what: &str) {
        let start = Instant::now();
        while !self.log().contains(what) {
            if let Some(s) = self.child.try_wait().unwrap() {
                panic!("exited ({s}) before logging {what:?}:\n{}", self.log());
            }
            assert!(start.elapsed() < WAIT, "timed out waiting for {what:?}:\n{}", self.log());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The next line on stdout.
    fn line(&self) -> String {
        self.out.recv_timeout(WAIT).unwrap_or_else(|e| panic!("no line on stdout ({e:?}):\n{}", self.log()))
    }

    fn signal_cli(&self) -> u32 {
        std::fs::read_to_string(self.dir.join("signal-cli.pid")).unwrap().trim().parse().unwrap()
    }
}

/// A folder with a short path: the dev bot's socket must fit in about 100
/// bytes.
fn tmp(tag: &str) -> PathBuf {
    let base = std::env::temp_dir();
    let base = if base.as_os_str().len() > 40 { PathBuf::from("/tmp") } else { base };
    let d = base.join(format!("sgstop-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The daemon with these flags and `--data DIR/data`, on the fake
/// signal-cli (which notes its pid), once it says it's up.
fn start(tag: &str, flags: &[&str]) -> Daemon {
    let dir = tmp(tag);
    let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/../guild-signalcli/tests/fake_signal_cli.py");
    let sc = dir.join("signal-cli");
    let pid = dir.join("signal-cli.pid");
    std::fs::write(&sc, format!("#!/bin/sh\necho $$ > '{}'\nexec python3 -I '{fake}' \"$@\"\n", pid.display())).unwrap();
    std::fs::set_permissions(&sc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut child = Command::new(BIN)
        .args(flags)
        .arg("--config")
        .arg(dir.join("signal-cli-config"))
        .arg("--data")
        .arg(dir.join("data"))
        .env("SIGNAL_CLI", &sc)
        .env("RUST_LOG", "info")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take();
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
    let err_reader = std::thread::spawn(move || {
        for l in BufReader::new(se).lines().map_while(Result::ok) {
            let mut e = e.lock().unwrap();
            e.push_str(&l);
            e.push('\n');
        }
    });
    let mut d = Daemon { child, stdin, out, err, err_reader, dir };
    // Logged once SIGINT and SIGTERM are ours to handle.
    d.logged("up; SIGINT or SIGTERM stops it");
    d
}

fn alive(pid: u32) -> bool {
    Command::new("kill").arg("-0").arg(pid.to_string()).stderr(Stdio::null()).status().unwrap().success()
}

/// The bridge answers Fletcher: stdin is being read.
fn bridge_answers(d: &mut Daemon) {
    let ready: serde_json::Value = serde_json::from_str(&d.line()).unwrap();
    assert_eq!(ready["op"], "ready", "{ready}");
    let stdin = d.stdin.as_mut().unwrap();
    stdin.write_all(b"{\"id\": 1, \"op\": \"ping\"}\n").unwrap();
    stdin.flush().unwrap();
    let pong: serde_json::Value = serde_json::from_str(&d.line()).unwrap();
    assert_eq!(pong, serde_json::json!({"re": 1, "ok": {}}));
}

/// Its exit within [`PROMPT`] of `since`, and signal-cli gone with it.
fn exits(d: &mut Daemon, since: Instant, after: &str) -> ExitStatus {
    let sc = d.signal_cli();
    let status = loop {
        if let Some(s) = d.child.try_wait().unwrap() {
            break s;
        }
        assert!(since.elapsed() < PROMPT, "still running {:?} after {after}:\n{}", since.elapsed(), d.log());
        std::thread::sleep(Duration::from_millis(20));
    };
    // Its last lines read.
    let exited = Instant::now();
    while !d.err_reader.is_finished() {
        assert!(exited.elapsed() < PROMPT, "stderr still open after the exit");
        std::thread::sleep(Duration::from_millis(20));
    }
    let gone = Instant::now();
    while alive(sc) {
        assert!(gone.elapsed() < PROMPT, "signal-cli ({sc}) outlived the daemon");
        std::thread::sleep(Duration::from_millis(20));
    }
    status
}

/// SIG`sig` (INT or TERM) with stdin still open: a clean stop, then gone
/// within [`PROMPT`], stdout closed and signal-cli with it.
fn stops_on(mut d: Daemon, sig: &str) {
    assert!(alive(d.signal_cli()), "signal-cli running before the stop");
    let sent = Instant::now();
    assert!(Command::new("kill").arg(format!("-{sig}")).arg(d.child.id().to_string()).status().unwrap().success());
    let status = exits(&mut d, sent, &format!("SIG{sig}, stdin open"));
    // Its own exit, not the signal's default: it went through its stop.
    assert!(status.success(), "{status}:\n{}", d.log());
    let log = d.log();
    assert!(log.contains(&format!("SIG{sig}: stopping")), "{log}");
    assert!(log.contains("saved; exiting"), "{log}");
    // stdout closed: how Fletcher knows.
    loop {
        match d.out.recv_timeout(PROMPT) {
            Ok(_) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => panic!("stdout still open after the exit"),
        }
    }
    assert!(d.stdin.is_some(), "stdin was held open throughout");
}

fn socket(d: &Daemon) -> PathBuf {
    d.data().join("devbot.sock")
}

fn fletchers_bridge(tag: &str, sig: &str) {
    let mut d = start(tag, FLETCHER);
    bridge_answers(&mut d);
    let sock = socket(&d);
    assert!(sock.exists());
    stops_on(d, sig);
    assert!(!sock.exists(), "the dev bot's socket is removed");
}

fn devbot(tag: &str, sig: &str) {
    let d = start(tag, &["--devbot"]);
    let sock = socket(&d);
    assert!(sock.exists());
    stops_on(d, sig);
    assert!(!sock.exists(), "the dev bot's socket is removed");
}

#[test]
fn fletchers_bridge_exits_on_sigint() {
    fletchers_bridge("bint", "INT");
}

#[test]
fn fletchers_bridge_exits_on_sigterm() {
    fletchers_bridge("bterm", "TERM");
}

#[test]
fn devbot_exits_on_sigint() {
    devbot("dint", "INT");
}

#[test]
fn devbot_exits_on_sigterm() {
    devbot("dterm", "TERM");
}

#[test]
fn plain_exits_on_sigint() {
    stops_on(start("pint", &[]), "INT");
}

#[test]
fn plain_exits_on_sigterm() {
    stops_on(start("pterm", &[]), "TERM");
}

/// What it always did, now on its own stdin thread: Fletcher gone (stdin
/// closed) stops it too.
#[test]
fn bridge_stops_when_stdin_closes() {
    let mut d = start("eof", &["--bridge"]);
    bridge_answers(&mut d);
    drop(d.stdin.take());
    let status = exits(&mut d, Instant::now(), "stdin closed");
    assert!(status.success(), "{status}:\n{}", d.log());
    let log = d.log();
    assert!(log.contains("bridge: stdin closed; stopping") && log.contains("saved; exiting"), "{log}");
}
