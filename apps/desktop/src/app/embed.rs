//! Link previews as Discord shows embeds: a card with an accent bar on the
//! left, the site, the title as a link, the description and the picture
//! (fetched like an attachment). Clicking opens the page in the browser.

use super::*;
use guild_core::LinkPreview;
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use guild_core::chat_pages::bots::{self, WORDS as W};

pub(super) const EMBED_IMAGE_MAX: (f32, f32) = (400., 225.);

impl GuildApp {
    /// `video`: the one that goes in it (app/card_video.rs).
    pub(super) fn render_preview(&mut self, id: usize, p: &LinkPreview, video: Option<&MessageView>, cx: &mut Context<Self>) -> AnyElement {
        // The card's words are core's, as the phone's are.
        let (host, title) = (p.host(), p.display_title());
        // (Its ids are apart from the message's own files'.)
        let video = video.and_then(|v| self.render_card_video(id + 50, v, p.image.as_ref(), cx));
        let most = self.card_picture_most();
        let image: Option<AnyElement> = p.image.clone().filter(|_| video.is_none()).map(|a| {
            let att = a.clone();
            let src = AttSrc::Remote(a);
            let url = p.url.clone();
            match self.attachment_image(&src, cx) {
                Some(Loaded::Image(image, dims)) => {
                    let (w, h) = media::fit(dims, most);
                    div()
                        .id(("embed-img", id))
                        .debug_selector(|| "box-link-picture".into())
                        .mt_2()
                        .w(px(w))
                        .h(px(h))
                        .rounded(px(4.))
                        .overflow_hidden()
                        .cursor_pointer()
                        .child(img(image).w(px(w)).h(px(h)))
                        // The picture opens in the viewer, with Open link
                        // there, as Discord's embeds do (viewer.rs).
                        .says(guild_core::spoken::words().show_picture.text())
                        .on_click(cx.listener(move |this, _, window, cx| this.view_preview(att.clone(), url.clone(), window, cx)))
                        .into_any_element()
                }
                // Not drawable: the card is enough.
                Some(_) => div().into_any_element(),
                None => {
                    let (w, h) = media::fit(src.dims_hint().unwrap_or((400, 225)), most);
                    div().debug_selector(|| "box-link-picture".into()).mt_2().w(px(w)).h(px(h)).rounded(px(4.)).bg(t::chat()).into_any_element()
                }
            }
        });
        let url = p.url.clone();
        let tip = p.url.clone();
        div()
            .debug_selector(|| "box-link".into())
            .mt_1()
            .max_w(px(self.in_message(432.)))
            .flex()
            .rounded(px(4.))
            .overflow_hidden()
            .bg(t::sidebar())
            .child(div().w(px(4.)).flex_none().bg(t::accent()))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .pl_3()
                    .pr_4()
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(host != title, |d| d.child(div().text_xs().text_color(t::muted()).child(tw::line(&host, px(14.)))))
                    .child(
                        div()
                            .id(("embed-title", id))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t::link())
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .tooltip_text(tip)
                            .child(SharedString::from(title.clone()))
                            .says_row(Role::Link, title)
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url))),
                    )
                    .when(!p.description.trim().is_empty(), |d| {
                        d.child(div().text_sm().text_color(t::text()).line_clamp(4).text_ellipsis().child(SharedString::from(p.description.trim().to_string())))
                    })
                    .children(video)
                    .children(image),
            )
            .into_any_element()
    }
}

impl GuildApp {
    /// A link code you sent to Note to Self from the phone (docs/design/
    /// linking.md, A computer shows the code), drawn to scan with your
    /// phone's Signal there. See guild_core::link_code.
    pub(super) fn render_link_code(&self, url: &str) -> Option<AnyElement> {
        let (size, modules) = crate::link::qr_modules(url).ok()?;
        Some(
            div()
                .debug_selector(|| "box-link-code".into())
                .mt_1()
                .w(px(432.))
                .max_w_full()
                .flex()
                .items_center()
                .gap_4()
                .p_3()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .child(crate::link::qr_grid(size, &modules, 4.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(W.link_code.text()))
                        .child(div().text_sm().text_color(t::muted()).child(
                            W.link_code_note.text(),
                        )),
                )
                .into_any_element(),
        )
    }

    /// An activity's start line as a card: what it is, whose, where Join
    /// goes, and Join (its session, in the browser).
    pub(super) fn render_activity_card(&mut self, id: usize, a: &guild_core::activity::Started, cx: &mut Context<Self>) -> AnyElement {
        let url = a.url.clone();
        div()
            .debug_selector(|| "box-activity".into())
            .mt_1()
            .w(px(432.))
            .max_w_full()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .child(div().size(px(40.)).flex_none().rounded(px(8.)).bg(t::accent()).flex().items_center().justify_center().child(tw::icon("rocket", px(22.)).text_color(t::on_accent())))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(tw::line(&a.name, px(16.))))
                    .child(div().text_xs().text_color(t::muted()).child(tw::line(&bots::activity(&a.app, &a.host), px(14.)))),
            )
            .child(Button::new(("activity-join", id)).small().primary().label(W.join.text()).tooltip(a.url.clone()).on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url))))
            .into_any_element()
    }
}
