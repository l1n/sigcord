//! Linux's location for the friend map, from GeoClue (the system bus's
//! `org.freedesktop.GeoClue2`, which most desktops run), as location.rs
//! does it with CoreLocation: only as much as `Client::map_capture` asks
//! for, and nothing before the map asks. Until then there's no connection
//! to ask on. Real accounts only; the demo and tests make theirs up.
//!
//! GeoClue wants to know who's asking (`DesktopId`, our bundle id). Since
//! 2.5 (2018) it asks the person only for sandboxed apps; for one like
//! ours the desktop's own location switch decides, which its agent holds.
//! Every way it says no is one of core's reasons, in core's words
//! (guild_core::friend_map::no_location).
//!
//! Not translated: what GeoClue calls things.

use guild_core::friend_map::no_location::NoLocation;
use guild_core::friend_map::{Capture, Fix};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;
use zbus::export::futures_core::Stream;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy};

const SERVICE: &str = "org.freedesktop.GeoClue2";
const MANAGER_PATH: &str = "/org/freedesktop/GeoClue2/Manager";
const MANAGER: &str = "org.freedesktop.GeoClue2.Manager";
const CLIENT: &str = "org.freedesktop.GeoClue2.Client";
const LOCATION: &str = "org.freedesktop.GeoClue2.Location";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Who's asking: the bundle id, as everywhere (main.rs).
const DESKTOP_ID: &str = "org.signalguilds.desktop";
/// GCLUE_ACCURACY_LEVEL_EXACT. Always, as how coarse a location goes out is
/// core's to decide: asked for less, GeoClue moves some positions kilometres
/// off at random (a place set by hand, seen with 2.8.2).
const EXACT: u32 = 8;

/// How long GeoClue may take to let us in before we say nothing here can,
/// and to look before we say it knows nothing; and how long until we ask
/// again after a reason that can pass.
#[derive(Clone, Copy)]
struct Waits {
    agent: Duration,
    no_fix: Duration,
    again: Duration,
}

const WAITS: Waits = Waits { agent: Duration::from_secs(10), no_fix: Duration::from_secs(45), again: Duration::from_secs(60) };

type Why = Arc<Mutex<Option<NoLocation>>>;

/// What the map wants, followed by a task of its own; it ends with this.
pub struct Locator {
    want: watch::Sender<Capture>,
    why: Why,
}

impl Locator {
    /// On the tokio runtime this is called in.
    pub fn new(fixes: UnboundedSender<Fix>) -> Option<Locator> {
        // The address libdbus uses: DBUS_SYSTEM_BUS_ADDRESS, else the
        // system's socket.
        Some(Self::on(None, WAITS, fixes))
    }

    /// On the bus at `address` (tests' own), else the system's.
    fn on(address: Option<String>, waits: Waits, fixes: UnboundedSender<Fix>) -> Locator {
        let (want, wants) = watch::channel(Capture::Off);
        let why = Why::default();
        tokio::spawn(run(address, waits, wants, fixes, why.clone()));
        Locator { want, why }
    }

    pub fn set(&mut self, want: Capture) {
        self.want.send_if_modified(|w| std::mem::replace(w, want) != want);
    }

    /// Why there's no position, while there's a reason.
    pub fn why(&self) -> Option<NoLocation> {
        *self.why.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn say(why: &Why, w: Option<NoLocation>) {
    let mut now = why.lock().unwrap_or_else(|e| e.into_inner());
    if *now != w {
        if let Some(w) = w {
            tracing::info!("friend map: no location from GeoClue ({w:?})");
        }
        *now = w;
    }
}

async fn run(address: Option<String>, waits: Waits, mut want: watch::Receiver<Capture>, fixes: UnboundedSender<Fix>, why: Why) {
    loop {
        if want.wait_for(|w| *w != Capture::Off).await.is_err() {
            return;
        }
        let looked = look(address.as_deref(), waits, &mut want, &fixes, &why).await;
        if let Err(w) = looked {
            say(&why, Some(w));
            // Until it's turned off; or a while, if the reason may go.
            let again = async {
                match w.may_pass() {
                    true => tokio::time::sleep(waits.again).await,
                    false => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = want.wait_for(|w| *w == Capture::Off) => {}
                _ = again => continue,
            }
        }
        say(&why, None);
    }
}

/// Follow GeoClue until the map wants nothing (Ok) or it gives a reason.
async fn look(address: Option<&str>, waits: Waits, want: &mut watch::Receiver<Capture>, fixes: &UnboundedSender<Fix>, why: &Why) -> Result<(), NoLocation> {
    let conn = connect(address).await.map_err(refusal)?;
    let manager = Proxy::new(&conn, SERVICE, MANAGER_PATH, MANAGER).await.map_err(refusal)?;
    // Ours alone, and gone with our connection. GeoClue answers this only
    // once there's an agent (which a desktop starts), however long.
    let path: OwnedObjectPath = {
        let get = manager.call("GetClient", &());
        tokio::pin!(get);
        let mut waited = false;
        loop {
            tokio::select! {
                r = &mut get => break r.map_err(refusal)?,
                _ = want.wait_for(|w| *w == Capture::Off) => return Ok(()),
                _ = tokio::time::sleep(waits.agent), if !waited => {
                    waited = true;
                    say(why, Some(NoLocation::NoAgent));
                }
            }
        }
    };
    let client = Proxy::new(&conn, SERVICE, path.clone(), CLIENT).await.map_err(refusal)?;
    client.set_property("DesktopId", DESKTOP_ID).await.map_err(|e| refusal(e.into()))?;
    client.set_property("RequestedAccuracyLevel", EXACT).await.map_err(|e| refusal(e.into()))?;
    let properties = Proxy::new(&conn, SERVICE, path.clone(), PROPERTIES).await.map_err(refusal)?;
    let mut moved = client.receive_signal("LocationUpdated").await.map_err(refusal)?;
    let mut changed = properties.receive_signal("PropertiesChanged").await.map_err(refusal)?;
    let mut owner = client.receive_owner_changed().await.map_err(refusal)?;
    tokio::select! {
        r = client.call::<_, _, ()>("Start", &()) => r.map_err(refusal)?,
        // Turned off before it answered (an agent may be asking).
        _ = want.wait_for(|w| *w == Capture::Off) => return Ok(()),
    }
    say(why, None);
    let mut nothing_by = Some(tokio::time::Instant::now() + waits.no_fix);
    let mut last: Option<Fix> = None;
    loop {
        // GeoClue's own thresholds stay at 0: they'd drop a good position
        // that comes soon after a rough one. `worth` doesn't.
        let Some(ask) = want.borrow_and_update().ask() else { break };
        let nothing_yet = async {
            match nothing_by {
                Some(t) => tokio::time::sleep_until(t).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            r = want.changed() => if r.is_err() { break },
            m = next(&mut moved) => {
                let Some(m) = m else { return Err(NoLocation::NoService) };
                let Ok((_, at)) = m.body().deserialize::<(OwnedObjectPath, OwnedObjectPath)>() else { continue };
                if let Some(fix) = read(&conn, at).await {
                    say(why, None);
                    nothing_by = None;
                    if ask.worth(last.as_ref(), &fix) {
                        last = Some(fix);
                        let _ = fixes.send(fix);
                    }
                }
            }
            // The switch turned off (and on) while we look: GeoClue stops
            // and starts us itself.
            m = next(&mut changed) => {
                let Some(m) = m else { return Err(NoLocation::NoService) };
                let Ok((_, now, _)) = m.body().deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>() else { continue };
                match now.get("Active").and_then(|v| bool::try_from(v).ok()) {
                    Some(false) => say(why, Some(NoLocation::SwitchedOff)),
                    Some(true) => say(why, None),
                    None => {}
                }
            }
            // GeoClue went away, or another took its place: start over.
            o = next(&mut owner) => match o {
                Some(None) | None => return Err(NoLocation::NoService),
                Some(Some(_)) => {}
            },
            _ = nothing_yet => {
                nothing_by = None;
                say(why, Some(NoLocation::NoFix));
            }
        }
    }
    let _ = manager.call::<_, _, ()>("DeleteClient", &(path,)).await;
    Ok(())
}

async fn connect(address: Option<&str>) -> zbus::Result<Connection> {
    match address {
        Some(a) => zbus::connection::Builder::address(a)?.build().await,
        None => Connection::system().await,
    }
}

async fn next<S: Stream + Unpin>(s: &mut S) -> Option<S::Item> {
    std::future::poll_fn(|cx| std::pin::Pin::new(&mut *s).poll_next(cx)).await
}

/// What a refused call means. GeoClue answers every no with AccessDenied
/// and says which in its text (src/gclue-service-client.c, untranslated).
fn refusal(e: zbus::Error) -> NoLocation {
    let (name, text) = match &e {
        zbus::Error::MethodError(name, text, _) => (name.as_str(), text.clone().unwrap_or_default()),
        zbus::Error::FDO(f) => match &**f {
            zbus::fdo::Error::AccessDenied(text) => (DENIED, text.clone()),
            _ => ("", String::new()),
        },
        _ => ("", String::new()),
    };
    tracing::debug!("friend map: GeoClue: {e}");
    why_denied(name, &text)
}

const DENIED: &str = "org.freedesktop.DBus.Error.AccessDenied";

fn why_denied(name: &str, text: &str) -> NoLocation {
    if name != DENIED {
        NoLocation::NoService
    } else if text.starts_with("Geolocation disabled") {
        NoLocation::SwitchedOff
    } else if text.contains("no agent") {
        NoLocation::NoAgent
    } else {
        NoLocation::Denied
    }
}

/// The location object at `path` as a fix, with the battery as it is now.
async fn read(conn: &Connection, path: OwnedObjectPath) -> Option<Fix> {
    let l = Proxy::new(conn, SERVICE, path, PROPERTIES).await.ok()?;
    let all: HashMap<String, OwnedValue> = l.call("GetAll", &(LOCATION,)).await.inspect_err(|e| tracing::debug!("friend map: GeoClue's location: {e}")).ok()?;
    fix_of(&all, super::battery::now(), guild_core::ids::now_ms())
}

/// GeoClue's location (its interface's units: degrees, metres, m/s, and
/// -1 for a speed or heading it doesn't know) as ours.
fn fix_of(all: &HashMap<String, OwnedValue>, battery: Option<(u8, bool)>, now: u64) -> Option<Fix> {
    let f = |k: &str| all.get(k).and_then(|v| f64::try_from(v).ok()).filter(|v| v.is_finite());
    let (lat, lon) = (f("Latitude")?, f("Longitude")?);
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    // (tt): seconds and microseconds; 0 before 2.4 and from some sources.
    let at = all.get("Timestamp").and_then(|v| match &**v {
        Value::Structure(s) => match s.fields() {
            [Value::U64(s), Value::U64(us)] if *s > 0 => Some(s.saturating_mul(1000).saturating_add(us / 1000)),
            _ => None,
        },
        _ => None,
    });
    let (battery, charging) = battery.map_or((None, false), |(b, c)| (Some(b), c));
    Some(Fix {
        lat,
        lon,
        acc: f("Accuracy").filter(|a| *a >= 0.0).unwrap_or(0.0) as f32,
        at: at.unwrap_or(now),
        speed: f("Speed").filter(|s| *s >= 0.0).map(|s| s as f32),
        heading: f("Heading").filter(|h| *h >= 0.0).map(|h| h as f32),
        battery,
        charging,
    })
}

#[cfg(test)]
mod tests;
