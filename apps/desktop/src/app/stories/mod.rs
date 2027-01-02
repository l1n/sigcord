//! Stories (see DESIGN.md, Stories): the rail's button, the list, the
//! viewer and the composer, drawn over the whole window as the image viewer
//! is. Signal Desktop's screens: My Stories on top, then a row for each
//! person or group (not yet viewed first, newest first), and a "Hidden
//! stories" section closed at first; the viewer's progress bars, a click on
//! its left fifth going back and elsewhere on, holding or Space pausing,
//! ← → and Esc; a reply bar with the quick reactions when replies are
//! allowed; Views and Delete on our own. The phones' twin is
//! mobile/app/lib/stories/.

use super::*;
use crate::player;
use gpui_kit::component::button::*;
use gpui_kit::component::input::Textarea as TextBox;
use gpui_kit::component::{Disableable as _, Sizable as _};
use guild_core::button_words as buttons;
use guild_core::chat_pages::stories::{self as words, WORDS as W};
use guild_core::chat_pages::with_key;
use guild_core::stories::{StoriesView, StoryRef, StoryView};

mod card;
mod composer;
mod list;
pub(super) mod logic;
mod viewer;

/// What's on screen.
pub(super) enum Page {
    List,
    Viewer(viewer::Viewing),
    Compose(Box<composer::Compose>),
}

/// A question before something that can't be undone; its words are
/// core's (`guild_core::asks`, Signal's, the phone's too).
#[derive(Clone)]
pub(super) enum Confirm {
    Delete(u64),
    TurnOff,
    Hide(GroupId, String),
}

pub(super) struct Screen {
    pub(super) view: StoriesView,
    pub(super) page: Page,
    pub(super) focus: FocusHandle,
    pub(super) reply: Entity<MessageBox>,
    /// The reply field has the keyboard: the story waits.
    pub(super) typing: bool,
    pub(super) text: Entity<gpui_kit::component::input::TextareaState>,
    pub(super) caption: Entity<gpui_kit::component::input::TextareaState>,
    pub(super) confirm: Option<Confirm>,
    /// The row whose menu is open.
    pub(super) menu: Option<GroupId>,
    pub(super) hidden_open: bool,
    /// "Reply sent", "Couldn't send": a moment at the foot.
    pub(super) note: Option<(String, Instant)>,
    _subs: Vec<Subscription>,
}

/// The stories' state on the app (one field on GuildApp).
#[derive(Default)]
pub(super) struct StoriesUi {
    pub(super) open: Option<Screen>,
    /// The rail's: stories on, and rows not yet viewed; read again after a
    /// change.
    ring: Option<(bool, u32)>,
    pub(super) ticking: bool,
}

/// The keys the stories take while they're open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SKey {
    Close,
    Prev,
    Next,
    Pause,
}

pub(super) fn key(k: &Keystroke, in_field: bool) -> Option<SKey> {
    let m = &k.modifiers;
    if m.control || m.alt || m.platform || m.function {
        return None;
    }
    match k.key.as_str() {
        "escape" => Some(SKey::Close),
        "left" if !in_field => Some(SKey::Prev),
        "right" if !in_field => Some(SKey::Next),
        "space" if !in_field => Some(SKey::Pause),
        _ => None,
    }
}

impl GuildApp {
    /// The rail's Stories button: a ring while there's a story not yet
    /// viewed; none at all with stories off.
    pub(super) fn render_stories_button(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (on, unviewed) = *self.stories.ring.get_or_insert_with(|| {
            let v = self.client.stories();
            (v.on, v.unviewed)
        });
        if !on {
            return None;
        }
        Some(
            div()
                .id("stories")
                .size(px(48.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(24.))
                .bg(t::chat())
                .border_2()
                .border_color(if unviewed > 0 { t::accent() } else { t::chat() })
                .cursor_pointer()
                .hover(|st| st.rounded(px(16.)).bg(t::green()))
                .child(tw::icon("circle-dashed", px(22.)).text_color(t::green()))
                .says_tip(words::button(unviewed as usize))
                .on_click(cx.listener(|this, _, window, cx| this.open_stories(None, window, cx)))
                .into_any_element(),
        )
    }

    /// Open the stories: the list, or a story (a reply's link to it).
    pub(super) fn open_stories(&mut self, at: Option<StoryRef>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_viewer(cx);
        let view = self.client.stories();
        if !view.on {
            return;
        }
        if self.stories.open.is_none() {
            let reply = message_box::new(W.reply.text(), window, cx);
            // The composer's words are core's (story_compose), the phone's too.
            let compose = guild_core::story_compose::words();
            let text = cx.new(|cx| gpui_kit::component::input::TextareaState::new(window, cx).placeholder(compose.text_hint.clone()).auto_grow(2, 6));
            let caption = cx.new(|cx| gpui_kit::component::input::TextareaState::new(window, cx).placeholder(compose.caption_hint.clone()).auto_grow(1, 4));
            let subs = vec![
                cx.subscribe_in(&reply, window, |this, input, ev: &InputEvent, w, cx| {
                    if let Some(s) = this.stories.open.as_mut() {
                        match ev {
                            InputEvent::Focus => s.typing = true,
                            InputEvent::Blur => s.typing = false,
                            _ => {}
                        }
                    }
                    if message_box::sends(input, ev, cx) {
                        this.send_story_reply(w, cx);
                    }
                    cx.notify();
                }),
                cx.subscribe_in(&text, window, |_, _, _: &InputEvent, _, cx| cx.notify()),
            ];
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            self.stories.open = Some(Screen { view, page: Page::List, focus, reply, typing: false, text, caption, confirm: None, menu: None, hidden_open: false, note: None, _subs: subs });
        } else if let Some(s) = self.stories.open.as_mut() {
            s.view = view;
        }
        if let Some(r) = at {
            self.view_story_at(&r, cx);
        }
        cx.notify();
    }

    pub(super) fn close_stories(&mut self, cx: &mut Context<Self>) {
        self.stop_viewer_video(cx);
        self.stories.open = None;
        cx.notify();
    }

    /// Stories came, went or were viewed: the rail and the open screens.
    pub(super) fn stories_changed(&mut self, cx: &mut Context<Self>) {
        self.stories.ring = None;
        let Some(s) = self.stories.open.as_mut() else { return };
        s.view = self.client.stories();
        if !s.view.on {
            self.close_stories(cx);
            return;
        }
        let gone = match &mut s.page {
            Page::Viewer(v) => v.refresh(&s.view) == logic::Step::Close,
            _ => false,
        };
        if gone {
            self.to_story_list(cx);
        }
        cx.notify();
    }

    pub(super) fn to_story_list(&mut self, cx: &mut Context<Self>) {
        self.stop_viewer_video(cx);
        if let Some(s) = self.stories.open.as_mut() {
            s.page = Page::List;
            s.confirm = None;
        }
        cx.notify();
    }

    pub(super) fn stories_key(&mut self, k: SKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.stories.open.as_mut() else { return };
        if k == SKey::Close {
            if s.confirm.take().is_some() || s.menu.take().is_some() {
                cx.notify();
                return;
            }
            if s.typing {
                window.focus(&s.focus, cx);
                s.typing = false;
                cx.notify();
                return;
            }
            match s.page {
                Page::List => self.close_stories(cx),
                _ => self.to_story_list(cx),
            }
            return;
        }
        if matches!(s.page, Page::Viewer(_)) {
            match k {
                SKey::Prev => self.story_step(false, cx),
                SKey::Next => self.story_step(true, cx),
                SKey::Pause => self.story_pause_toggle(cx),
                SKey::Close => {}
            }
        }
    }

    /// Turn stories on or off (Settings; the list's menu). Off deletes our
    /// own for everyone, as Signal's apps do.
    pub(super) fn set_stories(&mut self, on: bool, cx: &mut Context<Self>) {
        self.client.set_stories_on(on);
        if !on {
            self.close_stories(cx);
        }
        self.stories.ring = None;
        cx.notify();
    }

    pub(super) fn story_note(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(s) = self.stories.open.as_mut() {
            s.note = Some((text.into(), Instant::now()));
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(2600)).await;
            let _ = this.update(cx, |a, cx| {
                if let Some(s) = a.stories.open.as_mut() {
                    if s.note.as_ref().is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(2500)) {
                        s.note = None;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// The stories over the window, if open.
    pub(super) fn render_stories(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.stories.open.as_ref()?;
        let focus = s.focus.clone();
        let body = match s.page {
            Page::List => self.render_story_list(cx),
            Page::Viewer(_) => self.render_story_viewer(window, cx),
            Page::Compose(_) => self.render_story_composer(window, cx),
        };
        let s = self.stories.open.as_ref()?;
        let note = s.note.as_ref().map(|(n, _)| {
            div()
                .absolute()
                .bottom(px(24.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(div().px_4().py_2().rounded(px(8.)).bg(rgba(0x202225ee)).text_color(rgb(0xffffff)).text_sm().words(n.clone()))
        });
        let confirm = s.confirm.clone().map(|c| self.render_story_confirm(c, cx));
        let overlay = div()
            .id("stories-screen")
            .track_focus(&focus)
            .over()
            .aria_label(W.title.text())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .occlude()
            .bg(t::chat())
            .text_color(t::text())
            .child(body)
            .children(note)
            .children(confirm);
        Some(deferred(overlay).with_priority(9).into_any_element())
    }

    fn render_story_confirm(&mut self, c: Confirm, cx: &mut Context<Self>) -> AnyElement {
        let ask = match &c {
            Confirm::Delete(_) => guild_core::asks::delete_story_confirm(),
            Confirm::TurnOff => guild_core::asks::stories_off_confirm(),
            Confirm::Hide(_, name) => guild_core::asks::hide_story_confirm(name),
        };
        let (title, body, ok) = (ask.title, ask.body, ask.action);
        let look = if ask.danger { ButtonVariant::Danger } else { ButtonVariant::Primary };
        let c2 = c.clone();
        div()
            .id("story-confirm")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(rgba(0x000000aa))
            .flex()
            .items_center()
            .justify_center()
            // Spoken: Cancel, in it.
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(s) = this.stories.open.as_mut() {
                    s.confirm = None;
                }
                cx.notify();
            }))
            .child(
                div()
                    .id("story-confirm-box")
                    .w(px(420.))
                    .p_4()
                    .rounded(px(8.))
                    .bg(t::panel())
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_3()
                    // Spoken: what's in it.
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(title)))
                    .child(div().text_sm().text_color(t::text()).child(SharedString::from(body)))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(Button::new("story-confirm-cancel").ghost().label(buttons::CANCEL.text()).on_click(cx.listener(|this, _, _, cx| {
                                if let Some(s) = this.stories.open.as_mut() {
                                    s.confirm = None;
                                }
                                cx.notify();
                            })))
                            .child(Button::new("story-confirm-ok").with_variant(look).label(ok).on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(s) = this.stories.open.as_mut() {
                                    s.confirm = None;
                                }
                                this.story_confirmed(c2.clone(), cx);
                            }))),
                    ),
            )
            .into_any_element()
    }

    fn story_confirmed(&mut self, c: Confirm, cx: &mut Context<Self>) {
        match c {
            Confirm::Delete(sent_at) => {
                let client = self.client.clone();
                let h = self.rt.spawn(async move { client.delete_story(sent_at).await });
                cx.spawn(async move |this, cx| {
                    let note = went(h.await).map_or_else(|why| words::not_deleted(&why), |()| W.deleted.to_string());
                    let _ = this.update(cx, |a, cx| a.story_note(note, cx));
                })
                .detach();
            }
            Confirm::TurnOff => self.set_stories(false, cx),
            Confirm::Hide(chat, _) => {
                self.client.hide_stories(&chat, true);
                if let Some(s) = self.stories.open.as_mut() {
                    s.menu = None;
                }
            }
        }
        cx.notify();
    }

    /// Screenshots and tests: the list, a row's stories, ours, or the
    /// composer (with words typed), the story waiting; or a question
    /// ("ask:off", "ask:delete" on ours, "ask:hide:Name").
    pub fn debug_stories(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_stories(None, window, cx);
        let Some(s) = self.stories.open.as_ref() else { return };
        match what.split_once(':') {
            Some(("row", name)) => {
                if let Some(i) = s.view.rows.iter().position(|r| r.name.starts_with(name)) {
                    self.open_story_row(viewer::From::Rows, i, cx);
                }
            }
            Some(("compose", words)) => {
                self.open_story_composer(window, cx);
                if let Some(s) = self.stories.open.as_ref() {
                    let (text, words) = (s.text.clone(), words.to_string());
                    text.update(cx, |t, cx| t.set_value(words, window, cx));
                }
            }
            Some(("ask", which)) => {
                let ask = match which.split_once(':') {
                    Some(("hide", name)) => s.view.rows.iter().find(|r| r.name.starts_with(name)).map(|r| Confirm::Hide(r.chat, r.name.clone())),
                    _ if which == "delete" => {
                        let mine = s.view.mine.first().map(|m| m.sent_at);
                        self.open_story_row(viewer::From::Mine, 0, cx);
                        mine.map(Confirm::Delete)
                    }
                    _ => Some(Confirm::TurnOff),
                };
                if let Some(s) = self.stories.open.as_mut() {
                    // Turn off and Hide ask over the list, where they're offered.
                    if which != "delete" {
                        s.page = Page::List;
                    }
                    s.confirm = ask;
                }
            }
            _ if what == "next" => self.story_step(true, cx),
            _ if what == "mine" => self.open_story_row(viewer::From::Mine, 0, cx),
            _ if what == "views" => {
                self.open_story_row(viewer::From::Mine, 0, cx);
                self.toggle_story_views(cx);
            }
            _ => {}
        }
        if let Some(Page::Viewer(v)) = self.stories.open.as_mut().map(|s| &mut s.page) {
            v.hold(true);
        }
        cx.notify();
    }

    pub fn debug_close_stories(&mut self, cx: &mut Context<Self>) {
        self.close_stories(cx);
    }
}

/// Settings' Stories section: on or off, as Signal's own setting (turning
/// them off asks first, and deletes ours).
pub(super) fn settings_section(app: Entity<GuildApp>, cx: &App) -> AnyElement {
    let on = app.read(cx).client.stories().on;
    div()
        .flex()
        .flex_col()
        .gap_1()
        .pb_4()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(W.heading.text()))
        .child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().text_color(t::text_strong()).words(W.switch.text()))
                        .child(div().text_sm().text_color(t::muted()).words(W.switch_about.text())),
                )
                .child(div().flex_none().child(gpui_kit::component::switch::Switch::new("stories-on").accessibility_label(W.switch.text()).checked(on).on_click(move |on: &bool, window, cx| {
                    if *on {
                        app.update(cx, |a, cx| a.set_stories(true, cx));
                    } else {
                        let a = app.clone();
                        forms::confirm_asked(window, cx, guild_core::asks::stories_off_confirm(), None, move |_, cx| a.update(cx, |a, cx| a.set_stories(false, cx)));
                    }
                }))),
        )
        .into_any_element()
}

/// What came of something asked of core, or why it didn't, in words.
fn went<T, E>(got: Result<Result<T, guild_core::ClientError>, E>) -> Result<T, String>
where
    E: std::fmt::Display,
{
    got.map_err(|e| e.to_string())?.map_err(|e| e.user_text(guild_core::ids::now_ms()))
}

/// The text a story is drawn with: Signal's styles, in the Mac's fonts
/// nearest them (Signal ships Inter, EB Garamond, Parisienne and Barlow
/// Condensed; we ship none).
pub(super) fn family(f: &str) -> &'static str {
    // Not translated: fonts' names.
    match f {
        "serif" => "Georgia",
        "script" => "Snell Roundhand",
        "condensed" => "Avenir Next Condensed",
        _ => "Helvetica Neue",
    }
}

pub(super) fn story_ref(v: &StoryView) -> StoryRef {
    StoryRef { author: v.author.clone(), sent_at: v.sent_at }
}

