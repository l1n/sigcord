//! Files that Signal has deleted, had again and given again
//! (docs/design/files-again.md). Who may ask whom and what's due is
//! engine/files_again.rs's; here files are fetched, proved, uploaded and
//! kept, off the event loop.

use super::*;
use crate::auto_download::Connection;
use crate::files_again::{self as again, AgainView, Found, Seal, Standing};
use crate::store::short;

/// A message that a file came before is stored in this long.
const STORED_WITHIN: Duration = Duration::from_secs(60);
/// The bridge gets its file from Discord in this long, or not at all.
const SOURCE_WAIT: Duration = Duration::from_secs(120);

/// Files that aren't here but can be fetched again from elsewhere, the very
/// same bytes as were uploaded: the bridge's, from Discord.
#[async_trait::async_trait]
pub trait FileSource: Send + Sync + 'static {
    /// The `index`th file of a message, or nothing.
    async fn file(&self, message: &MessageRef, index: usize, file: &Attachment) -> Option<Vec<u8>>;
}

#[derive(Default)]
pub(super) struct State {
    /// Something's asked for: look what's due.
    due: tokio::sync::Notify,
    /// Files sent, or sharing turned on: look for seals.
    seals: tokio::sync::Notify,
    /// Held by whatever goes up for others, and by what comes back.
    up: tokio::sync::Mutex<()>,
    down: tokio::sync::Mutex<()>,
    /// Being fetched from their new places.
    taking: Mutex<HashSet<String>>,
    source: Mutex<Option<Arc<dyn FileSource>>>,
    /// Seals of files whose messages aren't stored yet: a photo is drawn
    /// as it arrives.
    early: Mutex<Vec<(std::time::Instant, String, [u8; 32], Seal)>>,
}

/// A request for files we have.
struct Job {
    server: ServerId,
    control: GroupId,
    who: Aci,
    id: String,
    key: String,
}

/// A file of one.
struct Have {
    n: u32,
    of: String,
    mark: [u8; 32],
    seal: Seal,
}

/// How a file had from `from` went.
enum Got {
    File(Vec<u8>),
    /// Nothing there, or another file (`true`).
    Bad(bool),
    Failed(BackendError),
}

impl Client {
    // ---------------------------------------------------------- what's here

    /// A file's bytes: as it's here, or from Signal, or where someone
    /// uploaded it again. [`ClientError::Gone`] if Signal has deleted it,
    /// and then its server's members are asked for it, with others wanted
    /// about now; [`Client::file_again`] says how that stands.
    pub async fn attachment(&self, id: &str) -> CResult<Vec<u8>> {
        let _seen = self.on_screen(id).await;
        let r = self.file_or_gone(id).await;
        if matches!(r, Err(ClientError::Gone)) {
            self.ask_by_itself(id);
        }
        r
    }

    /// [`Client::attachment`], and nobody's asked.
    pub(super) async fn file_or_gone(&self, id: &str) -> CResult<Vec<u8>> {
        if let Some(b) = self.sending_file(id).or_else(|| self.scheduled_file(id)) {
            return b;
        }
        if let Some(b) = self.cached_blob(&format!("a:{id}")) {
            return Ok(b);
        }
        if let Some(b) = self.kept_file(id) {
            return Ok(b);
        }
        // A backend that can't prove a file the same has no others asked.
        let known = self.inner.backend.file_mark(id).is_some();
        let was = self.store().filter(|_| known).and_then(|s| s.again(id)).unwrap_or_default();
        if let Some(at) = was.id {
            return match self.fetch_from(id, &at).await {
                Got::File(b) => Ok(b),
                Got::Bad(_) => {
                    self.set_again(id, |a| (a.id, a.gone) = (None, now_ms()));
                    Err(ClientError::Gone)
                }
                Got::Failed(e) => Err(e.into()),
            };
        }
        let old = known && self.inner.backend.file_uploaded_at(id).is_some_and(|at| now_ms() > at.saturating_add(again::SURELY_GONE));
        if was.gone > 0 {
            return Err(ClientError::Gone);
        }
        if old && self.is_a_messages(id).await {
            self.is_gone(id);
            return Err(ClientError::Gone);
        }
        match self.fetch_from(id, id).await {
            Got::File(b) => Ok(b),
            Got::Failed(e) => Err(e.into()),
            Got::Bad(true) => Err(BackendError::WrongFile.into()),
            Got::Bad(false) if known && self.is_a_messages(id).await => {
                self.is_gone(id);
                Err(ClientError::Gone)
            }
            // Not translated: what wasn't found, for the log.
            Got::Bad(false) => Err(BackendError::NotFound("attachment".into()).into()),
        }
    }

    /// Signal has deleted it, and nobody had found that out.
    fn is_gone(&self, id: &str) {
        self.set_again(id, |a| a.gone = now_ms());
        self.file_news(id);
    }

    /// Fetch a file from where `from` says it is, and keep it as `id`.
    async fn fetch_from(&self, id: &str, from: &str) -> Got {
        match self.inner.cdn.fetch("attachment", self.inner.backend.attachment_sealed(from)).await {
            Ok((b, seal)) => {
                self.keep_blob(&format!("a:{id}"), &b);
                if let (Some(seal), Some(mark)) = (seal, self.inner.backend.file_mark(from)) {
                    self.note_seal(id, Some((&mark, seal)));
                }
                Got::File(b)
            }
            Err(BackendError::NotFound(_)) => Got::Bad(false),
            Err(BackendError::WrongFile) => Got::Bad(true),
            Err(e) => Got::Failed(e),
        }
    }

    /// Whether a file is one of a message's own, which others can be asked
    /// for. It may have come a moment ago and not be in the store yet.
    async fn is_a_messages(&self, id: &str) -> bool {
        let of = short(id);
        let look = |c: &Client| c.inner.engine.lock().unwrap().file_message(&of).is_some();
        if look(self) {
            return true;
        }
        let c = self.clone();
        let _ = tokio::task::spawn_blocking(move || c.flush(false)).await;
        look(self)
    }

    fn set_again(&self, id: &str, change: impl FnOnce(&mut crate::store::again::Again)) {
        if let Some(Err(e)) = self.store().map(|s| s.set_again(id, change)) {
            tracing::warn!("{e}");
        }
    }

    fn note_seal(&self, id: &str, seal: Option<(&[u8; 32], Seal)>) {
        match (self.store().map(|s| s.keep_seal(id, seal)), seal) {
            (Some(Ok(false)), Some((mark, seal))) => self.inner.again.early.lock().unwrap().push((std::time::Instant::now(), id.to_string(), *mark, seal)),
            (Some(Err(e)), _) => tracing::warn!("{e}"),
            _ => {}
        }
    }

    /// Messages were stored: those whose files had come already.
    pub(super) fn note_early_seals(&self) {
        let early = std::mem::take(&mut *self.inner.again.early.lock().unwrap());
        let Some(store) = self.store() else { return };
        let left = early.into_iter().filter(|(at, id, mark, seal)| at.elapsed() < STORED_WITHIN && matches!(store.keep_seal(id, Some((mark, *seal))), Ok(false)));
        let left: Vec<_> = left.collect();
        self.inner.again.early.lock().unwrap().extend(left);
    }

    /// What messages' files were uploaded with, from whoever uploaded them
    /// beside the app: the bridge, once the messages are here. Whether
    /// they're kept.
    pub fn keep_seals(&self, all: impl IntoIterator<Item = (String, Seal)>) -> bool {
        let all: Vec<_> = all.into_iter().filter_map(|(id, seal)| Some((self.inner.backend.file_mark(&id)?, id, seal))).map(|(mark, id, seal)| (id, mark, seal)).collect();
        if all.is_empty() {
            return true;
        }
        self.flush(false);
        match self.store().map(|s| s.keep_seals(&all)) {
            Some(Ok(n)) => {
                tracing::info!("{n} files can be given again");
                true
            }
            Some(Err(e)) => {
                tracing::warn!("{e}");
                false
            }
            None => false,
        }
    }

    /// Where files come from that are asked of us and aren't here.
    pub fn files_from(&self, source: Arc<dyn FileSource>) {
        *self.inner.again.source.lock().unwrap() = Some(source);
    }

    /// Whether this device gives files to members who ask.
    pub fn set_share_files(&self, on: bool) {
        if self.inner.engine.lock().unwrap().set_share_files(on) && on {
            self.inner.again.seals.notify_one();
        }
    }

    // --------------------------------------------------------------- asking

    /// What the box of a file says that Signal has deleted; None: it's
    /// here, or nobody has found it gone. Again at [`Change::File`].
    pub fn file_again(&self, id: &str) -> Option<AgainView> {
        let store = self.store()?;
        store.again(id).filter(|a| a.gone > 0)?;
        if self.is_here(id) {
            return None;
        }
        let of = short(id);
        if self.inner.again.taking.lock().unwrap().contains(&of) {
            return Some(again::words(Standing::Coming));
        }
        let e = self.inner.engine.lock().unwrap();
        if let Some(s) = e.file_asked(&of) {
            return Some(again::words(s));
        }
        // After the engine: what ended there was kept first (`files_loop`).
        let a = store.again(id)?;
        // Somewhere it can be had from: an ordinary download.
        if a.id.is_some() {
            return None;
        }
        let phone_only = e.file_server(&of).is_none();
        let asked = if phone_only { a.no_phone > 0 } else { a.nobody > 0 };
        Some(again::words(if asked { Standing::Nobody { phone_only } } else { Standing::NotAsked { phone_only } }))
    }

    /// One that's drawn, or wanted in passing: the members are asked, if
    /// nobody has said lately that they haven't got it.
    fn ask_by_itself(&self, id: &str) {
        let Some(mark) = self.inner.backend.file_mark(id) else { return };
        let of = short(id);
        let was = {
            let mut e = self.inner.engine.lock().unwrap();
            let was = e.file_asked(&of).is_some();
            // After the engine: what ended there was kept first (`files_loop`).
            let nobody = self.store().and_then(|s| s.again(id)).map_or(0, |a| a.nobody);
            if nobody > 0 && now_ms() < nobody.saturating_add(self.inner.opts.files_again.again) {
                return;
            }
            let Some(server) = e.file_server(&of) else { return };
            e.want_file(server, &of, mark, false);
            was
        };
        // Always: the loop may have seen nothing to wait for just before.
        self.inner.again.due.notify_one();
        if !was {
            self.file_news(id);
        }
    }

    /// Someone pressed for a file that's gone: our own phone is asked, and
    /// the members if it says nothing.
    pub fn ask_for_file(&self, id: &str) {
        let Some(mark) = self.inner.backend.file_mark(id) else { return };
        let of = short(id);
        let target = {
            let mut e = self.inner.engine.lock().unwrap();
            let Some(target) = e.file_message(&of) else { return };
            let server = e.file_server(&of);
            e.asked_phone(target.clone(), &of, mark, server);
            target
        };
        self.file_news(id);
        let (c, id) = (self.clone(), id.to_string());
        self.inner.rt.spawn(async move {
            if let Err(e) = c.inner.backend.ask_phone(&target).await {
                // Not sent: no use waiting for it.
                tracing::info!("couldn't ask our phone for a file: {}", crate::cdn::kind(&e));
                c.inner.engine.lock().unwrap().phone_cant(&short(&id));
            }
            c.inner.again.due.notify_one();
        });
    }

    fn file_news(&self, id: &str) {
        self.emit(vec![Change::File { id: id.to_string() }]);
    }

    /// Sends the requests that are due, and says of those nobody answered
    /// that nobody has them.
    pub(super) async fn files_loop(&self) {
        while !self.stopped() {
            let due = self.inner.engine.lock().unwrap().files_due();
            for (ofs, phone) in [(&due.nobody, false), (&due.no_phone, true)] {
                for id in ofs.iter().filter_map(|of| self.file_called(of)) {
                    self.set_again(&id, |a| if phone { a.no_phone = now_ms() } else { a.nobody = now_ms() });
                    self.inner.engine.lock().unwrap().files_ended(&[short(&id)]);
                    self.file_news(&id);
                }
            }
            self.inner.engine.lock().unwrap().files_ended(&[due.nobody, due.no_phone].concat());
            for id in due.changed.iter().filter_map(|of| self.file_called(of)) {
                self.file_news(&id);
            }
            for cmd in due.cmds {
                let Command::SendControl { event: ControlEvent::FilesWanted { id, files, .. }, .. } = &cmd else { continue };
                let (id, n) = (id.clone(), files.len());
                match self.run_one(cmd).await {
                    Ok(()) => tracing::info!("asked a server's members for {n} files"),
                    Err(e) => {
                        tracing::info!("couldn't ask a server's members for {n} files: {e}");
                        let gone = self.inner.engine.lock().unwrap().not_asked(&id);
                        for id in gone.iter().filter_map(|of| self.file_called(of)) {
                            self.file_news(&id);
                        }
                    }
                }
            }
            let wait = due.next.map_or(3_600_000, |at| at.saturating_sub(now_ms()).max(1));
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(wait)) => {}
                _ = self.inner.again.due.notified() => {}
                _ = self.inner.shutdown.notified() => return,
            }
        }
    }

    /// The id of the file the store calls `of`.
    fn file_called(&self, of: &str) -> Option<String> {
        self.inner.engine.lock().unwrap().file_id(of)
    }

    // ------------------------------------------------- what comes, for us

    /// An answer: each file is fetched from where it says, and is the one
    /// its message has, or is thrown away and asked for again elsewhere.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn take_files(&self, server: ServerId, from: Aci, id: String, key: String, secret: [u8; 32], data: String, files: Vec<(u32, String)>) {
        // What it's waited for until when may have changed.
        self.inner.again.due.notify_one();
        if files.is_empty() {
            return;
        }
        let c = self.clone();
        tokio::spawn(async move {
            let found = again::open(&secret, &key, &id, &data).unwrap_or_else(|e| {
                tracing::info!("an answer with files didn't open: {e}");
                vec![]
            });
            let bad = |of: &str, lied: bool| {
                c.inner.engine.lock().unwrap().file_was_bad(&server, &id, of, &from, lied);
                c.inner.again.due.notify_one();
            };
            let mut take = vec![];
            for (n, of) in files {
                let Some(ours) = c.file_called(&of) else { continue };
                let place = found.iter().find(|f| f.n == n).and_then(|f| c.inner.backend.file_at(&ours, &f.place));
                match place {
                    Some(_) if c.is_here(&ours) => c.inner.engine.lock().unwrap().file_came(&of),
                    // Said to have it, and where makes no sense.
                    None => bad(&of, false),
                    Some(at) => take.push((of, ours, at)),
                }
            }
            for (of, ours, at) in &take {
                c.is_now_at(ours, at);
                c.inner.again.taking.lock().unwrap().insert(of.clone());
                c.file_news(ours);
            }
            let _one = c.inner.again.down.lock().await;
            for (of, ours, at) in take {
                let got = match c.is_here(&ours) {
                    true => Got::File(vec![]),
                    false => c.fetch_from(&ours, &at).await,
                };
                match got {
                    Got::Bad(lied) => {
                        tracing::info!("a file someone sent again {}", if lied { "was another file" } else { "wasn't there" });
                        c.set_again(&ours, |a| a.id = None);
                        bad(&of, lied);
                    }
                    // Not here yet, but it's known where: fetched from there
                    // whenever it's wanted next.
                    Got::File(_) | Got::Failed(_) => c.inner.engine.lock().unwrap().file_came(&of),
                }
                c.inner.again.taking.lock().unwrap().remove(&of);
                c.file_news(&ours);
            }
        });
    }

    /// Kept before it's fetched, so a start after this one goes on there.
    fn is_now_at(&self, id: &str, at: &str) {
        let up = self.inner.backend.file_uploaded_at(at).unwrap_or(0).min(now_ms());
        self.set_again(id, |a| (a.id, a.up, a.gone) = (Some(at.to_string()), up, a.gone.max(1)));
    }

    /// Our phone uploaded these again. It answers all our devices: one that
    /// didn't ask notes the places of what it knows to be gone.
    pub(super) fn take_phone_files(&self, files: Vec<(String, String)>) {
        self.inner.again.due.notify_one();
        let c = self.clone();
        tokio::spawn(async move {
            for (id, at) in files {
                let gone = c.store().and_then(|s| s.again(&id)).is_some_and(|a| a.gone > 0);
                if !gone || c.is_here(&id) {
                    continue;
                }
                let of = short(&id);
                let ours = c.inner.engine.lock().unwrap().file_asked(&of).is_some();
                c.is_now_at(&id, &at);
                if !ours {
                    continue;
                }
                c.inner.again.taking.lock().unwrap().insert(of.clone());
                c.file_news(&id);
                match c.fetch_from(&id, &at).await {
                    Got::Bad(_) => c.set_again(&id, |a| (a.id, a.no_phone) = (None, now_ms())),
                    Got::File(_) | Got::Failed(_) => {}
                }
                c.inner.engine.lock().unwrap().file_came(&of);
                c.inner.again.taking.lock().unwrap().remove(&of);
                c.file_news(&id);
            }
        });
    }

    // ------------------------------------------------ what goes, for others

    /// Whether anything goes up for others now.
    fn gives(&self) -> bool {
        !self.stopped() && self.data_settings().share_files && self.connection() == Connection::Wifi && !self.inner.cdn.paused()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn answer_files(&self, server: ServerId, control: GroupId, who: Aci, id: String, key: String, files: Vec<String>, first: bool, members: usize) {
        let (c, job) = (self.clone(), Job { server, control, who, id, key });
        tokio::spawn(async move {
            let Some(store) = c.store() else { return };
            let rid = job.id.clone();
            let have = tokio::task::spawn_blocking(move || {
                let names: HashMap<&str, u32> = files.iter().enumerate().map(|(n, f)| (f.as_str(), n as u32)).collect();
                let mut have = vec![];
                store.sealed(&mut |of, mark, seal| {
                    if let Some(n) = names.get(again::name(&rid, mark).as_str()) {
                        have.push(Have { n: *n, of: of.to_string(), mark: *mark, seal });
                    }
                })?;
                // As they're asked for: what someone pressed for goes first.
                have.sort_by_key(|h: &Have| h.n);
                Ok::<_, crate::store::StoreError>(have)
            });
            let mut have = match have.await {
                Ok(Ok(h)) => h,
                _ => return,
            };
            {
                let e = c.inner.engine.lock().unwrap();
                have.retain(|h| e.file_for(&h.of, &job.who, &job.server).is_some());
            }
            let lim = c.inner.opts.files_again.clone();
            let mut wait = if first { 0 } else { lim.head + again::wait(members, lim.spread, chance()) };
            while !have.is_empty() {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(wait)) => {}
                    _ = c.inner.shutdown.notified() => return,
                }
                // Whatever others say they're sending, again once they
                // should have; whoever then goes on is picked anew.
                let (left, until) = c.give(&job, have).await;
                have = left;
                wait = until.saturating_sub(now_ms()) + again::wait(members, lim.spread, chance());
            }
        });
    }

    /// Give what nobody else does of `have`; what others said is coming,
    /// and until when they have.
    async fn give(&self, job: &Job, have: Vec<Have>) -> (Vec<Have>, u64) {
        let _one = self.inner.again.up.lock().await;
        let done = (vec![], 0);
        let (Some(store), true) = (self.store(), self.gives()) else { return done };
        let lim = &self.inner.opts.files_again;
        let (mut left, mut until, mut places, mut up, mut total) = (vec![], 0, vec![], vec![], 0);
        for h in have {
            let (r, i, a) = {
                let e = self.inner.engine.lock().unwrap();
                match e.file_claimed(&job.server, &job.id, h.n, &h.of) {
                    Some(u64::MAX) => continue,
                    Some(t) => {
                        until = until.max(t);
                        left.push(h);
                        continue;
                    }
                    None => {}
                }
                let Some(f) = e.file_for(&h.of, &job.who, &job.server) else { continue };
                f
            };
            // Under its own digest, or the one our phone gave it.
            let was = store.again(&a.id).unwrap_or_default();
            let marked = |id: &String| self.inner.backend.file_mark(id) == Some(h.mark);
            let now_at = was.id.filter(marked);
            if let Some(place) = now_at.as_ref().filter(|_| now_ms() < was.up.saturating_add(again::PLACE_GOOD)).and_then(|id| self.inner.backend.file_place(id)) {
                places.push(Found { n: h.n, place });
                continue;
            }
            let Some(id) = now_at.or_else(|| Some(a.id.clone()).filter(marked)) else { continue };
            if !store.has_file(&a.id) && self.inner.again.source.lock().unwrap().is_none() {
                continue;
            }
            if self.inner.engine.lock().unwrap().day_allows(&job.who, total + a.size, self.inner.opts.share_a_day) {
                total += a.size;
                up.push((h, id, r, i, a));
            }
        }
        let coming: Vec<u32> = if total > lim.announce || up.len() > lim.announce_files { up.iter().map(|(h, ..)| h.n).collect() } else { vec![] };
        if !coming.is_empty() {
            self.say_files(job, std::mem::take(&mut places), coming).await;
        }
        let mut told = std::time::Instant::now();
        let n = up.len();
        for (k, (h, id, r, i, a)) in up.into_iter().enumerate() {
            if k > 0 {
                tokio::time::sleep(Duration::from_millis(lim.rest)).await;
            }
            // What the person sends goes first.
            while self.sends_files() && !self.stopped() {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            if !self.gives() {
                break;
            }
            let here = store.blob(&format!("a:{}", a.id)).or_else(|| self.kept_file(&a.id));
            let bytes = match here {
                Some(b) => b,
                None => {
                    let source = self.inner.again.source.lock().unwrap().clone();
                    let Some(s) = source else { continue };
                    let Ok(Some(b)) = tokio::time::timeout(SOURCE_WAIT, s.file(&r, i, &a)).await else { continue };
                    b
                }
            };
            let size = bytes.len() as u64;
            let went = self.inner.backend.put_again(&id, bytes, h.seal).await;
            self.inner.cdn.record_upload(&went);
            match went {
                Ok(at) => {
                    self.inner.engine.lock().unwrap().shared(&job.who, size);
                    let place = self.inner.backend.file_place(&at);
                    if let Some(Err(e)) = self.store().map(|s| s.set_again(&a.id, |x| (x.id, x.up) = (Some(at), now_ms()))) {
                        tracing::warn!("{e}");
                    }
                    places.extend(place.map(|place| Found { n: h.n, place }));
                }
                // Changed since, or never the same: not to be offered.
                Err(BackendError::WrongFile) => self.note_seal(&a.id, None),
                Err(e) => {
                    tracing::info!("couldn't upload a file again: {}", crate::cdn::kind(&e));
                    break;
                }
            }
            if k + 1 < n && !places.is_empty() && told.elapsed() >= Duration::from_millis(lim.tell) {
                self.say_files(job, std::mem::take(&mut places), vec![]).await;
                told = std::time::Instant::now();
            }
        }
        if !places.is_empty() {
            self.say_files(job, places, vec![]).await;
        }
        (left, until)
    }

    async fn say_files(&self, job: &Job, places: Vec<Found>, coming: Vec<u32>) {
        let (key, data) = match places.is_empty() {
            true => Default::default(),
            false => match again::seal(&job.key, &job.id, &places) {
                Ok(x) => x,
                Err(e) => return tracing::info!("sealing an answer with files failed: {e}"),
            },
        };
        let files: Vec<u32> = places.iter().map(|f| f.n).collect();
        tracing::info!("answering a member: {} files up, {} coming", files.len(), coming.len());
        let event = ControlEvent::FilesAgain { id: job.id.clone(), key, files, coming, data };
        if let Err(e) = self.run_one(Command::SendControl { group: job.control, event }).await {
            tracing::info!("couldn't answer a member who asked for files: {e}");
        }
    }

    /// Whether a message with files of ours is on its way out.
    pub(super) fn sends_files(&self) -> bool {
        self.inner.outbox.lock().unwrap().items.iter().any(|p| !p.msg.attachments.is_empty() && !p.view.failed())
    }

    // --------------------------------------------------------------- seals

    /// Files we sent, and those here from before seals were kept: while
    /// Signal still has one, its first bytes say its seal. The ones it
    /// deletes soonest go first.
    pub(super) async fn seals_loop(&self) {
        let look = Duration::from_millis(self.inner.opts.files_again.look);
        let mut sent = false;
        while !self.pause_or_stop(look).await {
            let mut all = vec![];
            if self.gives() {
                let c = self.clone();
                // What was just sent is stored first.
                let found = tokio::task::spawn_blocking(move || {
                    if sent {
                        c.flush(false);
                    }
                    c.store().map(|s| s.unsealed())
                });
                if let Ok(Some(Ok(ids))) = found.await {
                    let b = &self.inner.backend;
                    let alive = |id: &String| Some((b.file_mark(id).and(b.file_uploaded_at(id))?, id.clone()));
                    all = ids.iter().filter_map(alive).filter(|(at, _)| now_ms() < at.saturating_add(again::STILL_THERE)).collect();
                    all.sort();
                }
            }
            for (_, id) in all {
                if self.pause_or_stop(look).await || !self.gives() {
                    break;
                }
                let Some(bytes) = self.cached_blob(&format!("a:{id}")) else { continue };
                // Not through the breaker: a server that won't give a part
                // says nothing of the others' downloads.
                match self.inner.backend.find_seal(&id, bytes).await {
                    Ok(seal) => self.note_seal(&id, seal.and_then(|s| Some((self.inner.backend.file_mark(&id)?, s))).as_ref().map(|(m, s)| (m, *s))),
                    Err(BackendError::NotFound(_)) => self.note_seal(&id, None),
                    Err(BackendError::Unsupported(_)) => return,
                    // Again at the next look.
                    Err(_) => break,
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(3600)) => sent = false,
                _ = self.inner.again.seals.notified() => sent = true,
                _ = self.inner.shutdown.notified() => return,
            }
        }
    }

    /// Other waits than the app's, for its pictures.
    #[doc(hidden)]
    pub fn set_file_limits(&self, limits: crate::files_again::Limits) {
        self.inner.engine.lock().unwrap().set_file_limits(limits);
    }

    /// Whether a file could be given to a member who asks (tests).
    #[doc(hidden)]
    pub fn may_give(&self, id: &str) -> bool {
        let of = short(id);
        let mut found = false;
        let _ = self.store().map(|s| s.sealed(&mut |o, _, _| found |= o == of));
        found
    }

    /// Our files went out: their seals can be had.
    #[doc(hidden)]
    pub fn look_for_seals(&self) {
        self.inner.again.seals.notify_one();
    }

    /// Wait, and whether the client stopped meanwhile.
    pub(super) async fn pause_or_stop(&self, d: Duration) -> bool {
        tokio::select! {
            _ = tokio::time::sleep(d) => self.stopped(),
            _ = self.inner.shutdown.notified() => true,
        }
    }
}

/// A random number in 0..1.
fn chance() -> f64 {
    let mut b = [0; 8];
    match crate::at_rest::random(&mut b) {
        Ok(()) => (u64::from_le_bytes(b) >> 11) as f64 / (1u64 << 53) as f64,
        // Late rather than all at once.
        Err(_) => 1.0,
    }
}
