//! Our own Signal username (docs/design/own-profile.md, Our username): at
//! the foot of My Profile, with its link and the QR code Signal's phones
//! scan, and one tap to copy it in the status menu. What it is and every
//! word are core's (`guild_core::own_username`).

use super::*;
use crate::copied::{copy, What};
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use guild_core::own_username::OwnUsernameView;

/// The link as last drawn, so typing in the form above doesn't make its code
/// again.
struct Code {
    link: String,
    size: usize,
    modules: Vec<bool>,
}

pub struct OwnUsernameSection {
    app: Entity<GuildApp>,
    code: Option<Code>,
    /// The button that says "Copied": the username's (false) or the link's.
    copied: Option<bool>,
}

impl OwnUsernameSection {
    pub fn new(app: Entity<GuildApp>) -> Self {
        OwnUsernameSection { app, code: None, copied: None }
    }

    fn copy_button(&self, link: bool, label: &'static str, text: String, cx: &mut Context<Self>) -> AnyElement {
        let id = if link { "own-username-copy-link" } else { "own-username-copy" };
        let label = if self.copied == Some(link) { crate::copied::COPIED.text() } else { label };
        div()
            .debug_selector(move || id.into())
            .child(Button::new(id).small().label(label).on_click(cx.listener(move |f, _, _, cx| {
                copy(text.clone(), if link { What::Link } else { What::Text }, cx);
                f.copied = Some(link);
                cx.notify();
            })))
            .into_any_element()
    }

    fn code(&mut self, link: Option<&str>) -> Option<Div> {
        let link = link?;
        if self.code.as_ref().is_none_or(|c| c.link != link) {
            let (size, modules) = crate::link::qr_modules(link).ok()?;
            self.code = Some(Code { link: link.to_string(), size, modules });
        }
        self.code.as_ref().map(|c| crate::link::qr_grid(c.size, &c.modules, 3.))
    }
}

impl Render for OwnUsernameSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let v: OwnUsernameView = self.app.read(cx).client.own_username();
        let code = self.code(v.link.as_deref());
        let small = |s: &'static str| div().text_xs().text_color(t::faint()).words(s);
        div()
            .debug_selector(|| "own-username".into())
            .flex()
            .flex_col()
            .pb_4()
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(v.title.to_uppercase()))
            .children(v.none.map(|none| div().debug_selector(|| "own-username-none".into()).pt_1().text_color(t::text_strong()).child(none)))
            .children(v.name.clone().map(|name| {
                div()
                    .pt_1()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().min_w(px(0.)).text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).words(name.clone()))
                    .child(self.copy_button(false, v.copy, name, cx))
            }))
            .child(div().pt_1().child(small(v.note)))
            .children(v.link_note.map(|note| {
                div()
                    .pt_3()
                    .flex()
                    .items_start()
                    .gap_4()
                    .children(code.map(|c| div().debug_selector(|| "own-username-code".into()).flex_none().child(c)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(v.link.clone().map(|link| div().text_sm().text_color(t::text()).words(link)))
                            .children(v.link.clone().map(|link| div().flex().child(self.copy_button(true, v.copy_link, link, cx))))
                            .child(small(note)),
                    )
            }))
    }
}

impl GuildApp {
    /// The status menu's Copy Username; nothing without one.
    pub(super) fn copy_username_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.client.own_username();
        let name = v.name?;
        Some(
            div()
                .id("copy-username")
                .debug_selector(|| "status-copy-username".into())
                .mx_1()
                .px_2()
                .py_1p5()
                .rounded(px(4.))
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(tw::icon("copy", px(14.)).text_color(t::muted()))
                .child(div().flex_none().text_sm().text_color(t::text_strong()).child(v.menu))
                .child(div().flex_1().min_w(px(0.)).truncate().text_right().text_xs().text_color(t::muted()).child(SharedString::from(name.clone())))
                .says(guild_core::spoken::line([v.menu.to_string(), name.clone()]))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.faces.menu = false;
                    copy(name.clone(), What::Text, cx);
                    this.notify_done(v.copied, cx);
                }))
                .into_any_element(),
        )
    }

    /// Settings, scrolled to it (the shots do).
    #[cfg(feature = "screenshot")]
    pub fn debug_own_username(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = super::safety::open_user_settings(cx.entity(), window, cx);
        form.read(cx).scroll.set_offset(point(px(0.), px(-300.)));
    }
}
