//! A desktop that isn't there, for the tests and the shots of sharing a
//! screen: a real PipeWire of its own in a folder of the caller's, a
//! compositor's stream on it (stand-ins/compositor.c), and a portal on a
//! D-Bus of the caller's that says yes, says no or waits, as a person
//! before its dialog would. Nothing of this computer's screen is read.
//!
//! Not translated: for the tests.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

/// PipeWire with no devices, no session manager and nobody else's
/// settings.
const PIPEWIRE_CONF: &str = r#"
context.properties = { core.daemon = true core.name = pipewire-0 support.dbus = false mem.allow-mlock = false }
context.spa-libs = { support.* = support/libspa-support }
context.modules = [
  { name = libpipewire-module-protocol-native }
  { name = libpipewire-module-client-node }
  { name = libpipewire-module-link-factory }
  { name = libpipewire-module-metadata }
  { name = libpipewire-module-access args = { access.socket = { pipewire-0 = "unrestricted" } } }
]
"#;

/// What the person says to the dialog.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    /// The dialog is up.
    Thinking,
    Yes,
    /// Cancel (1), or the desktop's own no (2). (The shots' always says
    /// yes, and its stream is left as it is: `say` below.)
    #[cfg_attr(not(test), allow(dead_code))]
    No(u32),
}

#[derive(Clone)]
pub struct World {
    log: Arc<Mutex<Vec<String>>>,
    answer: Arc<watch::Sender<Answer>>,
    socket: PathBuf,
    node: u32,
}

/// PipeWire and the compositor; they end with it.
pub struct Desktop {
    pipewire: Child,
    compositor: Child,
    say: Option<ChildStdin>,
    pub world: World,
}

impl Desktop {
    /// Its files go in `dir`, a new folder of the caller's.
    pub fn start(dir: &Path, w: u32, h: u32) -> std::io::Result<Desktop> {
        let run = dir.join("run");
        std::fs::create_dir_all(&run)?;
        std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o700))?;
        let (conf, source, bin) = (dir.join("pipewire.conf"), dir.join("compositor.c"), dir.join("compositor"));
        std::fs::write(&conf, PIPEWIRE_CONF)?;
        std::fs::write(&source, include_str!("../../stand-ins/compositor.c"))?;
        let flags = Command::new("pkg-config").args(["--cflags", "--libs", "libpipewire-0.3"]).output()?;
        let flags = String::from_utf8_lossy(&flags.stdout).into_owned();
        let cc = Command::new("cc").args(["-O1", "-o"]).args([&bin, &source]).args(flags.split_whitespace()).output()?;
        if !cc.status.success() {
            return Err(std::io::Error::other(String::from_utf8_lossy(&cc.stderr).into_owned()));
        }
        let quiet = |name: &str| std::fs::File::create(dir.join(name)).map(Stdio::from);
        let ours = |c: &mut Command| {
            c.env("XDG_RUNTIME_DIR", &run).env("PIPEWIRE_RUNTIME_DIR", &run).env_remove("PIPEWIRE_REMOTE").env_remove("DBUS_SESSION_BUS_ADDRESS").env_remove("LD_PRELOAD");
        };
        let mut c = Command::new("pipewire");
        c.arg("-c").arg(&conf).stdin(Stdio::null()).stdout(quiet("pipewire.log")?).stderr(quiet("pipewire.err")?);
        ours(&mut c);
        let mut pipewire = c.spawn()?;
        let socket = run.join("pipewire-0");
        let start = Instant::now();
        while !socket.exists() {
            if start.elapsed() > Duration::from_secs(30) || pipewire.try_wait()?.is_some() {
                let _ = (pipewire.kill(), pipewire.wait());
                return Err(std::io::Error::other(format!("PipeWire didn't start: {}", std::fs::read_to_string(dir.join("pipewire.err")).unwrap_or_default())));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut c = Command::new(&bin);
        c.args([w.to_string(), h.to_string()]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(quiet("compositor.log")?);
        ours(&mut c);
        let mut compositor = c.spawn()?;
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(o) = compositor.stdout.take() {
            std::thread::spawn(move || {
                let mut line = String::new();
                let _ = BufReader::new(o).read_line(&mut line);
                let _ = tx.send(line);
            });
        }
        let line = rx.recv_timeout(Duration::from_secs(30)).unwrap_or_default();
        let node = line.trim().strip_prefix("node ").and_then(|n| n.parse().ok());
        let say = compositor.stdin.take();
        let world = World { log: Arc::default(), answer: Arc::new(watch::channel(Answer::Yes).0), socket, node: node.unwrap_or(0) };
        let d = Desktop { pipewire, compositor, say, world };
        match node {
            Some(_) => Ok(d),
            None => Err(std::io::Error::other(format!("the stand-in desktop didn't start: {}", std::fs::read_to_string(dir.join("compositor.log")).unwrap_or_default()))),
        }
    }

    /// A line to the compositor (stand-ins/compositor.c).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn say(&mut self, line: &str) {
        if let Some(s) = &mut self.say {
            let _ = writeln!(s, "{line}");
        }
    }

    /// PipeWire goes, and every stream with it.
    pub fn end_pipewire(&mut self) {
        let _ = (self.pipewire.kill(), self.pipewire.wait());
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.say = None;
        let _ = (self.compositor.kill(), self.compositor.wait());
        self.end_pipewire();
    }
}

impl World {
    pub fn answers(&self, a: Answer) {
        self.answer.send_replace(a);
    }
    /// What's been asked of the portal, and forget it.
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
    pub fn seen(&self, what: &str) -> bool {
        self.log.lock().unwrap().iter().any(|l| l.contains(what))
    }
    fn note(&self, s: String) {
        self.log.lock().unwrap().push(s);
    }
}

/// The portal, on the bus `on` is for, as long as its connection is kept;
/// on the tokio runtime this is called in. Built with the connection, so it
/// listens before anyone can find its name.
pub async fn portal(on: zbus::connection::Builder<'_>, world: World) -> zbus::Result<zbus::Connection> {
    on.serve_at("/org/freedesktop/portal/desktop", ScreenCast(world, tokio::runtime::Handle::current()))?.name("org.freedesktop.portal.Desktop")?.build().await
}

/// Its answers come from the runtime it was put up in: zbus calls it on a
/// thread of its own.
struct ScreenCast(World, tokio::runtime::Handle);

type Options = HashMap<String, OwnedValue>;

/// The options, sorted, without what's new each time.
fn told(o: &Options) -> String {
    let mut v: Vec<String> = o.iter().filter(|(k, _)| !k.ends_with("_token") || *k == "restore_token").map(|(k, v)| format!("{k}={}", **v).replace("uint32 ", "")).collect();
    v.sort();
    v.join(" ")
}

fn word(o: &Options, key: &str) -> String {
    o.get(key).and_then(|v| <&str>::try_from(v).ok()).unwrap_or("none").to_string()
}

/// A request's object: it can be closed until it answers.
struct Request {
    world: World,
    closed: watch::Sender<bool>,
}

#[zbus::interface(name = "org.freedesktop.portal.Request")]
impl Request {
    async fn close(&self) {
        self.world.note("Request.Close".into());
        self.closed.send_replace(true);
    }
}

struct Session(World);

#[zbus::interface(name = "org.freedesktop.portal.Session")]
impl Session {
    async fn close(&self) {
        self.0.note("Session.Close".into());
    }
    #[zbus(signal)]
    async fn closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

impl ScreenCast {
    /// The request's place, and its answer a moment later (or when the
    /// person gives one), as portals do.
    async fn answer(&self, server: &zbus::ObjectServer, header: &zbus::message::Header<'_>, conn: &zbus::Connection, options: &Options, wait: bool, results: HashMap<&'static str, OwnedValue>) -> zbus::fdo::Result<OwnedObjectPath> {
        let who = header.sender().map(|s| s.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        let path = OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/request/{who}/{}", word(options, "handle_token"))).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        let (closed, mut closing) = watch::channel(false);
        server.at(path.clone(), Request { world: self.0.clone(), closed }).await?;
        let (conn, to, at, mut answers) = (conn.clone(), header.sender().map(|s| s.to_owned()), path.clone(), self.0.answer.subscribe());
        self.1.spawn(async move {
            let answer = async {
                if !wait {
                    return Some(Answer::Yes);
                }
                answers.wait_for(|a| *a != Answer::Thinking).await.ok().map(|a| *a)
            };
            let answer = tokio::select! {
                a = answer => a,
                _ = closing.changed() => None,
            };
            let code = match answer {
                Some(Answer::Yes) => 0u32,
                Some(Answer::No(c)) => c,
                _ => return,
            };
            let results = if code == 0 { results } else { HashMap::new() };
            let _ = conn.emit_signal(to, &at, "org.freedesktop.portal.Request", "Response", &(code, results)).await;
            let _ = conn.object_server().remove::<Request, _>(&at).await;
        });
        Ok(path)
    }
}

#[zbus::interface(name = "org.freedesktop.portal.ScreenCast")]
impl ScreenCast {
    #[zbus(property)]
    async fn available_source_types(&self) -> u32 {
        // Screens, windows and virtual screens.
        7
    }
    #[zbus(property)]
    async fn available_cursor_modes(&self) -> u32 {
        7
    }
    #[zbus(property, name = "version")]
    async fn version(&self) -> u32 {
        5
    }

    async fn create_session(&self, options: Options, #[zbus(object_server)] server: &zbus::ObjectServer, #[zbus(header)] header: zbus::message::Header<'_>, #[zbus(connection)] conn: &zbus::Connection) -> zbus::fdo::Result<OwnedObjectPath> {
        self.0.note(format!("CreateSession {}", told(&options)).trim_end().into());
        let session = format!("/org/freedesktop/portal/desktop/session/stand_in/{}", word(&options, "session_handle_token"));
        server.at(ObjectPath::try_from(session.clone()).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?, Session(self.0.clone())).await?;
        self.0.note(format!("session {session}"));
        let v = OwnedValue::try_from(Value::from(session)).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        self.answer(server, &header, conn, &options, false, HashMap::from([("session_handle", v)])).await
    }

    async fn select_sources(&self, _session: OwnedObjectPath, options: Options, #[zbus(object_server)] server: &zbus::ObjectServer, #[zbus(header)] header: zbus::message::Header<'_>, #[zbus(connection)] conn: &zbus::Connection) -> zbus::fdo::Result<OwnedObjectPath> {
        self.0.note(format!("SelectSources {}", told(&options)));
        self.answer(server, &header, conn, &options, false, HashMap::new()).await
    }

    async fn start(&self, _session: OwnedObjectPath, parent: String, options: Options, #[zbus(object_server)] server: &zbus::ObjectServer, #[zbus(header)] header: zbus::message::Header<'_>, #[zbus(connection)] conn: &zbus::Connection) -> zbus::fdo::Result<OwnedObjectPath> {
        self.0.note(format!("Start over {parent:?}"));
        let about: HashMap<&str, Value> = HashMap::from([("source_type", Value::from(1u32))]);
        let streams = OwnedValue::try_from(Value::from(vec![(self.0.node, about)])).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        self.answer(server, &header, conn, &options, true, HashMap::from([("streams", streams)])).await
    }

    async fn open_pipe_wire_remote(&self, _session: OwnedObjectPath, _options: Options) -> zbus::fdo::Result<zbus::zvariant::OwnedFd> {
        self.0.note("OpenPipeWireRemote".into());
        let s = std::os::unix::net::UnixStream::connect(&self.0.socket).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok(std::os::fd::OwnedFd::from(s).into())
    }
}

/// The desktop's own Stop button, for the session `path`.
pub async fn stop_from_the_desktop(conn: &zbus::Connection, path: &str) -> zbus::Result<()> {
    Session::closed(&SignalEmitter::new(conn, path)?).await
}

/// Another program's window on the X server, right at the back, with a
/// colour in each corner; it closes when dropped. The server draws it
/// itself: each corner is a window's background.
#[cfg(feature = "screenshot")]
#[cfg_attr(test, allow(dead_code))]
pub struct OthersWindow(#[allow(dead_code)] x11rb::rust_connection::RustConnection);

#[cfg(feature = "screenshot")]
#[cfg_attr(test, allow(dead_code))]
impl OthersWindow {
    pub fn show(title: &str, program: &str, w: u16, h: u16) -> Result<OthersWindow, Box<dyn std::error::Error>> {
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xproto::{AtomEnum, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, PropMode, StackMode, WindowClass};
        use x11rb::wrapper::ConnectionExt as _;
        let (conn, n) = x11rb::connect(None)?;
        let root = conn.setup().roots[n].root;
        let make = |parent, x: u16, y: u16, w, h, colour| -> Result<u32, Box<dyn std::error::Error>> {
            let win = conn.generate_id()?;
            let about = CreateWindowAux::new().background_pixel(colour);
            conn.create_window(24, win, parent, x as i16, y as i16, w, h, 0, WindowClass::INPUT_OUTPUT, 0, &about)?.check()?;
            Ok(win)
        };
        let win = make(root, 40, 40, w, h, 0)?;
        for (i, colour) in [0xff0000, 0x00ff00, 0x0000ff, 0xffffff].into_iter().enumerate() {
            make(win, i as u16 % 2 * (w / 2), i as u16 / 2 * (h / 2), w - w / 2, h - h / 2, colour)?;
        }
        conn.map_subwindows(win)?.check()?;
        conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, title.as_bytes())?.check()?;
        conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, format!("{program}\0{program}\0").as_bytes())?.check()?;
        conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW))?.check()?;
        conn.map_window(win)?.check()?;
        Ok(OthersWindow(conn))
    }
}
