//! sigcord desktop client (GPUI), formerly signal-guilds.
//!
//! ```text
//! guild-desktop                              # real Signal via presage (links on first run); demo if built without `presage`
//! guild-desktop --signal [--name "My Mac"]   # same, explicitly
//! guild-desktop --demo                       # mock network with chatty bots
//! guild-desktop --signal-cli [--account N]   # real Signal through an already-linked signal-cli
//! ```

// A page has fewer devices and no command line, so parts go unused there.
#![cfg_attr(target_arch = "wasm32", allow(dead_code, unused_imports, unused_variables))]
// A Windows release build opens no console window beside its own.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_arch = "wasm32")]
extern crate web_std as std;
#[cfg(target_arch = "wasm32")]
extern crate web_tokio as tokio;

mod about;
mod app;
mod app_lock;
mod at_rest;
mod appearance;
mod both_ways;
mod bridge;
mod copied;
#[cfg(any(test, feature = "screenshot"))]
mod cut_off;
mod demo_bot;
mod dialogs;
mod discovery;
mod dock;
mod entry;
mod forms;
mod friend_map;
mod icons;
mod installed;
mod language;
mod invites;
#[cfg_attr(not(feature = "presage"), allow(dead_code))]
mod link;
mod local_time;
mod media;
mod memory;
mod onboarding;
mod one_line;
mod outcome;
mod pictures;
mod overrides;
mod pixels;
mod places;
mod player;
mod popup;
#[cfg(all(target_os = "macos", any(test, feature = "presage")))]
#[cfg_attr(test, allow(dead_code))]
mod mac_frames;
mod screen_share;
#[cfg(all(test, windows))]
mod crash_log_tests;
mod webcam;
// Apple's Vision cut-out, a reference for ours in tests only (DESIGN.md,
// Making sticker packs, The model).
#[cfg(all(test, target_os = "macos"))]
mod vision_reference;
mod says;
mod settings;
#[cfg(feature = "screenshot")]
mod real_input;
#[cfg(feature = "screenshot")]
mod shots;
mod sound;
mod backup;
mod backup_import;
mod templates;
mod webhooks;
#[cfg(not(target_os = "macos"))]
mod windows_privacy;
#[cfg(all(test, target_os = "linux"))]
mod private_bus;
mod theme;
mod twemoji;
// The App Store updates its own builds: theirs has no updater in it.
#[cfg_attr(feature = "app-store", path = "updates/none.rs")]
mod updates;
mod video_reactions;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(windows)]
mod wine_exit;
mod zoom;
/// Tests' waits, shared with guild-core's tests.
#[cfg(test)]
#[path = "../../../crates/guild-core/tests/support/mod.rs"]
mod test_wait;

use gpui_kit::*;
use guild_core::flavour::{Flavour, Shows};
use guild_core::{Backend, Client, ClientOptions};
#[cfg(any(feature = "presage", not(target_os = "macos")))]
use guild_core::lang::Why;
use link::{LinkProgress, LinkView, Linking};
use std::path::PathBuf;
use std::sync::Arc;

pub use bridge::Rt;

/// What this build shows, by who hands it out (guild_core::flavour). As
/// people get it, always: the Mac app they have is a debug build, and the
/// demo's own build opens it by itself.
const SHOWS: Shows = if cfg!(feature = "app-store") { Flavour::AppStore } else { Flavour::Direct }.shows(true);
#[cfg(all(feature = "app-store", not(target_os = "macos")))]
// Not translated: for whoever builds it.
compile_error!("app-store is the Mac App Store's build");

#[cfg(not(target_arch = "wasm32"))]
enum Mode {
    Demo,
    Signal { name: String },
    SignalCli { account: Option<String> },
}

#[cfg(not(target_arch = "wasm32"))]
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
            // Windows starts us for a press on a notification left in its
            // list, through COM (app/notify/toast/winrt.rs).
            "-ToastActivated" | "-Embedding" if cfg!(windows) => {}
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
    places::device_name()
}

pub fn data_root() -> PathBuf {
    places::data_root()
}

/// Start a client on any backend. This is the hook every real backend uses:
/// `--signal-cli` builds a `guild_signalcli::SignalCliBackend`, wraps it in
/// an `Arc<dyn Backend>` and calls this.
#[cfg(not(target_arch = "wasm32"))]
pub fn client_for_backend(rt: &Rt, backend: Arc<dyn Backend>, data_dir: PathBuf, vault: guild_core::at_rest::Vault) -> Client {
    // A phone sends our location on the friend map unless this computer is
    // chosen.
    let c = rt.handle().block_on(Client::start(backend, ClientOptions { data_dir: Some(data_dir), vault, map_source: false, zone: local_time::zone(), fetch_new: Some(backup_import::free_space), ..Default::default() }));
    c.picked_in(places::pasted_dir(), None);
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
            #[cfg(feature = "presage")]
            CallEngine::Signal => app::Capture::Real,
        }
    }

    /// What records voice messages: a real account's microphone; the demo
    /// makes its recordings up, as it does its video, unless `demo_real`.
    fn mic(&self, demo_real: bool) -> app::MicKind {
        match self {
            CallEngine::Demo(_) if !demo_real => app::MicKind::MadeUp,
            _ => app::MicKind::Real,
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
    Link(Linking),
    /// Its files are being encrypted, or can't be opened (at_rest.rs).
    Opening(at_rest::Opening),
}

/// RUST_LOG, or "info". libsignal-service logs every dropped socket as an
/// ERROR, though we reconnect within seconds; our receive loop reports
/// outages at a level that matches how long they last instead. Name the
/// target in RUST_LOG to see its lines again.
#[cfg(not(target_arch = "wasm32"))]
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
#[cfg(not(target_arch = "wasm32"))]
fn init_logging() {
    app::debug_log::init_logging(log_filter());
}

actions!(signal_guilds, [Quit, HideApp, LockApp]);

/// The app menu: Hide and Quit, with their usual keys. Help → Debug Log,
/// the phone's shake on a computer (app/debug_log.rs).
fn app_keys(cx: &mut App) {
    use app::debug_log::{OpenDebugLog, DEBUG_LOG_KEY};
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &HideApp, cx| cx.hide());
    cx.on_action(|_: &OpenDebugLog, cx| app::debug_log::open_from_menu(cx));
    cx.on_action(|_: &LockApp, cx| app_lock::lock_now(cx));
    // Linux and Windows: Ctrl+Q quits; there's nothing to hide into.
    if cfg!(target_os = "macos") {
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None), KeyBinding::new("cmd-h", HideApp, None), KeyBinding::new(DEBUG_LOG_KEY, OpenDebugLog, None)]);
    } else {
        cx.bind_keys([KeyBinding::new("ctrl-q", Quit, None), KeyBinding::new(DEBUG_LOG_KEY, OpenDebugLog, None)]);
    }
    cx.bind_keys([KeyBinding::new(if cfg!(target_os = "macos") { "ctrl-cmd-l" } else { "ctrl-alt-l" }, LockApp, None)]);
    zoom::keys(cx);
}

/// The menus; `locks`: App lock is on, with an item for it.
pub fn app_menu(locks: bool, cx: &mut App) {
    use app::debug_log::OpenDebugLog;
    use guild_core::tr;
    let mut items = vec![MenuItem::action(tr!("Hide sigcord", in "the menu bar"), HideApp)];
    if locks {
        items.push(MenuItem::action(guild_core::app_lock::words::LOCK_NOW.text(), LockApp));
    }
    items.extend([MenuItem::separator(), MenuItem::action(tr!("Quit sigcord", in "the menu bar"), Quit)]);
    cx.set_menus(vec![
        Menu { name: "sigcord".into(), items, disabled: false },
        zoom::menu(),
        Menu { name: tr!("Help", in "the menu bar").into(), items: vec![MenuItem::action(tr!("Debug Log", in "the menu bar"), OpenDebugLog)], disabled: false },
    ]);
}

/// Show the app again after its window was closed (it was only hidden).
#[cfg(not(target_arch = "wasm32"))]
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

/// A page starts at web::start, once it has its files.
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    // An update's relaunch helper on Linux and Windows (updates/relaunch.rs):
    // it does its job and ends here, before anything else starts.
    updates::relaunch::helper_main();
    init_logging();
    let (mode, shots) = parse_args();
    // A real account keeps running when its window closes, like Signal
    // Desktop: it still gets messages, rings and notifies. The demo and the
    // screenshots quit.
    let keep_running = !matches!(mode, Mode::Demo) && shots.is_none();
    #[cfg(feature = "screenshot")]
    if shots.is_some() {
        shots::own_temp();
        shots::clock::hold();
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(4).build().expect("tokio runtime");
    let rt = Rt::new(runtime.handle().clone());
    #[cfg(feature = "screenshot")]
    shots::clock::start(runtime.handle().clone());

    // Keep whatever owns the client's world alive for the life of the app.
    let mut _keep_alive: Option<Box<dyn std::any::Any>> = None;
    let mut calls = CallEngine::None;
    let start = match mode {
        Mode::Demo => {
            // A fresh directory per run: the demo world is rebuilt each time
            // with new accounts, so yesterday's state would not match it.
            // Emptied first: a process id comes round again, and an earlier
            // run's folder was loaded with it (under Wine, whose ids restart
            // low and whose temp folder lasts: the demo opened on 2536
            // groups, its unread badge 99+ where a fresh one has 9).
            let dir = std::env::temp_dir().join(format!("signal-guilds-demo-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            // Screenshots want a still world: no chatter bots, and the same
            // people, colours and times as the last run's.
            if shots.is_some() {
                guild_core::demo::same_each_run();
            }
            let (demo, demo_calls) = runtime.block_on(start_demo(&rt, dir, shots.is_none())).expect("demo world");
            // The screenshot driver has the bots post things only others can
            // send you (image attachments, files).
            #[cfg(feature = "screenshot")]
            shots::set_bots(demo.bots.clone());
            #[cfg(feature = "screenshot")]
            shots::set_network(demo.network.clone());
            #[cfg(feature = "screenshot")]
            shots::set_vanilla(demo.vanilla.clone());
            let c = demo.you.clone();
            // SIGCORD_UPDATE_DEMO: the update demo's group and posts, which
            // the updater then takes as a linked account's (updates/demo.rs).
            #[cfg(feature = "screenshot")]
            if shots.is_none() {
                updates::demo::setup(&runtime, &demo.network, &demo.you);
            }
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
                Ok(b) => Start::Ready(client_for_backend(&rt, Arc::new(b), data_root().join("signal-cli"), Default::default())),
                Err(e) => {
                    eprintln!("signal-cli: {e:#}\nLink it first: cargo run -p guild-signalcli --example link");
                    std::process::exit(1);
                }
            }
        }
    };

    let shots_off = shots.is_none();
    // Before the window opens: it's never in front in the screenshots.
    app::ALWAYS_BEHIND.store(!shots_off, std::sync::atomic::Ordering::Relaxed);
    let application = gpui_kit::application().with_assets(icons::WithOurs(gpui_kit::assets::AllAssets));
    // Clicking the Dock icon, or opening it again from Spotlight.
    application.on_reopen(unhide);
    launch(application, start, Begin { rt, calls, shots, keep_running });
    drop(_keep_alive);
    // Under Wine the usual way out can hang (wine_exit.rs): stop the
    // runtime, as returning would, and end the process here.
    #[cfg(windows)]
    if wine_exit::under_wine() {
        drop(runtime);
        wine_exit::now(0);
    }
}

/// The demo's world and its calls; `live`: with its chatter and commands
/// (the screenshots have neither).
async fn start_demo(rt: &Rt, dir: PathBuf, live: bool) -> anyhow::Result<(guild_core::demo::Demo, Arc<guild_core::calls::DemoCalls>)> {
    let pasted = dir.join("pasted");
    let demo = guild_core::demo::start(Some(dir), live).await?;
    demo.you.picked_in(pasted, None);
    // Ada's bot answers /vote with buttons. The screenshots register
    // their own commands; otherwise /vote is hers from the start.
    if let Some(ada) = demo.bots.first().cloned() {
        demo_bot::spawn_vote_bot(rt.handle(), ada.clone());
        if live {
            let (you, sid) = (demo.you.clone(), demo.server.clone());
            rt.spawn(async move { you.register_command_list(&sid, &ada.me(), demo_bot::demo_commands(&ada.me())).await });
        }
    }
    // They keep the runtime's handle: made inside it, as this is.
    let calls = guild_core::calls::DemoCalls::new(demo.you.clone());
    calls.seed_links();
    Ok((demo, Arc::new(calls)))
}

/// Run the app, its first window `start`'s.
fn launch(application: Application, start: Start, b: Begin) {
    let shots_off = b.shots.is_none();
    application.run(move |cx| {
        #[cfg(target_arch = "wasm32")]
        if let Err(e) = cx.text_system().add_fonts(web::fonts()) {
            tracing::error!("fonts: {e:#}");
        }
        gpui_kit::init(cx);
        #[cfg(target_arch = "wasm32")]
        {
            gpui_kit::component::Theme::global_mut(cx).mono_font_family = theme::MONO.into();
        }
        // The language first: everything after has words in it.
        language::init(shots_off.then(data_root), cx);
        forms::init(cx);
        // Linux's notifications carry the app's name, and Windows' toasts
        // need an AppUserModelID (the bundle id, as the Mac's).
        #[cfg(not(target_os = "macos"))]
        cx.set_app_identity("org.signalguilds.desktop", "sigcord");
        app_keys(cx);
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
        zoom::init(shots_off.then(|| data_root().join("zoom.json")), cx);
        app::pane_handle::init(shots_off.then(|| data_root().join("panes.json")), cx);
        app::own_video::init(shots_off.then(|| data_root().join("camera.json")), cx);
        // Before any window: a locked one shows nothing from the first
        // frame. The demo and the screenshots save nothing, and never raise
        // the system's own check.
        let real = b.keep_running;
        let check: Box<dyn app_lock::check::Check> = if real { app_lock::check::system() } else { Box::new(app_lock::check::MadeUp) };
        app_lock::init(real.then(data_root), check, shots_off, cx);
        // The link window closes once the main one is open, so only quit
        // when nothing is left.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        begin(start, b, None, cx);
    });
}

/// What every way in needs.
#[derive(Clone)]
struct Begin {
    rt: Rt,
    calls: CallEngine,
    shots: Option<PathBuf>,
    keep_running: bool,
}

type Then = Box<dyn FnOnce(&mut AsyncApp)>;

/// Open the window this start calls for; `then` once it's up (to close the
/// one before: with none open even for a moment, the app quits).
fn begin(start: Start, b: Begin, then: Option<Then>, cx: &mut App) {
    match start {
        Start::Ready(client) => open_main(client, b.rt, b.calls, b.shots, then, b.keep_running, cx),
        Start::Opening(o) => {
            let first = o.first;
            let act = o.act;
            let opened = gpui_kit::open_window(window_options("sigcord", zoom::window_size(size(px(560.), px(420.)), cx), cx), cx, |_, cx| cx.new(|_| at_rest::OpeningView::new(first, act)));
            let mut said = o.said;
            cx.spawn(async move |cx| {
                let Ok((handle, view)) = opened.await else { return };
                while let Some(m) = said.recv().await {
                    match m {
                        at_rest::Said::Show(s) => {
                            let _ = view.update(cx, |v, cx| v.show(s, cx));
                        }
                        at_rest::Said::Unlocked => {}
                        at_rest::Said::Started(next) => {
                            let close: Then = Box::new(move |cx| {
                                let _ = handle.update(cx, |_, w, _| w.remove_window());
                            });
                            let _ = cx.update(|cx| begin(*next, b, Some(close), cx));
                            break;
                        }
                    }
                }
            })
            .detach();
        }
        Start::Link(Linking { mut progress, stop, ask }) => {
            let opened = gpui_kit::open_window(window_options("sigcord", zoom::window_size(size(px(link::SIZE.0), px(link::SIZE.1)), cx), cx), cx, |_, cx| {
                cx.new(|_| LinkView::new(Some(ask)))
            });
            cx.spawn(async move |cx| {
                let Ok((handle, view)) = opened.await else { return };
                if let Some(then) = then {
                    then(cx);
                }
                if SHOWS.demo {
                    let b = b.clone();
                    let _ = view.update(cx, |v, cx| {
                        v.offer_demo(std::rc::Rc::new(move |view, cx| try_demo(view.clone(), handle, stop.clone(), b.clone(), cx)));
                        cx.notify()
                    });
                }
                while let Some(p) = progress.recv().await {
                    match p {
                        LinkProgress::Waiting(w) => {
                            let _ = view.update(cx, |v, cx| v.waiting(w, cx));
                        }
                        LinkProgress::Linked { history } => {
                            let _ = view.update(cx, |v, cx| v.linked(history, cx));
                        }
                        LinkProgress::Name(name) => {
                            let _ = view.update(cx, |v, cx| v.name(name, cx));
                        }
                        LinkProgress::OfferRestore { me, dir, vault, reply } => {
                            // Restored or skipped: back to hello, and the
                            // client starts on the data dir.
                            let reply = std::cell::RefCell::new(Some(reply));
                            let v2 = view.clone();
                            let on_done: std::rc::Rc<dyn Fn(&mut App)> = std::rc::Rc::new(move |cx| {
                                if let Some(r) = reply.borrow_mut().take() {
                                    let _ = r.send(());
                                }
                                v2.update(cx, |v, cx| v.restored(cx));
                            });
                            let _ = handle.update(cx, |_, window, cx| {
                                let form = cx.new(|cx| backup::RestoreForm::new(me, dir, vault, on_done, window, cx));
                                view.update(cx, |v, cx| v.restore(form, cx));
                            });
                        }
                        LinkProgress::Stopped(t) => {
                            let _ = view.update(cx, |v, cx| v.stopped(t, cx));
                        }
                        LinkProgress::Ready(client) => {
                            // Close the link window only once the main one
                            // is up: with no window open even for a moment,
                            // the app quits.
                            let close: Box<dyn FnOnce(&mut AsyncApp)> = Box::new(move |cx| {
                                let _ = handle.update(cx, |_, w, _| w.remove_window());
                            });
                            let b = b.clone();
                            let enter = Box::new(move |cx: &mut App| open_main(client, b.rt, b.calls, None, Some(close), b.keep_running, cx));
                            let _ = view.update(cx, |v, cx| v.ready(enter, cx));
                        }
                    }
                }
            })
            .detach();
        }
    }
}

/// The link window's demo, for whoever has no account to link (a store's
/// reviewers): linking stops, and the demo opens in the window's place, as
/// `--demo` starts it. Not once the phone has said yes: that link is kept.
fn try_demo(view: Entity<LinkView>, window: AnyWindowHandle, stop: link::Stop, b: Begin, cx: &mut App) {
    if !stop.now() {
        return;
    }
    view.update(cx, |v, cx| v.opening_demo(cx));
    let dir = std::env::temp_dir().join(format!("signal-guilds-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = b.rt.clone();
    let started = b.rt.spawn(async move { start_demo(&rt, dir, true).await });
    cx.spawn(async move |cx| {
        let e = match started.await {
            Ok(Ok((demo, calls))) => {
                let client = demo.you.clone();
                // Its world lasts as long as the app.
                std::mem::forget(demo);
                let close: Then = Box::new(move |cx| {
                    let _ = window.update(cx, |_, w, _| w.remove_window());
                });
                let _ = cx.update(|cx| open_main(client, b.rt, CallEngine::Demo(calls), None, Some(close), false, cx));
                return;
            }
            Ok(Err(e)) => format!("{e:#}"),
            Err(e) => e.to_string(),
        };
        tracing::error!("the demo didn't start: {e}");
        let _ = view.update(cx, |v, cx| v.no_demo(cx));
    })
    .detach();
}

pub(crate) fn window_options(title: &'static str, sz: Size<Pixels>, cx: &mut App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, sz, cx))),
        window_min_size: Some(zoom::LEAST),
        titlebar: Some(TitlebarOptions { title: Some(title.into()), ..Default::default() }),
        ..Default::default()
    }
}

fn open_main(client: Client, rt: Rt, calls: CallEngine, shots: Option<PathBuf>, then: Option<Box<dyn FnOnce(&mut AsyncApp)>>, keep_running: bool, cx: &mut App) {
    // The demo's map is made up; a real account's may use the Mac's location.
    let (map_client, map_rt, real) = (client.clone(), rt.clone(), !matches!(calls, CallEngine::Demo(_)));
    // Updates through the update group: a linked account (presage, as
    // Android's), never the demo or the screenshots, but for the update
    // demo's own group.
    #[cfg(feature = "presage")]
    let linked = matches!(calls, CallEngine::Signal);
    #[cfg(not(feature = "presage"))]
    let linked = false;
    #[cfg(feature = "screenshot")]
    let linked = linked || updates::demo::active();
    let updatable = linked && shots.is_none() && SHOWS.updates;
    let (up_client, up_rt) = (client.clone(), rt.clone());
    let engine = app::CallSetup {
        engine: calls.start(&client, &rt),
        capture: calls.capture(),
        // The screenshots never make a sound.
        sounds: shots.is_none(),
        // SIGNAL_GUILDS_DEMO_MIC=1: the demo records from the microphone,
        // to try it without an account (sent only to the demo's people).
        // Never the screenshots.
        mic: calls.mic(shots.is_none() && std::env::var("SIGNAL_GUILDS_DEMO_MIC").is_ok_and(|v| v == "1")),
    };
    // 28 of its height were the system's title bar.
    let mut opts = window_options("sigcord", size(px(1320.), px(868.)), cx);
    app::title_bar::ours(&mut opts);
    // After a restart into an update, where the window was.
    updates::place_window(&mut opts);
    let opened = gpui_kit::open_window(opts, cx, move |window, cx| {
        appearance::follow_system(window);
        // Linux and Windows can't hide an app (GPUI has no tray icon there
        // either), so closing the window quits, as Signal Desktop does
        // unless it's kept in the tray.
        if keep_running && cfg!(target_os = "macos") {
            // Closing hides the app instead (Quit is in its menu, ⌘Q).
            window.on_window_should_close(cx, |_, cx| {
                cx.hide();
                false
            });
        }
        cx.new(|cx| {
            // What moves counts from here: as far along in every run.
            #[cfg(feature = "screenshot")]
            shots::clock::whole_minute();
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
                // Linux and Windows: no Dock to find it in, so nothing would
                // show and nothing would quit. Say why, and stop.
                #[cfg(not(target_os = "macos"))]
                {
                    say_why(&Why::said(|| guild_core::tr!("sigcord couldn't open its window: {why}", why = e)));
                    let _ = cx.update(|cx| cx.quit());
                }
                return;
            }
        };
        // For Help → Debug Log.
        let _ = cx.update(|cx| app::debug_log::main_window_opened(handle, view.downgrade(), cx));
        cx.update(|cx| memory::watch(&view, cx));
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

/// Why the app stops before it has a window: to the terminal, and on
/// Windows in a message box too, for who started it.
#[cfg(any(feature = "presage", not(target_os = "macos")))]
fn say_why(why: &Why) {
    eprintln!("{}", why.log());
    #[cfg(windows)]
    windows_alert(why);
}

/// A message box, for what can't wait for a window (a release build has
/// no console to print to).
#[cfg(windows)]
fn windows_alert(text: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(owner: *mut core::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (text, caption) = (wide(text), wide("sigcord"));
    const MB_ICONERROR: u32 = 0x10;
    // SAFETY: two NUL-terminated wide strings that outlive the call; no owner.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), MB_ICONERROR);
    }
}

/// Real Signal through presage: open the linked store, or link first.
#[cfg(feature = "presage")]
fn start_presage(rt: &Rt, name: String) -> Start {
    // The log's too, unless it was sent elsewhere (SG_LOG_DIR).
    let logs = std::env::var_os("SG_LOG_DIR").is_none().then(|| app::debug_log::log_dir(false));
    places::keep_private(&[data_root(), places::cache_root()].iter().chain(&logs).map(|p| p.as_path()).collect::<Vec<_>>());
    let dir = data_root().join("presage");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        say_why(&Why::said(|| guild_core::tr!("cannot create {folder}: {why}", in "why sigcord stops before it has a window", folder = dir.display(), why = e)));
        std::process::exit(1);
    }
    // One copy per account: two would fight over the same store. A second
    // start (from a terminal while the app runs, say) just stops.
    match std::fs::File::create(dir.join("instance.lock")).map(|f| (f.try_lock(), f)) {
        Ok((Ok(()), f)) => std::mem::forget(f),
        Ok((Err(std::fs::TryLockError::WouldBlock), _)) => {
            say_why(&if cfg!(target_os = "macos") {
                guild_core::word!("sigcord is already running for this account (click it in the Dock)").into()
            } else {
                guild_core::word!("sigcord is already running for this account").into()
            });
            std::process::exit(0);
        }
        Ok((Err(e), _)) => tracing::warn!("instance lock: {e}"),
        Err(e) => tracing::warn!("instance lock: {e}"),
    }
    // This copy holds the account: before its store opens, a new build's
    // first start counts itself, and an earlier start that crashed puts
    // the old app back (DESIGN.md, "Mac updates through the same group").
    updates::guard::start();
    let rt = rt.clone();
    at_rest::start(&dir.clone(), move |vault| open_account(&rt, name, dir, vault))
}

/// The linked store, opened as `vault` says, or linking.
#[cfg(feature = "presage")]
fn open_account(rt: &Rt, name: String, dir: PathBuf, vault: guild_core::at_rest::Vault) -> Start {
    use guild_core::linking::Trouble;
    use guild_presage::PresageBackend;
    let db = dir.join("store.db");
    match rt.handle().block_on(PresageBackend::open_in(&db, &vault)) {
        Ok(Some(b)) => match guild_core::linking::restore::still_asked(&dir) {
            Ok(false) => Start::Ready(client_for_backend(rt, Arc::new(b), dir, vault)),
            // sigcord ended before the question about a backup was answered.
            Ok(true) => {
                let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
                let registered = guild_core::linking::Registered::default();
                registered.set();
                let ask = link::Ask::default();
                let asked = ask.clone();
                let task = rt.spawn(async move {
                    let _ = tx.send(LinkProgress::Linked { history: false });
                    ask_and_start(Arc::new(b), dir, vault, tx, asked).await;
                });
                Start::Link(Linking { progress: rx, stop: link::Stop::new(registered, task.abort_handle()), ask })
            }
            Err(e) => {
                say_why(&Why::said(|| guild_core::tr!("could not open sigcord's data in {folder}: {why}", in "why sigcord stops before it has a window", folder = dir.display(), why = e)));
                std::process::exit(1);
            }
        },
        Ok(None) => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            let registered = guild_core::linking::Registered::default();
            let ask = link::Ask::default();
            let (stop, asked) = (registered.clone(), ask.clone());
            let task = rt.spawn(async move {
                // A fresh install: on disk before there's an account, that a
                // backup is offered first.
                while backup::needs_restore(&dir) {
                    let Err(e) = guild_core::linking::restore::will_ask(&dir) else { break };
                    if tx.send(LinkProgress::Stopped(Trouble::of(&e.into()))).is_err() {
                        return;
                    }
                    asked.again.notified().await;
                }
                let b = loop {
                    let said = tx.clone();
                    let linked = PresageBackend::link_in(&db, &vault, &name, &registered, &asked.fresh, move |w| {
                        let _ = said.send(LinkProgress::Waiting(w));
                    })
                    .await;
                    match linked {
                        Ok(b) => break b,
                        Err(e) => {
                            registered.clear();
                            if tx.send(LinkProgress::Stopped(Trouble::of(&e))).is_err() {
                                return;
                            }
                            asked.again.notified().await;
                        }
                    }
                };
                let b: Arc<dyn Backend> = Arc::new(b);
                let _ = tx.send(LinkProgress::Linked { history: registered.history() });
                ask_and_start(b, dir, vault, tx, asked).await;
            });
            Start::Link(Linking { progress: rx, stop: link::Stop::new(stop, task.abort_handle()), ask })
        }
        Err(e) => {
            say_why(&Why::said(|| guild_core::tr!("could not open the Signal store at {file}: {why}", in "why sigcord stops before it has a window", file = db.display(), why = format!("{e:#}"))));
            std::process::exit(1);
        }
    }
}

/// Just linked, or never got further: a fresh install offers a backup before
/// the client starts on this data dir, and takes nothing from Signal till
/// then (guild_core::linking::restore).
#[cfg(feature = "presage")]
async fn ask_and_start(b: Arc<dyn Backend>, dir: PathBuf, vault: guild_core::at_rest::Vault, tx: tokio::sync::mpsc::UnboundedSender<LinkProgress>, asked: link::Ask) {
    use guild_core::linking::{restore, Trouble};
    // To say hello by, whenever it comes.
    let (hello, theirs) = (tx.clone(), b.clone());
    tokio::spawn(async move {
        if let Some(name) = guild_core::linking::name(&*theirs).await {
            let _ = hello.send(LinkProgress::Name(name));
        }
    });
    if backup::needs_restore(&dir) {
        let (reply, answered) = tokio::sync::oneshot::channel();
        let me = b.me();
        if tx.send(LinkProgress::OfferRestore { me, dir: dir.clone(), vault: vault.clone(), reply }).is_ok() {
            let _ = answered.await;
        }
    }
    while let Err(e) = restore::answered(&dir) {
        tracing::error!("could not start in {}: {e}", dir.display());
        if tx.send(LinkProgress::Stopped(Trouble::NotOpen)).is_err() {
            return;
        }
        asked.again.notified().await;
    }
    let c = Client::start(b, ClientOptions { data_dir: Some(dir), vault, map_source: false, zone: local_time::zone(), fetch_new: Some(backup_import::free_space), ..Default::default() }).await;
    c.picked_in(places::pasted_dir(), None);
    let _ = tx.send(LinkProgress::Ready(c));
}

#[cfg(not(feature = "presage"))]
fn start_presage(_: &Rt, _: String) -> Start {
    unreachable!("--signal is rejected without the presage feature")
}
