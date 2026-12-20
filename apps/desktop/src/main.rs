//! sigcord desktop client (GPUI), formerly signal-guilds.
//!
//! ```text
//! guild-desktop                              # real Signal via presage (links on first run); demo if built without `presage`
//! guild-desktop --signal [--name "My Mac"]   # same, explicitly
//! guild-desktop --demo                       # mock network with chatty bots
//! guild-desktop --signal-cli [--account N]   # real Signal through an already-linked signal-cli
//! ```

mod about;
mod app;
mod appearance;
mod bridge;
mod demo_bot;
mod discovery;
mod dock;
mod forms;
mod friend_map;
mod invites;
#[cfg_attr(not(feature = "presage"), allow(dead_code))]
mod link;
mod local_time;
mod media;
mod onboarding;
mod overrides;
mod pixels;
mod player;
#[cfg(all(feature = "presage", target_os = "macos"))]
mod capture;
// Apple's Vision cut-out, a reference for ours in tests only (DESIGN.md,
// Making sticker packs, The model).
#[cfg(all(test, target_os = "macos"))]
mod vision_reference;
mod settings;
#[cfg(feature = "screenshot")]
mod shots;
mod backup;
mod templates;
mod webhooks;
mod theme;
mod twemoji;
mod updates;
mod video_reactions;
/// Tests' waits, shared with guild-core's tests.
#[cfg(test)]
#[path = "../../../crates/guild-core/tests/support/mod.rs"]
mod test_wait;

use gpui_kit::*;
use guild_core::{Backend, Client, ClientOptions};
use link::{LinkProgress, LinkView};
use std::path::PathBuf;
use std::sync::Arc;

pub use bridge::Rt;

enum Mode {
    Demo,
    Signal { name: String },
    SignalCli { account: Option<String> },
}

fn parse_args() -> (Mode, Option<PathBuf>) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = if cfg!(feature = "presage") { Mode::Signal { name: String::new() } } else { Mode::Demo };
    let mut account = None;
    let mut name = None;
    let mut shots = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--demo" => mode = Mode::Demo,
            "--signal" => {
                if !cfg!(feature = "presage") {
                    eprintln!("--signal needs a build with `--features presage` (./dev signal)");
                    std::process::exit(2);
                }
                mode = Mode::Signal { name: String::new() };
            }
            "--name" => {
                i += 1;
                name = args.get(i).cloned();
            }
            "--signal-cli" => mode = Mode::SignalCli { account: None },
            "--account" => {
                i += 1;
                account = args.get(i).cloned();
            }
            "--screenshot" => {
                // Shots post nothing to the real notification center.
                app::notify::disable_system_notifications();
                i += 1;
                shots = args.get(i).map(PathBuf::from);
                if !cfg!(feature = "screenshot") {
                    eprintln!("--screenshot needs a build with `--features screenshot`");
                    std::process::exit(2);
                }
            }
            "-h" | "--help" => {
                println!("usage: guild-desktop [--signal [--name NAME] | --demo | --signal-cli [--account +15551234567]] [--screenshot DIR]");
                std::process::exit(0);
            }
            // Older macOS passes a process serial number to apps it opens.
            psn if psn.starts_with("-psn_") => {}
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    match mode {
        Mode::SignalCli { .. } => mode = Mode::SignalCli { account },
        Mode::Signal { .. } => mode = Mode::Signal { name: name.unwrap_or_else(default_device_name) },
        Mode::Demo => {}
    }
    (mode, shots)
}

fn default_device_name() -> String {
    let host = std::process::Command::new("scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Mac".into());
    format!("sigcord on {host}")
}

pub fn data_root() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Library/Application Support/signal-guilds")
}

/// Start a client on any backend. This is the hook every real backend uses:
/// `--signal-cli` builds a `guild_signalcli::SignalCliBackend`, wraps it in
/// an `Arc<dyn Backend>` and calls this.
pub fn client_for_backend(rt: &Rt, backend: Arc<dyn Backend>, data_dir: PathBuf) -> Client {
    let c = rt.handle().block_on(Client::start(backend, ClientOptions { data_dir: Some(data_dir), ..Default::default() }));
    friend_map::not_the_source_by_default(&c);
    c
}

/// What places and takes 1:1 calls.
#[derive(Clone)]
enum CallEngine {
    /// signal-cli: no calls, so no call button.
    None,
    /// The demo acts calls out.
    Demo(Arc<guild_core::calls::DemoCalls>),
    /// Real Signal: RingRTC, through Signal's relays.
    #[cfg(feature = "presage")]
    Signal,
}

impl CallEngine {
    /// Where our video comes from: the demo makes it up and never touches
    /// the camera or screen; only real Signal captures.
    fn capture(&self) -> app::Capture {
        match self {
            CallEngine::None => app::Capture::None,
            CallEngine::Demo(_) => app::Capture::MadeUp,
            #[cfg(all(feature = "presage", target_os = "macos"))]
            CallEngine::Signal => app::Capture::Real,
            #[cfg(all(feature = "presage", not(target_os = "macos")))]
            CallEngine::Signal => app::Capture::None,
        }
    }

    #[cfg_attr(not(feature = "presage"), allow(unused_variables))]
    fn start(&self, client: &Client, rt: &Rt) -> Option<Arc<dyn guild_core::calls::CallControl>> {
        match self {
            CallEngine::None => None,
            CallEngine::Demo(d) => Some(d.clone()),
            #[cfg(feature = "presage")]
            CallEngine::Signal => {
                // It spawns onto the runtime it's started in.
                let _in_rt = rt.handle().enter();
                match guild_calls::Calls::start(client.clone(), guild_calls::CallOptions::default()) {
                    Ok(c) => Some(Arc::new(c)),
                    Err(e) => {
                        tracing::warn!("calls didn't start, so there's no call button: {e:#}");
                        None
                    }
                }
            }
        }
    }
}

#[cfg_attr(not(feature = "presage"), allow(dead_code))]
enum Start {
    Ready(Client),
    Link(tokio::sync::mpsc::UnboundedReceiver<LinkProgress>),
}

/// RUST_LOG, or "info". libsignal-service logs every dropped socket as an
/// ERROR, though we reconnect within seconds; our receive loop reports
/// outages at a level that matches how long they last instead. Name the
/// target in RUST_LOG to see its lines again.
fn log_filter() -> tracing_subscriber::EnvFilter {
    let spec = std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into());
    let mut f = tracing_subscriber::EnvFilter::try_new(&spec).unwrap_or_else(|_| "info".into());
    if !spec.contains("libsignal_service") {
        f = f.add_directive("libsignal_service::websocket=off".parse().expect("directive"));
    }
    f
}

/// Logs go to the terminal, and from the first line on to the debug log
/// (app/debug_log.rs): ~/Library/Logs/sigcord, scrubbed, what Privacy &
/// Safety → Debug log shows, copies and sends.
fn init_logging() {
    app::debug_log::init_logging(log_filter());
}

actions!(signal_guilds, [Quit, HideApp]);

/// The app menu: Hide and Quit, with their usual keys. Help → Debug Log,
/// the phone's shake on a computer (app/debug_log.rs).
fn app_menu(cx: &mut App) {
    use app::debug_log::{OpenDebugLog, DEBUG_LOG_KEY};
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &HideApp, cx| cx.hide());
    cx.on_action(|_: &OpenDebugLog, cx| app::debug_log::open_from_menu(cx));
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None), KeyBinding::new("cmd-h", HideApp, None), KeyBinding::new(DEBUG_LOG_KEY, OpenDebugLog, None)]);
    cx.set_menus(vec![
        Menu {
            name: "sigcord".into(),
            items: vec![MenuItem::action("Hide sigcord", HideApp), MenuItem::separator(), MenuItem::action("Quit sigcord", Quit)],
            disabled: false,
        },
        Menu { name: "Help".into(), items: vec![MenuItem::action("Debug Log", OpenDebugLog)], disabled: false },
    ]);
}

/// Show the app again after its window was closed (it was only hidden).
fn unhide(cx: &mut App) {
    #[cfg(all(target_os = "macos", feature = "presage"))]
    // SAFETY: on the main thread (GPUI's callbacks run there); NSApp
    // exists once the application runs.
    unsafe {
        use objc2::runtime::AnyObject;
        let app: *mut AnyObject = objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
        if !app.is_null() {
            let _: () = objc2::msg_send![app, unhide: std::ptr::null_mut::<AnyObject>()];
        }
    }
    cx.activate(true);
}

fn main() {
    init_logging();
    let (mode, shots) = parse_args();
    // A real account keeps running when its window closes, like Signal
    // Desktop: it still gets messages, rings and notifies. The demo and the
    // screenshots quit.
    let keep_running = !matches!(mode, Mode::Demo) && shots.is_none();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(4).build().expect("tokio runtime");
    let rt = Rt::new(runtime.handle().clone());

    // Keep whatever owns the client's world alive for the life of the app.
    let mut _keep_alive: Option<Box<dyn std::any::Any>> = None;
    let mut calls = CallEngine::None;
    let start = match mode {
        Mode::Demo => {
            // A fresh directory per run: the demo world is rebuilt each time
            // with new accounts, so yesterday's state would not match it.
            let dir = std::env::temp_dir().join(format!("signal-guilds-demo-{}", std::process::id()));
            // Screenshots want a still world: no chatter bots.
            let demo = runtime.block_on(guild_core::demo::start(Some(dir), shots.is_none())).expect("demo world");
            // The screenshot driver has the bots post things only others can
            // send you (image attachments, files).
            #[cfg(feature = "screenshot")]
            shots::set_bots(demo.bots.clone());
            #[cfg(feature = "screenshot")]
            shots::set_network(demo.network.clone());
            #[cfg(feature = "screenshot")]
            shots::set_vanilla(demo.vanilla.clone());
            // Ada's bot answers /vote with buttons. The screenshots register
            // their own commands; otherwise /vote is hers from the start.
            if let Some(ada) = demo.bots.first().cloned() {
                demo_bot::spawn_vote_bot(runtime.handle(), ada.clone());
                if shots.is_none() {
                    let (you, sid) = (demo.you.clone(), demo.server.clone());
                    runtime.spawn(async move { you.register_command_list(&sid, &ada.me(), demo_bot::demo_commands(&ada.me())).await });
                }
            }
            let c = demo.you.clone();
            // It keeps the runtime's handle: made inside it.
            let demo_calls = {
                let _in_rt = runtime.enter();
                Arc::new(guild_core::calls::DemoCalls::new(c.clone()))
            };
            #[cfg(feature = "screenshot")]
            shots::set_demo_calls(demo_calls.clone());
            calls = CallEngine::Demo(demo_calls);
            _keep_alive = Some(Box::new(demo));
            Start::Ready(c)
        }
        Mode::Signal { name } => {
            #[cfg(feature = "presage")]
            {
                calls = CallEngine::Signal;
            }
            start_presage(&rt, name)
        }
        Mode::SignalCli { account } => {
            let opts = guild_signalcli::SignalCliOptions { account, ..Default::default() };
            match runtime.block_on(guild_signalcli::SignalCliBackend::start(opts)) {
                Ok(b) => Start::Ready(client_for_backend(&rt, Arc::new(b), data_root().join("signal-cli"))),
                Err(e) => {
                    eprintln!("signal-cli: {e:#}\nLink it first: cargo run -p guild-signalcli --example link");
                    std::process::exit(1);
                }
            }
        }
    };

    let shots_off = shots.is_none();
    let application = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    // Clicking the Dock icon, or opening it again from Spotlight.
    application.on_reopen(unhide);
    application.run(move |cx| {
        gpui_kit::init(cx);
        app_menu(cx);
        // A new build's first start that quits cleanly isn't a crash
        // (updates/guard.rs).
        cx.on_app_quit(|_| {
            updates::guard::on_quit();
            async {}
        })
        .detach();
        // The theme chosen on this computer; the screenshots always use
        // the default and save nothing.
        appearance::init(shots_off.then(|| data_root().join("appearance.json")), cx);
        // The link window closes once the main one is open, so only quit
        // when nothing is left.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        match start {
            Start::Ready(client) => open_main(client, rt.clone(), calls.clone(), shots.clone(), None, keep_running, cx),
            Start::Link(mut progress) => {
                let opened = gpui_kit::open_window(window_options("Link sigcord", size(px(560.), px(720.)), cx), cx, |_, cx| {
                    cx.new(|_| LinkView::new("Link sigcord to Signal"))
                });
                let rt = rt.clone();
                cx.spawn(async move |cx| {
                    let Ok((handle, view)) = opened.await else { return };
                    while let Some(p) = progress.recv().await {
                        match p {
                            LinkProgress::Url(url) => {
                                let _ = view.update(cx, |v, cx| v.show_url(url, cx));
                            }
                            LinkProgress::Linked => {
                                let _ = view.update(cx, |v, cx| {
                                    v.state = link::LinkState::Finishing;
                                    cx.notify()
                                });
                            }
                            LinkProgress::OfferRestore { me, dir, reply } => {
                                // Restored or skipped: back to "Syncing…", and
                                // the client starts on the data dir.
                                let reply = std::cell::RefCell::new(Some(reply));
                                let v2 = view.clone();
                                let on_done: std::rc::Rc<dyn Fn(&mut App)> = std::rc::Rc::new(move |cx| {
                                    if let Some(r) = reply.borrow_mut().take() {
                                        let _ = r.send(());
                                    }
                                    v2.update(cx, |v, cx| {
                                        v.state = link::LinkState::Finishing;
                                        cx.notify()
                                    });
                                });
                                let _ = handle.update(cx, |_, window, cx| {
                                    let form = cx.new(|cx| backup::RestoreForm::new(me, dir, on_done, window, cx));
                                    view.update(cx, |v, cx| {
                                        v.state = link::LinkState::Restore(form);
                                        cx.notify()
                                    });
                                });
                            }
                            LinkProgress::Failed(e) => {
                                let _ = view.update(cx, |v, cx| {
                                    v.state = link::LinkState::Failed(e);
                                    cx.notify()
                                });
                            }
                            LinkProgress::Ready(client) => {
                                // Close the link window only once the main one
                                // is up: with no window open even for a moment,
                                // the app quits.
                                let close: Box<dyn FnOnce(&mut AsyncApp)> = Box::new(move |cx| {
                                    let _ = handle.update(cx, |_, w, _| w.remove_window());
                                });
                                let _ = cx.update(|cx| open_main(client, rt.clone(), calls.clone(), None, Some(close), keep_running, cx));
                                break;
                            }
                        }
                    }
                })
                .detach();
            }
        }
    });
    drop(_keep_alive);
}

pub(crate) fn window_options(title: &'static str, sz: Size<Pixels>, cx: &mut App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, sz, cx))),
        titlebar: Some(TitlebarOptions { title: Some(title.into()), ..Default::default() }),
        ..Default::default()
    }
}

fn open_main(client: Client, rt: Rt, calls: CallEngine, shots: Option<PathBuf>, then: Option<Box<dyn FnOnce(&mut AsyncApp)>>, keep_running: bool, cx: &mut App) {
    // The demo's map is made up; a real account's may use the Mac's location.
    let (map_client, map_rt, real) = (client.clone(), rt.clone(), !matches!(calls, CallEngine::Demo(_)));
    // Updates through the update group: a linked account (presage, as
    // Android's), never the demo or the screenshots.
    #[cfg(feature = "presage")]
    let updatable = matches!(calls, CallEngine::Signal) && shots.is_none();
    #[cfg(not(feature = "presage"))]
    let updatable = false;
    let (up_client, up_rt) = (client.clone(), rt.clone());
    let engine = app::CallSetup {
        engine: calls.start(&client, &rt),
        capture: calls.capture(),
        // The screenshots never make a sound.
        sounds: shots.is_none(),
    };
    let mut opts = window_options("sigcord", size(px(1320.), px(840.)), cx);
    // After a restart into an update, where the window was.
    updates::place_window(&mut opts);
    let opened = gpui_kit::open_window(opts, cx, move |window, cx| {
        appearance::follow_system(window);
        if keep_running {
            // Closing hides the app instead (Quit is in its menu, ⌘Q).
            window.on_window_should_close(cx, |_, cx| {
                cx.hide();
                false
            });
        }
        cx.new(|cx| {
            let mut a = app::GuildApp::new(client.clone(), rt.clone(), engine.clone(), window, cx);
            if keep_running {
                a.badge_the_dock();
            }
            a
        })
    });
    cx.spawn(async move |cx| {
        let (handle, view) = match opened.await {
            Ok(x) => x,
            Err(e) => {
                tracing::error!("could not open window: {e}");
                return;
            }
        };
        // For Help → Debug Log.
        let _ = cx.update(|cx| app::debug_log::main_window_opened(handle, view.downgrade(), cx));
        // The screenshots leave its toasts out of other states' pictures.
        if shots.is_none() {
            let _ = cx.update(|cx| friend_map::start(view.clone(), map_client, map_rt, real, cx));
        }
        if updatable {
            cx.update(|cx| {
                updates::put_back(&view, handle, cx);
                updates::start(view.clone(), handle, up_client, up_rt, cx)
            });
        }
        if let Some(then) = then {
            then(cx);
        }
        #[cfg(feature = "screenshot")]
        if let Some(dir) = shots {
            let _ = cx.update(|cx| shots::run(handle, view, dir, cx));
        }
        #[cfg(not(feature = "screenshot"))]
        let _ = (handle, view, shots, &cx);
    })
    .detach();
}

/// Real Signal through presage: open the linked store, or link first.
#[cfg(feature = "presage")]
fn start_presage(rt: &Rt, name: String) -> Start {
    use guild_presage::PresageBackend;
    let dir = data_root().join("presage");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("cannot create {}: {e}", dir.display());
        std::process::exit(1);
    }
    // One copy per account: two would fight over the same store. A second
    // start (from a terminal while the app runs, say) just stops.
    match std::fs::File::create(dir.join("instance.lock")).map(|f| (f.try_lock(), f)) {
        Ok((Ok(()), f)) => std::mem::forget(f),
        Ok((Err(std::fs::TryLockError::WouldBlock), _)) => {
            eprintln!("sigcord is already running for this account (click it in the Dock)");
            std::process::exit(0);
        }
        Ok((Err(e), _)) => tracing::warn!("instance lock: {e}"),
        Err(e) => tracing::warn!("instance lock: {e}"),
    }
    // This copy holds the account: before its store opens, a new build's
    // first start counts itself, and an earlier start that crashed puts
    // the old app back (DESIGN.md, "Mac updates through the same group").
    updates::guard::start();
    let db = dir.join("store.db");
    match rt.handle().block_on(PresageBackend::open(&db)) {
        Ok(Some(b)) => Start::Ready(client_for_backend(rt, Arc::new(b), dir)),
        Ok(None) => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            rt.spawn(async move {
                // Signal closes the pairing socket after about 90 s with no
                // scan. Like Signal Desktop, show a fresh code then, for a
                // while (an hour), rather than a dead one.
                let mut attempt = 0;
                loop {
                    attempt += 1;
                    let url_tx = tx.clone();
                    let started = std::time::Instant::now();
                    match PresageBackend::link(&db, &name, move |url| {
                        let _ = url_tx.send(LinkProgress::Url(url));
                    })
                    .await
                    {
                        Ok(b) => {
                            let _ = tx.send(LinkProgress::Linked);
                            // A fresh install: offer a backup before the
                            // client starts on this data dir.
                            if backup::needs_restore(&dir) {
                                let (reply, answered) = tokio::sync::oneshot::channel();
                                let me = guild_core::Backend::me(&b);
                                if tx.send(LinkProgress::OfferRestore { me, dir: dir.clone(), reply }).is_ok() {
                                    let _ = answered.await;
                                }
                            }
                            let c = Client::start(Arc::new(b), ClientOptions { data_dir: Some(dir), ..Default::default() }).await;
                            friend_map::not_the_source_by_default(&c);
                            let _ = tx.send(LinkProgress::Ready(c));
                            return;
                        }
                        // A code that expired unscanned takes a minute or more;
                        // anything quicker is a real error worth showing.
                        Err(e) if attempt < 40 && started.elapsed() > std::time::Duration::from_secs(45) => {
                            eprintln!("link code expired ({e:#}); showing a new one");
                        }
                        Err(e) => {
                            let _ = tx.send(LinkProgress::Failed(format!("Linking failed: {e:#}")));
                            return;
                        }
                    }
                }
            });
            Start::Link(rx)
        }
        Err(e) => {
            eprintln!("could not open the Signal store at {}: {e:#}", db.display());
            std::process::exit(1);
        }
    }
}

#[cfg(not(feature = "presage"))]
fn start_presage(_: &Rt, _: String) -> Start {
    unreachable!("--signal is rejected without the presage feature")
}
