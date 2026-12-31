//! What encrypting messages.redb costs, on a made-up store:
//!   cargo run --release -p guild-core --example at_rest -- [messages] [picture MB]
//! (docs/design/encryption-at-rest.md, What it costs), and with redb's cache
//! at several sizes (picture-memory.md, Core's own).
use guild_core::at_rest::{after_with, open_as, KeyStore, Place, Ran, SignalDb, Start, State, Trouble, Vault};
use guild_core::engine::StoredMessage;
use guild_core::ids::GroupId;
use guild_core::store::{MessageSource, Store, StoreOp};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Default)]
struct Keys(Mutex<HashMap<String, Vec<u8>>>);
impl KeyStore for Keys {
    fn load(&self, n: &str) -> Result<Option<Vec<u8>>, Trouble> {
        Ok(self.0.lock().unwrap().get(n).cloned())
    }
    fn store(&self, n: &str, b: &[u8]) -> Result<(), Trouble> {
        self.0.lock().unwrap().insert(n.into(), b.into());
        Ok(())
    }
    fn remove(&self, _: &str) -> Result<(), Trouble> {
        Ok(())
    }
}
struct None_;
impl SignalDb for None_ {
    fn seal(&self, _: &Path, _: &Path, _: &str, _: &dyn Fn(u64)) -> anyhow::Result<()> {
        unreachable!("no Signal database here")
    }
}

const CHATS: u64 = 50;
fn chat(i: u64) -> GroupId {
    let mut g = [3u8; 32];
    g[..8].copy_from_slice(&i.to_le_bytes());
    GroupId(g)
}
fn msg(at: u64) -> StoredMessage {
    let words = ["owl", "lighthouse", "tonight", "bring", "the", "map", "and", "a", "lantern", "north", "window", "quiet"];
    let body: Vec<&str> = (0..14).map(|k| words[((at.wrapping_mul(2654435761) >> (k % 24)) % 12) as usize]).collect();
    serde_json::from_value(serde_json::json!({ "author": format!("{:08x}-0000-4000-8000-000000000000", at % 40), "sent_at": at, "received_at": at, "body": format!("{} {at}", body.join(" ")) })).unwrap()
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// This process, as the Mac counts it against us. 0 elsewhere.
fn footprint_mb() -> f64 {
    let out = std::process::Command::new("footprint").arg(std::process::id().to_string()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let mut words = out.split("Footprint: ").nth(1).unwrap_or_default().split_whitespace();
    let n: f64 = words.next().and_then(|n| n.parse().ok()).unwrap_or(0.);
    n * match words.next() { Some("GB") => 1024., Some("KB") => 1. / 1024., _ => 1. }
}

/// What a store takes in memory after a search through all of it and its
/// pictures, in a process of its own (a Mac's allocator keeps what the last
/// one freed). Plain: redb's cache is above the encryption.
fn held(file: &Path, cache: Option<usize>, mb: u64) {
    let start = footprint_mb();
    let s = Store::open_holding(file, &Vault::plain(), cache).unwrap();
    let opened = footprint_mb() - start;
    let mut n = 0;
    for c in 0..CHATS {
        s.scan_newest(&chat(c), &mut |_| { n += 1; true });
    }
    let searched = footprint_mb() - start;
    for i in 0..mb {
        s.blob(&format!("a:{i}")).unwrap();
    }
    println!("cache {:>7}: {opened:.0} MB opened, {searched:.0} once {n} messages are searched, {:.0} once {mb} MB of pictures are read", size(cache), footprint_mb() - start);
}

fn size(cache: Option<usize>) -> String {
    cache.map_or("redb's".into(), |c| format!("{} MB", c >> 20))
}

const CACHES: [Option<usize>; 4] = [None, Some(128 << 20), Some(32 << 20), Some(8 << 20)];

fn main() {
    if let [_, what, file, cache, mb] = &std::env::args().collect::<Vec<_>>()[..] {
        assert_eq!(what, "held");
        return held(Path::new(file), CACHES[cache.parse::<usize>().unwrap()], mb.parse().unwrap());
    }
    let args: Vec<u64> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let (n, mb) = (*args.first().unwrap_or(&1_000_000), *args.get(1).unwrap_or(&500));
    let dir = std::env::temp_dir().join(format!("sg-at-rest-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let place = Place { db: dir.join("store.db"), data: dir.clone() };
    let file = dir.join("messages.redb");
    let s = Store::open(&file).unwrap();
    for from in (0..n).step_by(20_000) {
        s.write(&(from..(from + 20_000).min(n)).map(|i| StoreOp::Message { group: chat(i % CHATS), msg: msg(i + 1) }).collect::<Vec<_>>(), true).unwrap();
    }
    let mut x = 1u64;
    let pic: Vec<u8> = (0..1 << 20).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1); (x >> 56) as u8 }).collect();
    for i in 0..mb {
        s.put_blob(&format!("a:{i}"), &pic, u64::MAX / 4).unwrap();
    }
    s.write(&[], true).unwrap();
    drop(s);
    println!("{n} messages in {CHATS} chats, {mb} MB of pictures: {:.0} MB on disk", std::fs::metadata(&file).unwrap().len() as f64 / 1e6);

    let measure = |what: &str, file: &Path, v: &Vault, cache: Option<usize>| {
        let t = Instant::now();
        let s = Store::open_holding(file, v, cache).unwrap();
        let open = ms(t);
        let t = Instant::now();
        let page = s.recent(&chat(1), None, 300).len();
        let first = ms(t);
        // Back through one chat, a page at a time.
        let (mut before, mut pages, t) = (None, 0, Instant::now());
        while pages < 40 {
            let p = s.recent(&chat(2), before.as_ref().map(|(a, b)| (*a, b)), 50);
            let Some(f) = p.first() else { break };
            before = Some((f.sent_at, f.author.clone()));
            pages += 1;
        }
        let scroll = ms(t) / f64::from(pages.max(1));
        let t = Instant::now();
        let mut hits = 0;
        let mut search_all = || {
            for c in 0..CHATS {
                s.scan_newest(&chat(c), &mut |m| { hits += usize::from(m.body.contains("lantern")); true });
            }
        };
        search_all();
        let search = ms(t);
        let t = Instant::now();
        search_all();
        let again = ms(t);
        let t = Instant::now();
        for i in 0..100 {
            s.write(&[StoreOp::Message { group: chat(1), msg: msg(n + 1000 + i) }], true).unwrap();
        }
        let send = ms(t) / 100.;
        let t = Instant::now();
        for i in 0..mb.min(50) {
            s.blob(&format!("a:{i}")).unwrap();
        }
        let pics = ms(t) / mb.clamp(1, 50) as f64;
        let t = Instant::now();
        drop(s);
        println!("{what:9}, cache {:>7}: open {open:.0} ms, a chat ({page}) {first:.1} ms, a page back {scroll:.2} ms, search all {search:.0} ms ({hits}) and again {again:.0} ms, a send {send:.2} ms, a 1 MB picture {pics:.2} ms, close {:.0} ms", size(cache), ms(t));
    };
    let keys = Keys::default();
    after_with(true, Ran::Minute, &place, &keys, "bench");
    let start = Start { place: &place, keys: &keys, db: &None_, back: None, free: None };
    let t = Instant::now();
    let o = open_as(true, &start, "later", &|_, _| {}).unwrap();
    assert_eq!(o.state, State::Encrypted);
    println!("encrypting it, checking it and swapping it in: {:.1} s", ms(t) / 1e3);
    // In turn, so what else the computer is doing falls on both.
    for _ in 0..3 {
        measure("plain", &dir.join("before-encryption/messages.redb"), &Vault::plain(), None);
        for cache in CACHES {
            measure("encrypted", &file, &o.vault, cache);
        }
    }
    for i in 0..CACHES.len() {
        let me = std::env::current_exe().unwrap();
        let done = std::process::Command::new(me).arg("held").arg(dir.join("before-encryption/messages.redb")).args([i.to_string(), mb.to_string()]).status();
        assert!(done.unwrap().success());
    }
    println!("{:.0} MB on disk", std::fs::metadata(&file).unwrap().len() as f64 / 1e6);
    std::fs::remove_dir_all(&dir).unwrap();
}
