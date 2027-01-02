//! A window narrower than its parts, zoomed in or just small
//! (docs/design/zoom.md, A narrow window). A chat keeps the width its
//! header needs, and what doesn't fit beside it gives way: first a thread,
//! which takes the chat's place, and what a search found, over it; then the
//! member list, put away till its button (or Ctrl/⌘+U) brings it over the
//! chat; then the channels, which take turns with the chat, as on a phone: a
//! button in its header, or the server in the rail, brings them. Before any
//! of them gives way it's as narrow as it can be made by hand
//! (pane_handle.rs). What's in a message is made to fit (`in_message`).

use super::*;
use guild_core::media::Kind;
use guild_core::pane_width::{share, Pane, Picked};

const RAIL: f32 = 72.;
/// The chat's, at least, with anything beside it.
const CHAT: f32 = 440.;
/// What a chat's header needs for its buttons and the search box. The
/// usual window has it with a thread or a search open (568).
const HEADER: f32 = 560.;
/// And for a word or two of the topic beside them.
const TOPIC: f32 = 640.;
/// What a message has beside what's in it: whose it is, and its edges.
const BESIDE: f32 = 80.;
/// And a card's own (chat_style/cards.rs).
const ON_CARD: f32 = 24.;
/// A GIF's star, beside it (gifs.rs).
const STAR: f32 = 32.;

/// What stands at the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Members,
    Search,
    Thread,
}

impl Side {
    fn pane(self) -> Pane {
        match self {
            Side::Members => Pane::Members,
            Side::Search => Pane::Search,
            Side::Thread => Pane::Thread,
        }
    }
}

/// A chat, by its server and group.
type Chat = (String, Option<String>);

#[derive(Default)]
pub(super) struct Narrow {
    /// The window's under its title bar, in its own pixels, as it's drawn;
    /// none before.
    width: Option<f32>,
    height: Option<f32>,
    /// The chat the channels were brought from, in whose place they are.
    /// Another one opened, they're gone.
    channels: Option<Chat>,
    /// The chat the member list was brought over.
    members: Option<Chat>,
    /// Something is in the open chat's place.
    pub(super) covered: bool,
    /// The chat's own width.
    chat: Option<f32>,
    /// What's at the right.
    side: Option<Side>,
    /// How wide each is to be where there's room (pane_handle.rs), and the
    /// handle being dragged.
    pub(super) picked: Picked,
    pub(super) held: Option<pane_handle::Held>,
}

impl Narrow {
    /// A chat or a call was gone to: nothing is in its place, or over it.
    pub(super) fn put_away(&mut self) {
        (self.channels, self.members) = (None, None);
    }
}

/// Where things go in this draw.
pub(super) struct Fit {
    pub(super) channels: bool,
    pub(super) main: bool,
    /// The right side goes over the chat, not beside it.
    pub(super) over: bool,
}

impl GuildApp {
    /// How wide the channels and `side` are beside the chat, with `picked`;
    /// none if there isn't room for them.
    fn widths(&self, side: Option<Side>, picked: Picked) -> Option<[f32; 2]> {
        let of = |p: Pane| (p.least(), picked.of(p));
        let side = side.map_or((0., 0.), |s| of(s.pane()));
        share(self.window_width() - RAIL - CHAT, [of(Pane::Channels), side])
    }

    fn beside(&self, side: Option<Side>) -> bool {
        self.widths(side, self.nav.narrow.picked).is_some()
    }

    /// The channels', with `side` at the right, beside the chat or not.
    fn channels_width(&self, side: Option<Side>) -> f32 {
        let of = |side| self.widths(side, self.nav.narrow.picked);
        of(side).or_else(|| of(None)).map_or(0., |[channels, _]| channels)
    }

    /// Right of the rail, and of the channels where they're always there.
    fn room(&self) -> f32 {
        self.window_width() - self.left_width()
    }

    pub(super) fn left_width(&self) -> f32 {
        RAIL + self.channels_width(self.nav.narrow.side)
    }

    /// How wide `side` is drawn.
    pub(super) fn side_width(&self, side: Side) -> Pixels {
        let picked = self.nav.narrow.picked;
        let room = || self.window_width() - RAIL - self.channels_width(Some(side));
        px(match (self.widths(Some(side), picked), side) {
            (Some([_, wide]), _) => wide,
            (None, Side::Thread) => room(),
            (None, _) => picked.of(side.pane()).min(room()),
        })
    }

    /// How wide `pane` is beside the chat, and with another width picked.
    pub(super) fn pane_width(&self, pane: Pane) -> f32 {
        self.pane_width_if(pane, self.nav.narrow.picked.of(pane))
    }

    pub(super) fn pane_width_if(&self, pane: Pane, width: f32) -> f32 {
        let side = self.nav.narrow.side;
        let picked = self.nav.narrow.picked.with(pane, width);
        let [channels, at_side] = self.widths(side, picked).or_else(|| Some([self.widths(None, picked)?[0], 0.])).unwrap_or_default();
        if pane == Pane::Channels { channels } else { at_side }
    }

    pub(super) fn narrower_than(&self, width: f32) -> bool {
        self.window_width() < width
    }

    pub(super) fn window_width(&self) -> f32 {
        self.nav.narrow.width.unwrap_or(f32::MAX)
    }

    pub(super) fn window_height(&self) -> f32 {
        self.nav.narrow.height.unwrap_or(f32::MAX)
    }

    /// A popup's list: `tall`, or in a low window what's left of it by the
    /// `rest`, the popup's other parts and what's above and below it.
    pub(super) fn list_height(&self, tall: f32, rest: f32) -> Pixels {
        px((self.window_height() - rest).clamp(120., tall))
    }

    fn here(&self) -> Chat {
        (self.selected_server.clone(), self.selected_group.clone())
    }

    /// Before anything's drawn.
    pub(super) fn measure(&mut self, window: &Window, cx: &App) {
        self.nav.narrow.picked = pane_handle::picked(cx);
        let size = title_bar::room(window).size;
        (self.nav.narrow.width, self.nav.narrow.height) = (Some(size.width.into()), Some(size.height.into()));
    }

    /// What fits, with `side` at the right, or a call or the map in the
    /// chat's place (`other`).
    pub(super) fn fit(&mut self, side: Option<Side>, other: bool, window: &mut Window, cx: &mut Context<Self>) -> Fit {
        let beside = side.is_none_or(|s| self.beside(Some(s)));
        let channels = self.channels_up();
        let thread = side == Some(Side::Thread) && !beside;
        let covered = !other && (channels || thread);
        self.nav.narrow.side = side;
        self.nav.narrow.chat = Some(self.room() - side.filter(|_| beside).map_or(0., |s| self.side_width(s).into()));
        if std::mem::replace(&mut self.nav.narrow.covered, covered) && !covered {
            // Seen again: what came meanwhile is read.
            cx.defer_in(window, |this, _, cx| {
                if this.chat_in_sight() {
                    this.back_in_sight(false, cx);
                }
            });
        }
        Fit { channels: channels || self.beside(None), main: !channels && !(thread && !other), over: !channels && !beside && !thread }
    }

    /// The channels are in the chat's place.
    pub(super) fn channels_up(&self) -> bool {
        !self.beside(None) && self.nav.narrow.channels == Some(self.here())
    }

    pub(super) fn members_shown(&self) -> bool {
        if self.beside(Some(Side::Members)) {
            !self.nav.members_hidden
        } else {
            self.nav.narrow.members == Some(self.here())
        }
    }

    pub(super) fn toggle_members(&mut self, cx: &mut Context<Self>) {
        if self.beside(Some(Side::Members)) {
            self.nav.members_hidden = !self.nav.members_hidden;
        } else {
            self.nav.narrow.members = if self.members_shown() { None } else { Some(self.here()) };
        }
        cx.notify();
    }

    /// The channels, in the chat's place, or away again: only where they
    /// aren't beside it. Either way nothing is left over the chat.
    pub(super) fn show_channels(&mut self, on: bool, cx: &mut Context<Self>) {
        self.nav.narrow.put_away();
        self.nav.narrow.channels = (on && !self.beside(None)).then(|| self.here());
        if !on {
            self.notification_seen(cx);
        }
        cx.notify();
    }

    /// Its header is wanted (the search box): what's in the chat's place
    /// goes, a thread too.
    pub(super) fn uncover_chat(&mut self, cx: &mut Context<Self>) {
        self.show_channels(false, cx);
        if self.thread.is_some() && !self.beside(Some(Side::Thread)) {
            self.close_thread(cx);
        }
    }

    /// The screenshots' steps.
    #[cfg(feature = "screenshot")]
    pub fn debug_narrow(&mut self, what: &str, cx: &mut Context<Self>) {
        match what {
            "members" => self.toggle_members(cx),
            what => self.show_channels(what == "channels", cx),
        }
    }

    /// What changes how wide `side` is, where it's beside the chat.
    pub(super) fn side_handle(&self, side: Side, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.beside(Some(side)).then(|| self.pane_handle(side.pane(), window, cx))
    }

    /// The chat header's way back to them.
    pub(super) fn channels_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (!self.beside(None)).then(|| {
            div()
                .debug_selector(|| "to-channels".into())
                .flex_none()
                .child(Self::icon_btn("to-channels", "arrow-left", guild_core::app_words::TO_CHANNELS.text(), false).on_click(cx.listener(|this, _, _, cx| this.show_channels(true, cx))))
                .into_any_element()
        })
    }

    /// How wide what's in the chat's place is drawn.
    pub(super) fn width_there(&self) -> f32 {
        self.nav.narrow.chat.unwrap_or_else(|| self.room())
    }

    /// How wide a box in the message being drawn is: `wide`, or what a
    /// narrow chat or thread has for it. In pixels, not `max_w_full`: a
    /// picture's height follows its width.
    pub(super) fn in_message(&self, wide: f32) -> f32 {
        let (pane, more) = match self.in_thread {
            // (1: the line at its left.)
            Some(_) => (self.side_width(Side::Thread).into(), 1.),
            None => (self.width_there(), if self.styles.row.is_some() { ON_CARD } else { 0. }),
        };
        wide.min((pane - BESIDE - more).max(0.))
    }

    /// The most a picture or a player of `kind` takes there. One that's on
    /// its way asks here too, so the chat doesn't jump as it comes.
    pub(super) fn picture_most(&self, kind: Kind) -> (f32, f32) {
        let (w, h) = if self.in_thread.is_some() { THREAD_THUMB_MAX } else { THUMB_MAX };
        let star = if kind == Kind::Gif { STAR } else { 0. };
        (self.in_message(w + star) - star, h)
    }

    /// The same in a link's card, whose bar and edges take 32 (embed.rs).
    pub(super) fn card_picture_most(&self) -> (f32, f32) {
        let (w, h) = embed::EMBED_IMAGE_MAX;
        (self.in_message(w + 32.) - 32., h)
    }

    /// The chat's header has less than its buttons and the search box take.
    pub(super) fn tight_header(&self) -> bool {
        // The button to the channels is in it too.
        let back = if self.beside(None) { 0. } else { 40. };
        self.nav.narrow.chat.is_some_and(|w| w - back < HEADER)
    }

    pub(super) fn topic_fits(&self) -> bool {
        self.nav.narrow.chat.is_none_or(|w| w >= TOPIC)
    }

    /// How wide the header's search box is, open: what a short name and the
    /// buttons leave of 260, and in a tight header there's no name.
    pub(super) fn open_search_width(&self) -> Pixels {
        let chat = self.nav.narrow.chat.unwrap_or(f32::MAX);
        px(if self.tight_header() { (chat - 290.).clamp(130., 260.) } else { (chat - 340.).clamp(200., 260.) })
    }
}

/// A menu or card as tall as what's in it, in a window that's as low as
/// `height`: too tall for it, it scrolls. Not where there's room, as a
/// scrolling one is laid out as a plain block (a flex column would squeeze
/// its rows to fit first).
pub(super) fn within(card: Stateful<Div>, height: Pixels) -> Stateful<Div> {
    if height >= px(800.) {
        return card;
    }
    card.block().max_h(height - px(16.)).overflow_y_scroll()
}
