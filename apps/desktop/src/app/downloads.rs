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
    pub(super) comes: HashMap<String, bool>,
    /// And of those Signal has deleted (files_again.rs).
    pub(super) gone: HashMap<String, Option<guild_core::files_again::AgainView>>,
    /// Asked for here: fetched whatever the settings say.
    asked: HashSet<String>,
    /// Fetched before they were drawn ([`GuildApp::fetch_unseen`]).
    fetched: HashSet<String>,
    /// How often what may come changed.
    turn: u64,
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
        self.downloads.turn += 1;
        cx.notify();
    }

    /// What drawing a message does besides, for all that are held: those out
    /// of sight aren't drawn (rows.rs). A burst on one is over by the time
    /// it's scrolled to, and its files come now: Signal's servers keep one
    /// for some 45 days. Once each time what's held changes.
    pub(super) fn see_held(&mut self, held: &rows::Shared, scroll: &rows::Scroll, cx: &mut Context<Self>) {
        if !scroll.files_wanted(self.downloads.turn) {
            return;
        }
        for m in held {
            for r in &m.reactions {
                self.burst_started(m, r);
            }
            if m.deleted || m.view_once || self.flagged_hidden(m) {
                continue;
            }
            let in_card = m.card_video.iter().filter(|v| v.sending.is_none()).flat_map(|v| &v.attachments);
            for a in m.attachments.iter().chain(in_card) {
                if !self.comes(a) {
                    continue;
                }
                match guild_core::media::kind(a) {
                    // (On its way since `comes` was asked.)
                    Kind::Voice | Kind::File => {}
                    Kind::Picture if !a.content_type.eq_ignore_ascii_case("image/gif") => {
                        self.attachment_image(&AttSrc::Remote(a.clone()), cx);
                    }
                    _ => self.fetch_unseen(a),
                }
            }
            let contacts = m.special.iter().flat_map(|s| &s.contacts).filter_map(|c| c.avatar.as_ref());
            for a in m.previews.iter().filter_map(|p| p.image.as_ref()).chain(contacts).chain(&m.webhook_avatar) {
                self.attachment_image(&AttSrc::Remote(a.clone()), cx);
            }
        }
    }

    /// A video or GIF: its player's copy is made once it's drawn.
    fn fetch_unseen(&mut self, a: &Attachment) {
        if !self.downloads.fetched.insert(a.id.clone()) {
            return;
        }
        let (c, a, chat) = (self.client.clone(), a.clone(), self.selected_gid());
        self.rt.spawn(async move {
            if let Err(e) = c.fetch_ahead(&a, chat.as_ref()).await {
                tracing::debug!("not fetched ahead: {e}");
            }
        });
    }

    /// Deleted from this computer: what was made of them goes too.
    pub(super) fn files_deleted(&mut self, ids: &[String], cx: &mut Context<Self>) {
        for id in ids {
            self.downloads.asked.remove(id);
            self.downloads.fetched.remove(id);
            self.downloads.gone.remove(id);
            if let Some(Loaded::Image(p, _)) = self.attachments.remove(id) {
                pictures::forget(&p, cx);
            }
            self.voice_files.remove(id);
            self.forget_played(id);
        }
        self.downloads_changed(cx);
    }

    /// "Download · 2.5 MB": a click lets `a` be fetched.
    pub(super) fn download_button(&mut self, id: usize, a: &Attachment, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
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
                let src = AttSrc::Remote(a.clone());
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ask_for(&src);
                    cx.notify();
                })
            })
    }

    /// `a` in a message, if it waits to be asked for: its size and a button,
    /// where it'll be (a picture, a GIF, a video) or beside its name (a
    /// voice message). A plain file's own card has both already.
    pub(super) fn waiting_file(&mut self, id: usize, a: &Attachment, cx: &mut Context<Self>) -> Option<AnyElement> {
        let kind = guild_core::media::kind(a);
        if self.comes(a) || kind == Kind::File {
            return None;
        }
        let max = self.picture_most(kind);
        let src = AttSrc::Remote(a.clone());
        let button = self.download_button(id, a, cx);
        if kind == Kind::Voice {
            return Some(
                div()
                    .debug_selector(|| "box-waits".into())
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
        let usual = match kind {
            Kind::Picture => (240, 160),
            Kind::Gif => (240, 240),
            _ => (320, 180),
        };
        let (w, h) = media::fit(src.dims_hint().unwrap_or(usual), max);
        let (w, h) = (w.max(180.), h.max(48.));
        Some(
            div()
                .id(("att-waits", id))
                .debug_selector(|| "box-waits".into())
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
        let mut row = div().px_3().pb_2().flex().items_center().gap_2().child(tw::icon("image", px(14.)).text_color(t::muted())).child(div().text_sm().text_color(t::text()).words(photo_quality::CHOICE.text()));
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
