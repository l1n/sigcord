//! App lock and hiding sigcord, the computer's part
//! (docs/design/app-lock.md). Core decides and has the words
//! (`guild_core::app_lock`); here:
//!
//! - [`gate`] draws the lock in every window, instead of the app, whose
//!   views aren't even built meanwhile: nothing of a chat is painted, read
//!   out, focused or clicked, and it's all as it was after;
//! - [`check`] is the system's own check, behind a trait: the demo's, the
//!   screenshots' and the tests' are made up, so only a real account ever
//!   raises Touch ID or a password prompt;
//! - `mac` and `windows` hear when the app goes behind another, and when
//!   the computer locks or sleeps, and keep our windows out of pictures.
//!
//! What a notification or the menu asked for while locked waits in [`Lock`]
//! until it's open. The app's side of a turn is app/locking.rs.

use crate::app::GuildApp;
use gpui_kit::*;
use guild_core::app_lock::{clock, Ask, Change, Device, Do, Os, View};
use std::cell::Cell;
use std::path::PathBuf;
use std::time::Duration;

pub mod check;
mod gate;
#[cfg(target_os = "macos")]
mod mac;
mod settings;
#[cfg(windows)]
mod windows;

use check::Check;
pub(crate) use gate::said;
pub use settings::{opened, settings_section};

thread_local! {
    // The window's thread's, where all of this runs. (Each test has its own.)
    static LOCKED: Cell<bool> = const { Cell::new(false) };
    /// Why our windows are kept out of pictures: the setting, and a
    /// view-once photo that shows. Either's end leaves the other's.
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
    static VIEW_ONCE: Cell<bool> = const { Cell::new(false) };
    /// What the system was last told: a Mac's windows are its default till
    /// something hides them.
    static PRIVATE: Cell<bool> = const { Cell::new(false) };
}

/// Locked: nothing of the app is drawn, or to be reached.
pub fn locked() -> bool {
    LOCKED.get()
}

/// Goes to something asked for from outside.
pub type Open = Box<dyn FnOnce(&mut GuildApp, &mut Window, &mut Context<GuildApp>)>;

pub struct Lock {
    core: guild_core::app_lock::AppLock,
    /// How it stands.
    view: View,
    check: Box<dyn Check>,
    /// The check that's up.
    up: Option<u64>,
    /// Waits for unlocking, by core's number, the newest alone; then ready
    /// for the app to take.
    waiting: Option<(u64, Open)>,
    ready: Option<Open>,
    say: Option<String>,
    app: Option<WeakEntity<GuildApp>>,
    /// Looks again when it's time to lock.
    _again: Option<Task<()>>,
    _app: Option<Subscription>,
    /// A call's on the lock.
    call: bool,
}

struct TheLock(Entity<Lock>);
impl Global for TheLock {}

/// Before any window: they're built with the gate in them. `dir`: where
/// the settings are kept (none: they aren't). `watch`: follow the system.
pub fn init(dir: Option<PathBuf>, check: Box<dyn Check>, watch: bool, cx: &mut App) {
    let device = Device { os: Os::desktop(), sdk: 0 };
    let mut core = guild_core::app_lock::AppLock::start(dir.as_deref(), device, check.able(), clock::since_boot_ms());
    let view = core.tell(Do::Look, clock::since_boot_ms());
    LOCKED.set(view.locked);
    HIDDEN.set(view.block_shots);
    let lock = cx.new(|_| Lock { core, view, check, up: None, waiting: None, ready: None, say: None, app: None, _again: None, _app: None, call: false });
    cx.set_global(TheLock(lock.clone()));
    gpui_kit::base::Root::register_plugin::<gate::Gate>(cx, gate::Gate::new);
    menu(cx);
    if !watch {
        return;
    }
    let (_said, mut heard) = tokio::sync::mpsc::unbounded_channel::<Do>();
    #[cfg(target_os = "macos")]
    mac::watch(_said);
    #[cfg(windows)]
    windows::watch(_said);
    let lock = lock.downgrade();
    cx.spawn(async move |cx| {
        while let Some(what) = heard.recv().await {
            if lock.update(cx, |l, cx| l.happened(what, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
}

/// The menu bar, whose Lock is there once App lock is on; again too when
/// its words change.
pub fn menu(cx: &mut App) {
    let on = cx.try_global::<TheLock>().is_some_and(|l| l.0.read(cx).view.settings.on);
    crate::app_menu(on, cx);
}

/// Not in the tests that have none.
fn the(cx: &App) -> Option<Entity<Lock>> {
    cx.try_global::<TheLock>().map(|l| l.0.clone())
}

/// Locked at this moment, not at the last look: before something shows,
/// or says, what the lock would leave out.
pub fn look(cx: &mut App) -> bool {
    if let Some(l) = the(cx) {
        l.update(cx, |l, cx| l.tell(Do::Look, cx));
    }
    locked()
}

/// As the system says it, in the tests and the screenshots.
#[cfg(any(test, feature = "screenshot"))]
pub fn debug_tell(what: Do, cx: &mut App) {
    if let Some(l) = the(cx) {
        l.update(cx, |l, cx| l.happened(what, cx));
    }
}

/// "Lock sigcord".
pub fn lock_now(cx: &mut App) {
    if let Some(l) = the(cx) {
        l.update(cx, |l, cx| l.tell(Do::Lock, cx));
    }
}

/// Settings' switches.
fn set(change: Change, cx: &mut App) {
    if let Some(l) = the(cx) {
        l.update(cx, |l, cx| l.tell(Do::Set(change), cx));
    }
}

/// Keep `open` until it's unlocked: only the newest of them waits.
pub fn hold(open: Open, cx: &mut App) {
    if let Some(l) = the(cx) {
        l.update(cx, |l, cx| {
            if let Some(n) = l.tell(Do::Arrive, cx) {
                l.waiting = Some((n, open));
            }
        });
    }
}

/// Starting to share the screen: what the others won't see of us.
pub fn sharing_note(cx: &App) -> Option<&'static str> {
    the(cx)?.read(cx).core.sharing_note()
}

/// Settings are drawn again as it changes.
pub fn redraws<V: 'static>(cx: &mut Context<V>) -> Option<Subscription> {
    the(cx).map(|l| cx.observe(&l, |_, _, cx| cx.notify()))
}

/// The app's window is up: `turned` runs in it as it's locked and
/// unlocked, with what to open and to say by then.
pub fn follow(window: &mut Window, cx: &mut Context<GuildApp>, turned: fn(&mut GuildApp, Option<Open>, Option<String>, &mut Window, &mut Context<GuildApp>)) {
    let Some(lock) = the(cx) else { return };
    let app = cx.entity();
    lock.update(cx, |l, cx| {
        l.app = Some(app.downgrade());
        // A call's changes show on the lock.
        l._app = Some(cx.observe(&app, |l, app, cx| {
            let call = locked() && app.read(cx).lock_call().is_some();
            if call && !std::mem::replace(&mut l.call, call) {
                l.tell(Do::Call, cx);
            }
            l.call = call;
            if locked() {
                cx.notify()
            }
        }));
    });
    cx.observe_in(&lock, window, move |app, lock, window, cx| {
        // Nothing to do or say till it's open.
        let (open, say) = lock.update(cx, |l, _| if locked() { (None, None) } else { (l.ready.take(), l.say.take()) });
        turned(app, open, say, window, cx);
    })
    .detach();
}

/// A view-once photo or video shows, or is closed.
pub fn view_once(on: bool) {
    VIEW_ONCE.set(on);
    keep_private();
}

/// Our windows in or out of screenshots and shared screens.
fn keep_private() {
    if !PRIVATE.replace(HIDDEN.get() || VIEW_ONCE.get()) && !PRIVATE.get() {
        return;
    }
    // Not in tests: they've no window of the system's.
    #[cfg(all(target_os = "macos", not(test)))]
    mac::private(PRIVATE.get());
    #[cfg(all(windows, not(test)))]
    windows::private(PRIVATE.get());
}

/// A plain page over what the windows show, till the lock is drawn: one
/// that's hidden or minimised draws nothing, and would come back with its
/// last picture, a chat.
fn cover(_on: bool) {
    #[cfg(all(target_os = "macos", not(test)))]
    mac::cover(_on);
}

/// The lock's on the screen.
fn drawn() {
    #[cfg(all(target_os = "macos", not(test)))]
    mac::drawn();
}

impl Lock {
    /// The system says so. Come for a call, the check stays off its buttons.
    fn happened(&mut self, what: Do, cx: &mut Context<Self>) {
        let call = matches!(what, Do::InSight { .. }) && self.app.as_ref().and_then(|a| a.upgrade()).is_some_and(|a| a.read(cx).lock_call().is_some());
        self.tell(if call { Do::InSight { call } } else { what }, cx);
    }

    /// Tell core, and do what it says; the number something waits under.
    fn tell(&mut self, what: Do, cx: &mut Context<Self>) -> Option<u64> {
        let v = self.core.tell(what, clock::since_boot_ms());
        let (was, had) = (self.view.locked, self.view.settings);
        LOCKED.set(v.locked);
        if HIDDEN.replace(v.block_shots) != v.block_shots {
            keep_private();
        }
        if v.locked != was {
            cover(v.locked);
        }
        if v.settings.on != had.on {
            crate::app_menu(v.settings.on, cx);
        }
        self.raise(v.ask.as_ref(), cx);
        self._again = v.locks_in.map(|ms| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(ms + 20)).await;
                let _ = this.update(cx, |l, cx| l.tell(Do::Look, cx));
            })
        });
        if let Some(n) = v.open {
            self.ready = self.waiting.take().filter(|(waited, _)| *waited == n).map(|(_, open)| open);
        }
        if v.say.is_some() {
            self.say = v.say.clone();
        }
        let (wait, news) = (v.wait, v.open.is_some() || v.say.is_some());
        // As it was, nothing is drawn again.
        let changed = news || (&v.settings, v.locked, &v.screen, &v.ask) != (&self.view.settings, self.view.locked, &self.view.screen, &self.view.ask);
        self.view = v;
        if changed {
            cx.notify();
        }
        wait
    }

    /// The check core wants, once each; ours taken down when it wants none.
    fn raise(&mut self, ask: Option<&Ask>, cx: &mut Context<Self>) {
        let id = ask.map(|a| a.id);
        if id == self.up {
            return;
        }
        if std::mem::replace(&mut self.up, id).is_some() {
            self.check.take_down();
        }
        let Some(ask) = ask else { return };
        let (id, answer) = (ask.id, self.check.ask(ask.reason));
        cx.spawn(async move |this, cx| {
            // Gone without a word: as cancelled.
            let answer = answer.await.unwrap_or(guild_core::app_lock::Answer::No);
            let _ = this.update(cx, |l, cx| l.tell(Do::Answer { id, answer }, cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    /// Hidden for as long as the setting or a view-once picture wants it:
    /// neither's end shows what the other hides.
    #[test]
    fn a_view_once_picture_and_the_setting_share_the_windows() {
        let shown = |setting: bool, once: bool| {
            HIDDEN.set(setting);
            view_once(once);
            PRIVATE.get()
        };
        assert_eq!([shown(false, false), shown(false, true), shown(false, false)], [false, true, false]);
        assert_eq!([shown(true, false), shown(true, true), shown(true, false)], [true; 3], "closed, with the setting on");
        assert!(shown(false, true), "turned off with one showing");
        assert!(!shown(false, false));
    }
}
