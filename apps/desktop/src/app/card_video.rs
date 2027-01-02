//! The video of a link's card (docs/design/card-videos.md), where the
//! card's still is: the still itself until the video is here, then the
//! tile any video in the chat has (a click plays it in the viewer), or a
//! GIF, which loops in the card. Ours on its way, or that failed, says so
//! over the still (app/sending.rs).

use super::*;
use guild_core::media::Kind;

/// The box of one whose card has no still.
const NO_STILL: (u32, u32) = (1280, 720);

/// Messages, each followed by the one in its card.
pub(super) fn with_card_videos(msgs: &[MessageView]) -> impl Iterator<Item = &MessageView> {
    msgs.iter().flat_map(|m| std::iter::once(m).chain(m.card_video.as_deref().filter(|v| v.sending.is_none())))
}

impl GuildApp {
    /// `v`, in the card that has `still`. None: it has no file (any more).
    pub(super) fn render_card_video(&mut self, id: usize, v: &MessageView, still: Option<&Attachment>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = v.attachments.first().cloned()?;
        let gif = guild_core::media::kind(&a) == Kind::Gif;
        let (w, h) = self.card_picture_most();
        let max = if self.in_thread.is_some() || gif { (w, THUMB_MAX.1) } else { (w, h) };
        if let Some(s) = v.sending.clone() {
            // Its file may not even be here yet.
            let el = self.card_still(still, max, None, cx);
            return Some(self.with_sending(id, v, &s, el, cx));
        }
        if let Some(gone) = self.gone_in_card(id, &a, cx) {
            return Some(self.card_still(still, max, Some(gone), cx));
        }
        if !self.comes(&a) {
            let button = self.download_button(id, &a, cx).into_any_element();
            return Some(self.card_still(still, max, Some(button), cx));
        }
        if let Ok(false) = self.video_here(&a, cx) {
            let spinner = tw::icon("loader", px(28.)).text_color(rgba(0xffffffaa)).into_any_element();
            return Some(self.card_still(still, max, Some(spinner), cx));
        }
        let tile = if gif { self.render_gif_video(id, a.clone(), max, cx) } else { self.render_video(id, a.clone(), max, cx) };
        // One that can't be played here: the still, and the file.
        Some(tile.unwrap_or_else(|| {
            let el = self.card_still(still, max, None, cx);
            div().child(el).child(self.render_attachment(id, AttSrc::Remote(a), cx)).into_any_element()
        }))
    }

    /// The still, in the box its video will have, with something in the
    /// middle.
    fn card_still(&mut self, still: Option<&Attachment>, max: (f32, f32), over: Option<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let src = still.map(|s| AttSrc::Remote(s.clone()));
        let drawn = match src.as_ref().and_then(|s| self.attachment_image(s, cx)) {
            Some(Loaded::Image(p, dims)) => Some((p, dims)),
            _ => None,
        };
        let dims = drawn.as_ref().map(|d| d.1).or_else(|| src.as_ref().and_then(|s| s.dims_hint())).unwrap_or(NO_STILL);
        let (w, h) = media::fit(dims, max);
        div()
            .debug_selector(|| "box-still".into())
            .relative()
            .mt_1()
            .w(px(w))
            .h(px(h))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(t::chat())
            .children(drawn.map(|(p, _)| img(p).w(px(w)).h(px(h))))
            .when_some(over, |d, o| d.child(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(o)))
            .into_any_element()
    }
}
