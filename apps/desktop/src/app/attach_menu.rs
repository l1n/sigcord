//! A composer's ⊕, the chat's and the open thread's: its button and its
//! menu. What's in it there, and why a row is off, is core's
//! (`guild_core::attach_menu`), the phone's + too.

use super::paste::Stage;
use super::*;
use guild_core::attach_menu::{self, Alone, Menu};

impl GuildApp {
    /// Core's menu for that composer as it is now.
    fn attach_menu(&self, at: Stage) -> Menu {
        let group = match at {
            Stage::Channel => self.selected_group.as_ref(),
            Stage::Thread => self.thread.as_ref().map(|t| &t.group),
        };
        let ch = group.and_then(|g| self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.group == *g));
        attach_menu::menu(at == Stage::Thread, ch.is_none_or(|c| self.slowmode_left(c) == 0), false)
    }

    /// The ⊕ button.
    pub(super) fn render_attach_tool(&mut self, at: Stage, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.composer_picker == Some(ComposerPicker::Plus(at));
        let id = match at {
            Stage::Channel => "attach",
            Stage::Thread => "thread-attach",
        };
        div()
            .id(id)
            .debug_selector(move || id.into())
            .group(id)
            .size(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .says_tip(self.attach_menu(at).tip)
            .aria_expanded(on)
            .child(tw::icon("circle-plus", px(22.)).text_color(if on { t::text_strong() } else { t::muted() }).group_hover(id, |s| s.text_color(t::text_strong())))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_composer_picker(ComposerPicker::Plus(at));
                cx.notify();
            }))
    }

    /// Its menu.
    pub(super) fn render_attach_menu(&mut self, at: Stage, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = div()
            .w(px(240.))
            .p_1p5()
            .rounded(px(6.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_0p5()
            .font_weight(FontWeight::MEDIUM);
        for r in self.attach_menu(at).rows {
            let (id, icon) = match r.id {
                "poll" => ("plus-poll", "chart-bar"),
                "contact" => ("plus-contact", "contact-round"),
                _ => ("plus-upload", "upload"),
            };
            let row = div().id(id).debug_selector(move || id.into()).group(id).min_h(px(36.)).px_2().py_1().flex().items_center().gap_3().rounded(px(4.));
            rows = rows.child(if r.off {
                // Why, under it: nothing says so where it's pressed.
                row.opacity(0.7).child(tw::icon(icon, px(20.)).text_color(t::faint())).child(
                    div().flex_1().min_w(px(0.)).flex().flex_col().child(div().text_color(t::faint()).child(r.label)).child(div().text_xs().font_weight(FontWeight::NORMAL).text_color(t::muted()).words(r.note)),
                )
            } else {
                row.text_color(t::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                    .child(tw::icon(icon, px(20.)).text_color(t::muted()).group_hover(id, |s| s.text_color(t::on_accent())))
                    .child(r.label)
                    .says(r.label)
                    .on_click(cx.listener(move |this, _, w, cx| match id {
                        "plus-poll" => this.open_create_poll(w, cx),
                        "plus-contact" => drop(this.open_share_contact(at, w, cx)),
                        _ => {
                            this.composer_picker = None;
                            this.pick_files(at, cx);
                            cx.notify();
                        }
                    }))
            });
        }
        rows.into_any_element()
    }

    /// Open the file picker; chosen files wait above that composer.
    pub(super) fn pick_files(&mut self, at: Stage, cx: &mut Context<Self>) {
        let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Upload".into()) }, cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let _ = this.update(cx, |app, cx| app.stage_files(at, paths, cx));
        })
        .detach();
    }

    /// Over the chat's box while replying to `who`: that, with `text`, what
    /// they said; or, with view-once on, that it goes without the reply.
    pub(super) fn reply_line(&self, who: &str, text: &str) -> String {
        if self.view_once && guild_core::staging::view_once_ok(&staged_files(&self.pending_files), guild_core::paste::Composer::Chat) {
            return attach_menu::no_reply(Alone::ViewOnce, who);
        }
        format!("Replying to {who}: {}", text.chars().take(80).collect::<String>())
    }

    /// The same of a poll, in its dialog.
    pub(super) fn poll_reply_line(&self) -> Option<String> {
        Some(attach_menu::no_reply(Alone::Poll, &self.reply.as_ref()?.author_name))
    }
}
