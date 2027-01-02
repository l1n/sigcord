//! The files signal-cli fetches. It keeps each for good, in `attachments`
//! beside its accounts, those of disappearing and view-once messages too. It
//! fetches every message's or none, has them before it tells us of the
//! message, and no call of its own deletes one. So they're deleted here, as
//! soon as nobody needs them (docs/design/bridges.md, What signal-cli keeps).
//!
//! What a message brings is [`Received::came`]'s to sort: most of it (1:1,
//! stories, the pictures of quotes and links) nobody reads, and it goes at
//! once. An event's files are held until whoever takes the events says
//! [`Received::done`]; a control message's, which the client reads for itself,
//! go once they're read. Behind that stand limits on age and size, for what
//! was missed.

use crate::uploads;
use guild_core_signal::backend::BackendEvent;
use guild_core_signal::control;
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// One that nobody holds: it was missed, or is to be read and wasn't. Longer
/// than signal-cli takes for one message's files, which are all there before
/// we hear of any.
const MISSED: Duration = Duration::from_secs(3600);
/// Any file at all: a day longer than one waits to go up again (guild-admind's
/// `bridge/later.rs`).
const OLDEST: Duration = Duration::from_secs(15 * 86_400);
/// All of them together. The oldest go first.
const MOST: u64 = 2 << 30;
/// How often those limits are looked at.
const LOOK: Duration = Duration::from_secs(600);

/// Who still needs a file. The same one can come with several messages.
#[derive(Debug, Default, Clone, Copy)]
struct Need {
    held: u32,
    /// How often it's yet to be read by someone who doesn't say `done`.
    reads: u32,
}

#[derive(Debug)]
pub struct Received {
    folder: PathBuf,
    /// Whether all of the folder is one account's, so what we don't know can
    /// go too. If not, only files go that were named to us.
    ours: bool,
    needs: Mutex<HashMap<String, Need>>,
}

impl Received {
    /// Those of the signal-cli folder `config` (its default if None).
    pub async fn new(config: Option<&Path>) -> io::Result<Received> {
        let folder = uploads::folder(config)?.join("attachments");
        let ours = uploads::accounts_in(config).await.is_ok_and(|n| n == 1);
        if !ours {
            tracing::info!("signal-cli's folder isn't one account's alone: files we don't know of stay there");
        }
        if std::fs::symlink_metadata(&folder).is_ok_and(|m| !m.is_dir()) {
            tracing::warn!("signal-cli's attachments are somewhere else than in its folder: what it receives stays there");
        }
        Ok(Received { folder, ours, needs: Default::default() })
    }

    /// Before signal-cli starts: of what's left from before, only files that
    /// still wait (each to be [`Received::done`]) stay.
    pub fn start(&self, waiting: impl IntoIterator<Item = String>) {
        waiting.into_iter().for_each(|id| self.hold(&id));
        let gone: Vec<File> = self.files().into_iter().filter(|f| !self.needed(&f.id())).collect();
        self.remove_all(gone, "left from before");
    }

    /// An envelope has come, with files. `events`: those of it that whoever
    /// takes our events gets. `read`: somebody reads all of them besides.
    pub(crate) fn came(&self, envelope: &Value, events: &[BackendEvent], read: bool) {
        let mut named = vec![];
        names(envelope, &mut named);
        if named.is_empty() {
            return;
        }
        {
            let mut needs = self.needs.lock().unwrap();
            for ev in events {
                let BackendEvent::Message { body, attachments, .. } = ev else { continue };
                for a in attachments {
                    let n = needs.entry(a.id.clone()).or_default();
                    match control::is_control_body(body) {
                        true => n.reads += 1,
                        false => n.held += 1,
                    }
                }
            }
            if read {
                for id in &named {
                    needs.entry(id.to_string()).or_default().reads += 1;
                }
            }
        }
        for id in named {
            self.remove_unneeded(id);
        }
    }

    /// Somebody needs it, until they say it's [`Received::done`].
    pub fn hold(&self, id: &str) {
        self.needs.lock().unwrap().entry(id.to_string()).or_default().held += 1;
    }

    /// One that was held, by an event or otherwise, isn't needed for that any
    /// more.
    pub fn done(&self, id: &str) {
        self.less(id, |n| n.held = n.held.saturating_sub(1));
    }

    /// signal-cli has given somebody this one.
    pub(crate) fn was_read(&self, id: &str) {
        self.less(id, |n| n.reads = n.reads.saturating_sub(1));
    }

    fn less(&self, id: &str, by: impl FnOnce(&mut Need)) {
        {
            let mut needs = self.needs.lock().unwrap();
            let Some(n) = needs.get_mut(id) else { return };
            by(n);
            if n.held + n.reads == 0 {
                needs.remove(id);
            }
        }
        self.remove_unneeded(id);
    }

    fn needed(&self, id: &str) -> bool {
        // (A file's small picture, `ID.preview`, needs nobody: nobody reads it.)
        self.needs.lock().unwrap().contains_key(id)
    }

    fn remove_unneeded(&self, id: &str) {
        for name in [id.to_string(), format!("{id}.preview")] {
            if self.needed(&name) {
                continue;
            }
            match self.remove(name.as_ref()) {
                // It never came, or has no such picture.
                Err(e) if e.kind() != io::ErrorKind::NotFound => tracing::warn!("a received file stays: {e}"),
                _ => {}
            }
        }
    }

    /// Delete the one called so. Whoever sent it had a say in that name (its
    /// ending is theirs), so it's taken only for a file's right there.
    fn remove(&self, name: &OsStr) -> io::Result<()> {
        let mut parts = Path::new(name).components();
        let plain = matches!((parts.next(), parts.next()), (Some(Component::Normal(one)), None) if one == name);
        if !plain {
            return Err(io::Error::other("that's no file of signal-cli's"));
        }
        if !self.there() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let file = self.folder.join(name);
        // A link is no file of signal-cli's either.
        match std::fs::symlink_metadata(&file)?.is_file() {
            true => std::fs::remove_file(file),
            false => Err(io::Error::other("that's no file")),
        }
    }

    /// Whether the folder is there, and a folder: not a link to another.
    fn there(&self) -> bool {
        std::fs::symlink_metadata(&self.folder).is_ok_and(|m| m.is_dir())
    }

    /// All there are, if they're all the account's.
    fn files(&self) -> Vec<File> {
        if !self.ours || !self.there() {
            return vec![];
        }
        let Ok(dir) = std::fs::read_dir(&self.folder) else { return vec![] };
        let of = |f: std::fs::DirEntry| {
            // (Of a link, this is the link's own.)
            let m = f.metadata().ok().filter(|m| m.is_file())?;
            Some(File { name: f.file_name(), size: m.len(), at: m.modified().ok()? })
        };
        dir.flatten().filter_map(of).collect()
    }

    fn remove_all(&self, files: Vec<File>, why: &str) {
        let (mut n, mut bytes) = (0, 0);
        for f in files {
            match self.remove(&f.name) {
                Ok(()) => (n, bytes) = (n + 1, bytes + f.size),
                Err(e) => tracing::warn!("a received file stays: {e}"),
            }
        }
        if n > 0 {
            tracing::info!("deleted {n} files that signal-cli had received ({} KB): {why}", bytes.div_ceil(1024));
        }
    }

    /// The limits, as of `now`.
    fn tidy(&self, now: SystemTime) {
        let mut all = self.files();
        all.sort_by_key(|f| f.at);
        let age = |f: &File| now.duration_since(f.at).unwrap_or_default();
        // One that's yet to be read isn't held: an hour was time enough.
        let held = |f: &File| self.needs.lock().unwrap().get(&*f.id()).is_some_and(|n| n.held > 0);
        let (old, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|f| age(f) > if held(f) { OLDEST } else { MISSED });
        let mut over = rest.iter().map(|f| f.size).sum::<u64>().saturating_sub(MOST);
        let big = rest.into_iter().take_while(|f| {
            let goes = over > 0;
            over = over.saturating_sub(f.size);
            goes
        });
        let (old, big): (Vec<_>, Vec<_>) = (old, big.collect());
        for f in old.iter().chain(&big) {
            self.needs.lock().unwrap().remove(&*f.id());
        }
        self.remove_all(old, "too old");
        self.remove_all(big, "too much");
    }

    /// Look at the limits every so often, for as long as signal-cli runs.
    pub(crate) async fn watch(self: Arc<Self>) {
        loop {
            tokio::time::sleep(LOOK).await;
            let here = self.clone();
            let _ = tokio::task::spawn_blocking(move || here.tidy(SystemTime::now())).await;
        }
    }
}

struct File {
    name: OsString,
    size: u64,
    at: SystemTime,
}

impl File {
    /// What signal-cli calls it.
    fn id(&self) -> std::borrow::Cow<'_, str> {
        self.name.to_string_lossy()
    }
}

/// The ids of all files an envelope names, wherever in it: signal-cli's
/// `JsonAttachment` is the one thing in it with a `contentType` and an `id`.
fn names<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::Object(o) => {
            if let (Some(_), Some(Value::String(id))) = (o.get("contentType"), o.get("id")) {
                out.push(id);
            }
            o.values().for_each(|v| names(v, out));
        }
        Value::Array(a) => a.iter().for_each(|v| names(v, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core_signal::backend::{Attachment, MessageMeta};
    use guild_core_signal::ids::{Aci, GroupId};
    use serde_json::json;

    /// signal-cli's folder with so many accounts in it, and these files.
    async fn folder(accounts: usize, files: &[&str]) -> (PathBuf, Received) {
        let dir = std::env::temp_dir().join(format!("sg-received-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::create_dir_all(dir.join("attachments/folder")).unwrap();
        let list: Vec<Value> = (0..accounts).map(|i| json!({"path": i.to_string(), "environment": "LIVE", "number": null, "uuid": null})).collect();
        std::fs::write(dir.join("data/accounts.json"), json!({"accounts": list, "version": 2}).to_string()).unwrap();
        for f in files {
            std::fs::write(dir.join("attachments").join(f), b"x").unwrap();
        }
        let r = Received::new(Some(&dir)).await.unwrap();
        (dir, r)
    }

    fn there(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir.join("attachments")).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    fn message(body: &str, files: &[&str]) -> BackendEvent {
        let attachments = files.iter().map(|id| Attachment { id: id.to_string(), ..Default::default() }).collect();
        BackendEvent::Message { group: GroupId([7; 32]), author: Aci("a".into()), sent_at: 1, body: body.into(), quote: None, sticker: None, attachments, edit_of: None, meta: MessageMeta::default() }
    }

    /// A file as signal-cli names one in its JSON.
    fn file(id: &str) -> Value {
        json!({"contentType": "image/jpeg", "filename": null, "id": id, "size": 1, "width": null, "height": null, "caption": null, "uploadTimestamp": null, "isVoiceNote": false})
    }

    /// Nothing but a plain file right in the folder can go, whatever it's
    /// called: no folder, no link, nothing elsewhere, and nothing at all if
    /// the folder is a link to somewhere.
    #[tokio::test]
    async fn only_a_file_right_there_goes() {
        let (dir, r) = folder(1, &["aB3_-x.png", "an odd;näme \u{202e}gpj.\n", ".hidden", "folder/x", "-rf"]).await;
        std::fs::write(dir.join("data.png"), b"x").unwrap();
        std::os::unix::fs::symlink(dir.join("data.png"), dir.join("attachments/link.png")).unwrap();
        std::os::unix::fs::symlink(dir.join("data"), dir.join("attachments/link")).unwrap();
        let up = dir.join("data.png").to_string_lossy().into_owned();
        for id in ["", ".", "..", "/", "../data.png", "x/../../data.png", up.as_str(), "./aB3_-x.png", "aB3_-x.png/", "folder/x", "folder", "link.png", "link", "link/accounts.json", "gone.png", "a\0b"] {
            assert!(r.remove(id.as_ref()).is_err(), "{id:?}");
        }
        assert_eq!(there(&dir).len(), 7);
        r.remove("aB3_-x.png".as_ref()).unwrap();
        r.start([]);
        assert_eq!(there(&dir), ["folder", "link", "link.png"], "every file, and no more");
        assert!(dir.join("attachments/folder/x").exists() && dir.join("data.png").exists() && dir.join("data/accounts.json").exists());

        std::fs::rename(dir.join("attachments"), dir.join("pictures")).unwrap();
        std::os::unix::fs::symlink(dir.join("pictures"), dir.join("attachments")).unwrap();
        std::fs::write(dir.join("pictures/mine.png"), b"x").unwrap();
        r.start([]);
        r.hold("mine.png");
        r.done("mine.png");
        r.tidy(SystemTime::now() + OLDEST * 2);
        assert!(dir.join("pictures/mine.png").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What nobody reads goes as it comes, whichever part of a message it's
    /// in; the rest once the last one who needs it is done.
    #[tokio::test]
    async fn a_file_goes_once_nobody_needs_it() {
        let (dir, r) = folder(1, &["photo", "photo.preview", "quoted", "card", "face", "long", "other"]).await;
        let env = json!({"sourceUuid": "a", "timestamp": 1, "dataMessage": {"timestamp": 1, "message": "hi",
            "quote": {"id": 900, "text": "", "attachments": [{"contentType": "image/png", "filename": "id", "thumbnail": file("quoted")}]},
            "previews": [{"url": "", "title": "", "description": "", "image": file("card")}],
            "contacts": [{"name": {}, "avatar": {"attachment": file("face"), "isProfile": false}}],
            "attachments": [file("photo"), file("long"), file("never came"), file("../data/accounts.json")]}});
        r.came(&env, &[message("hi", &["photo"])], false);
        assert_eq!(there(&dir), ["folder", "other", "photo"]);
        assert!(dir.join("data/accounts.json").exists());
        // Another message with the same file, which is passed on first.
        r.came(&json!({"dataMessage": {"attachments": [file("photo")]}}), &[message("again", &["photo"])], false);
        r.done("photo");
        r.was_read("photo");
        assert_eq!(there(&dir), ["folder", "other", "photo"]);
        r.done("photo");
        r.done("photo");
        r.done("other");
        assert_eq!(there(&dir), ["folder", "other"], "never one that wasn't held");

        // A story's, one in a transcript of our own, and a 1:1 message's.
        for (i, env) in [json!({"storyMessage": {"allowsReplies": true, "fileAttachment": file("f0")}}), json!({"syncMessage": {"sentMessage": {"attachments": [file("f1")]}}}), json!({"dataMessage": {"message": "psst", "attachments": [file("f2")]}})].iter().enumerate() {
            std::fs::write(dir.join(format!("attachments/f{i}")), b"x").unwrap();
            r.came(env, &[], false);
            assert_eq!(there(&dir), ["folder", "other"]);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A control message's file is the client's to read, and a debug log's the
    /// dev bot's: gone once that's done.
    #[tokio::test]
    async fn one_to_be_read_goes_once_it_was() {
        let (dir, r) = folder(1, &["page", "log"]).await;
        let control = control::encode(&control::ControlEvent::HistoryRequest { groups: vec![], id: "x".into(), key: String::new(), before: 1 }).remove(0);
        r.came(&json!({"dataMessage": {"attachments": [file("page")]}}), &[message(&control, &["page"])], false);
        r.came(&json!({"dataMessage": {"attachments": [file("log")]}}), &[], true);
        r.done("log");
        assert_eq!(there(&dir), ["folder", "log", "page"]);
        r.was_read("page");
        assert_eq!(there(&dir), ["folder", "log"]);
        r.was_read("log");
        assert_eq!(there(&dir), ["folder"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Behind all that: an hour for one that nobody holds, two weeks and a day
    /// for any, and so much for them all.
    #[tokio::test]
    async fn limits_take_what_was_missed() {
        let (dir, r) = folder(1, &["missed", "unread", "waits"]).await;
        r.came(&json!({"dataMessage": {"attachments": [file("unread")]}}), &[], true);
        r.hold("waits");
        let later = |d: Duration| r.tidy(SystemTime::now() + d);
        later(MISSED - Duration::from_secs(60));
        assert_eq!(there(&dir), ["folder", "missed", "unread", "waits"]);
        later(MISSED + Duration::from_secs(60));
        assert_eq!(there(&dir), ["folder", "waits"]);
        later(OLDEST - Duration::from_secs(60));
        assert_eq!(there(&dir), ["folder", "waits"]);
        later(OLDEST + Duration::from_secs(60));
        assert_eq!(there(&dir), ["folder"]);

        // Files of half of it and a bit more, with nothing in them.
        for (i, name) in ["first", "second", "third"].iter().enumerate() {
            let f = std::fs::File::create(dir.join("attachments").join(name)).unwrap();
            f.set_len(MOST / 2 + 1).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(60 - i as u64)).unwrap();
            r.hold(name);
        }
        later(Duration::ZERO);
        assert_eq!(there(&dir), ["folder", "third"], "the oldest first, held or not");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// With another account in the same folder, what isn't known to be ours
    /// stays.
    #[tokio::test]
    async fn another_accounts_files_stay() {
        for accounts in [0, 2] {
            let (dir, r) = folder(accounts, &["ours", "theirs"]).await;
            r.start([]);
            r.tidy(SystemTime::now() + OLDEST * 2);
            assert_eq!(there(&dir), ["folder", "ours", "theirs"]);
            r.came(&json!({"dataMessage": {"attachments": [file("ours")]}}), &[], false);
            assert_eq!(there(&dir), ["folder", "theirs"]);
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
