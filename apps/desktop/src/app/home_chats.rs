//! Home's plain Signal chats (1:1 chats and groups outside servers), as the
//! phone organises them in Signal: its chat folders as tabs, pinned chats
//! first, archived chats behind an "Archived chats" entry, muted ones dimmed.
//! All read from Signal's storage service by core, never written back.
//!
//! And "Hide and mute plain Signal chats" (Privacy & Safety): on this
//! computer only. Core keeps hidden chats off every badge and out of
//! notifications; here Home says they're hidden, with a button to show them.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use guild_core::chats::ALL;

#[derive(Default)]
pub struct HomeChats {
    /// The folder tab picked ("" for All).
    pub folder: String,
    /// Shown although the setting hides them (until the app restarts).
    pub reveal: bool,
    /// Listing the archive instead of the folder.
    pub archive: bool,
    pub view: HomeView,
}

impl HomeChats {
    pub fn reload(&mut self, client: &Client, open: Option<&GroupId>) {
        self.view = client.home(&self.folder, self.reveal, open);
        // A folder deleted on the phone: back to All.
        self.folder = self.view.folder.clone();
        if self.view.archived.is_empty() {
            self.archive = false;
        }
    }

    /// The chats to list, as one nameless category: the folder's, or the
    /// archive's. None while they're hidden.
    pub fn listed(&self) -> Vec<CategoryView> {
        if self.view.hidden {
            return vec![];
        }
        let channels = if self.archive { self.view.archived.clone() } else { self.view.chats.clone() };
        vec![CategoryView { id: None, name: String::new(), channels }]
    }

    /// The chat Home opens first.
    pub fn first(&self) -> Option<String> {
        self.view.chats.first().map(|c| c.group.clone())
    }
}

fn archive_label(count: usize) -> String {
    format!("Archived chats ({count})")
}

impl GuildApp {
    /// Above Home's chats: Signal's folder tabs, the line saying plain
    /// chats are hidden, or the archive's header.
    pub(super) fn render_home_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = &self.home.view;
        if v.hidden {
            return Some(
                div()
                    .id("plain-hidden")
                    .mx_1()
                    .my_2()
                    .p_3()
                    .rounded(px(6.))
                    .bg(t::rail())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().flex().items_center().gap_2().text_sm().text_color(t::muted()).child(tw::icon("eye-off", px(16.)).text_color(t::faint())).words(v.hidden_line.clone()))
                    .child(div().flex().child(Button::new("plain-show").small().label("Show them").on_click(cx.listener(|this, _, _, cx| this.reveal_plain(true, cx)))))
                    .into_any_element(),
            );
        }
        if self.home.archive {
            return Some(
                div()
                    .id("archive-back")
                    .mx_1()
                    .mt_2()
                    .h(px(30.))
                    .px_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("chevron-left", px(16.)).text_color(t::muted()))
                    .child("Archived chats")
                    .says("Archived chats")
                    .on_click(cx.listener(|this, _, _, cx| this.open_archive(false, cx)))
                    .into_any_element(),
            );
        }
        let mut col = div().flex().flex_col().gap_1();
        if v.hide_plain {
            // Shown on request: still muted, and a way to hide them again.
            col = col.child(
                div()
                    .id("plain-rehide")
                    .mx_1()
                    .px_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .text_color(t::faint())
                    .child(tw::icon("eye", px(14.)).text_color(t::faint()))
                    .child(div().flex_1().words("Plain chats stay muted."))
                    .child(div().id("plain-hide").cursor_pointer().text_color(t::link()).hover(|s| s.underline()).child("Hide").says("Hide").on_click(cx.listener(|this, _, _, cx| this.reveal_plain(false, cx)))),
            );
        }
        if !v.folders.is_empty() {
            let mut tabs = div().id("folder-tabs").mx_1().mt_1().flex().flex_wrap().gap_1();
            for (i, f) in v.folders.iter().enumerate() {
                let on = f.id == v.folder;
                let id = f.id.clone();
                tabs = tabs.child(
                    div()
                        .id(("folder", i))
                        .h(px(24.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_1()
                        .rounded_full()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .when(on, |d| d.bg(t::selected()).text_color(t::text_strong()))
                        .when(!on, |d| d.bg(t::rail()).text_color(t::muted()).hover(|s| s.bg(t::hover_strong()).text_color(t::text())))
                        .child(tw::line(&f.name, px(13.)))
                        .when(f.unread > 0, |d| d.child(div().text_color(t::text_strong()).child(SharedString::from(f.unread.to_string()))))
                        .says_tab(guild_core::spoken::unread(&f.name, f.unread), on)
                        .on_click(cx.listener(move |this, _, _, cx| this.pick_folder(id.clone(), cx))),
                );
            }
            col = col.child(tabs);
        }
        Some(col.into_any_element())
    }

    /// Below Home's chats: the way into the archive.
    pub(super) fn render_archive_entry(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = &self.home.view;
        if v.hidden || self.home.archive || v.archived.is_empty() {
            return None;
        }
        let unread = v.archived_unread;
        Some(
            div()
                .id("archived-chats")
                .mx_1()
                .mt_1()
                .h(px(36.))
                .px_2()
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(4.))
                .text_color(t::muted())
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()).text_color(t::text()))
                .child(tw::icon("archive", px(18.)).text_color(t::muted()))
                .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(archive_label(v.archived.len())))
                .when(unread > 0, |d| d.child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(unread.to_string()))))
                .says(guild_core::spoken::unread(&archive_label(v.archived.len()), unread))
                .on_click(cx.listener(|this, _, _, cx| this.open_archive(true, cx)))
                .into_any_element(),
        )
    }

    fn pick_folder(&mut self, id: String, cx: &mut Context<Self>) {
        self.home.folder = id;
        self.home.archive = false;
        self.reload_tree();
        cx.notify();
    }

    fn open_archive(&mut self, on: bool, cx: &mut Context<Self>) {
        self.home.archive = on;
        cx.notify();
    }

    fn reveal_plain(&mut self, on: bool, cx: &mut Context<Self>) {
        self.home.reveal = on;
        self.home.folder = ALL.into();
        self.reload_tree();
        cx.notify();
    }

    pub(super) fn set_hide_plain(&mut self, on: bool, cx: &mut Context<Self>) {
        self.home.reveal = false;
        self.client.set_hide_plain_chats(on);
        cx.notify();
    }
}

/// Privacy & Safety's switch for "Hide and mute plain Signal chats".
pub fn settings_section(app: Entity<GuildApp>, cx: &App) -> Div {
    let on = app.read(cx).client.hide_plain_chats();
    div()
        .flex()
        .flex_col()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("SIGNAL CHATS"))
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
                        .child(div().text_color(t::text_strong()).words("Hide and mute plain Signal chats"))
                        .child(div().text_sm().text_color(t::muted()).child(
                            "Direct messages and groups that aren't servers leave Home, never notify, and never count towards a badge. Only on this computer: Signal and your phone don't change.",
                        )),
                )
                .child(div().flex_none().child(gpui_kit::component::switch::Switch::new("hide-plain").accessibility_label("Hide and mute plain Signal chats").checked(on).on_click(move |on: &bool, _, cx| {
                    let on = *on;
                    app.update(cx, |a, cx| a.set_hide_plain(on, cx));
                }))),
        )
}

#[cfg(test)]
mod tests {
    use super::{archive_label, HomeChats, HOME};
    use guild_core::engine::app_badge::count as dock_count;
    use std::time::{Duration, Instant};

    #[test]
    fn words() {
        assert_eq!(archive_label(2), "Archived chats (2)");
    }

    /// The Dock badge (core's app badge, the phone's too) leaves hidden
    /// plain chats out (core zeroes Home's count), and keeps servers'
    /// mentions.
    #[test]
    fn dock_badge_without_plain_chats() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let demo = guild_core::demo::start(None, false).await.unwrap();
            let you = &demo.you;
            let home = || you.servers().into_iter().find(|s| s.id == HOME).unwrap();
            let start = Instant::now();
            while home().unread == 0 && start.elapsed() < crate::test_wait::WAIT {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let plain = home().unread;
            assert!(plain > 0, "the demo's Family and Book Club have unread messages");
            let mentions: u32 = you.servers().iter().filter(|s| s.id != HOME).map(|s| s.mentions).sum();
            assert_eq!(dock_count(&you.servers()), plain + mentions);
            you.set_hide_plain_chats(true);
            assert_eq!(dock_count(&you.servers()), mentions);
            let mut chats = HomeChats::default();
            chats.reload(you, None);
            assert!(chats.view.hidden && chats.listed().is_empty() && chats.first().is_none());
            // The line it draws is core's (HomeView's hidden_line).
            assert!(chats.view.hidden_line.ends_with("hidden and muted."), "{}", chats.view.hidden_line);
            chats.reveal = true;
            chats.reload(you, None);
            assert_eq!(chats.listed()[0].channels.len(), chats.view.chats.len());
            assert!(chats.view.chats.iter().all(|c| c.muted));
        });
    }
}
