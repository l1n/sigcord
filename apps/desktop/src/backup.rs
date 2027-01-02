//! Encrypted backups: everything signal-guilds keeps on this computer
//! (servers, messages, settings) in one file, opened with a recovery key
//! that's shown once. Signal's own data comes back from the phone; this is
//! the part Signal doesn't have.

use crate::app::GuildApp;
use crate::says::Words as _;
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::at_rest::Vault;
use guild_core::backup_words::WORDS as W;
use guild_core::button_words::DONE;
use guild_core::lang::capitals;
use guild_core::{Aci, Client};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// "sigcord-2026-12-14.sgbackup".
// Not translated: a file's name.
pub fn default_name(date: &str) -> String {
    format!("sigcord-{date}.sgbackup")
}

/// A data dir with none of our state yet: a backup can go in.
#[cfg_attr(not(any(feature = "presage", test)), allow(dead_code))]
pub fn needs_restore(dir: &Path) -> bool {
    !guild_core::linking::restore::has_data(dir)
}

/// Restore `file` into `dir` (before the client starts there), saying
/// what went wrong in words.
pub fn restore(file: &Path, key: &str, dir: &Path, me: &Aci, vault: &Vault) -> Result<(), String> {
    Client::restore_backup(file, key, dir, me, vault).map_err(|e| guild_core::backup::not_restored(&e))
}

// ------------------------------------------------------------ making one

enum Step {
    Working,
    Key { key: String, path: PathBuf, copied: bool },
    Failed(String),
}

pub struct BackupView {
    step: Step,
}

/// Settings → Backups → Create backup…: where to save, then the key, once.
/// First, that scheduled messages don't come along, if any wait.
pub fn create(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) {
    // Deferred, so that a click inside the app's own update may call this.
    window.defer(cx, move |window, cx| match app.read(cx).client.scheduled_leaving(guild_core::scheduled::Leaving::Backup) {
        Some(ask) => crate::forms::confirm_asked(window, cx, ask, None, move |w, cx| save_as(app.clone(), w, cx)),
        None => save_as(app, window, cx),
    });
}

fn save_as(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) {
    let rx = crate::dialogs::save(&crate::media::downloads_dir(), Some(&default_name(&crate::app::local_date())), cx);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(path))) = rx.await else { return };
        let _ = handle.update(cx, |_, window, cx| start(app, path, window, cx));
    })
    .detach();
}

/// Write the backup to `path` and show its key (the shots call this).
pub fn start(app: Entity<GuildApp>, path: PathBuf, window: &mut Window, cx: &mut App) -> Entity<BackupView> {
    let view = cx.new(|_| BackupView { step: Step::Working });
    let (c, rt) = {
        let a = app.read(cx);
        (a.client.clone(), a.rt.clone())
    };
    let p = path.clone();
    let h = rt.spawn(async move { c.export_backup(&p).await });
    let v = view.clone();
    window
        .spawn(cx, async move |cx| {
            let r = h.await;
            let _ = v.update(cx, |v, cx| {
                v.step = match crate::outcome::of(r) {
                    Ok(key) => {
                        crate::dialogs::saved(&path);
                        Step::Key { key, path, copied: false }
                    }
                    Err(why) => Step::Failed(guild_core::tr!("Couldn't write the backup: {why}")),
                };
                cx.notify()
            });
        })
        .detach();
    let v = view.clone();
    window.open_dialog(cx, move |d, _, cx| {
        let (done, label) = match v.read(cx).step {
            Step::Working => (false, DONE),
            Step::Failed(_) => (true, DONE),
            // Closing it takes the key away for good.
            Step::Key { .. } => (true, W.key_saved),
        };
        d.title(guild_core::tr!("Encrypted Backup", in "a window's title: a backup is being made")).w(px(520.)).child(v.clone()).footer(
            div().flex().justify_end().pt_3().child(Button::new("backup-done").primary().label(label.text()).disabled(!done).on_click(|_, w, cx| w.close_dialog(cx))),
        )
    });
    view
}

/// The key as Signal shows its own: groups of four, in rows.
fn key_grid(key: &str) -> Div {
    let mut grid = div().flex().flex_wrap().gap_x_3().gap_y_1p5().p_3().rounded(px(6.)).bg(t::input_bg()).font_family(crate::theme::MONO).text_color(t::text_strong());
    for g in key.split_whitespace() {
        grid = grid.child(div().w(px(52.)).words(g.to_string()));
    }
    grid
}

impl Render for BackupView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.step {
            Step::Working => div().py_4().flex().items_center().gap_2().text_color(t::muted()).child(tw::icon("loader", px(16.))).words(W.making.text()).into_any_element(),
            Step::Failed(e) => div().py_2().text_color(t::danger()).words(e.clone()).into_any_element(),
            Step::Key { key, path, copied } => {
                let (k, copied) = (key.clone(), *copied);
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .text_color(t::text())
                            .child(tw::icon("circle-check", px(16.)).text_color(t::green()))
                            .child(div().min_w(px(0.)).words(guild_core::tr!("Saved to {file}", in "a backup", file = path.display()))),
                    )
                    .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(capitals(W.key.text())))
                    .child(key_grid(key))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_2()
                            .p_2()
                            .rounded(px(6.))
                            .bg(t::warning_tint())
                            .border_1()
                            .border_color(t::warning())
                            .text_sm()
                            .text_color(t::text_strong())
                            .child(tw::icon("triangle-alert", px(16.)).text_color(t::warning()))
                            .child(div().flex_1().min_w(px(0.)).words(W.key_warning.text())),
                    )
                    .child(div().flex().child(Button::new("backup-copy").label(if copied { crate::copied::COPIED } else { W.copy_key }.text()).on_click(cx.listener(move |v, _, _, cx| {
                        crate::copied::copy(k.clone(), crate::copied::What::RecoveryKey, cx);
                        if let Step::Key { copied, .. } = &mut v.step {
                            *copied = true;
                        }
                        cx.notify()
                    }))))
                    .into_any_element()
            }
        }
    }
}

/// The Backups part of Settings.
pub fn settings_section(app: Entity<GuildApp>) -> Div {
    div()
        .flex()
        .flex_col()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(capitals(guild_core::tr!("Backups", in "a heading in Settings"))))
        .child(
            div()
                .pt_1()
                .pb_4()
                .flex()
                .items_start()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().text_color(t::text_strong()).words(guild_core::tr!("Encrypted backup")))
                        .child(div().text_sm().text_color(t::muted()).words(W.about.text())),
                )
                .child(div().flex_none().child(Button::new("backup-create").label(guild_core::tr!("Create backup…", in "a button: asks where to save it")).on_click({
                    let app = app.clone();
                    move |_, w, cx| create(app.clone(), w, cx)
                }))),
        )
        .children(crate::backup_import::settings_row(app))
}

// ------------------------------------------------------------- restoring

/// First run, after linking: "Restore a backup?" Restores into the
/// fresh data dir before the client starts there, or skips.
pub struct RestoreForm {
    me: Aci,
    dir: PathBuf,
    vault: Vault,
    file: Option<PathBuf>,
    key: Entity<InputState>,
    error: Option<String>,
    busy: bool,
    on_done: Rc<dyn Fn(&mut App)>,
    _sub: Subscription,
}

impl RestoreForm {
    pub fn new(me: Aci, dir: PathBuf, vault: Vault, on_done: Rc<dyn Fn(&mut App)>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let key = cx.new(|cx| InputState::new(window, cx).placeholder(guild_core::tr!("Recovery key (13 groups of 4)", in "in the empty box for a backup's")));
        let sub = cx.subscribe_in(&key, window, |f: &mut Self, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => f.restore(window, cx),
            InputEvent::Change => {
                f.error = None;
                cx.notify()
            }
            _ => {}
        });
        RestoreForm { me, dir, vault, file: None, key, error: None, busy: false, on_done, _sub: sub }
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(guild_core::tr!("Restore", in "a button of the system's file picker: takes the backup chosen").into()) }, cx);
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = rx.await {
                if let Some(p) = paths.pop() {
                    let _ = this.update(cx, |f, cx| {
                        f.file = Some(p);
                        f.error = None;
                        cx.notify()
                    });
                }
            }
        })
        .detach();
    }

    /// Pick the file and type the key (the shots do).
    #[allow(dead_code)]
    pub fn debug_fill(&mut self, file: PathBuf, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.file = Some(file);
        self.key.update(cx, |s, cx| s.set_value(key.to_string(), window, cx));
        self.error = None;
    }

    pub fn restore(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone() else {
            self.error = Some(guild_core::tr!("Choose the backup file first.").into());
            cx.notify();
            return;
        };
        if self.busy {
            return;
        }
        let key = self.key.read(cx).value().to_string();
        let (dir, me, vault) = (self.dir.clone(), self.me.clone(), self.vault.clone());
        self.busy = true;
        self.error = None;
        cx.notify();
        let task = cx.background_spawn(async move { restore(&file, &key, &dir, &me, &vault) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |f, cx| {
                f.busy = false;
                match r {
                    Ok(()) => (f.on_done)(cx),
                    Err(e) => f.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn skip(&mut self, cx: &mut Context<Self>) {
        (self.on_done)(cx);
    }
}

impl Render for RestoreForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let file = self.file.as_ref().map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string()));
        let ready = self.file.is_some() && !self.key.read(cx).value().trim().is_empty() && !self.busy;
        div()
            .w(px(440.))
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(W.restore_title.text()))
            .child(div().text_sm().text_color(t::muted()).words(W.about_restoring.text()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1p5()
                            .rounded(px(4.))
                            .bg(t::input_bg())
                            .text_sm()
                            .child(tw::icon("file-archive", px(16.)).text_color(t::muted()))
                            .child(div().min_w(px(0.)).truncate().text_color(if file.is_some() { t::text_strong() } else { t::faint() }).words(file.unwrap_or_else(|| guild_core::tr!("No file chosen (.sgbackup)", in "in place of the backup's name").into()))),
                    )
                    .child(Button::new("restore-pick").label(guild_core::tr!("Choose File…", in "a button: a backup")).on_click(cx.listener(|f, _, _, cx| f.pick(cx)))),
            )
            .child(div().rounded(px(4.)).bg(t::input_bg()).px_2().py_1().font_family(crate::theme::MONO).child(crate::copied::field(&self.key, crate::copied::What::RecoveryKey).child(Input::new(&self.key).appearance(false))))
            .children(self.error.clone().map(|e| div().text_sm().text_color(t::danger()).words(e)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(Button::new("restore-skip").ghost().label(W.fresh.text()).disabled(self.busy).on_click(cx.listener(|f, _, _, cx| f.skip(cx))))
                    .child(Button::new("restore-go").primary().label(if self.busy { guild_core::tr!("Restoring…", in "on a button, while the backup is put back") } else { W.restore.text() }).disabled(!ready).on_click(cx.listener(|f, _, w, cx| f.restore(w, cx)))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use guild_core::mock::MockNetwork;
    use guild_core::ClientOptions;
    use std::sync::Arc;

    #[test]
    fn names_backups_by_date() {
        assert_eq!(default_name("2026-12-14"), "sigcord-2026-12-14.sgbackup");
    }

    /// A key typed or pasted into the form, then copied or cut from it again,
    /// goes on the clipboard as the key's own Copy puts it there.
    #[gpui_kit::test]
    fn a_key_copied_from_the_form_is_a_secret(cx: &mut TestAppContext) {
        use gpui_kit::component::input::{Copy, Cut, SelectAll};
        cx.update(gpui_kit::init);
        cx.update(|cx| crate::appearance::init(None, cx));
        let mut form = None;
        let window = cx.open_window(size(px(600.), px(500.)), |window, cx| {
            let view = cx.new(|cx| RestoreForm::new(Aci::new("me"), PathBuf::new(), Vault::plain(), Rc::new(|_| {}), window, cx));
            form = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        let form = form.unwrap();
        let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
        cx.update(|window, cx| {
            let key = form.read(cx).key.clone();
            key.update(cx, |s, cx| {
                s.set_value("abcd efgh", window, cx);
                s.focus(window, cx);
            });
        });
        for cut in [false, true] {
            cx.run_until_parked();
            cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("before".into())));
            cx.dispatch_action(SelectAll);
            if cut { cx.dispatch_action(Cut) } else { cx.dispatch_action(Copy) }
            let on = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
            assert_eq!((on.text().as_deref(), on.metadata().map(String::as_str)), (Some("abcd efgh"), Some(crate::copied::SECRET_METADATA)), "cut: {cut}");
            assert_eq!(cx.update(|_, cx| form.read(cx).key.read(cx).value()).is_empty(), cut);
        }
    }

    /// Back up a mock account, then restore it into a fresh dir the way
    /// first run does (temp dirs only).
    #[test]
    fn restores_into_a_fresh_dir_only() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let root = std::env::temp_dir().join(format!("sg-desktop-backup-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        let (a, b, file) = (root.join("a"), root.join("b"), root.join("test.sgbackup"));
        let net = MockNetwork::new();
        let me = net.account("Owner");
        let opts = |d: &Path| ClientOptions { data_dir: Some(d.to_path_buf()), ..Default::default() };
        let (key, sid) = rt.block_on(async {
            let c = Client::start(Arc::new(me.clone()), opts(&a)).await;
            let sid = c.create_server("Night Owls", None).await.unwrap();
            let key = c.export_backup(&file).await.unwrap();
            c.shutdown();
            (key, sid)
        });
        assert_eq!(key.split_whitespace().count(), 13);
        assert!(!needs_restore(&a) && needs_restore(&b));
        let me_aci = guild_core::Backend::me(&me);
        assert!(restore(&file, "not a key", &b, &me_aci, &Vault::plain()).unwrap_err().contains("13 groups"));
        assert!(restore(&file, &key, &a, &me_aci, &Vault::plain()).is_err(), "not over existing data");
        restore(&file, &key, &b, &me_aci, &Vault::plain()).unwrap();
        assert!(!needs_restore(&b));
        rt.block_on(async {
            let c = Client::start(Arc::new(net.link_device(&me)), opts(&b)).await;
            assert!(c.manifest(&sid).is_some(), "the server is back");
            c.shutdown();
        });
        let _ = std::fs::remove_dir_all(&root);
    }
}
