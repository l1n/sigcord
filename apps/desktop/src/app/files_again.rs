//! A file that Signal has deleted (docs/design/files-again.md): what its box
//! says and the button that asks for it, where the file would be, until it
//! comes. Every word, and how it stands, is core's (`Client::file_again`),
//! the phone's too.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use guild_core::files_again::AgainView;
use guild_core::media::Kind;

/// Under this a box has no room for its words above the button.
const TALL: f32 = 112.;

impl GuildApp {
    /// How a file that Signal has deleted stands; None for any other. Core
    /// looks into its store for it, so once each, and at `Change::File`.
    pub(super) fn file_again(&mut self, id: &str) -> Option<AgainView> {
        if let Some(had) = self.downloads.gone.get(id) {
            return had.clone();
        }
        let v = self.client.file_again(id);
        self.downloads.gone.insert(id.to_string(), v.clone());
        v
    }

    /// `Change::File`: it's found gone, asked for, or here at last. What
    /// failed to draw is drawn anew.
    pub(super) fn file_changed(&mut self, id: &str, cx: &mut Context<Self>) {
        self.downloads.gone.remove(id);
        self.downloads.comes.remove(id);
        if matches!(self.attachments.get(id), Some(Loaded::Failed { .. })) {
            self.attachments.remove(id);
        }
        if self.file_again(id).is_none() {
            self.voice_files.remove(id);
            self.forget_played(id);
        }
        cx.notify();
    }

    /// The button that asks, if there's anything to press now.
    fn ask_button(&self, name: &'static str, id: usize, a: &Attachment, v: &AgainView, cx: &mut Context<Self>) -> Option<Button> {
        let (label, file) = (SharedString::from(v.button.clone()?), a.id.clone());
        Some(Button::new((name, id)).debug_selector(move || name.into()).small().label(label).on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.client.ask_for_file(&file);
            cx.notify();
        })))
    }

    /// `a` in a message, if it's one: its words and button in the box the
    /// picture will have, so nothing moves when it comes, or beside its
    /// name, for a voice message or a plain file.
    pub(super) fn gone_file(&mut self, id: usize, a: &Attachment, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.file_again(&a.id)?;
        let kind = guild_core::media::kind(a);
        let max = if self.in_thread.is_some() { THREAD_THUMB_MAX } else { THUMB_MAX };
        let src = AttSrc::Remote(a.clone());
        let button = self.ask_button("att-ask", id, a, &v, cx).map(|b| div().flex_none().child(b));
        let said = SharedString::from(v.text.clone());
        let icon = match kind {
            Kind::Voice => "mic",
            Kind::File => "file-text",
            Kind::Picture if v.asking => "image",
            Kind::Picture => "image-off",
            _ => "film",
        };
        let row = |w: f32| {
            div()
                .id(("att-gone", id))
                .debug_selector(|| "att-gone".into())
                .mt_1()
                .w(px(w))
                // Its button is whole in a narrow chat too.
                .max_w_full()
                .px_3()
                .py_2p5()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .flex()
                .items_center()
                .gap_3()
                .child(tw::icon(icon, px(if kind == Kind::File { 32. } else { 20. })).text_color(t::muted()))
        };
        if matches!(kind, Kind::Voice | Kind::File) {
            let w = if max == THREAD_THUMB_MAX { max.0 } else { 420. };
            let name = div().truncate().text_color(t::text()).child(SharedString::from(src.name()));
            let what = div().flex_1().min_w(px(0.)).flex().flex_col().child(name).child(div().text_xs().text_color(t::muted()).child(said));
            return Some(row(w).child(what).children(button).into_any_element());
        }
        let (w, h) = src.dims_hint().map(|d| media::fit(d, max)).unwrap_or(match kind {
            Kind::Picture => (240., 160.),
            Kind::Gif => (240., 240.),
            _ => (320., 180.),
        });
        if h < TALL {
            // A wide one: on two lines if they fit, all of it where the mouse is.
            let line = div().flex_1().min_w(px(0.)).text_xs().text_color(t::muted()).map(|d| if h < 64. { d.truncate() } else { d.line_clamp(2) }).child(said.clone());
            return Some(row(w.max(240.)).h(px(h.max(44.))).tooltip_text(said).child(line).children(button).into_any_element());
        }
        Some(
            div()
                .id(("att-gone", id))
                .debug_selector(|| "att-gone".into())
                .mt_1()
                .w(px(w.max(180.)))
                .h(px(h))
                .px_3()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .tooltip_text(src.name())
                .when(h > 150., |d| d.child(tw::icon(icon, px(32.)).text_color(t::faint())))
                .child(div().text_sm().text_center().text_color(t::muted()).child(said))
                .children(button)
                .into_any_element(),
        )
    }

    /// The same in the viewer, over its dark background.
    pub(super) fn gone_in_viewer(&mut self, src: &AttSrc, cx: &mut Context<Self>) -> Option<Div> {
        let AttSrc::Remote(a) = src else { return None };
        let v = self.file_again(&a.id)?;
        let button = self.ask_button("viewer-ask", 0, a, &v, cx);
        let icon = if v.asking { "image" } else { "image-off" };
        Some(
            div()
                .debug_selector(|| "viewer-gone".into())
                .max_w(px(420.))
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .child(tw::icon(icon, px(40.)).text_color(rgba(0xffffffaa)))
                .child(div().text_center().child(SharedString::from(v.text)))
                .children(button),
        )
    }

    /// A card's video (app/card_video.rs): over the card's still, which
    /// stays, darkened.
    pub(super) fn gone_in_card(&mut self, id: usize, a: &Attachment, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.file_again(&a.id)?;
        let button = self.ask_button("card-ask", id, a, &v, cx);
        Some(
            div()
                .debug_selector(|| "card-gone".into())
                .size_full()
                .px_3()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .bg(rgba(0x000000b0))
                .text_sm()
                .text_color(rgba(0xffffffff))
                .child(div().text_center().child(SharedString::from(v.text)))
                .children(button)
                .into_any_element(),
        )
    }

    #[cfg(feature = "screenshot")]
    pub fn debug_view_file(&mut self, a: &Attachment, window: &mut Window, cx: &mut Context<Self>) {
        self.view_attachment(AttSrc::Remote(a.clone()), window, cx);
    }

    /// Settings, at Data and storage.
    #[cfg(feature = "screenshot")]
    pub fn debug_data_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = super::safety::open_user_settings(cx.entity(), window, cx);
        form.read(cx).scroll.scroll_to_item(super::safety::DATA);
    }
}
