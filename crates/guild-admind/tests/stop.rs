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
    start_with(tag, flags, &[])
}

/// With these in its and the fake's environment.
fn start_with(tag: &str, flags: &[&str], env: &[(&str, &str)]) -> Daemon {
    start_in(tmp(tag), flags, env)
}

/// In this folder, where another may have been before.
fn start_in(dir: PathBuf, flags: &[&str], env: &[(&str, &str)]) -> Daemon {
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", std::env::var("CARGO_MANIFEST_DIR").unwrap());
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
        .envs(env.iter().copied())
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
/// within [`PROMPT`], stdout closed and signal-cli with it. What it still
/// said on stdout.
fn stops_on(mut d: Daemon, sig: &str) -> Vec<String> {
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
    let mut said = vec![];
    loop {
        match d.out.recv_timeout(PROMPT) {
            Ok(l) => said.push(l),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => panic!("stdout still open after the exit"),
        }
    }
    assert!(d.stdin.is_some(), "stdin was held open throughout");
    said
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

/// Stopped while a post with a photo waits for Signal to have room, and
/// another behind it, as when it's restarted in the middle of a copy. Both
/// go, in order and once, the first as words with a link, and Fletcher, which
/// wouldn't send them again, is told of both.
#[test]
fn what_waits_goes_before_it_stops() {
    let sent = tmp("posts-sent").with_extension("jsonl");
    let mut d = start_with("posts", FLETCHER, &[("FAKE_SIGNAL_ROOM", "0,30"), ("FAKE_SIGNAL_SENT", sent.to_str().unwrap())]);
    bridge_answers(&mut d);
    let photo = d.dir.join("fl-0a0a0a0a0a0a-owl.png");
    std::fs::write(&photo, guild_core::png::draw_emoji(32, 0x3D5AFE, guild_core::png::Face::Eyes)).unwrap();
    let post = |id: u64, files: serde_json::Value| serde_json::json!({"channel": 20 + id % 2, "id": id, "author": {"name": "Dee"}, "content": format!("owl {id}"), "files": files});
    for (id, op, data) in [
        (2, "mirror", serde_json::json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}, {"id": 21, "name": "owls"}]})),
        (3, "post", post(1001, serde_json::json!([{"path": photo}]))),
        (4, "post", post(1002, serde_json::json!([]))),
    ] {
        writeln!(d.stdin.as_mut().unwrap(), "{}", serde_json::json!({"id": id, "op": op, "data": data})).unwrap();
    }
    d.logged("Signal has no room for a message's files (Live)");
    let said: Vec<serde_json::Value> = stops_on(d, "INT").iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    for id in [3, 4] {
        let a = said.iter().find(|v| v["re"] == id).unwrap_or_else(|| panic!("no answer to {id}: {said:?}"));
        assert!(a["ok"]["sent_at"].is_u64(), "{a}");
    }
    let went = std::fs::read_to_string(&sent).unwrap();
    let went: Vec<String> = went.lines().map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["message"].as_str().unwrap().to_string()).filter(|m| m.contains("\nowl ")).collect();
    assert!(went.len() == 2 && went[0].contains("owl 1001\n📎 owl.png") && went[0].ends_with("https://discord.com/channels/1/21/1001") && went[1].ends_with("owl 1002"), "{went:?}");
    let _ = std::fs::remove_file(&sent);
}

/// Stopped while a post is on its way and takes a while: Fletcher still gets
/// its answer, and so knows that it's out.
#[test]
fn a_slow_post_is_answered_before_it_stops() {
    let mut d = start_with("slow", FLETCHER, &[("FAKE_SIGNAL_SLOW", "a slow owl")]);
    bridge_answers(&mut d);
    for (id, op, data) in [
        (2, "mirror", serde_json::json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})),
        (3, "post", serde_json::json!({"channel": 20, "id": 1001, "author": {"name": "Dee"}, "content": "a slow owl"})),
    ] {
        writeln!(d.stdin.as_mut().unwrap(), "{}", serde_json::json!({"id": id, "op": op, "data": data})).unwrap();
    }
    d.logged("a slow send");
    let said = stops_on(d, "INT");
    let answer = said.iter().map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()).find(|v| v["re"] == 3);
    assert!(answer.as_ref().is_some_and(|a| a["ok"]["sent_at"].is_u64()), "{said:?}");
}

/// What comes once it stops isn't begun, not even in the instant after its
/// last answer: on Signal, and the sidecar gone before it has kept that, it
/// would be posted a second time by the next. Nor is it lost: unanswered,
/// it's asked of the next, and goes once. Here one that was halfway through
/// being read when the signal came, and one from after it.
#[test]
fn what_comes_once_it_stops_goes_with_the_next() {
    let dir = tmp("late");
    let (sent, groups) = (dir.join("sent.jsonl"), dir.join("groups.json"));
    let env = [("FAKE_SIGNAL_SLOW", "a slow owl"), ("FAKE_SIGNAL_SENT", sent.to_str().unwrap()), ("FAKE_SIGNAL_KEEP", groups.to_str().unwrap())];
    let post = |id: u64, n: u64, words: &str| format!("{}\n", serde_json::json!({"id": id, "op": "post", "data": {"channel": 20, "id": n, "author": {"name": "Dee"}, "content": words}}));
    let went = || -> Vec<String> {
        let lines = std::fs::read_to_string(&sent).unwrap();
        let all = lines.lines().map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["message"].as_str().unwrap().to_string());
        all.filter_map(|m| m.lines().last().filter(|l| l.ends_with(" owl")).map(Into::into)).collect()
    };
    let answer = |d: &Daemon, id: u64| loop {
        let v: serde_json::Value = serde_json::from_str(&d.line()).unwrap();
        if v["re"] == id {
            break v;
        }
    };

    let mut d = start_in(dir.clone(), FLETCHER, &env);
    bridge_answers(&mut d);
    let mirror = serde_json::json!({"id": 2, "op": "mirror", "data": {"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]}});
    let half = post(4, 1002, "half an owl");
    let (begun, rest) = half.split_at(half.len() / 2);
    let stdin = d.stdin.as_mut().unwrap();
    write!(stdin, "{mirror}\n{}{begun}", post(3, 1001, "a slow owl")).unwrap();
    stdin.flush().unwrap();
    d.logged("a slow send");
    let told = Instant::now();
    assert!(Command::new("kill").arg("-TERM").arg(d.child.id().to_string()).status().unwrap().success());
    d.logged("SIGTERM: stopping");
    assert!(answer(&d, 3)["ok"]["sent_at"].is_u64(), "what it was at is done");
    // It has 0.1 s left. (Gone already, it doesn't get these at all.)
    let _ = d.stdin.as_mut().unwrap().write_all(format!("{rest}{}", post(5, 1003, "a late owl")).as_bytes());
    exits(&mut d, told, "SIGTERM");
    let said: Vec<String> = d.out.iter().collect();
    assert!(!said.iter().any(|l| l.contains("\"re\"")), "{said:?}");
    assert_eq!(went(), ["a slow owl"], "nothing new was begun");

    let mut next = start_in(dir, FLETCHER, &env);
    bridge_answers(&mut next);
    let stdin = next.stdin.as_mut().unwrap();
    write!(stdin, "{}{half}{}", post(3, 1001, "a slow owl"), post(5, 1003, "a late owl")).unwrap();
    assert_eq!(answer(&next, 3)["ok"]["again"], true, "that one it knows");
    for id in [4, 5] {
        let a = answer(&next, id);
        assert!(a["ok"]["sent_at"].is_u64() && a["ok"]["again"].is_null(), "{a}");
    }
    assert_eq!(went(), ["a slow owl", "half an owl", "a late owl"], "each once, in order");
}

/// A card's video isn't waited for, as it may take minutes. Here one has
/// reached Signal when the stop comes, without our knowing yet, and another
/// is asked for after that, which isn't begun. Fletcher asks the next for
/// both: the first goes as the same message again, by its time, which
/// nobody sees twice.
#[test]
fn a_cards_video_is_the_same_message_from_the_next() {
    let dir = tmp("video");
    let (sent, groups, video) = (dir.join("sent.jsonl"), dir.join("groups.json"), dir.join("fl-0a1b2c.mp4"));
    std::fs::write(&video, guild_core::demo::clips::BLINK).unwrap();
    let env = [("FAKE_SIGNAL_SLOW", ".mp4"), ("FAKE_SIGNAL_SENT", sent.to_str().unwrap()), ("FAKE_SIGNAL_KEEP", groups.to_str().unwrap())];
    let link = |n: u64| format!("https://fixupx.com/owl_county_parks/status/{n}");
    let post = |id: u64, n: u64| serde_json::json!({"id": id, "op": "post", "data": {"channel": 20, "id": n, "author": {"name": "Dee"}, "content": link(n), "card": {"url": link(n), "title": "Owls"}}});
    let its_video = |id: u64, n: u64| serde_json::json!({"id": id, "op": "card_video", "data": {"id": n, "url": link(n), "path": video, "gif": false}});
    let videos = || -> Vec<u64> {
        let lines = std::fs::read_to_string(&sent).unwrap();
        lines.lines().map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()).filter(|v| v["message"] == "").map(|v| v["at"].as_u64().unwrap()).collect()
    };
    let gone_at = |d: &Daemon, id: u64| loop {
        let v: serde_json::Value = serde_json::from_str(&d.line()).unwrap();
        if v["re"] == id {
            break v["ok"]["sent_at"].as_u64().unwrap_or_else(|| panic!("{v}"));
        }
    };

    let mut d = start_in(dir.clone(), FLETCHER, &env);
    bridge_answers(&mut d);
    let mirror = serde_json::json!({"id": 2, "op": "mirror", "data": {"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]}});
    writeln!(d.stdin.as_mut().unwrap(), "{mirror}\n{}\n{}", post(3, 1001), post(4, 1002)).unwrap();
    let posts = [gone_at(&d, 3), gone_at(&d, 4)];
    writeln!(d.stdin.as_mut().unwrap(), "{}", its_video(5, 1001)).unwrap();
    d.logged("a slow send");
    let told = Instant::now();
    assert!(Command::new("kill").arg("-TERM").arg(d.child.id().to_string()).status().unwrap().success());
    d.logged("SIGTERM: stopping");
    // (Gone already, it doesn't get this at all.)
    let _ = writeln!(d.stdin.as_mut().unwrap(), "{}", its_video(6, 1002));
    exits(&mut d, told, "SIGTERM");
    let said: Vec<String> = d.out.iter().collect();
    assert!(!said.iter().any(|l| l.contains("\"re\"")), "{said:?}");
    assert_eq!(videos(), [posts[0] + 1], "nothing new was begun");

    let mut next = start_in(dir, FLETCHER, &env);
    bridge_answers(&mut next);
    for (id, n, at) in [(5, 1001, posts[0]), (6, 1002, posts[1])] {
        writeln!(next.stdin.as_mut().unwrap(), "{}", its_video(id, n)).unwrap();
        assert_eq!(gone_at(&next, id), at + 1);
    }
    assert_eq!(videos(), [posts[0] + 1, posts[0] + 1, posts[1] + 1]);
}

/// Killed as soon as it has answered, as Fletcher kills one that hangs: what
/// it was asked for is done in its own copy too, which new members have their
/// past from.
#[test]
fn what_it_has_answered_is_in_its_copy_if_its_killed() {
    let dir = tmp("killed");
    let groups = dir.join("groups.json");
    let env = [("FAKE_SIGNAL_KEEP", groups.to_str().unwrap())];
    let post = |id: u64, words: &str| serde_json::json!({"channel": 20, "id": id, "author": {"name": "Dee"}, "content": words});
    // Each asked of the one after the one that was killed.
    let asked = [
        ("post", post(1001, "an owl"), vec!["an owl"]),
        ("edit", post(1001, "two owls"), vec!["two owls"]),
        ("post", post(1002, "a third"), vec!["two owls", "a third"]),
        ("delete", serde_json::json!({"id": 1001}), vec!["a third"]),
    ];
    let mirror = serde_json::json!({"id": 2, "op": "mirror", "data": {"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]}});
    for (n, (op, data, copy)) in asked.into_iter().enumerate() {
        let mut d = start_in(dir.clone(), FLETCHER, &env);
        bridge_answers(&mut d);
        if n == 0 {
            writeln!(d.stdin.as_mut().unwrap(), "{mirror}").unwrap();
        }
        writeln!(d.stdin.as_mut().unwrap(), "{}", serde_json::json!({"id": 3, "op": op, "data": data})).unwrap();
        let answer = loop {
            let v: serde_json::Value = serde_json::from_str(&d.line()).unwrap();
            if v["re"] == 3 {
                break v;
            }
        };
        d.child.kill().unwrap();
        d.child.wait().unwrap();
        assert!(answer["ok"].is_object() && answer["ok"]["skipped"].is_null(), "{op}: {answer}");
        assert_eq!(in_its_copy(&d), copy, "after the {op}");
        // (Its folder stays for the next.)
        std::mem::forget(d);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The words of Discord's posts on the daemon's disk, oldest first, but for
/// deleted ones.
fn in_its_copy(d: &Daemon) -> Vec<String> {
    use redb::{ReadableDatabase, ReadableTable};
    const MESSAGES: redb::TableDefinition<(&[u8], u64, &str), &[u8]> = redb::TableDefinition::new("messages");
    let db = redb::Database::open(d.data().join("messages.redb")).unwrap();
    let all = db.begin_read().unwrap().open_table(MESSAGES).unwrap();
    let mut posts: Vec<(u64, String)> = all
        .iter()
        .unwrap()
        .map(|r| {
            let (k, v) = r.unwrap();
            (k.value().1, serde_json::from_slice::<serde_json::Value>(v.value()).unwrap())
        })
        .filter(|(_, m)| m["deleted"] != true)
        .filter_map(|(at, m)| Some((at, m["body"].as_str()?.strip_prefix("🪝 Dee\n")?.to_string())))
        .collect();
    posts.sort();
    posts.into_iter().map(|(_, words)| words).collect()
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
