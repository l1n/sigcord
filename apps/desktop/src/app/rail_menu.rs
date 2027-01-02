//! A server's right-click on the rail: the phone's long-press sheet
//! (server_sheet.dart) on the computer, for any server, open or not. Mark
//! As Read, core's mute and notification rows (Mute Server or Unmute
//! Server, Notification Settings: notify_menu.rs, each row's page a page
//! of the menu), Server Settings, Copy Invite Link and Leave Server, in
//! the sheet's order and by the core flags it reads, with the rows that put
//! it in a folder or move it (server_folders.rs) above Leave, then Developer
//! Mode's ids. The words and the lines between are Discord's.
//! Server Settings opens the server first, as the phone's does; Leave asks
//! core's question and leaves it from wherever we are.

use super::*;
use guild_core::server_folders::{Item, MenuRow};
use moderation::menu_item;

#[cfg(test)]
mod ui_tests;

/// What the menu offers for one server: its tree's flags, as core gave
/// them when the menu opened.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RailMenu {
    pub server: String,
    /// It, or the folder the menu is about.
    pub item: Item,
    pub name: String,
    /// The rows that arrange it (server_folders.rs).
    pub arrange: Vec<MenuRow>,
    /// Add to Folder's page shows instead.
    pub into: Option<Vec<MenuRow>>,
    pub at: Point<Pixels>,
    /// Mark As Read does something (`can_mark_read`, as the server menu's
    /// and the sheet's); it rests otherwise.
    pub mark_read: bool,
    /// Server Settings: a page of it is ours (core's `caps.settings`, as
    /// for the server menu's and the phone's).
    pub settings: bool,
    /// Its invite link, while it's on and we may invite (`can.invite`).
    pub invite: Option<String>,
    /// We may leave: not the owner, who hands it on first. Not while its
    /// tree can't be read, as the sheet.
    pub leave: bool,
    /// A mute or notification row's page shows instead.
    pub page: Option<guild_core::notify_menu::EntryKind>,
}

impl RailMenu {
    /// From `tree`, the server's channels as core gives them.
    pub fn of(server: String, name: String, tree: &ChannelTree, arrange: Vec<MenuRow>, at: Point<Pixels>) -> Self {
        RailMenu {
            item: Item::Server(server.clone()),
            server,
            name,
            arrange,
            into: None,
            at,
            mark_read: tree.can_mark_read,
            settings: crate::settings::available_in(&tree.caps),
            // Core's: the link only for those who may invite, Leave only
            // for a server we don't own (the phone's too).
            invite: tree.invite_link.clone(),
            leave: tree.can_leave,
            page: None,
        }
    }

    /// A folder's: only what arranges it.
    pub fn folder(item: Item, name: String, arrange: Vec<MenuRow>, at: Point<Pixels>) -> Self {
        RailMenu { server: String::new(), item, name, arrange, into: None, at, mark_read: false, settings: false, invite: None, leave: false, page: None }
    }
}

fn title(name: &str) -> Div {
    div().px_2().pt_1().pb_1().text_xs().text_color(t::faint()).child(tw::line(name, px(14.)))
}

fn line() -> Div {
    div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong())
}

impl GuildApp {
    /// A right-click on `server`'s icon.
    pub(super) fn open_rail_menu(&mut self, server: String, name: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        // Core's as it is now: `tree` may be a moment behind, and offer to
        // read what was just read.
        let tree = self.client.channels(&server);
        let arrange = self.client.rail_menu(&Item::Server(server.clone()));
        self.show_rail_menu(RailMenu::of(server, name, &tree, arrange, at), cx);
    }

    pub(super) fn show_rail_menu(&mut self, menu: RailMenu, cx: &mut Context<Self>) {
        self.chan_menu = None;
        self.cat_menu = None;
        self.copy_menu = None;
        self.member_menu = None;
        self.server_menu = false;
        self.rail_menu = Some(menu);
        cx.notify();
    }

    /// Leave Server for `sid`, after core's question
    /// (`asks::leave_server_confirm`, the phone's too).
    pub(crate) fn confirm_leave_server(&mut self, sid: ServerId, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let ask = guild_core::asks::leave_server_confirm(name);
        let app = cx.entity();
        forms::confirm_asked(window, cx, ask, None, move |_, cx| {
            let sid = sid.clone();
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.leave_server(&sid).await }));
        });
    }

    pub(super) fn render_rail_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.rail_menu.clone()?;
        let server = menu.server.clone();
        let panel = div()
            .id("rail-menu")
            .occlude()
            .w(px(232.))
            .p_1p5()
            .rounded(px(6.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_0p5()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .closes(cx.listener(|this, _, _, cx| {
                this.rail_menu = None;
                cx.notify();
            }));
        let panel = if let Some(page) = menu.page {
            let items = self.notify_page("rail-menu", &server, &notify_menu::server_place(), page, |this| {
                if let Some(m) = this.rail_menu.as_mut() {
                    m.page = None;
                }
            }, cx);
            panel.children(items)
        } else if menu.into.is_some() || menu.server.is_empty() {
            let rows = self.arrange_rows(&menu.item, menu.into.as_ref().unwrap_or(&menu.arrange), cx);
            panel.child(title(&menu.name)).children(rows)
        } else {
            self.rail_menu_items(&menu, panel, cx)
        };
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(narrow::within(panel, px(self.window_height())))).with_priority(2).into_any_element())
    }

    fn rail_menu_items(&mut self, menu: &RailMenu, panel: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let read: AnyElement = if menu.mark_read {
            let s = menu.server.clone();
            menu_item("rail-menu-read", guild_core::app_words::MARK_READ.text(), false)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.rail_menu = None;
                    this.client.mark_server_read(&s);
                    cx.notify();
                }))
                .into_any_element()
        } else {
            // Resting, as the server menu's: it still takes the click.
            div()
                .id("rail-menu-read")
                .debug_selector(|| "rail-menu-read-resting".into())
                .occlude()
                .h(px(32.))
                .px_2()
                .flex()
                .items_center()
                .text_color(t::faint())
                .child(guild_core::app_words::MARK_READ.text())
                .into_any_element()
        };
        let notify = self.notify_rows("rail-menu", &menu.server, &notify_menu::server_place(), |this, page| {
            if let Some(m) = this.rail_menu.as_mut() {
                m.page = Some(page);
            }
        }, cx);
        let settings = menu.settings.then(|| {
            let s = menu.server.clone();
            menu_item("rail-menu-settings", guild_core::app_words::SERVER_SETTINGS.text(), false).on_click(cx.listener(move |this, _, w, cx| {
                this.rail_menu = None;
                // Its settings are the open server's.
                if this.selected_server != s {
                    this.select_server(s.clone(), cx);
                }
                crate::settings::open(cx.entity(), this, None, w, cx);
            }))
        });
        let invite = menu.invite.clone().map(|link| {
            menu_item("rail-menu-invite", guild_core::app_words::COPY_INVITE_LINK.text(), false).on_click(cx.listener(move |this, _, _, cx| {
                this.rail_menu = None;
                crate::copied::copy(link.clone(), crate::copied::What::Link, cx);
                this.notify_error(guild_core::server_words::invites::WORDS.link_copied.text(), cx);
            }))
        });
        let leave = menu.leave.then(|| {
            let (s, name) = (menu.server.clone(), menu.name.clone());
            menu_item("rail-menu-leave", guild_core::app_words::LEAVE_SERVER.text(), true).on_click(cx.listener(move |this, _, w, cx| {
                this.rail_menu = None;
                this.confirm_leave_server(ServerId(s.clone()), &name, w, cx);
            }))
        });
        let style = self.chat_style_row("rail-menu-style", guild_core::chat_style::Place::Server(ServerId(menu.server.clone())), cx);
        let arrange = self.arrange_rows(&menu.item, &menu.arrange, cx);
        let middle = settings.is_some() || invite.is_some();
        let copy_ids = self.copy_rows("rail-menu-copy", &guild_core::engine::copy_ids::CopyTarget::Server { server: menu.server.clone() }, cx);
        panel
            .child(title(&menu.name))
            .child(read)
            .child(line())
            .children(notify)
            .child(style)
            .when(middle, |d| d.child(line()))
            .children(settings)
            .children(invite)
            .when(!arrange.is_empty(), |d| d.child(line()).children(arrange))
            .when_some(leave, |d, leave| d.child(line()).child(leave))
            .children(copy_ids)
    }

    /// The shots and tests: `server`'s menu, as a right-click on its icon
    /// opens it.
    #[allow(dead_code)]
    pub fn debug_rail_menu(&mut self, at: Point<Pixels>, page: Option<guild_core::notify_menu::EntryKind>, cx: &mut Context<Self>) {
        let Some(s) = self.servers.iter().find(|s| s.id != HOME).cloned() else { return };
        self.open_rail_menu(s.id, s.name, at, cx);
        if let Some(m) = self.rail_menu.as_mut() {
            m.page = page;
        }
    }
}
