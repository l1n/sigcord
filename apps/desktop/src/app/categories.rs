//! A category's right-click menu (people with manage_channels): Edit
//! Category (its name), Create Channel in it, Delete Category. As in
//! Discord, deleting a category keeps its channels; they join the
//! uncategorised ones at the top.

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
}

impl GuildApp {
    pub(super) fn open_cat_menu(&mut self, cat: &CategoryView, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(id) = cat.id.clone() else { return };
        self.chan_menu = None;
        self.cat_menu = Some(CatMenu { id, name: cat.name.clone(), channels: cat.channels.len(), at });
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
                .h(px(32.))
                .px_2()
                .flex()
                .items_center()
                .rounded(px(4.))
                .text_color(if danger { t::danger_text() } else { t::text() })
                .cursor_pointer()
                .hover(move |s| if danger { s.bg(t::danger()).text_color(t::on_fill()) } else { s.bg(t::accent()).text_color(t::on_accent()) })
                .child(text)
        };
        let (m1, m2, m3) = (menu.clone(), menu.clone(), menu.clone());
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
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.cat_menu = None;
                cx.notify();
            }))
            .child(div().px_2().pt_1().pb_1().text_xs().text_color(t::faint()).child(tw::line(&menu.name.to_uppercase(), px(14.))))
            .child(item("cat-menu-edit", "Edit Category", false).on_click(cx.listener(move |this, _, w, cx| {
                this.cat_menu = None;
                this.open_rename_category(&m1, w, cx);
            })))
            .child(item("cat-menu-channel", "Create Channel", false).on_click(cx.listener(move |this, _, w, cx| {
                this.cat_menu = None;
                if let Some(f) = forms::open_create_channel(cx.entity(), this, w, cx) {
                    let id = m2.id.clone();
                    f.update(cx, |f, _| f.category = Some(id));
                }
            })))
            .child(div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()))
            .child(item("cat-menu-delete", "Delete Category", true).on_click(cx.listener(move |this, _, w, cx| {
                this.cat_menu = None;
                this.confirm_delete_category(&m3, w, cx);
            })));
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(panel)).with_priority(2).into_any_element())
    }

    fn open_rename_category(&mut self, menu: &CatMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let name = forms::input(window, cx, "Category name", &menu.name);
        let (app, id) = (cx.entity(), CategoryId(menu.id.clone()));
        window.open_dialog(cx, move |d, _, _| {
            let (name2, app2, sid2, id2) = (name.clone(), app.clone(), sid.clone(), id.clone());
            d.title("Edit Category").w(px(400.)).child(forms::label("CATEGORY NAME")).child(Input::new(&name)).footer(forms::footer("Save", move |_, cx| {
                let n = forms::value(&name2, cx);
                let (sid, id) = (sid2.clone(), id2.clone());
                app2.update(cx, |a, cx| a.run(cx, move |c| async move { c.rename_category(&sid, &id, &n).await }));
            }))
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
