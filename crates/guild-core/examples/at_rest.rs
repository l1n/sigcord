//! What encrypting messages.redb costs, on a made-up store:
//!   cargo run --release -p guild-core --example at_rest -- [messages] [picture MB]
//! (docs/design/encryption-at-rest.md, What it costs).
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

fn main() {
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

    let measure = |what: &str, file: &Path, v: &Vault| {
        let t = Instant::now();
        let s = Store::open_in(file, v).unwrap();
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
        for c in 0..CHATS {
            s.scan_newest(&chat(c), &mut |m| { hits += usize::from(m.body.contains("lantern")); true });
        }
        let search = ms(t);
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
        println!("{what:9}: open {open:.0} ms, a chat ({page}) {first:.1} ms, a page back {scroll:.2} ms, search all {search:.0} ms ({hits}), a send {send:.2} ms, a 1 MB picture {pics:.2} ms, close {:.0} ms", ms(t));
    };
    let keys = Keys::default();
    after_with(true, Ran::Minute, &place, &keys, "bench");
    let start = Start { place: &place, keys: &keys, db: &None_, back: None, free: None };
    let t = Instant::now();
    let o = open_as(true, &start, "later", &|_, _| {}).unwrap();
    assert_eq!(o.state, State::Encrypted);
    println!("encrypting it, checking it and swapping it in: {:.1} s", ms(t) / 1e3);
    // In turn, so what else the computer is doing falls on both.
    for _ in 0..4 {
        measure("plain", &dir.join("before-encryption/messages.redb"), &Vault::plain());
        measure("encrypted", &file, &o.vault);
    }
    println!("{:.0} MB on disk", std::fs::metadata(&file).unwrap().len() as f64 / 1e6);
    std::fs::remove_dir_all(&dir).unwrap();
}
