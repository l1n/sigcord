//! Files that come by themselves and those that wait to be asked for
//! (docs/design/storage-and-downloads.md, Automatic downloads). Core
//! decides which (`Client::comes_by_itself`); here a file that waits shows
//! its size and a button in the place it'll have, as Signal's do.

use super::*;
use guild_core::media::Kind;
use guild_core::photo_quality::{self, Quality};

#[derive(Default)]
pub(super) struct Downloads {
    /// What core said of each file drawn, until something changes.
    comes: HashMap<String, bool>,
    /// Asked for here: fetched whatever the settings say.
    asked: HashSet<String>,
}

impl GuildApp {
    /// Whether `a` may be fetched to be drawn, unasked: it's here, it may
    /// come by itself, or someone has clicked on it.
    pub(super) fn comes(&mut self, a: &Attachment) -> bool {
        if self.downloads.asked.contains(&a.id) {
            return true;
        }
        if let Some(c) = self.downloads.comes.get(&a.id) {
            return *c;
        }
        let chat = self.selected_gid();
        let comes = self.client.comes_by_itself(a, chat.as_ref());
        self.downloads.comes.insert(a.id.clone(), comes);
        // Shown by its name alone: here for when it's opened.
        if comes && matches!(guild_core::media::kind(a), Kind::Voice | Kind::File) {
            let (c, a) = (self.client.clone(), a.clone());
            self.rt.spawn(async move {
                if let Err(e) = c.fetch_ahead(&a, chat.as_ref()).await {
                    tracing::debug!("not fetched ahead: {e}");
                }
            });
        }
        comes
    }

    /// Someone wants to see it.
    pub(super) fn ask_for(&mut self, src: &AttSrc) {
        if let AttSrc::Remote(a) = src {
            self.downloads.asked.insert(a.id.clone());
        }
    }

    /// `Change::Downloads`: what may come is asked again as it's drawn.
    pub(super) fn downloads_changed(&mut self, cx: &mut Context<Self>) {
        self.downloads.comes.clear();
        cx.notify();
    }

    /// Deleted from this computer: what was made of them goes too.
    pub(super) fn files_deleted(&mut self, ids: &[String], cx: &mut Context<Self>) {
        for id in ids {
            self.downloads.asked.remove(id);
            self.attachments.remove(id);
            self.voice_files.remove(id);
            self.forget_played(id);
        }
        self.downloads_changed(cx);
    }

    /// `a` in a message, if it waits to be asked for: its size and a button,
    /// where it'll be (a picture, a GIF, a video) or beside its name (a
    /// voice message). A plain file's own card has both already.
    pub(super) fn waiting_file(&mut self, id: usize, a: &Attachment, cx: &mut Context<Self>) -> Option<AnyElement> {
        let kind = guild_core::media::kind(a);
        if self.comes(a) || kind == Kind::File {
            return None;
        }
        let max = if self.in_thread.is_some() { THREAD_THUMB_MAX } else { THUMB_MAX };
        let src = AttSrc::Remote(a.clone());
        let button = div()
            .id(("att-download", id))
            .debug_selector(|| "att-download".into())
            .h(px(32.))
            .px_3()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .rounded_full()
            .bg(t::chat())
            .border_1()
            .border_color(t::border())
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .text_sm()
            .text_color(t::text_strong())
            .child(tw::icon("arrow-down", px(16.)).text_color(t::text_strong()))
            .child(SharedString::from(guild_core::auto_download::download_label(a.size)))
            .says(guild_core::auto_download::download_label(a.size))
            .on_click({
                let src = src.clone();
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ask_for(&src);
                    cx.notify();
                })
            });
        if kind == Kind::Voice {
            return Some(
                div()
                    .mt_1()
                    .w(px(max.0.min(340.)))
                    .px_3()
                    .py_2p5()
                    .rounded(px(8.))
                    .bg(t::sidebar())
                    .border_1()
                    .border_color(t::border())
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(tw::icon("mic", px(20.)).text_color(t::muted()))
                    .child(div().flex_1().min_w(px(0.)).truncate().text_color(t::text()).child(SharedString::from(src.name())))
                    .child(button)
                    .into_any_element(),
            );
        }
        // The box it has once it's in, so the chat doesn't move.
        let (w, h) = src.dims_hint().map(|d| media::fit(d, max)).unwrap_or(match kind {
            Kind::Picture => (240., 160.),
            Kind::Gif => (240., 240.),
            _ => (320., 180.),
        });
        let (w, h) = (w.max(180.), h.max(48.));
        Some(
            div()
                .id(("att-waits", id))
                .mt_1()
                .w(px(w))
                .h(px(h))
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
                .when(h > 100., |d| d.child(tw::icon(if kind == Kind::Picture { "image" } else { "film" }, px(32.)).text_color(t::faint())))
                .child(button)
                .into_any_element(),
        )
    }

    // ---------------------------------------------------- photos we send

    /// How big the photos waiting above that composer go, where one does.
    pub(super) fn quality_row(&mut self, at: paste::Stage, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picked = picked_quality(self.staged(at)).unwrap_or_else(|| self.client.photo_quality());
        let choice = guild_core::data_settings::quality_choice(&staged_files(self.staged(at)), picked)?;
        let mut row = div().px_3().pb_2().flex().items_center().gap_2().child(tw::icon("image", px(14.)).text_color(t::muted())).child(div().text_sm().text_color(t::text()).words(photo_quality::CHOICE));
        for (q, c) in Quality::ALL.into_iter().zip(choice.choices) {
            row = row.child(
                div()
                    .id(("quality", q as usize))
                    .debug_selector(move || format!("quality-{}", q.id()))
                    .px_2()
                    .py_0p5()
                    .rounded(px(6.))
                    .text_sm()
                    .cursor_pointer()
                    .map(|d| if c.on { d.bg(t::accent()).text_color(t::on_accent()) } else { d.bg(t::chip()).text_color(t::text()).hover(|s| s.bg(t::hover_strong())) })
                    .child(SharedString::from(c.label))
                    .says_tip(c.note.unwrap_or_default())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        for f in this.staged_mut(at).into_iter().flatten() {
                            f.photos = Some(q);
                        }
                        cx.notify();
                    })),
            );
        }
        Some(row.into_any_element())
    }
}

/// The choice made above the composer for these, if one was. It's on the
/// files, so it stays with them in a draft and when a send comes back.
pub(super) fn picked_quality(files: &[PendingFile]) -> Option<Quality> {
    files.iter().find_map(|f| f.photos)
}
