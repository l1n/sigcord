//! What the shots' tries read back after each real key or click (shots.rs,
//! 91 to 94; real_input.rs sends them): where we are and what's open, as a
//! person looking at the window would say it, and where on screen to click.

use super::*;

/// The window as a person sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    /// The open server's name ("Home" for Home).
    pub server: String,
    /// The open chat's name.
    pub chat: Option<String>,
    pub thread: bool,
    pub switcher: bool,
    pub inbox: bool,
    pub pins: bool,
    pub members_hidden: bool,
    /// The composer's picker: "emoji", "gifs", "stickers" or "plus".
    pub picker: Option<&'static str>,
    /// What has the keyboard: "composer", "search", "switcher", "edit",
    /// "field" or "nothing".
    pub focus: &'static str,
    pub composer: String,
    pub editing: bool,
    pub reply: bool,
    /// A dialog or sheet is up (filled in by the caller: asking needs the
    /// window mutably).
    pub dialog: bool,
    /// The unread bar is up.
    pub bar: bool,
    /// The NEW line is in the chat.
    pub new_line: bool,
    /// How far its top is under the top of the messages' view, in pixels.
    pub new_line_top: Option<f32>,
    /// The text of the message just under the NEW line.
    pub first_new: Option<String>,
    /// How far up from the newest message the list is, in pixels.
    pub from_bottom: f32,
    /// Files waiting above the composer.
    pub staged: usize,
    /// The message flashed by a jump (its text).
    pub flash: Option<String>,
    /// A jump's note ("Original message was deleted").
    pub note: Option<String>,
    /// Unread messages per channel of the open server, by name.
    pub unread: Vec<(String, u32)>,
    /// A voice message is playing out loud (not only its clock).
    pub playing_out_loud: bool,
    pub playing: bool,
}

impl GuildApp {
    pub fn debug_probe(&self, window: &Window, cx: &App) -> Probe {
        let focused = |e: &Entity<InputState>| e.read(cx).focus_handle(cx).is_focused(window);
        let typing_in = |e: &Entity<MessageBox>| e.read(cx).focus_handle(cx).is_focused(window);
        let focus = if typing_in(&self.composer) {
            "composer"
        } else if focused(&self.search_input) {
            "search"
        } else if self.nav.switcher.as_ref().is_some_and(|s| focused(&s.input)) {
            "switcher"
        } else if self.editing.as_ref().is_some_and(|e| typing_in(&e.input)) {
            "edit"
        } else if window.focused(cx).is_some() {
            "field"
        } else {
            "nothing"
        };
        let chats: Vec<ChannelView> = if self.selected_server == HOME {
            self.home.listed().into_iter().flat_map(|c| c.channels).collect()
        } else {
            self.tree.categories.iter().flat_map(|c| c.channels.clone()).collect()
        };
        let chat = self.selected_group.as_ref().and_then(|g| chats.iter().find(|c| &c.group == g)).map(|c| c.name.clone());
        let body_of = |r: &MessageRef| self.messages.iter().find(|m| m.sent_at == r.sent_at && m.author == r.author.0).map(|m| m.body.clone());
        let (off, max) = (self.scroll.offset(), self.scroll.max_offset());
        Probe {
            server: if self.selected_server == HOME { "Home".into() } else { self.server_name() },
            chat,
            thread: self.thread.is_some(),
            switcher: self.nav.switcher.is_some(),
            inbox: self.nav.inbox.is_some(),
            pins: self.pins_open,
            members_hidden: self.nav.members_hidden,
            picker: self.composer_picker.map(|p| match p {
                ComposerPicker::Emoji(_) => "emoji",
                ComposerPicker::Gifs(_) => "gifs",
                ComposerPicker::Stickers(_) => "stickers",
                ComposerPicker::Plus(_) => "plus",
            }),
            focus,
            composer: self.composer.read(cx).value().to_string(),
            editing: self.editing.is_some(),
            reply: self.reply.is_some(),
            dialog: false,
            bar: self.unread_bar_up(),
            new_line: self.new_line_at().is_some(),
            new_line_top: self.new_line_at().and_then(|ix| self.scroll.bounds_for_item(self.item_of(ix))).map(|b| f32::from(b.top() - self.scroll.bounds().top() + off.y)),
            first_new: self.new_line_at().and_then(|ix| self.messages.get(ix)).map(|m| m.body.clone()),
            from_bottom: f32::from(max.y + off.y),
            staged: self.pending_files.len(),
            flash: self.flash.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(3)).and_then(|(r, _)| body_of(r)),
            note: self.jumps.note.as_ref().map(|(t, _)| t.clone()),
            unread: chats.iter().map(|c| (c.name.clone(), c.unread)).collect(),
            playing_out_loud: self.debug_voice_out_loud(),
            playing: self.playing.is_some(),
        }
    }

    /// Where to click the quote above the newest message whose text has
    /// `body`, in the window; None if it isn't laid out on screen.
    pub fn debug_quote_point(&self, body: &str) -> Option<Point<Pixels>> {
        let ix = self.messages.iter().rposition(|m| m.body.contains(body) && m.quote.is_some())?;
        // Child bounds are laid out unscrolled; the quote is the row's
        // first line (its padding, then a line of small text).
        let b = self.scroll.bounds_for_item(self.item_of(ix))?;
        let y = b.top() + self.scroll.offset().y + px(12.);
        let view = self.scroll.bounds();
        (y > view.top() && y < view.bottom()).then(|| point(b.left() + px(120.), y))
    }

    /// The unread bar's text (a click there goes back to the NEW line), and
    /// its Mark As Read at the right: the bar sits just above the list.
    pub fn debug_unread_bar_points(&self) -> (Point<Pixels>, Point<Pixels>) {
        let v = self.scroll.bounds();
        (point(v.left() + px(80.), v.top() - px(14.)), point(v.right() - px(60.), v.top() - px(14.)))
    }

    /// Jump to Present's bar, floating over the bottom of the list.
    pub fn debug_present_bar_point(&self) -> Point<Pixels> {
        let v = self.scroll.bounds();
        point(v.left() + px(80.), v.bottom() - px(23.))
    }

    /// Somewhere in the middle of the messages, on nothing in particular.
    pub fn debug_messages_middle(&self) -> Point<Pixels> {
        let v = self.scroll.bounds();
        point(v.left() + v.size.width * 0.7, v.top() + v.size.height * 0.5)
    }

    /// Where to click the newest voice message's Play.
    pub fn debug_voice_play_point(&self) -> Option<Point<Pixels>> {
        let ix = self.messages.iter().rposition(|m| m.attachments.iter().any(|a| guild_core::media::kind(a) == guild_core::media::Kind::Voice))?;
        let b = self.scroll.bounds_for_item(self.item_of(ix))?;
        // Under the author's line (the row's padding, then a line of text),
        // the player (its margin, then 56 high): its round button comes
        // first, after the avatar's column and the player's padding.
        Some(point(b.left() + px(56. + 8. + 12. + 18.), b.top() + self.scroll.offset().y + px(2. + 24. + 4. + 28.)))
    }

    /// The composer takes the keyboard (as a click in it).
    pub fn debug_focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |s, cx| s.focus(window, cx));
    }

    /// The composer emptied (after a try pasted into it).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn debug_clear_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |s, cx| s.set_value("", window, cx));
    }

    /// Sounds out loud, or not (the shots keep quiet unless asked).
    pub fn debug_sounds(&mut self, on: bool) {
        self.call.sounds = on;
    }

    /// Create a reply to our newest message here (as its hover's Reply).
    pub fn debug_reply_to_last_own(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.messages.iter().rev().find(|m| m.is_me).cloned() else { return };
        if let Some(r) = self.message_ref(&m) {
            self.reply = Some(Reply { target: r, author_name: m.author_name.clone(), text: m.body.clone() });
            cx.notify();
        }
    }
}
