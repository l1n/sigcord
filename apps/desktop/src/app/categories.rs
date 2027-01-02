//! A category's right-click menu: core's mute and notification rows for
//! everyone (Mute Category, Notification Settings: notify_menu.rs), then,
//! for people with manage_channels, Edit Category (its name), Create
//! Channel in it, Delete Category. As in Discord, deleting a category
//! keeps its channels; they join the uncategorised ones at the top.

use super::*;
use crate::forms;
use gpui_kit::component::input::Input;
use gpui_kit::component::WindowExt as _;
use guild_core::CategoryId;

#[derive(Clone)]
pub(super) struct CatMenu {
    pub id: String,
    pub name: String,
    pub channels: usize,
    pub at: Point<Pixels>,
    /// A mute or notification row's page, shown instead.
    pub page: Option<guild_core::notify_menu::EntryKind>,
}

impl GuildApp {
    pub(super) fn open_cat_menu(&mut self, cat: &CategoryView, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(id) = cat.id.clone() else { return };
        self.chan_menu = None;
        self.cat_menu = Some(CatMenu { id, name: cat.name.clone(), channels: cat.channels.len(), at, page: None });
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn debug_cat_menu(&mut self, name: &str, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(cat) = self.tree.categories.iter().find(|c| c.name == name).cloned() {
            self.open_cat_menu(&cat, at, cx);
        }
    }

    pub(super) fn render_cat_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.cat_menu.clone()?;
        let item = |id: &'static str, text: &'static str, danger: bool| {
            div()
                .id(id)
                .debug_selector(move || format!("menu-item-{text}"))
                .h(px(32.))
                .px_2()
                .flex()
                .items_center()
                .rounded(px(4.))
                .text_color(if danger { t::danger_text() } else { t::text() })
                .cursor_pointer()
                .hover(move |s| if danger { s.bg(t::danger()).text_color(t::on_fill()) } else { s.bg(t::accent()).text_color(t::on_accent()) })
                .child(text)
                .says(text)
        };
        let (m1, m2, m3) = (menu.clone(), menu.clone(), menu.clone());
        let server = self.selected_server.clone();
        // Core's rows, or the page one opened (notify_menu.rs).
        let target = guild_core::notify_menu::category_target(&server, &menu.id);
        let place = notify_menu::category_place();
        let notify = match menu.page {
            Some(page) => self.notify_page("cat-menu", &target, &place, page, |this| {
                if let Some(m) = this.cat_menu.as_mut() {
                    m.page = None;
                }
            }, cx),
            None => self.notify_rows("cat-menu", &target, &place, |this, page| {
                if let Some(m) = this.cat_menu.as_mut() {
                    m.page = Some(page);
                }
            }, cx),
        };
        let manage = self.tree.can.manage_channels && menu.page.is_none();
        let copy_ids = if menu.page.is_some() { vec![] } else { self.copy_rows("cat-menu-copy", &guild_core::engine::copy_ids::CopyTarget::Category { server, category: menu.id.clone() }, cx) };
        let panel = div()
            .id("cat-menu")
            .occlude()
            .w(px(220.))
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
                this.cat_menu = None;
                cx.notify();
            }))
            .when(menu.page.is_none(), |d| d.child(div().px_2().pt_1().pb_1().text_xs().text_color(t::faint()).words_line(&menu.name.to_uppercase(), px(14.))))
            .children(notify)
            .when(manage, |d| {
                d.child(div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()))
                    .child(item("cat-menu-edit", guild_core::menu_words::EDIT_CATEGORY.text(), false).on_click(cx.listener(move |this, _, w, cx| {
                        this.cat_menu = None;
                        this.open_rename_category(&m1, w, cx);
                    })))
                    .child(item("cat-menu-channel", guild_core::menu_words::CREATE_CHANNEL.text(), false).on_click(cx.listener(move |this, _, w, cx| {
                        this.cat_menu = None;
                        if let Some(f) = forms::open_create_channel(cx.entity(), this, w, cx) {
                            let id = m2.id.clone();
                            f.update(cx, |f, _| f.set_category(Some(id)));
                        }
                    })))
                    .child(div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()))
                    .child(item("cat-menu-delete", guild_core::menu_words::DELETE_CATEGORY.text(), true).on_click(cx.listener(move |this, _, w, cx| {
                        this.cat_menu = None;
                        this.confirm_delete_category(&m3, w, cx);
                    })))
            })
            .children(copy_ids);
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(narrow::within(panel, px(self.window_height())))).with_priority(2).into_any_element())
    }

    pub(super) fn open_rename_category(&mut self, menu: &CatMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let name = forms::input(window, cx, guild_core::menu_words::CATEGORY_NAME.text(), &menu.name);
        let (app, id) = (cx.entity(), CategoryId(menu.id.clone()));
        let name2 = name.clone();
        let submit = forms::Submit::closing(move |_, cx| {
            let (n, sid, id) = (forms::value(&name2, cx), sid.clone(), id.clone());
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.rename_category(&sid, &id, &n).await }));
        });
        let enter = submit.on_enter(&name, window, cx);
        window.open_dialog(cx, move |d, _, cx| {
            let _ = &enter;
            d.title(guild_core::menu_words::EDIT_CATEGORY.text()).w(px(400.)).child(forms::label(guild_core::lang::capitals(guild_core::menu_words::CATEGORY_NAME.text()))).child(Input::new(&name).aria_label(guild_core::menu_words::CATEGORY_NAME.text())).footer(submit.footer(guild_core::button_words::SAVE.text(), cx))
        });
    }

    /// The open category menu's Delete question (the shots).
    #[allow(dead_code)]
    pub fn debug_delete_category(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.cat_menu.take() {
            self.confirm_delete_category(&menu, window, cx);
        }
    }

    fn confirm_delete_category(&mut self, menu: &CatMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let (app, id) = (cx.entity(), CategoryId(menu.id.clone()));
        // Core's question, the phone's too: its channels stay.
        let ask = guild_core::asks::delete_category_confirm(&menu.name, menu.channels);
        forms::confirm_asked(window, cx, ask, None, move |_, cx| {
            let (sid, id) = (sid.clone(), id.clone());
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.delete_category(&sid, &id).await }));
        });
    }
}
