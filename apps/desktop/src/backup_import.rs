//! Importing Signal's own on-device backup: choose its folder, type its
//! recovery key if the one from linking doesn't fit, and go. Every word,
//! and what's wrong with a folder or a key, is core's
//! (guild_core::backup_import); how it goes on is the history card's.

use crate::app::GuildApp;
use crate::bridge::Rt;
use crate::says::Words as _;
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::backup_import::{DiskFolder, Refusal, WORDS};
use guild_core::Client;
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(feature = "presage")]
pub(crate) use guild_keystore::free_space;

/// The demo's build has no real backup to fill a disk with.
#[cfg(not(feature = "presage"))]
pub(crate) fn free_space(_: &std::path::Path) -> Option<u64> {
    None
}

pub struct ImportView {
    client: Client,
    rt: Rt,
    folder: Option<PathBuf>,
    key: Entity<InputState>,
    checking: bool,
    refused: Option<Refusal>,
    _sub: Subscription,
}

/// Closed while it was being looked at: it doesn't start by itself later.
impl Drop for ImportView {
    fn drop(&mut self) {
        if self.checking {
            self.client.stop_import();
        }
    }
}

pub fn open(client: Client, rt: Rt, window: &mut Window, cx: &mut App) -> Entity<ImportView> {
    let view = cx.new(|cx| {
        let key = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(WORDS.key_label.text()));
        let sub = cx.subscribe_in(&key, window, |v: &mut ImportView, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => v.import(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        ImportView { client, rt, folder: None, key, checking: false, refused: None, _sub: sub }
    });
    let v = view.clone();
    window.open_dialog(cx, move |d, _, _| d.title(WORDS.title.text()).w(px(520.)).child(v.clone()));
    view
}

impl ImportView {
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = crate::dialogs::choose(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(WORDS.choose.text().into()) }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = rx.await else { return };
            let Some(p) = paths.pop() else { return };
            let _ = this.update_in(cx, |v, window, cx| v.chosen(p, window, cx));
        })
        .detach();
    }

    /// This folder, without a key at first (the shots call this).
    pub fn chosen(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.folder = Some(folder);
        self.key.update(cx, |k, cx| k.set_value("", window, cx));
        self.import(window, cx);
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone().filter(|_| !self.checking) else { return };
        let key = Some(self.key.read(cx).value().to_string()).filter(|k| !k.is_empty());
        let c = self.client.clone();
        self.checking = true;
        let done = self.rt.spawn(async move { c.import_backup(Arc::new(DiskFolder::new(folder)), key.as_deref(), free_space).await });
        cx.spawn_in(window, async move |this, cx| {
            let r = done.await.unwrap_or(Err(Refusal::Unreadable));
            let _ = this.update_in(cx, |v, window, cx| {
                v.checking = false;
                match r {
                    // Under way: the card over the chat tells the rest.
                    Ok(()) => window.close_dialog(cx),
                    Err(why) => v.refused = Some(why),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for ImportView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let d = div().flex().flex_col().gap_4().child(div().text_sm().text_color(t::text()).words(WORDS.how.text()));
        if self.checking {
            return d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(t::muted())
                    .child(tw::icon("loader", px(16.)))
                    .child(div().flex_1().words(WORDS.checking.text()))
                    .child(Button::new("import-cancel").ghost().label(WORDS.cancel.text()).on_click(cx.listener(|v, _, _, _| v.client.stop_import()))),
            );
        }
        let needs_key = self.refused.as_ref().is_some_and(Refusal::needs_key);
        let again = Button::new("import-choose").label(if self.refused.is_some() { WORDS.choose_again.text() } else { WORDS.choose.text() });
        let choose = if needs_key { again.ghost() } else { again.primary() }.on_click(cx.listener(|v, _, w, cx| v.choose(w, cx)));
        d.children(self.refused.as_ref().map(|r| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(r.title()))
                .child(div().text_sm().text_color(t::muted()).words(r.detail()))
        }))
        .when(needs_key, |d| d.child(crate::copied::field(&self.key, crate::copied::What::RecoveryKey).child(Input::new(&self.key).mask_toggle())))
        .child(
            div().flex().justify_end().gap_2().child(choose).when(needs_key, |d| {
                let empty = self.key.read(cx).value().is_empty();
                d.child(Button::new("import-go").primary().label(WORDS.import.text()).disabled(empty).on_click(cx.listener(|v, _, w, cx| v.import(w, cx))))
            }),
        )
    }
}

/// Its line in Settings, under Backups. Not in a browser, which can't give
/// a page a folder.
pub fn settings_row(app: Entity<GuildApp>) -> Option<Div> {
    (!cfg!(target_arch = "wasm32")).then(|| {
        div()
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
                    .child(div().text_color(t::text_strong()).words(WORDS.title.text()))
                    .child(div().text_sm().text_color(t::muted()).words(WORDS.about.text())),
            )
            .child(div().flex_none().child(Button::new("backup-import").label(guild_core::tr!("Import…", in "a button: Signal's own backup, whose file is asked for next")).on_click(move |_, w, cx| {
                let a = app.read(cx);
                open(a.client.clone(), a.rt.clone(), w, cx);
            })))
    })
}
