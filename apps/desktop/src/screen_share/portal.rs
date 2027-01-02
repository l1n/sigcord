//! The desktop's portal for sharing a screen (org.freedesktop.portal.
//! ScreenCast, xdg-desktop-portal): the desktop's own dialog asks the
//! person what to share, and its answer is a stream of that and nothing
//! else. We ask for screens or windows, with the pointer in the picture as
//! a Mac's share has it, and never to be let in again without asking: no
//! grant is kept (`persist_mode` 0, no restore token), so the next share
//! asks afresh.
//!
//! Not translated: D-Bus names, and causes for us.

use guild_core::capture::ScreenTrouble;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio::sync::watch;
use zbus::export::futures_core::Stream;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SCREEN_CAST: &str = "org.freedesktop.portal.ScreenCast";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";

/// Whole screens and windows, of the kinds a portal may offer.
const KINDS: u32 = 1 | 2;
/// The pointer drawn into the picture.
const POINTER_IN_PICTURE: u32 = 2;
/// A portal is started by asking for it; one that doesn't answer by now is
/// broken.
const ANSWERS_IN: Duration = Duration::from_secs(10);

type Options<'a> = HashMap<&'static str, Value<'a>>;

/// This desktop's portal.
pub struct Portal {
    conn: Connection,
    cast: Proxy<'static>,
    kinds: u32,
    pointer: bool,
}

/// What the person chose: PipeWire's stream of it, for as long as the
/// session lasts.
pub struct Session {
    pub handle: Handle,
    pub remote: OwnedFd,
    pub node: u32,
}

/// The desktop's end of it.
pub struct Handle {
    session: Proxy<'static>,
    closed: zbus::proxy::SignalStream<'static>,
    /// Who answers for the portal: one that goes takes its Stop button
    /// with it.
    owner: zbus::proxy::OwnerChangedStream<'static>,
}

async fn next<T>(s: &mut (impl Stream<Item = T> + Unpin)) -> Option<T> {
    std::future::poll_fn(|cx| std::pin::Pin::new(&mut *s).poll_next(cx)).await
}

fn failed(e: zbus::Error) -> ScreenTrouble {
    ScreenTrouble::Failed(match e {
        zbus::Error::MethodError(name, text, _) => text.unwrap_or_else(|| name.to_string()),
        e => e.to_string(),
    })
}

/// A word of ours for a request or session, new each time.
fn token() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    format!("sigcord{}_{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

impl Portal {
    /// The one on the session bus (or the one at `address`), if it can
    /// share a screen or a window.
    pub async fn find(address: Option<&str>) -> Option<Portal> {
        let look = async {
            let conn = match address {
                Some(a) => zbus::connection::Builder::address(a).ok()?.build().await.ok()?,
                None => Connection::session().await.ok()?,
            };
            let cast = Proxy::new(&conn, DESKTOP, PATH, SCREEN_CAST).await.ok()?;
            let has = async |p: &str| cast.get_property::<u32>(p).await.unwrap_or(0);
            let kinds = has("AvailableSourceTypes").await & KINDS;
            let pointer = has("AvailableCursorModes").await & POINTER_IN_PICTURE != 0;
            (kinds != 0).then_some(Portal { conn, cast, kinds, pointer })
        };
        tokio::time::timeout(ANSWERS_IN, look).await.ok()?
    }

    /// Ask the person; None if `going` ends first, which takes the
    /// question away.
    pub async fn choose(&self, parent: &str, going: &mut watch::Receiver<()>) -> Result<Option<Session>, ScreenTrouble> {
        let ours = token();
        let options = Options::from([("session_handle_token", Value::from(ours.as_str()))]);
        let Some(made) = self.request("CreateSession", |o| (merge(o, options),), going).await? else { return Ok(None) };
        // A string by the portal's own word for it, a path from some.
        let path = made.get("session_handle").and_then(|v| match &**v {
            Value::Str(s) => OwnedObjectPath::try_from(s.as_str()).ok(),
            Value::ObjectPath(p) => Some(p.clone().into()),
            _ => None,
        });
        let path = path.ok_or_else(|| ScreenTrouble::Failed("the desktop gave no session.".into()))?;
        let session = Proxy::new(&self.conn, DESKTOP, path.clone(), SESSION).await.map_err(failed)?;
        let closed = session.receive_signal("Closed").await.map_err(failed)?;
        let owner = self.cast.receive_owner_changed().await.map_err(failed)?;
        let mut handle = Handle { session, closed, owner };
        let chosen = tokio::select! {
            c = self.of(&path, parent, going) => c,
            _ = handle.closed() => Err(ScreenTrouble::Cancelled),
        };
        match chosen {
            Ok(Some((remote, node))) => Ok(Some(Session { handle, remote, node })),
            // Its question goes with it.
            other => {
                handle.close().await;
                other.map(|_| None)
            }
        }
    }

    async fn of(&self, session: &OwnedObjectPath, parent: &str, going: &mut watch::Receiver<()>) -> Result<Option<(OwnedFd, u32)>, ScreenTrouble> {
        let mut options = Options::from([("types", Value::from(self.kinds)), ("multiple", Value::from(false))]);
        if self.pointer {
            options.insert("cursor_mode", Value::from(POINTER_IN_PICTURE));
        }
        // Said outright where the portal knows the word (version 4).
        if self.cast.get_property::<u32>("version").await.unwrap_or(0) >= 4 {
            options.insert("persist_mode", Value::from(0u32));
        }
        let path: ObjectPath<'_> = session.as_ref();
        if self.request("SelectSources", |o| (path.clone(), merge(o, options)), going).await?.is_none() {
            return Ok(None);
        }
        let Some(chosen) = self.request("Start", |o| (path.clone(), parent, o), going).await? else { return Ok(None) };
        let streams = chosen.get("streams").and_then(|v| <Vec<(u32, HashMap<String, OwnedValue>)>>::try_from(v.clone()).ok()).unwrap_or_default();
        let (node, _) = streams.first().ok_or_else(|| ScreenTrouble::Failed("the desktop gave no picture.".into()))?;
        let remote: zbus::zvariant::OwnedFd = self.cast.call("OpenPipeWireRemote", &(path, Options::new())).await.map_err(failed)?;
        Ok(Some((remote.into(), *node)))
    }

    /// Call `method` and wait for what the portal answers, however long the
    /// person takes. None if `going` ends first.
    async fn request<'a, A>(&self, method: &str, args: impl FnOnce(Options<'a>) -> A, going: &mut watch::Receiver<()>) -> Result<Option<HashMap<String, OwnedValue>>, ScreenTrouble>
    where
        A: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
    {
        let ours = token();
        // Where it will answer is known, so listening comes first.
        let me = self.conn.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        let path = format!("{PATH}/request/{me}/{ours}");
        let mut request = Proxy::new(&self.conn, DESKTOP, path.clone(), REQUEST).await.map_err(failed)?;
        let mut answers = request.receive_signal("Response").await.map_err(failed)?;
        let args = args(Options::from([("handle_token", Value::from(ours))]));
        let at: OwnedObjectPath = self.cast.call(method, &args).await.map_err(failed)?;
        // Old portals (before 0.9) answer at a place of their own.
        if at.as_str() != path {
            request = Proxy::new(&self.conn, DESKTOP, at, REQUEST).await.map_err(failed)?;
            answers = request.receive_signal("Response").await.map_err(failed)?;
        }
        let answer = tokio::select! {
            a = next(&mut answers) => a,
            _ = going.changed() => {
                let _: Result<(), _> = request.call("Close", &()).await;
                return Ok(None);
            }
        };
        let answer = answer.ok_or_else(|| ScreenTrouble::Failed("the desktop's portal went away.".into()))?;
        let (code, results): (u32, HashMap<String, OwnedValue>) = answer.body().deserialize().map_err(failed)?;
        match code {
            0 => Ok(Some(results)),
            1 => Err(ScreenTrouble::Cancelled),
            _ => Err(ScreenTrouble::Failed(guild_core::capture::REFUSED.text().into())),
        }
    }
}

fn merge<'a>(mut a: Options<'a>, b: Options<'a>) -> Options<'a> {
    a.extend(b);
    a
}

impl Handle {
    /// Until the desktop ends it (its own Stop button, the window shared
    /// closing).
    pub async fn closed(&mut self) {
        let gone = async {
            while let Some(owner) = next(&mut self.owner).await {
                if owner.is_none() {
                    return;
                }
            }
        };
        tokio::select! {
            _ = next(&mut self.closed) => {}
            _ = gone => {}
        }
    }

    pub async fn close(&self) {
        let _: Result<(), _> = self.session.call("Close", &()).await;
    }
}
