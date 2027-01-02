//! The stories list, Signal Desktop's: My Stories (add one, or view ours),
//! then a row per person or group with a ring while it has a story not yet
//! viewed, and the hidden ones folded away under "Hidden stories". A row's
//! menu hides or unhides that person's or group's stories.

use super::*;
use guild_core::stories::{StoryBody, StoryRow, StoryView};

impl GuildApp {
    pub(super) fn render_story_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(s) = self.stories.open.as_ref() else { return div().into_any_element() };
        let (mine, rows, hidden, hidden_open, menu) = (s.view.mine.clone(), s.view.rows.clone(), s.view.hidden.clone(), s.hidden_open, s.menu.clone());
        let me = self.client.me();
        let my_face = self.face(&me.0, "You", 40., cx);
        let my_sub = match mine.last() {
            None => "Add a story".to_string(),
            Some(last) if mine.len() == 1 => last.time.clone(),
            Some(last) => format!("{} stories · {}", mine.len(), last.time),
        };
        let has_mine = !mine.is_empty();
        let my_thumb = mine.last().map(|m| self.story_thumb(m, cx));
        let my_row = div()
            .id("story-mine")
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover()))
            .child(
                div().relative().child(ring(my_face, false)).child(
                    div()
                        .absolute()
                        .bottom(px(-2.))
                        .right(px(-2.))
                        .size(px(18.))
                        .rounded_full()
                        .bg(t::accent())
                        .border_2()
                        .border_color(t::sidebar())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(tw::icon("plus", px(12.)).text_color(t::on_accent())),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child("My Stories"))
                    .child(div().text_xs().text_color(t::muted()).child(SharedString::from(my_sub))),
            )
            .children(my_thumb)
            .says("My Stories")
            .on_click(cx.listener(move |this, _, window, cx| {
                if has_mine {
                    this.open_story_row(viewer::From::Mine, 0, cx);
                } else {
                    this.open_story_composer(window, cx);
                }
            }));

        let mut list = div().id("story-rows").flex_1().min_h(px(0.)).overflow_y_scroll().flex().flex_col().gap_0p5().px_2().child(my_row);
        if rows.is_empty() && hidden.is_empty() {
            list = list.child(div().px_3().py_4().text_sm().text_color(t::muted()).words("No stories from your contacts yet. Stories disappear after 24 hours."));
        }
        for (i, row) in rows.iter().enumerate() {
            let open = menu.as_ref() == Some(&row.chat);
            let el = self.story_row(row, i, viewer::From::Rows, open, cx);
            list = list.child(el);
        }
        if !hidden.is_empty() {
            list = list.child(
                div()
                    .id("stories-hidden")
                    .mt_3()
                    .px_3()
                    .py_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t::muted())
                    .cursor_pointer()
                    .child(tw::icon(if hidden_open { "chevron-down" } else { "chevron-right" }, px(14.)).text_color(t::muted()))
                    .child(SharedString::from(format!("HIDDEN STORIES — {}", hidden.len())))
                    .says(format!("Hidden stories, {}", hidden.len())).aria_expanded(hidden_open)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(s) = this.stories.open.as_mut() {
                            s.hidden_open = !s.hidden_open;
                        }
                        cx.notify();
                    })),
            );
            if hidden_open {
                for (i, row) in hidden.iter().enumerate() {
                    let open = menu.as_ref() == Some(&row.chat);
                    let el = self.story_row(row, i, viewer::From::Hidden, open, cx);
                    list = list.child(el);
                }
            }
        }

        let header = div()
            .h(px(56.))
            .px_4()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(t::border())
            .child(div().flex_1().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words("Stories"))
            .child(
                Self::icon_btn("story-add", "plus", "Add a story", false).on_click(cx.listener(|this, _, window, cx| this.open_story_composer(window, cx))),
            );
        let foot = div().p_3().border_t_1().border_color(t::border()).child(Button::new("stories-turn-off").ghost().small().label("Turn Off Stories").on_click(cx.listener(|this, _, _, cx| {
            if let Some(s) = this.stories.open.as_mut() {
                s.confirm = Some(Confirm::TurnOff);
            }
            cx.notify();
        })));
        let left = div().w(px(380.)).h_full().flex().flex_col().bg(t::sidebar()).border_r_1().border_color(t::border()).child(header).child(list).child(foot);
        let right = div()
            .flex_1()
            .h_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .text_color(t::muted())
            .child(tw::icon("circle-dashed", px(48.)).text_color(t::faint()))
            .words("Click a story to view it")
            .child(
                div()
                    .id("stories-close")
                    .absolute()
                    .top(px(16.))
                    .right(px(16.))
                    .size(px(36.))
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(tw::icon("x", px(22.)).text_color(t::muted()))
                    .says_tip("Close (Esc)")
                    .on_click(cx.listener(|this, _, _, cx| this.close_stories(cx))),
            );
        div().size_full().flex().child(left).child(right).into_any_element()
    }

    fn story_row(&mut self, row: &StoryRow, i: usize, from: viewer::From, menu_open: bool, cx: &mut Context<Self>) -> AnyElement {
        let face = match &row.aci {
            Some(a) if !row.is_group => self.face(&a.0, &row.name, 40., cx),
            _ => dm::avatar(&row.chat.to_base64(), &row.name, 40.),
        };
        let thumb = row.stories.last().map(|s| self.story_thumb(s, cx));
        let chat = row.chat.clone();
        let (chat2, name2, hidden) = (row.chat.clone(), row.name.clone(), row.hidden);
        let id = if from == viewer::From::Hidden { ("story-hidden-row", i) } else { ("story-row", i) };
        let item = div()
            .id(id)
            .group("story-row")
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover()))
            .child(ring(face, row.unviewed))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().font_weight(if row.unviewed { FontWeight::BOLD } else { FontWeight::NORMAL }).text_color(t::text_strong()).truncate().child(SharedString::from(row.name.clone())))
                    .child(div().text_xs().text_color(t::muted()).child(SharedString::from(row.time.clone()))),
            )
            .child(
                div()
                    .id(("story-row-menu", i + if from == viewer::From::Hidden { 10_000 } else { 0 }))
                    .p_1()
                    .rounded(px(4.))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("ellipsis", px(16.)).text_color(t::muted()))
                    .says(guild_core::spoken::does(guild_core::spoken::Does::OpenMenu, &row.name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(s) = this.stories.open.as_mut() {
                            s.menu = if s.menu.as_ref() == Some(&chat) { None } else { Some(chat.clone()) };
                        }
                        cx.notify();
                    })),
            )
            .children(thumb)
            .says(guild_core::spoken::line([row.name.clone(), if row.unviewed { "new".into() } else { String::new() }, row.time.clone()]))
            .on_click(cx.listener(move |this, _, _, cx| this.open_story_row(from, i, cx)));
        let menu = menu_open.then(|| {
            div()
                .id(("story-row-hide", i))
                .ml(px(64.))
                .mb_1()
                .px_3()
                .py_1p5()
                .rounded(px(6.))
                .bg(t::panel())
                .border_1()
                .border_color(t::border())
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(tw::icon(if hidden { "eye" } else { "eye-off" }, px(16.)).text_color(t::muted()))
                .child(if hidden { "Unhide story" } else { "Hide story" })
                .says(if hidden { "Unhide story" } else { "Hide story" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if hidden {
                        this.client.hide_stories(&chat2, false);
                        if let Some(s) = this.stories.open.as_mut() {
                            s.menu = None;
                        }
                    } else if let Some(s) = this.stories.open.as_mut() {
                        s.confirm = Some(Confirm::Hide(chat2.clone(), name2.clone()));
                    }
                    cx.notify();
                }))
        });
        div().flex().flex_col().child(item).children(menu).into_any_element()
    }

    /// A story's small picture beside its row.
    fn story_thumb(&mut self, s: &StoryView, cx: &mut Context<Self>) -> AnyElement {
        let (w, h) = (32., 56.);
        let inner: AnyElement = match &s.body {
            StoryBody::Text(t) => card::text_card(t, s.text.as_ref(), w, h, false, cx).into_any_element(),
            StoryBody::File { attachment, .. } if !s.video && self.comes(attachment) => match self.attachment_image(&AttSrc::Remote(attachment.clone()), cx) {
                Some(Loaded::Image(i, _)) => img(i).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                _ => div().into_any_element(),
            },
            StoryBody::File { .. } => div().size_full().flex().items_center().justify_center().child(tw::icon("play", px(14.)).text_color(rgb(0xffffff))).into_any_element(),
        };
        div().flex_none().w(px(w)).h(px(h)).rounded(px(4.)).overflow_hidden().bg(rgb(0x000000)).child(inner).into_any_element()
    }
}

/// A face in a ring: Signal's blue while there's a story not yet viewed.
fn ring(face: Div, unviewed: bool) -> Div {
    div().flex_none().size(px(48.)).rounded_full().border_2().border_color(if unviewed { t::accent() } else { t::faint() }).flex().items_center().justify_center().child(face)
}
