//! "Update available: 0.1.1 — Restart to update": a card above the
//! sidebar's bottom, as Signal Desktop shows its updates, plus one system
//! notification per build. With "Install updates automatically" on (the
//! default), the update also installs as the app quits, and restarts the
//! app by itself when nobody needs it (`auto.rs` says when). After an
//! update, the same card says "sigcord updated to 0.1.1", once.

use super::auto::{self, Hold};
use super::guard::{self, How, Outcome, Resume};
use super::{cache_dir, key, settings, Build, Installed, Ready, Watcher};
use crate::app::GuildApp;
use crate::bridge::Rt;
use crate::says::Words as _;
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::desktop_os::DesktopOs;
use guild_core::lang::{Why, Word};
use guild_core::presence::PresenceState;
use guild_core::{tr, update_words as words, word, Client};
use std::path::PathBuf;

pub(super) const RESTART: Word = word!("Restart to update", in "a button: sigcord closes, and opens as the new version");

enum Phase {
    Ready,
    Installing,
    Failed(Why),
    /// This build was installed, didn't start, and the old one came back.
    DidntStart,
    /// Installed, but it didn't reopen by itself: say what to do.
    Done(String),
}

pub struct Banner {
    rt: Rt,
    /// The running sigcord.app.
    bundle: PathBuf,
    /// Our own version, to tell builds of one version apart.
    ours: String,
    ours_build: Build,
    ready: Option<Ready>,
    phase: Phase,
    /// "Later": hidden until a newer build is ready.
    dismissed: bool,
    /// "sigcord updated to …", after an update, until OK.
    updated: Option<String>,
    /// A build that didn't start and was put back: its card says so.
    went_back: Option<(Build, String)>,
    /// For a restart by itself: what the app is doing, and the window.
    app: WeakEntity<GuildApp>,
    window: Option<AnyWindowHandle>,
    /// The update cache, where the tried mark and the swap's record live.
    dir: PathBuf,
    /// Why an automatic restart last waited, to log each change once.
    waiting: Option<Hold>,
}

/// With the main window, for a linked account (never the demo, but for
/// the update demo's own group): watch the update group, if this build has
/// an update config and key and runs from sigcord.app (or, on Linux and
/// Windows, a packaged folder). Otherwise nothing is joined or shown.
pub fn start(app: Entity<GuildApp>, window: AnyWindowHandle, client: Client, rt: Rt, cx: &mut App) {
    #[cfg(feature = "screenshot")]
    let demo = super::demo::get();
    #[cfg(not(feature = "screenshot"))]
    let demo: Option<(super::Config, ed25519_dalek::VerifyingKey)> = None;
    let cfg = demo.as_ref().map(|d| d.0.clone()).unwrap_or_else(super::embedded_config);
    if !cfg.enabled() {
        // An update group an earlier build hid is a group again.
        guild_core::updates::off(&client);
        return;
    }
    let key = match demo.map(|d| Ok(Some(d.1))).unwrap_or_else(key::embedded) {
        Ok(Some(k)) => k,
        Ok(None) => {
            tracing::info!("updates: this build has no update key (apps/desktop/update-key.pub), so no updates");
            return;
        }
        Err(e) => {
            tracing::warn!("updates: update-key.pub: {e}; no updates");
            return;
        }
    };
    let Some(me) = Installed::running() else {
        tracing::info!("updates: not running from sigcord.app or a packaged folder, so no updates");
        return;
    };
    settings::init(Some(crate::data_root().join("updates.json")), cx);
    // The old copy goes once this one has run a minute (guard.rs).
    let (updated, went_back) = match guard::outcome() {
        Outcome::Updated { name, .. } => (Some(name), None),
        Outcome::WentBack { name, build, .. } => (None, Some((build, name))),
        _ => (None, None),
    };
    let banner = cx.new(|_| Banner {
        rt: rt.clone(),
        bundle: me.bundle.clone(),
        ours: me.info.name.clone(),
        ours_build: me.info.build,
        ready: None,
        phase: Phase::Ready,
        dismissed: false,
        updated,
        went_back,
        app: app.downgrade(),
        window: Some(window),
        dir: cache_dir(),
        waiting: None,
    });
    install_as_it_quits(&banner, cx);
    app.update(cx, |a, cx| {
        a.updates = Some(banner.clone());
        cx.notify();
    });
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let watcher = Watcher { client: client.clone(), cfg, key, me, cache: cache_dir() };
    rt.spawn(watcher.run(tx));
    let weak = banner.downgrade();
    cx.spawn(async move |cx| {
        while let Some(r) = rx.recv().await {
            let notify = notify_once(&r);
            let ok = weak.update(cx, |b, cx| {
                // Mid-install or installed, the newer one waits for the
                // next start.
                if matches!(b.phase, Phase::Installing | Phase::Done(_)) {
                    return;
                }
                b.phase = match &b.went_back {
                    Some((build, _)) if *build == r.build => Phase::DidntStart,
                    _ => Phase::Ready,
                };
                b.ready = Some(r);
                b.dismissed = false;
                b.waiting = None;
                cx.notify();
                b.tick(cx);
            });
            if ok.is_err() {
                break;
            }
            if let Some((title, body)) = notify.filter(|_| !in_the_banner_only(&client) && std::env::var_os("GUILDS_NO_SYSTEM_NOTIFY").is_none()) {
                // Clicking it just brings the app forward, to the banner.
                cx.update(|cx| crate::app::notify::show_update(title.into(), body.into(), cx));
            }
        }
    })
    .detach();
    // A ready update looks for its moment every half minute.
    let weak = banner.downgrade();
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(auto::CHECK_EVERY).await;
        if weak.update(cx, |b, cx| b.tick(cx)).is_err() {
            break;
        }
    })
    .detach();
}

/// Quitting with an update ready: in it goes, for the next launch. The
/// app's own hook, holding the card: on Linux and Windows closing the
/// window quits, and with it goes the view that has the card.
fn install_as_it_quits(banner: &Entity<Banner>, cx: &mut App) {
    let banner = banner.clone();
    cx.on_app_quit(move |cx| {
        banner.update(cx, |b, cx| b.install_on_quit(cx));
        async {}
    })
    .detach();
}

/// After a restart into an update (or back from one that didn't start):
/// the main window where it was, in place of the default.
pub fn place_window(opts: &mut WindowOptions) {
    let Some(r) = guard::resume() else { return };
    // Linux and Windows: a window that wasn't in front doesn't take the
    // focus (the Mac's `open -g` does this there).
    if !cfg!(target_os = "macos") && r.shown != guard::Shown::Front {
        opts.focus = false;
    }
    let Some(f) = r.frame else { return };
    let [x, y, w, h] = f.bounds;
    let b = Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
    opts.window_bounds = Some(match f.state {
        guard::FrameState::Windowed => WindowBounds::Windowed(b),
        guard::FrameState::Maximized => WindowBounds::Maximized(b),
        guard::FrameState::Fullscreen => WindowBounds::Fullscreen(b),
    });
}

/// Once the main window is open: hidden again if it was, and the chat
/// that was open.
pub fn put_back(app: &Entity<GuildApp>, window: AnyWindowHandle, cx: &mut App) {
    let Some(r) = guard::resume() else { return };
    let _ = cx.update_window(window, |_, window, cx| app.update(cx, |a, cx| a.resume_place(&r, window, cx)));
    if r.shown == guard::Shown::Hidden {
        cx.hide();
    }
}

/// No notification on Do Not Disturb, nor while a notification profile is
/// on: the banner says it's there.
pub(super) fn in_the_banner_only(client: &Client) -> bool {
    let p = client.my_presence();
    p.share && p.state == PresenceState::Dnd || client.notify_profile_on(false).is_some()
}

/// The notification for `r`, unless one was shown for its build already
/// (remembered across restarts).
fn notify_once(r: &Ready) -> Option<(String, String)> {
    let mark = cache_dir().join("notified");
    let build = r.build.to_string();
    if std::fs::read_to_string(&mark).is_ok_and(|s| s.trim() == build) {
        return None;
    }
    let _ = std::fs::write(&mark, &build);
    Some((words::available(&r.name), tr!("Restart sigcord to update.").into()))
}

/// What the app is doing, and where to come back to, from the main window.
fn snapshot(app: &Entity<GuildApp>, window: &mut Window, cx: &mut App) -> (auto::Activity, Resume) {
    app.update(cx, |a, cx| a.update_snapshot(window, cx))
}

impl Banner {
    fn label(&self, r: &Ready) -> String {
        // bundle.sh keeps one version name across builds: then say which.
        if r.name == self.ours {
            words::available(&format!("{} ({})", r.name, r.build_text))
        } else {
            words::available(&r.name)
        }
    }

    /// Whether an update installs itself now (or as the app quits), and
    /// if it may restart now, what to put back.
    fn decide(&mut self, cx: &mut Context<Self>) -> Result<Resume, Hold> {
        let r = self.ready.as_ref().ok_or(Hold::Busy)?;
        if !matches!(self.phase, Phase::Ready) {
            return Err(Hold::Busy);
        }
        auto::may_install(settings::auto_install(cx), r, auto::tried(&self.dir))?;
        let (app, win) = (self.app.upgrade().ok_or(Hold::Busy)?, self.window.ok_or(Hold::Busy)?);
        let (activity, resume) = cx.update_window(win, |_, window, cx| snapshot(&app, window, cx)).map_err(|_| Hold::Busy)?;
        auto::may_restart_now(&activity)?;
        Ok(resume)
    }

    /// Every half minute, and when an update gets ready: restart into it
    /// if it may install itself and nobody needs the app now.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.ready.clone() else { return };
        match self.decide(cx) {
            Ok(resume) => {
                tracing::info!("updates: nobody's using sigcord: restarting into {} ({})", r.name, r.build);
                self.waiting = None;
                self.restart(How::Auto, Some(resume), cx);
            }
            Err(h) => {
                if self.waiting != Some(h) {
                    tracing::info!("updates: {} ({}) doesn't install by itself yet: {}", r.name, r.build, h.why());
                    self.waiting = Some(h);
                }
            }
        }
    }

    /// Quitting (⌘Q, or the Mac logging out or shutting down): swap the
    /// update in now, so the next launch is the new build. It doesn't
    /// reopen. Once per build, like a restart by itself.
    fn install_on_quit(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.ready.clone() else { return };
        if !matches!(self.phase, Phase::Ready) {
            return;
        }
        if let Err(h) = auto::may_install(settings::auto_install(cx), &r, auto::tried(&self.dir)) {
            tracing::info!("updates: not installing {} ({}) as we quit: {}", r.name, r.build, h.why());
            return;
        }
        auto::mark_tried(&self.dir, r.build);
        match guard::swap(&r, &self.bundle, &self.dir, self.ours_build, How::Quit, None) {
            Ok(()) => tracing::info!("updates: installed sigcord {} ({}) as we quit; it opens next time", r.name, r.build),
            Err(e) => tracing::warn!("updates: couldn't install {} ({}) as we quit: {e:?}", r.name, r.build),
        }
    }

    /// Restart to update (or Try again), from the window it's clicked in.
    fn restart_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let resume = self.app.upgrade().map(|app| snapshot(&app, window, cx).1);
        self.restart(How::Restart, resume, cx);
    }

    /// Swap the app for the update, and reopen it once we've quit. A
    /// restart by itself marks its build tried first: whatever happens, it
    /// isn't tried by itself again.
    fn restart(&mut self, how: How, resume: Option<Resume>, cx: &mut Context<Self>) {
        let Some(r) = self.ready.clone() else { return };
        if matches!(self.phase, Phase::Installing) {
            return;
        }
        if how == How::Auto {
            auto::mark_tried(&self.dir, r.build);
        }
        self.phase = Phase::Installing;
        cx.notify();
        let (bundle, dir, from) = (self.bundle.clone(), self.dir.clone(), self.ours_build);
        let flags = guard::open_flags(how, resume.as_ref().map(|r| r.shown).unwrap_or_default());
        // Installed, then whether it'll reopen by itself.
        let job = self.rt.handle().spawn_blocking(move || {
            guard::swap(&r, &bundle, &dir, from, how, resume)?;
            tracing::info!("updates: installed sigcord {} ({}); reopening", r.name, r.build);
            Ok::<_, super::bundle::InstallError>(super::bundle::relaunch_watched(&bundle, &dir, &flags))
        });
        cx.spawn(async move |this, cx| {
            let res = job.await.unwrap_or_else(|e| {
                tracing::error!("updates: the install broke off: {e}");
                Err(super::bundle::InstallError::Failed(guild_core::client_error::BROKE_OFF.into()))
            });
            if let Ok(Ok(())) = res {
                cx.update(|cx| cx.quit());
                return;
            }
            let _ = this.update(cx, |b, cx| {
                match res {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        tracing::warn!("updates: installed, but couldn't reopen: {e}");
                        b.phase = Phase::Done(tr!("It's installed. Quit sigcord ({keys}) and open it again to finish.", in "an update", keys = if cfg!(target_os = "macos") { "⌘Q" } else { "Ctrl+Q" }));
                    }
                    Err(super::bundle::InstallError::NotWritable(dir)) => {
                        if let Some(r) = b.ready.as_mut() {
                            r.blocked = Some(dir);
                        }
                        b.phase = Phase::Ready;
                    }
                    Err(super::bundle::InstallError::Failed(why)) => {
                        tracing::warn!("updates: {}", why.log());
                        b.phase = Phase::Failed(why);
                    }
                }
                // A failed try by itself shows: today's card, no retry.
                b.dismissed = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// What the card shows, in order: an update ready, then the notice
    /// that one just went in.
    fn card(&self, cx: &mut Context<Self>) -> Option<(String, &'static str, String, Div)> {
        if let Some(r) = self.ready.clone().filter(|_| !self.dismissed) {
            return Some(self.ready_card(&r, cx));
        }
        let name = self.updated.clone()?;
        let buttons = div().flex().flex_wrap().gap_2().pt_1().child(Button::new("update-ok").small().primary().label(tr!("OK", in "a button: takes the notice away that sigcord was updated")).on_click(cx.listener(|b, _, _, cx| {
            b.updated = None;
            cx.notify();
        })));
        Some((tr!("sigcord updated to {version}", version = name), "circle-check", tr!("You're on the new version.").into(), buttons))
    }

    fn ready_card(&self, r: &Ready, cx: &mut Context<Self>) -> (String, &'static str, String, Div) {
        let title = self.label(r);
        let auto_on = settings::auto_install(cx) && auto::tried(&self.dir) != Some(r.build);
        let (icon, line): (&str, String) = match (&self.phase, &r.blocked) {
            (Phase::Installing, _) => ("loader", tr!("Installing…", in "an update").into()),
            (Phase::DidntStart, _) => ("triangle-alert", tr!("It was installed but didn't start, so this is sigcord {version} again.", in "an update", version = self.ours)),
            (Phase::Failed(why), _) => ("triangle-alert", tr!("The update didn't install: {why}", why = &**why)),
            (Phase::Done(what), _) => ("circle-check", what.clone()),
            (Phase::Ready, Some(_)) if super::bundle::translocated(&self.bundle) => (
                "triangle-alert",
                tr!("sigcord can't update itself: macOS runs it from a temporary copy. Move sigcord to Applications and open it from there.").into(),
            ),
            (Phase::Ready, Some(dir)) => ("triangle-alert", tr!("sigcord can't update itself: it can't write to {folder}. Move the new copy there yourself.", folder = dir.display())),
            (Phase::Ready, None) if auto_on => ("download", tr!("It installs when you quit, or while you're away.", in "an update").into()),
            (Phase::Ready, None) => ("download", tr!("Restart to update.", in "under: Update available").into()),
        };
        let mut buttons = div().flex().flex_wrap().gap_2().pt_1();
        match (&self.phase, &r.blocked) {
            (Phase::Installing | Phase::Done(_), _) => {}
            (Phase::Ready, Some(_)) => {
                let zip = r.zip.clone();
                let label = match DesktopOs::current() {
                    DesktopOs::Mac => tr!("Show in Finder", in "a button: the update that was downloaded"),
                    DesktopOs::Linux | DesktopOs::Web => tr!("Show in Files", in "a button: the update that was downloaded"),
                    DesktopOs::Windows => tr!("Show in Explorer", in "a button: the update that was downloaded"),
                };
                buttons = buttons.child(Button::new("update-show").small().primary().label(label).on_click(move |_, _, cx| {
                    if cfg!(target_os = "macos") {
                        super::bundle::show_in_finder(&zip)
                    } else {
                        cx.reveal_path(&zip)
                    }
                }));
            }
            (Phase::Failed(_) | Phase::DidntStart, _) => {
                buttons = buttons.child(Button::new("update-retry").small().primary().label(words::TRY_AGAIN.text()).on_click(cx.listener(|b, _, window, cx| {
                    b.phase = Phase::Ready;
                    b.restart_clicked(window, cx);
                })));
            }
            (Phase::Ready, None) => {
                buttons = buttons.child(Button::new("update-restart").small().primary().label(RESTART.text()).on_click(cx.listener(|b, _, window, cx| b.restart_clicked(window, cx))));
            }
        }
        if !matches!(self.phase, Phase::Installing) {
            buttons = buttons.child(Button::new("update-later").small().ghost().label(words::LATER.text()).on_click(cx.listener(|b, _, _, cx| {
                b.dismissed = true;
                cx.notify();
            })));
        }
        (title, icon, line, buttons)
    }
}

impl Render for Banner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((title, icon, line, buttons)) = self.card(cx) else {
            // Out of the window's layout when there's nothing to show.
            return div().absolute().into_any_element();
        };
        div()
            .id("update-banner")
            .occlude()
            .absolute()
            .left(px(84.))
            .bottom(px(68.))
            .w(px(288.))
            .pl_4()
            .pr_3()
            .py_2p5()
            .rounded(px(8.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .overflow_hidden()
            .flex()
            .gap_3()
            .child(div().absolute().left_0().top_0().bottom_0().w(px(4.)).bg(t::accent()))
            .child(div().pt_0p5().child(tw::icon(icon, px(18.)).text_color(t::muted())))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(title))
                    .child(div().text_sm().text_color(t::text()).words(line))
                    .child(buttons),
            )
            .into_any_element()
    }
}

/// The screenshots' card states, on the demo: nothing is downloaded,
/// installed or saved, and no timer or quit hook is set.
#[cfg(feature = "screenshot")]
pub mod shots {
    use super::*;

    #[derive(Clone, Copy)]
    pub enum Show {
        /// 0.1.1 ready, installing by itself.
        Ready,
        /// Just updated to 0.1.1.
        Updated,
        /// 0.1.1 didn't start and was put back.
        WentBack,
        /// Nothing.
        Off,
    }

    pub fn show(app: &Entity<GuildApp>, which: Show, cx: &mut App) {
        settings::init(None, cx);
        let rt = app.read(cx).rt.clone();
        let tmp = std::env::temp_dir().join(format!("signal-guilds-shots-updates-{}", std::process::id()));
        let ready = Ready {
            name: "0.1.1".into(),
            build: Build::parse("20261221.0900").expect("build"),
            build_text: "20261221.0900".into(),
            staged: tmp.join("staged"),
            zip: tmp.join("sigcord-mac.zip"),
            blocked: None,
        };
        let ours = Build::parse("20261220.0900").expect("build");
        let banner = match which {
            Show::Off => None,
            _ => Some(cx.new(|_| Banner {
                rt,
                bundle: PathBuf::from("/Applications/sigcord.app"),
                ours: "0.1.0".into(),
                ours_build: ours,
                ready: matches!(which, Show::Ready | Show::WentBack).then(|| ready.clone()),
                phase: if matches!(which, Show::WentBack) { Phase::DidntStart } else { Phase::Ready },
                dismissed: false,
                updated: matches!(which, Show::Updated).then(|| "0.1.1".into()),
                went_back: None,
                app: app.downgrade(),
                window: None,
                // Never read: no tried mark, so the card says it installs
                // by itself.
                dir: tmp.join("cache"),
                waiting: None,
            })),
        };
        app.update(cx, |a, cx| {
            a.updates = banner;
            cx.notify();
        });
    }
}

#[cfg(test)]
mod quit_tests;
