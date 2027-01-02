//! The update watcher: the same policy on every app (see DESIGN.md,
//! One watcher, in core). It joins the update group through its link (or asks to),
//! keeps it quiet and out of every list ([`Client::set_app_groups`]), and
//! looks for offers: when a post arrives there, on reconnecting, and every
//! half hour even when nothing does (a post missed while asleep, a
//! download that gave up, a join that failed with no reconnect after it).
//! The best offer it hasn't been told to skip is the one: it downloads it
//! into the app's folder, giving up on a download that stalls, and tries a
//! failed one again at the next look. The app checks what it downloaded
//! and installs it, and says when its checks refuse one ([`Watcher::refuse`]):
//! that one is never offered again this run, and the next best is.
//!
//! Each app gets the watcher's state as an [`UpdateView`]: the desktop
//! reads it directly, and guild-ffi passes it to the phone as
//! `{"type":"update", ...}`.

use super::*;
use crate::lang::Word;
use crate::views::{NotifyLevel, NotifySetting};
use crate::{tr, word, Change, Client, GroupId};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::time::Instant;

/// What to watch for, and where downloads go.
#[derive(Clone, Debug)]
pub struct Watch {
    pub config: Config,
    pub platform: Platform,
    /// This app's build: only builds above it are offered.
    pub installed: Build,
    /// The app's own folder for downloads. None: nothing is downloaded
    /// (iOS opens an install page instead).
    pub dir: Option<PathBuf>,
    /// Download each offer as soon as it's seen: the desktop always,
    /// Android when it installs updates by itself. Otherwise only when the app
    /// asks ([`Watcher::fetch`], its Install).
    pub fetch: bool,
}

/// The watcher's clock. Tests shorten it.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// After a failed join, how long before trying again on a reconnect.
    pub join_retry: Duration,
    /// A post arrives as several changes: let them settle first.
    pub settle: Duration,
    /// Look again this often even when nothing arrives.
    pub look_every: Duration,
    /// A download that hasn't finished by now has stalled: give it up, and
    /// try again at the next look. A slow link (74 KB/s) moves the Mac's
    /// 48 MB in about ten minutes.
    pub download_limit: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            join_retry: Duration::from_secs(60),
            settle: Duration::from_millis(300),
            look_every: Duration::from_secs(30 * 60),
            download_limit: Duration::from_secs(30 * 60),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// No offer, or one that waits for the app to ask for it (not
    /// downloaded yet, or an install page).
    #[default]
    Idle,
    Downloading,
    /// In the folder (`path`): the app checks it, then installs it.
    Downloaded,
    /// The download failed (`error`): tried again at the next look while
    /// downloading by itself, or when the app asks.
    Failed,
    /// The app's checks refused it (`error`), and there's no other offer:
    /// not tried again unless the app asks.
    Refused,
}

/// The watcher's state, as the apps get it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpdateView {
    pub phase: Phase,
    /// The update group (base64), once its link has been used.
    pub group: Option<String>,
    pub offer: Option<OfferView>,
    /// The download, once there.
    pub path: Option<String>,
    pub error: Option<String>,
}

struct State {
    group: Option<GroupId>,
    /// The last look's offers, best first.
    offers: Vec<Offer>,
    current: Option<Offer>,
    phase: Phase,
    path: Option<PathBuf>,
    error: Option<String>,
    /// Offers the app's checks refused (by key), this run.
    refused: HashSet<String>,
    fetch: bool,
    /// The store has none of the group's files (any more).
    tidied: bool,
    /// The download under way.
    download: Option<tokio::task::AbortHandle>,
}

struct Shared {
    client: Client,
    watch: Watch,
    timing: Timing,
    rt: tokio::runtime::Handle,
    state: Mutex<State>,
    tx: tokio::sync::watch::Sender<UpdateView>,
    poke: tokio::sync::Notify,
}

/// Joins and watches the update group, and gets the best offer ready. Stops
/// when the last copy of it goes.
#[derive(Clone)]
pub struct Watcher {
    shared: Arc<Shared>,
    _task: Arc<Stop>,
}

struct Stop(tokio::task::AbortHandle, Arc<Shared>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.abort();
        if let Some(d) = self.1.state.lock().unwrap().download.take() {
            d.abort();
        }
    }
}

impl Watcher {
    /// Start watching, on the current tokio runtime.
    pub fn start(client: &Client, watch: Watch, timing: Timing) -> Watcher {
        let state = State {
            group: None,
            offers: vec![],
            current: None,
            phase: Phase::Idle,
            path: None,
            error: None,
            refused: HashSet::new(),
            fetch: watch.fetch,
            tidied: false,
            download: None,
        };
        let shared = Arc::new(Shared {
            client: client.clone(),
            watch,
            timing,
            rt: tokio::runtime::Handle::current(),
            state: Mutex::new(state),
            tx: tokio::sync::watch::channel(UpdateView::default()).0,
            poke: tokio::sync::Notify::new(),
        });
        let task = shared.rt.spawn(run(shared.clone())).abort_handle();
        Watcher { _task: Arc::new(Stop(task, shared.clone())), shared }
    }

    pub fn state(&self) -> UpdateView {
        self.shared.tx.borrow().clone()
    }

    /// Each change of [`Self::state`].
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<UpdateView> {
        self.shared.tx.subscribe()
    }

    /// Download offers as soon as they're seen, or only when asked.
    pub fn set_fetch(&self, on: bool) {
        let sh = &self.shared;
        let mut st = sh.state.lock().unwrap();
        st.fetch = on;
        if on && matches!(st.phase, Phase::Idle | Phase::Failed) {
            sh.download(&mut st);
        }
        sh.publish(&st);
    }

    /// The offer `key`'s download, for the app to check: there already,
    /// or downloaded now (waiting for one under way). Asked for by the
    /// person (Install, Try again), so an offer refused before is tried
    /// again too.
    pub async fn fetch(&self, key: &str) -> Result<PathBuf, String> {
        let sh = &self.shared;
        let mut rx = sh.tx.subscribe();
        {
            let mut st = sh.state.lock().unwrap();
            let Some(o) = st.current.clone().filter(|o| o.key() == key) else { return Err(GONE.text().into()) };
            if o.file.is_none() || sh.watch.dir.is_none() {
                return Err(tr!("there's nothing to download", in "why an update of sigcord couldn't be downloaded").into());
            }
            st.refused.remove(key);
            match (st.phase, st.path.clone()) {
                (Phase::Downloaded, Some(p)) => return Ok(p),
                (Phase::Downloading, _) => {}
                _ => {
                    st.phase = Phase::Idle;
                    sh.download(&mut st);
                }
            }
            sh.publish(&st);
        }
        loop {
            {
                let v = rx.borrow_and_update();
                if v.offer.as_ref().map(|o| o.key.as_str()) != Some(key) {
                    return Err(GONE.text().into());
                }
                match v.phase {
                    Phase::Downloaded => return v.path.clone().map(PathBuf::from).ok_or_else(|| GONE.text().into()),
                    Phase::Failed | Phase::Refused => return Err(v.error.clone().unwrap_or_default()),
                    Phase::Idle | Phase::Downloading => {}
                }
            }
            // Not translated: the app is closing.
            rx.changed().await.map_err(|_| "updates stopped".to_string())?;
        }
    }

    /// The app's checks refused offer `key` (`why`): never this one again
    /// this run; the next best instead, if there is one.
    pub fn refuse(&self, key: &str, why: &str) {
        let sh = &self.shared;
        let mut st = sh.state.lock().unwrap();
        if let Some(o) = st.current.iter().chain(&st.offers).find(|o| o.key() == key) {
            tracing::warn!("updates: not installing {} ({}): {why}", o.line.name, o.line.build);
        }
        st.refused.insert(key.to_string());
        if st.current.as_ref().is_some_and(|o| o.key() == key) {
            let next = st.offers.iter().find(|o| !st.refused.contains(&o.key())).cloned();
            match next {
                Some(n) => sh.offer(&mut st, Some(n)),
                None => {
                    st.phase = Phase::Refused;
                    st.error = Some(why.to_string());
                    st.path = None;
                }
            }
        }
        sh.publish(&st);
    }

    /// The app couldn't check offer `key` now (`why`: its disk, say): as a
    /// failed download, tried again at the next look.
    pub fn later(&self, key: &str, why: &str) {
        let sh = &self.shared;
        let mut st = sh.state.lock().unwrap();
        if let Some(o) = st.current.as_ref().filter(|o| o.key() == key) {
            tracing::info!("updates: couldn't get {} ({}) yet: {why}", o.line.name, o.line.build);
            st.phase = Phase::Failed;
            st.error = Some(why.to_string());
            st.path = None;
            sh.publish(&st);
        }
    }

    /// Look at the group now.
    pub fn look_now(&self) {
        self.shared.poke.notify_one();
    }
}

const GONE: Word = word!("that update isn't offered any more", in "why an update of sigcord couldn't be downloaded");

async fn run(sh: Arc<Shared>) {
    let mut changes = sh.client.subscribe();
    if let Some(dir) = sh.watch.dir.clone() {
        let (platform, installed) = (sh.watch.platform, sh.watch.installed);
        let _ = tokio::task::spawn_blocking(move || clean(&dir, platform, installed)).await;
    }
    let t = sh.timing;
    let mut tried: Option<Instant> = None;
    let mut join_at: Option<Instant> = None;
    let mut next_look = Instant::now() + t.look_every;
    let mut look = true;
    loop {
        if look {
            look = false;
            let joined = sh.state.lock().unwrap().group.is_some();
            if !joined && tried.is_none_or(|at| at.elapsed() >= t.join_retry) {
                tried = Some(Instant::now());
                join_at = None;
                sh.join().await;
            }
            sh.look();
            sh.tidy().await;
        }
        let wake_join = async {
            match join_at {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            r = changes.recv() => {
                let ours = sh.state.lock().unwrap().group;
                match r {
                Ok(Change::Messages { group }) if ours == Some(group) => {
                    tokio::time::sleep(t.settle).await;
                    loop {
                        match changes.try_recv() {
                            Ok(_) | Err(TryRecvError::Lagged(_)) => {}
                            Err(_) => break,
                        }
                    }
                    look = true;
                }
                // The first join may have had no network; a download may
                // have failed for want of it.
                Ok(Change::Connection { connected: true }) => match tried {
                    Some(at) if ours.is_none() && at.elapsed() < t.join_retry => join_at = Some(at + t.join_retry),
                    _ => look = true,
                },
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
                }
            }
            _ = tokio::time::sleep_until(next_look) => {
                next_look = Instant::now() + t.look_every;
                look = true;
            }
            _ = wake_join => {
                join_at = None;
                look = true;
            }
            _ = sh.poke.notified() => look = true,
        }
    }
}

impl Shared {
    /// Join (or ask to), then quiet it and keep it out of the lists.
    /// Already in: the backend answers from its store, with no network.
    async fn join(&self) {
        match self.client.join_by_link(&self.watch.config.link).await {
            Ok(p) => {
                if !p.joined {
                    tracing::info!("updates: asked to join the update group; its admin lets us in");
                }
                quiet(&self.client, &p.group.id);
                self.client.set_app_groups(&[p.group.id]);
                tracing::info!(joined = p.joined, "updates: watching the update group");
                let mut st = self.state.lock().unwrap();
                st.group = Some(p.group.id);
                self.publish(&st);
            }
            Err(e) => tracing::warn!("updates: couldn't join the update group: {e}"),
        }
    }

    /// Read the group's last posts: the best offer becomes the one (and is
    /// downloaded, if fetching), or a download that failed goes again.
    fn look(self: &Arc<Self>) {
        let Some(g) = self.state.lock().unwrap().group else { return };
        let w = &self.watch;
        let msgs = self.client.messages(&g, 50, None);
        let found = offers(msgs.iter().map(Post::from), &w.config, w.platform, w.installed);
        if found.is_empty() {
            // Counts only: why nothing here is for us (no names, no text).
            let theirs: Vec<Post> = msgs.iter().map(Post::from).filter(|p| !p.gone && w.config.publishers.contains(&p.author.to_lowercase())).collect();
            let lines: Vec<Line> = theirs.iter().filter_map(|p| line(w.platform, p.body)).collect();
            let with_file = theirs.iter().filter(|p| offer_of(p, &w.config, w.platform).is_some()).count();
            tracing::info!(
                messages = msgs.len(),
                from_publisher = theirs.len(),
                posts = lines.len(),
                with_file,
                newest = %lines.iter().map(|l| l.build).max().map(|b| b.to_string()).unwrap_or_default(),
                installed = %w.installed,
                "updates: nothing newer in the update group"
            );
        }
        let mut st = self.state.lock().unwrap();
        st.offers = found;
        let best = st.offers.iter().find(|o| !st.refused.contains(&o.key())).cloned();
        let current = st.current.as_ref().map(Offer::key);
        match best {
            Some(b) if Some(b.key()) == current => {
                if st.phase == Phase::Failed && st.fetch {
                    self.download(&mut st);
                }
            }
            // Refused, and nothing else: keep saying why while it's posted.
            None if st.phase == Phase::Refused && st.offers.iter().any(|o| Some(o.key()) == current) => {}
            best => self.offer(&mut st, best),
        }
        self.publish(&st);
    }

    /// Updates a version from before fetched into the message store go from
    /// there, once a run.
    async fn tidy(&self) {
        let group = {
            let st = self.state.lock().unwrap();
            st.group.filter(|_| !st.tidied)
        };
        let Some(g) = group else { return };
        let c = self.client.clone();
        let done = tokio::task::spawn_blocking(move || c.drop_files_of(&g)).await;
        self.state.lock().unwrap().tidied = done.unwrap_or(true);
    }

    /// `o` is the offer now.
    fn offer(self: &Arc<Self>, st: &mut State, o: Option<Offer>) {
        if let Some(d) = st.download.take() {
            d.abort();
        }
        st.current = o;
        st.phase = Phase::Idle;
        st.path = None;
        st.error = None;
        if st.fetch {
            self.download(st);
        }
    }

    /// Download the offer into the folder, unless it's there already.
    fn download(self: &Arc<Self>, st: &mut State) {
        let Some(o) = st.current.clone() else { return };
        let (Some(dir), Some(file)) = (self.watch.dir.clone(), o.file.clone()) else { return };
        if matches!(st.phase, Phase::Downloading | Phase::Downloaded | Phase::Refused) {
            return;
        }
        st.phase = Phase::Downloading;
        st.path = None;
        st.error = None;
        let sh = self.clone();
        let task = self.rt.spawn(async move {
            let r = sh.fetch_file(&o, &file, &dir).await;
            let mut st = sh.state.lock().unwrap();
            if st.current.as_ref().map(Offer::key) != Some(o.key()) || st.phase != Phase::Downloading {
                return;
            }
            st.download = None;
            match r {
                Ok(p) => {
                    st.phase = Phase::Downloaded;
                    st.path = Some(p);
                }
                Err(e) => {
                    tracing::info!("updates: couldn't get {} ({}) yet: {e}", o.line.name, o.line.build);
                    st.phase = Phase::Failed;
                    st.error = Some(e);
                }
            }
            sh.publish(&st);
        });
        st.download = Some(task.abort_handle());
    }

    async fn fetch_file(&self, o: &Offer, file: &Attachment, dir: &Path) -> Result<PathBuf, String> {
        let path = dir.join(o.file_name());
        // Kept from an earlier run: the app checks it again rather than
        // download it again.
        let (p, size) = (path.clone(), file.size);
        let kept = tokio::task::spawn_blocking(move || size > 0 && std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() == size)).await.unwrap_or(false);
        if kept {
            return Ok(path);
        }
        // The download says nothing until it ends, and on a slow link
        // that's minutes: say it started.
        tracing::info!("updates: downloading {} ({}), {} MB", o.line.name, o.line.build, size.div_ceil(1 << 20));
        let limit = self.timing.download_limit;
        // Not kept in the message store as well: that's as much again for
        // every release.
        let bytes = tokio::time::timeout(limit, self.client.attachment_unkept(&file.id))
            .await
            .map_err(|_| tr!("the download took over {time}", in "why an update of sigcord couldn't be downloaded", time = crate::fmt::long_duration(limit.as_secs())))?
            .map_err(|e| e.user_text(crate::now_ms()))?;
        let (dir, p) = (dir.to_path_buf(), path.clone());
        tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&dir)?;
            let part = p.with_extension("part");
            std::fs::write(&part, &bytes)?;
            std::fs::rename(&part, &p)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{}: {e}", path.display()))?;
        tracing::info!("updates: downloaded {} ({})", o.line.name, o.line.build);
        Ok(path)
    }

    fn publish(&self, st: &State) {
        let v = UpdateView {
            phase: st.phase,
            group: st.group.map(|g| g.to_base64()),
            offer: st.current.as_ref().map(Offer::view),
            path: st.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            error: st.error.clone(),
        };
        self.tx.send_if_modified(|old| {
            let changed = *old != v;
            if changed {
                *old = v;
            }
            changed
        });
    }
}

/// Updates are off in this build (update.json empty or wrong): the update
/// group a build before hid, if any, is listed again.
pub fn off(client: &Client) {
    client.set_app_groups(&[]);
}

/// Never a notification or an unread count for the update group (on this
/// device only; Signal's apps keep their own setting).
pub fn quiet(client: &Client, g: &GroupId) {
    let key = g.to_base64();
    let s = client.notify_setting(&key);
    if s.level != NotifyLevel::Nothing || s.muted_until != Some(u64::MAX) {
        client.set_notify(&key, NotifySetting { level: NotifyLevel::Nothing, muted_until: Some(u64::MAX) });
    }
}

/// Downloads of builds we've reached, and anything half written. Android's
/// folder is the updater's alone, so anything else there goes too; a
/// desktop's holds the app's own files beside them (guard.rs), so only ours.
pub fn clean(dir: &Path, platform: Platform, installed: Build) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let path = e.path();
        match platform {
            Platform::Android => {
                if !crate::files::is_file(&path) {
                    continue;
                }
                let code = name.strip_prefix("signal-guilds-").and_then(|r| {
                    let digits = &r[..r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len())];
                    r[digits.len()..].starts_with('-').then(|| digits.parse::<u64>().ok()).flatten()
                });
                if name.ends_with(".part") || code.is_none_or(|c| Build::code(c) <= installed) {
                    let _ = std::fs::remove_file(&path);
                }
            }
            Platform::Mac | Platform::Linux | Platform::Windows => {
                let prefix = format!("sigcord-{}-", platform.desktop_word().unwrap_or_default());
                if let Some(rest) = name.strip_prefix(prefix.as_str()) {
                    let newer = rest.split('-').next().and_then(Build::parse).is_some_and(|b| b > installed);
                    if !(newer && name.ends_with(".zip")) {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
            Platform::Ios => {}
        }
    }
}
