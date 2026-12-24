//! A notification server for tests, on a D-Bus of the test's own: the
//! desktop's side of org.freedesktop.Notifications, keeping what it was
//! sent and pressing what a person would.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

/// What Notify was called with.
#[derive(Debug, Clone)]
pub struct Sent {
    pub id: u32,
    pub app: String,
    pub replaces: u32,
    pub summary: String,
    pub body: String,
    pub actions: Vec<String>,
    pub hints: HashMap<String, OwnedValue>,
    pub expire: i32,
}

#[derive(Default)]
struct State {
    caps: Vec<String>,
    vendor: String,
    spec: String,
    sent: Vec<Sent>,
    /// Up now, by number.
    up: Vec<u32>,
    closed: Vec<u32>,
    next: u32,
}

#[derive(Clone)]
pub struct Fake {
    state: Arc<Mutex<State>>,
    pub conn: zbus::Connection,
}

struct Iface(Arc<Mutex<State>>);

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Iface {
    fn get_capabilities(&self) -> Vec<String> {
        self.0.lock().unwrap().caps.clone()
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        let s = self.0.lock().unwrap();
        ("fake".into(), s.vendor.clone(), "1".into(), s.spec.clone())
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(&self, app: String, replaces: u32, _icon: String, summary: String, body: String, actions: Vec<String>, hints: HashMap<String, OwnedValue>, expire: i32) -> u32 {
        let mut s = self.0.lock().unwrap();
        // As the spec says: the number it replaces, else a new one.
        let id = if replaces != 0 { replaces } else {
            s.next += 1;
            s.next
        };
        s.up.retain(|i| *i != id);
        s.up.push(id);
        s.sent.push(Sent { id, app, replaces, summary, body, actions, hints, expire });
        id
    }

    async fn close_notification(&self, id: u32, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        {
            let mut s = self.0.lock().unwrap();
            s.up.retain(|i| *i != id);
            s.closed.push(id);
        }
        // 3: closed by a call.
        let _ = Self::notification_closed(&emitter, id, 3).await;
    }

    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, key: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activation_token(emitter: &SignalEmitter<'_>, id: u32, token: &str) -> zbus::Result<()>;
    /// KDE's.
    #[zbus(signal)]
    async fn notification_replied(emitter: &SignalEmitter<'_>, id: u32, text: &str) -> zbus::Result<()>;
}

/// GNOME Shell's (js/ui/notificationDaemon.js).
pub const GNOME: &[&str] = &["actions", "body", "body-markup", "icon-static", "persistence", "sound"];
/// Plasma's.
pub const KDE: &[&str] = &["body", "body-hyperlinks", "body-markup", "body-images", "icon-static", "actions", "persistence", "inline-reply", "x-kde-urls"];

impl Fake {
    pub async fn start(bus: &crate::private_bus::Bus, caps: &[&str]) -> Fake {
        let state = Arc::new(Mutex::new(State { caps: caps.iter().map(|c| c.to_string()).collect(), vendor: "sigcord's tests".into(), spec: "1.2".into(), ..Default::default() }));
        let conn = bus.connect().await;
        conn.object_server().at(super::PATH, Iface(state.clone())).await.unwrap();
        conn.request_name(super::SERVICE).await.unwrap();
        Fake { state, conn }
    }

    pub fn set_caps(&self, caps: &[&str], spec: &str) {
        let mut s = self.state.lock().unwrap();
        (s.caps, s.spec) = (caps.iter().map(|c| c.to_string()).collect(), spec.into());
    }

    /// Who made it, before it's first asked.
    pub fn set_vendor(&self, vendor: &str) {
        self.state.lock().unwrap().vendor = vendor.into();
    }

    pub fn sent(&self) -> Vec<Sent> {
        self.state.lock().unwrap().sent.clone()
    }

    /// The numbers up now.
    pub fn up(&self) -> Vec<u32> {
        self.state.lock().unwrap().up.clone()
    }

    pub fn closed(&self) -> Vec<u32> {
        self.state.lock().unwrap().closed.clone()
    }

    async fn emitter(&self) -> SignalEmitter<'static> {
        self.conn.object_server().interface::<_, Iface>(super::PATH).await.unwrap().signal_emitter().to_owned()
    }

    /// The person clicks a button ("default": the notification itself);
    /// it closes, as desktops do.
    pub async fn press(&self, id: u32, key: &str) {
        let e = self.emitter().await;
        Iface::action_invoked(&e, id, key).await.unwrap();
        self.dismissed(id).await;
    }

    pub async fn token(&self, id: u32, token: &str) {
        Iface::activation_token(&self.emitter().await, id, token).await.unwrap();
    }

    pub async fn reply(&self, id: u32, text: &str) {
        let e = self.emitter().await;
        Iface::notification_replied(&e, id, text).await.unwrap();
        self.dismissed(id).await;
    }

    /// Its time is up (1): KDE says so, and keeps it in its list.
    pub async fn expired(&self, id: u32) {
        Iface::notification_closed(&self.emitter().await, id, 1).await.unwrap();
    }

    /// The person closes it (2).
    pub async fn dismissed(&self, id: u32) {
        self.state.lock().unwrap().up.retain(|i| *i != id);
        Iface::notification_closed(&self.emitter().await, id, 2).await.unwrap();
    }
}
