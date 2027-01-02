//! A message box's GIF, sticker and emoji buttons, the chat's and the open
//! thread's, and their panels. Which of them it has now is core's
//! (`guild_core::picker::choices`), the phone's panel too; what's picked
//! goes where the panel was opened from, in reply as the box says.

use super::paste::Stage;
use super::*;
use guild_core::picker::{self, Choice};
use guild_core::ClientError;

impl ComposerPicker {
    /// Whose it is.
    pub(super) fn at(self) -> Stage {
        match self {
            Self::Emoji(at) | Self::Stickers(at) | Self::Gifs(at) | Self::Plus(at) => at,
        }
    }

    fn of(choice: Choice, at: Stage) -> Self {
        match choice {
            Choice::Emoji => Self::Emoji(at),
            Choice::Gifs => Self::Gifs(at),
            Choice::Stickers => Self::Stickers(at),
        }
    }
}

/// Where a sticker or a GIF goes.
pub(super) enum Into {
    Chat(GroupId),
    Thread(ServerId, String),
}

impl GuildApp {
    /// A message may go now from that box: slowmode isn't counting down.
    pub(super) fn may_send_now(&self, at: Stage) -> bool {
        let group = match at {
            Stage::Channel => self.selected_group.as_ref(),
            Stage::Thread => self.thread.as_ref().map(|t| &t.group),
        };
        let ch = group.and_then(|g| self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.group == *g));
        ch.is_none_or(|c| self.slowmode_left(c) == 0)
    }

    /// The buttons, after the box. Those that wait for slowmode stay in
    /// their place, faint: it says how long under the box.
    pub(super) fn render_pick_tools(&mut self, at: Stage, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let now = picker::choices(false, self.may_send_now(at));
        let w = picker::WORDS;
        [(Choice::Gifs, "image-play", w.open_gifs), (Choice::Stickers, "sticker", w.open_stickers), (Choice::Emoji, "face-slightly-smiling", w.open_emoji)]
            .into_iter()
            .map(|(choice, icon, tip)| {
                let id = match (choice, at) {
                    (Choice::Gifs, Stage::Channel) => "gifs",
                    (Choice::Stickers, Stage::Channel) => "stickers",
                    (Choice::Emoji, Stage::Channel) => "emoji",
                    (Choice::Gifs, Stage::Thread) => "thread-gifs",
                    (Choice::Stickers, Stage::Thread) => "thread-stickers",
                    (Choice::Emoji, Stage::Thread) => "thread-emoji",
                };
                let picker = ComposerPicker::of(choice, at);
                let tool = div().id(id).debug_selector(move || id.into()).group(id).size(px(32.)).flex_none().flex().items_center().justify_center().rounded(px(4.));
                if !now.contains(&choice) {
                    return tool.opacity(0.4).child(tw::icon(icon, px(22.)).text_color(t::muted()));
                }
                let on = self.composer_picker == Some(picker);
                tool.cursor_pointer()
                    .says_tip(tip.text())
                    .aria_expanded(on)
                    .child(tw::icon(icon, px(22.)).text_color(if on { t::text_strong() } else { t::muted() }).group_hover(id, |s| s.text_color(t::text_strong())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_composer_picker(picker);
                        cx.notify();
                    }))
            })
            .collect()
    }

    /// The panel or menu open over that box, if one is.
    pub(super) fn render_composer_picker(&mut self, at: Stage, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.composer_picker.filter(|p| p.at() == at)?;
        // Slowmode began under it: what it has would be refused.
        let held = match picker {
            ComposerPicker::Stickers(_) => Some(Choice::Stickers),
            ComposerPicker::Gifs(_) => Some(Choice::Gifs),
            _ => None,
        };
        if held.is_some_and(|c| !picker::choices(false, self.may_send_now(at)).contains(&c)) {
            self.composer_picker = None;
            return None;
        }
        let w = picker::WORDS;
        let in_server = self.selected_server != HOME;
        let (id, ix, side) = match at {
            Stage::Channel => ("composer-picker", 99_999, px(16.)),
            Stage::Thread => ("thread-picker", 99_997, px(12.)),
        };
        // A click on it stays on it: the messages are right under. One
        // anywhere else closes it.
        let over = div().id(id).debug_selector(move || id.into()).occlude().absolute().bottom(relative(1.)).closes(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_composer_picker(cx)));
        Some(match picker {
            ComposerPicker::Emoji(_) => over.right(side).aria_label(w.open_emoji.text()).child(self.render_picker(ix, PickTarget::Composer(at), in_server, cx)),
            // (Nearly as wide as the thread's column.)
            ComposerPicker::Stickers(_) => over.right(if at == Stage::Thread { px(2.) } else { side }).aria_label(w.open_stickers.text()).child(self.render_sticker_picker(cx)),
            ComposerPicker::Gifs(_) => over.right(side).aria_label(w.open_gifs.text()).child(self.render_gif_picker(cx)),
            ComposerPicker::Plus(_) => over.left(side).child(self.render_attach_menu(at, cx)),
        }
        .into_any_element())
    }

    /// Send what was picked in the open panel to the box it's over, in
    /// reply to what that says, and close it. (/giphy's is the chat's.)
    pub(super) fn send_picked<F>(&mut self, cx: &mut Context<Self>, send: impl FnOnce(Client, Into, Option<MessageRef>) -> F)
    where
        F: std::future::Future<Output = Result<u64, ClientError>> + Send + 'static,
    {
        let at = self.composer_picker.take().map_or(Stage::Channel, ComposerPicker::at);
        let place = match (at, &self.thread) {
            (Stage::Channel, _) => self.selected_gid().map(Into::Chat),
            (Stage::Thread, t) => t.as_ref().map(|t| Into::Thread(t.server.clone(), t.id.clone())),
        };
        let Some(place) = place else { return };
        self.run_reply(at, cx, move |c, to| send(c, place, to));
        match (at, &self.thread) {
            (Stage::Thread, Some(t)) => t.scroll.scroll_to_bottom(),
            _ => self.to_newest(),
        }
        cx.notify();
    }

    /// The box of the chat, or of the open thread.
    pub(super) fn box_at(&self, at: Stage) -> Entity<MessageBox> {
        match (at, &self.thread) {
            (Stage::Thread, Some(t)) => t.composer.clone(),
            _ => self.composer.clone(),
        }
    }
}
