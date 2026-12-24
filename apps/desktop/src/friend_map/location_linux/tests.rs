//! Our side of GeoClue, against a stand-in service on a D-Bus of the
//! test's own: real messages through a real dbus-daemon, with GeoClue's
//! interfaces (interface/*.xml in its tree) and its own words for a no
//! (src/gclue-service-client.c, 2.8). Nothing reads this computer's place.

use super::*;
use crate::private_bus::Bus;
use crate::test_wait::until;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::ObjectPath;

/// What Start answers.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Yes,
    No(&'static str),
    /// An agent is asking the person.
    Asking,
}

#[derive(Clone)]
struct World {
    log: Arc<Mutex<Vec<String>>>,
    answer: Arc<Mutex<Answer>>,
    /// The desktop's agent, without which GetClient waits.
    agent: Arc<watch::Sender<bool>>,
}

impl World {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    fn note(&self, s: impl Into<String>) {
        self.log.lock().unwrap().push(s.into());
    }
}

struct Manager(World);

const CLIENT_PATH: &str = "/org/freedesktop/GeoClue2/Client/1";

#[zbus::interface(name = "org.freedesktop.GeoClue2.Manager")]
impl Manager {
    async fn get_client(&self, #[zbus(object_server)] server: &zbus::ObjectServer) -> OwnedObjectPath {
        self.0.note("GetClient");
        let _ = self.0.agent.subscribe().wait_for(|there| *there).await;
        let client = Client { world: self.0.clone(), desktop_id: String::new(), level: 0, active: AtomicBool::new(false) };
        server.at(CLIENT_PATH, client).await.unwrap();
        ObjectPath::from_static_str_unchecked(CLIENT_PATH).into()
    }
    async fn delete_client(&self, client: OwnedObjectPath, #[zbus(object_server)] server: &zbus::ObjectServer) {
        assert_eq!(client.as_str(), CLIENT_PATH);
        self.0.note("DeleteClient");
        server.remove::<Client, _>(CLIENT_PATH).await.unwrap();
    }
}

struct Client {
    world: World,
    desktop_id: String,
    level: u32,
    active: AtomicBool,
}

#[zbus::interface(name = "org.freedesktop.GeoClue2.Client")]
impl Client {
    async fn start(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) -> zbus::fdo::Result<()> {
        self.world.note(format!("Start {} level={}", self.desktop_id, self.level));
        let answer = *self.world.answer.lock().unwrap();
        match answer {
            Answer::Yes => {
                self.active.store(true, Ordering::SeqCst);
                self.active_changed(&emitter).await?;
                Ok(())
            }
            Answer::No(why) => Err(zbus::fdo::Error::AccessDenied(why.into())),
            Answer::Asking => std::future::pending().await,
        }
    }
    fn stop(&self) {
        self.active.store(false, Ordering::SeqCst);
    }
    #[zbus(property)]
    fn desktop_id(&self) -> String {
        self.desktop_id.clone()
    }
    #[zbus(property)]
    fn set_desktop_id(&mut self, id: String) {
        self.desktop_id = id;
    }
    #[zbus(property)]
    fn requested_accuracy_level(&self) -> u32 {
        self.level
    }
    #[zbus(property)]
    fn set_requested_accuracy_level(&mut self, level: u32) {
        self.level = level;
    }
    #[zbus(property)]
    fn active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }
    #[zbus(signal)]
    async fn location_updated(emitter: &SignalEmitter<'_>, old: ObjectPath<'_>, new: ObjectPath<'_>) -> zbus::Result<()>;
}

struct Location {
    lat: f64,
    lon: f64,
    at: u64,
}

#[zbus::interface(name = "org.freedesktop.GeoClue2.Location")]
impl Location {
    #[zbus(property)]
    fn latitude(&self) -> f64 {
        self.lat
    }
    #[zbus(property)]
    fn longitude(&self) -> f64 {
        self.lon
    }
    #[zbus(property)]
    fn accuracy(&self) -> f64 {
        30.0
    }
    #[zbus(property)]
    fn altitude(&self) -> f64 {
        -f64::MAX
    }
    #[zbus(property)]
    fn speed(&self) -> f64 {
        -1.0
    }
    #[zbus(property)]
    fn heading(&self) -> f64 {
        -1.0
    }
    #[zbus(property)]
    fn description(&self) -> String {
        "test".into()
    }
    #[zbus(property)]
    fn timestamp(&self) -> (u64, u64) {
        (self.at / 1000, self.at % 1000 * 1000)
    }
}

/// GeoClue on `bus`: its connection, to act through, and what it heard.
async fn geoclue(bus: &Bus, answer: Answer) -> (zbus::Connection, World) {
    let world = World { log: Default::default(), answer: Arc::new(Mutex::new(answer)), agent: Arc::new(watch::channel(true).0) };
    let conn = bus.connect().await;
    conn.object_server().at(MANAGER_PATH, Manager(world.clone())).await.unwrap();
    conn.request_name(SERVICE).await.unwrap();
    (conn, world)
}

/// It found where we are; gives when.
async fn found(conn: &zbus::Connection, lat: f64, lon: f64) -> u64 {
    static N: AtomicU32 = AtomicU32::new(0);
    let path = format!("{CLIENT_PATH}/Location/{}", N.fetch_add(1, Ordering::Relaxed));
    let at = guild_core::ids::now_ms();
    conn.object_server().at(path.as_str(), Location { lat, lon, at }).await.unwrap();
    let client = conn.object_server().interface::<_, Client>(CLIENT_PATH).await.unwrap();
    Client::location_updated(client.signal_emitter(), ObjectPath::from_static_str_unchecked("/"), ObjectPath::try_from(path).unwrap()).await.unwrap();
    at
}

/// The desktop's switch went off or on while we looked.
async fn switched(conn: &zbus::Connection, on: bool) {
    let client = conn.object_server().interface::<_, Client>(CLIENT_PATH).await.unwrap();
    let client_now = client.get().await;
    client_now.active.store(on, Ordering::SeqCst);
    client_now.active_changed(client.signal_emitter()).await.unwrap();
}

const SHORT: Waits = Waits { agent: Duration::from_secs(600), no_fix: Duration::from_secs(600), again: Duration::from_millis(50) };

fn started() -> String {
    format!("Start {DESKTOP_ID} level={EXACT}")
}

#[tokio::test]
async fn nothing_is_asked_until_the_map_wants_it_and_a_fix_arrives() {
    let bus = Bus::start();
    let (geoclue, world) = geoclue(&bus, Answer::Yes).await;
    let (tx, mut fixes) = tokio::sync::mpsc::unbounded_channel();
    let mut l = Locator::on(Some(bus.address.clone()), SHORT, tx);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(world.log().is_empty(), "nothing before sharing is on: {:?}", world.log());

    l.set(Capture::Background);
    until("started", || world.log() == ["GetClient".to_string(), started()]).await;
    let at = found(&geoclue, 37.8, -122.4).await;
    let f = crate::test_wait::within("a fix", fixes.recv()).await.unwrap();
    assert_eq!((f.lat, f.lon, f.acc, f.at), (37.8, -122.4, 30.0, at));
    assert_eq!((f.speed, f.heading), (None, None), "-1 is unknown");
    assert_eq!(l.why(), None);

    // A step isn't news in the background; it is once a friend looks.
    found(&geoclue, 37.8001, -122.4).await;
    found(&geoclue, 37.9, -122.5).await;
    assert_eq!(crate::test_wait::within("a fix", fixes.recv()).await.unwrap().lat, 37.9);
    l.set(Capture::Live);
    tokio::time::sleep(Duration::from_millis(100)).await;
    found(&geoclue, 37.9001, -122.5).await;
    assert_eq!(crate::test_wait::within("a fix", fixes.recv()).await.unwrap().lat, 37.9001);
    assert_eq!(world.log().len(), 2, "started once: {:?}", world.log());

    // Off: GeoClue forgets us, and nothing more comes.
    l.set(Capture::Off);
    until("gone", || world.log().last().is_some_and(|s| s == "DeleteClient")).await;
    assert!(fixes.try_recv().is_err());
}

/// Each way GeoClue says no, in its own words, is one of core's reasons.
#[tokio::test]
async fn each_no_is_a_reason() {
    for (text, why) in [
        ("Geolocation disabled for UID 1000", NoLocation::SwitchedOff),
        ("'org.signalguilds.desktop' disallowed, no agent for UID 1000", NoLocation::NoAgent),
        ("'org.signalguilds.desktop' disallowed by configuration for UID 1000", NoLocation::Denied),
        ("Agent rejected 'org.signalguilds.desktop' for user '1000'. Please ensure that 'org.signalguilds.desktop' has installed a valid org.signalguilds.desktop.desktop file.", NoLocation::Denied),
    ] {
        let bus = Bus::start();
        let (_geoclue, world) = geoclue(&bus, Answer::No(text)).await;
        let (tx, mut fixes) = tokio::sync::mpsc::unbounded_channel();
        let mut l = Locator::on(Some(bus.address.clone()), SHORT, tx);
        l.set(Capture::Foreground);
        until(text, || l.why() == Some(why)).await;
        assert!(fixes.try_recv().is_err());
        let starts = || world.log().iter().filter(|s| s.starts_with("Start")).count();
        if why == NoLocation::Denied {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert_eq!(starts(), 1, "a no isn't asked again");
            // Until sharing starts again.
            l.set(Capture::Off);
            until("off", || l.why().is_none()).await;
            *world.answer.lock().unwrap() = Answer::Yes;
            l.set(Capture::Foreground);
        } else {
            // Turned on (or an agent started): it goes on by itself.
            until("asked again", || starts() > 2).await;
            assert_eq!(l.why(), Some(why), "still said meanwhile");
            *world.answer.lock().unwrap() = Answer::Yes;
        }
        until("allowed now", || l.why().is_none()).await;
    }
}

#[tokio::test]
async fn no_geoclue_and_no_bus_are_no_service() {
    let bus = Bus::start();
    let (tx, _fixes) = tokio::sync::mpsc::unbounded_channel();
    let mut l = Locator::on(Some(bus.address.clone()), SHORT, tx.clone());
    l.set(Capture::Background);
    until("no service", || l.why() == Some(NoLocation::NoService)).await;
    // It's installed and starts: found by itself.
    let (_geoclue, world) = geoclue(&bus, Answer::Yes).await;
    until("found", || world.log().iter().any(|s| s.starts_with("Start"))).await;
    until("no reason left", || l.why().is_none()).await;

    let mut l = Locator::on(Some("unix:path=/nonexistent/sg-bus".into()), SHORT, tx);
    l.set(Capture::Background);
    until("no bus", || l.why() == Some(NoLocation::NoService)).await;
}

/// The switch goes off while we share: GeoClue says so through Active, and
/// back on starts us again itself. And GeoClue itself going away.
#[tokio::test]
async fn the_switch_turned_while_sharing() {
    let bus = Bus::start();
    let (conn, world) = geoclue(&bus, Answer::Yes).await;
    let (tx, _fixes) = tokio::sync::mpsc::unbounded_channel();
    let mut l = Locator::on(Some(bus.address.clone()), Waits { again: Duration::from_secs(600), ..SHORT }, tx);
    l.set(Capture::Background);
    until("started", || world.log().len() == 2).await;
    switched(&conn, false).await;
    until("off", || l.why() == Some(NoLocation::SwitchedOff)).await;
    switched(&conn, true).await;
    until("on", || l.why().is_none()).await;
    conn.release_name(SERVICE).await.unwrap();
    until("gone", || l.why() == Some(NoLocation::NoService)).await;
}

/// No agent on this desktop: GeoClue never answers, so we say why, and go
/// on by ourselves once one starts. Stopping doesn't wait for it.
#[tokio::test]
async fn without_an_agent() {
    let bus = Bus::start();
    let (_conn, world) = geoclue(&bus, Answer::Yes).await;
    world.agent.send_replace(false);
    let (tx, _fixes) = tokio::sync::mpsc::unbounded_channel();
    let mut l = Locator::on(Some(bus.address.clone()), Waits { agent: Duration::from_millis(50), ..SHORT }, tx);
    l.set(Capture::Background);
    until("no agent", || l.why() == Some(NoLocation::NoAgent)).await;
    l.set(Capture::Off);
    until("off", || l.why().is_none()).await;
    l.set(Capture::Background);
    until("no agent", || l.why() == Some(NoLocation::NoAgent)).await;
    world.agent.send_replace(true);
    until("started", || world.log().last() == Some(&started()) && l.why().is_none()).await;
}

/// It may ask, and look, for as long as it likes, but we say it when
/// there's nothing to share; and stopping while it asks doesn't wait.
#[tokio::test]
async fn looking_for_long_and_asking_for_long() {
    let bus = Bus::start();
    let (conn, world) = geoclue(&bus, Answer::Yes).await;
    let (tx, mut fixes) = tokio::sync::mpsc::unbounded_channel();
    let mut l = Locator::on(Some(bus.address.clone()), Waits { no_fix: Duration::from_millis(50), ..SHORT }, tx);
    l.set(Capture::Background);
    until("nothing found", || l.why() == Some(NoLocation::NoFix)).await;
    found(&conn, 1.0, 2.0).await;
    crate::test_wait::within("a fix", fixes.recv()).await.unwrap();
    until("found", || l.why().is_none()).await;
    l.set(Capture::Off);
    until("deleted", || world.log().last().is_some_and(|s| s == "DeleteClient")).await;

    *world.answer.lock().unwrap() = Answer::Asking;
    l.set(Capture::Background);
    until("asking", || world.log().last().is_some_and(|s| s.starts_with("Start"))).await;
    assert_eq!(l.why(), None);
    // GeoClue forgets us as our connection goes.
    l.set(Capture::Off);
    tokio::time::sleep(Duration::from_millis(200)).await;
    l.set(Capture::Background);
    until("asked anew", || world.log().iter().filter(|s| *s == "GetClient").count() == 3).await;
}

/// By hand, against a GeoClue that's really running, on a bus of its own
/// (SG_GEOCLUE_BUS, never this computer's): says what we made of it, for
/// SG_GEOCLUE_SECS. See docs/design/desktop-platforms.md, Location on
/// Linux and Windows.
#[tokio::test]
#[ignore = "needs a real GeoClue on a bus of its own (SG_GEOCLUE_BUS)"]
async fn a_real_geoclue() {
    let bus = std::env::var("SG_GEOCLUE_BUS").expect("SG_GEOCLUE_BUS");
    let secs: u64 = std::env::var("SG_GEOCLUE_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    let (tx, mut fixes) = tokio::sync::mpsc::unbounded_channel();
    let mut l = Locator::on(Some(bus), Waits { agent: Duration::from_secs(4), again: Duration::from_secs(2), no_fix: Duration::from_secs(10) }, tx);
    l.set(Capture::Background);
    let start = std::time::Instant::now();
    let mut said = None;
    println!("asked");
    while start.elapsed().as_secs() < secs {
        if start.elapsed().as_secs() > secs / 2 {
            l.set(Capture::Live);
        }
        while let Ok(f) = fixes.try_recv() {
            println!("{:>4.1} s  {f:?}", start.elapsed().as_secs_f32());
        }
        if said != Some(l.why()) {
            said = Some(l.why());
            println!("{:>4.1} s  why: {:?}", start.elapsed().as_secs_f32(), l.why());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    l.set(Capture::Off);
    tokio::time::sleep(Duration::from_millis(500)).await;
    println!("off");
}

#[test]
fn a_location_with_nothing_but_a_place() {
    let v = |f: f64| OwnedValue::from(f);
    let all = |lat: f64| HashMap::from([("Latitude".to_string(), v(lat)), ("Longitude".to_string(), v(2.0))]);
    let f = fix_of(&all(1.0), Some((50, false)), 42).unwrap();
    assert_eq!((f.lat, f.lon, f.acc, f.at, f.battery, f.charging), (1.0, 2.0, 0.0, 42, Some(50), false));
    assert_eq!(fix_of(&all(91.0), None, 42), None);
    assert_eq!(fix_of(&all(f64::NAN), None, 42), None);
    assert_eq!(fix_of(&HashMap::new(), None, 42), None);
}

/// The whole of it: the friend map of a real client (on the mock network)
/// asks GeoClue for nothing until this computer is chosen, then its fix is
/// where the map says we are, and the reason is there for the map to say.
#[gpui_kit::test]
fn the_map_asks_only_once_this_computer_shares(cx: &mut gpui_kit::TestAppContext) {
    cx.executor().allow_parking();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let _in_rt = runtime.enter();
    let bus = Bus::start();
    let (geoclue, world) = runtime.block_on(geoclue(&bus, Answer::Yes));
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    // Ada, sharing with nobody to begin with. (The demo's own account is
    // the one that moves by itself.)
    let (me, friend) = (demo.bots[0].clone(), demo.bots[1].me());
    for f in [&demo.you.me(), &friend] {
        runtime.block_on(me.map_share(f, Default::default())).unwrap();
    }
    me.map_set_default_source(false);
    runtime.block_on(me.map_enable(false));
    let rt = crate::bridge::Rt::new(runtime.handle().clone());
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let locator = Locator::on(Some(bus.address.clone()), SHORT, tx);
    cx.update(|cx| crate::friend_map::follow_with(me.clone(), &rt, locator, rx, cx));
    let ticks = |cx: &mut gpui_kit::TestAppContext, what: &str, f: &dyn Fn() -> bool| {
        crate::test_wait::until_blocking(what, || {
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            f()
        })
    };
    let settle = |cx: &mut gpui_kit::TestAppContext| {
        for _ in 0..10 {
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    settle(cx);
    assert!(world.log().is_empty(), "the map is off");
    runtime.block_on(me.map_enable(true));
    settle(cx);
    assert!(world.log().is_empty(), "the map is on, our phone shares");
    runtime.block_on(me.map_set_source(true));
    settle(cx);
    assert!(world.log().is_empty(), "chosen, but with nobody to share with and the map closed");
    runtime.block_on(me.map_share(&friend, guild_core::friend_map::Share { mode: Some(guild_core::friend_map::ShareMode::Precise), ..Default::default() })).unwrap();
    ticks(cx, "GeoClue asked", &|| world.log().last().is_some_and(|s| *s == started()));
    runtime.block_on(found(&geoclue, 48.85, 2.35));
    ticks(cx, "our own pin", &|| me.map_view().me.is_some_and(|m| (m.lat, m.lon) == (48.85, 2.35)));

    runtime.block_on(switched(&geoclue, false));
    ticks(cx, "why, for the map to say", &|| *crate::friend_map::WHY.lock().unwrap() == Some(NoLocation::SwitchedOff));
    runtime.block_on(me.map_set_source(false));
    ticks(cx, "GeoClue let go", &|| world.log().last().is_some_and(|s| s == "DeleteClient"));
    ticks(cx, "no reason left", &|| crate::friend_map::WHY.lock().unwrap().is_none());
}
