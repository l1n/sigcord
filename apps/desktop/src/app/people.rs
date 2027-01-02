//! Who reacted, who voted for each answer, who has played one of ours: one
//! dialog, with a strip along the top to switch where there's more than
//! one list (All, then each emoji, as Discord's). Core makes the lists
//! (guild_core::views::people; DESIGN.md, Who reacted), the phone's too
//! (people_sheet.dart). A right-click on a reaction opens it, or the
//! message menu's View Reactions; a click on a poll's count or a Played
//! mark, theirs.

use super::*;
use gpui_kit::component::WindowExt as _;
use guild_core::views::people::{self, PeopleOf, PeopleRow};

/// Which of a message's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    Reactions,
    Votes,
    Viewers,
}

pub struct PeopleDialog {
    app: Entity<GuildApp>,
    /// As it last was: the chat may be left while this is open.
    msg: MessageView,
    what: What,
    /// The tab shown, by its key.
    tab: Option<String>,
    _observe: Subscription,
}

impl GuildApp {
    pub(super) fn open_people(&mut self, msg: MessageView, what: What, open: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_menu = None;
        let app = cx.entity();
        let title = match what {
            What::Reactions => "Reactions",
            What::Votes => "Votes",
            What::Viewers if msg.viewed.as_ref().is_some_and(|v| v.played) => "Played by",
            What::Viewers => "Viewed by",
        };
        let list = cx.new(|cx| PeopleDialog { _observe: cx.observe(&app, |_, _, cx| cx.notify()), app, msg, what, tab: open });
        window.open_dialog(cx, move |d, _, _| d.title(title).w(px(440.)).child(list.clone()));
    }

    /// The message menu's View Reactions, on a message with some.
    pub(super) fn view_reactions_row(&mut self, r: &MessageRef, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.messages.iter().find(|m| m.sent_at == r.sent_at && m.author == r.author.0).filter(|m| !m.reactions.is_empty())?.clone();
        Some(
            moderation::menu_item("message-view-reactions", guild_core::chat_words::VIEW_REACTIONS.text(), false)
                .debug_selector(|| "message-view-reactions".into())
                .on_click(cx.listener(move |this, _, w, cx| this.open_people(m.clone(), What::Reactions, None, w, cx)))
                .into_any_element(),
        )
    }

    /// The shots and tests: who reacted to the newest message with some.
    #[allow(dead_code)]
    pub fn debug_open_reactors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.messages.iter().rev().find(|m| !m.reactions.is_empty()).cloned() {
            self.open_people(m, What::Reactions, None, window, cx);
        }
    }

    fn reaction_face(&mut self, r: &ReactionView, size: f32, cx: &mut Context<Self>) -> AnyElement {
        match &r.custom {
            Some(seg) => self.emoji_el(seg, px(size), cx),
            None if !r.twemoji.is_empty() => tw::emoji_files(&r.label, &r.twemoji, px(size)),
            None => div().words(r.label.clone()).into_any_element(),
        }
    }
}

impl PeopleDialog {
    fn row(&self, i: usize, row: &PeopleRow, all: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = &row.person;
        let gave: Vec<(ReactionView, bool)> = row.gave.iter().filter_map(|g| Some((self.msg.reactions.get(g.reaction)?.clone(), g.burst))).collect();
        let (face, glyphs) = self.app.update(cx, |a, cx| {
            let glyphs: Vec<AnyElement> = gave
                .iter()
                .flat_map(|(r, burst)| [burst.then(|| tw::emoji("✨", px(14.)).into_any_element()), all.then(|| a.reaction_face(r, 20., cx))])
                .flatten()
                .collect();
            (a.face(&p.aci.0, &p.name, 32., cx), glyphs)
        });
        let (app, aci) = (self.app.clone(), p.aci.0.clone());
        let key = format!("person-row-{}-{i}", p.aci.0);
        // Ours to take back, where it's clear which (each has its own tab).
        let burst = gave.first().is_some_and(|g| g.1);
        let mine = gave.into_iter().next().filter(|_| row.gave.len() == 1 && p.me && self.msg.actions.can_react).and_then(|(r, _)| Some((r.emoji, MessageRef { group: group_id(&self.msg.group).ok()?, author: Aci(self.msg.author.clone()), sent_at: self.msg.sent_at })));
        people_picker::person_row(("person-row", i), face, &p.name, None)
            .debug_selector(move || key.clone())
            // Their card, where the click was: this makes way for it.
            .on_click(move |ev, window, cx| {
                let (app, aci, at) = (app.clone(), aci.clone(), ev.position());
                window.close_dialog(cx);
                app.update(cx, |a, cx| a.show_user(aci, at, cx));
            })
            .when_some(mine, |d, (emoji, target)| {
                let app = self.app.clone();
                d.child(
                    div()
                        .id(("remove-reaction", i))
                        .px_2()
                        .py_0p5()
                        .rounded(px(4.))
                        .text_xs()
                        .text_color(t::muted())
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()).text_color(t::text()))
                        .child(guild_core::chat_words::REMOVE_REACTION.text())
                        .says(guild_core::chat_words::REMOVE_REACTION.text())
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            let (emoji, target) = (emoji.clone(), target.clone());
                            app.update(cx, |a, cx| if burst { a.super_react(target, emoji, false, cx) } else { a.toggle_reaction(target, emoji, false, cx) });
                        }),
                )
            })
            .child(div().flex().flex_wrap().justify_end().items_center().gap_1p5().max_w(px(180.)).children(glyphs))
            .into_any_element()
    }
}

impl Render for PeopleDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.msg;
        if let Some(now) = self.app.read(cx).messages.iter().find(|n| n.sent_at == m.sent_at && n.author == m.author && n.group == m.group).cloned() {
            self.msg = now;
        }
        let list = match self.what {
            What::Reactions => people::reactors(&self.msg.reactions),
            What::Votes => self.msg.poll.clone().map(|p| people::list(&PeopleOf::Poll(p))).unwrap_or_default(),
            What::Viewers => self.msg.viewed.as_ref().map(people::viewers).unwrap_or_default(),
        };
        let at = list.tabs.iter().position(|t| Some(&t.key) == self.tab.as_ref()).unwrap_or(0);
        let mut strip = div().flex().flex_wrap().gap_1().pb_2();
        if list.tabs.len() > 1 {
            for (i, tab) in list.tabs.iter().enumerate() {
                let r = tab.reaction.and_then(|i| self.msg.reactions.get(i)).cloned();
                let face = match r {
                    Some(r) => self.app.update(cx, |a, cx| a.reaction_face(&r, 18., cx)),
                    None => div().max_w(px(140.)).truncate().child(tw::line(&tab.label, px(16.))).into_any_element(),
                };
                let key = tab.key.clone();
                strip = strip.child(
                    div()
                        .id(("people-tab", i))
                        .debug_selector(move || format!("people-tab-{i}"))
                        .h(px(30.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .rounded(px(15.))
                        .border_1()
                        .cursor_pointer()
                        .when(i == at, |d| d.bg(t::chip_me()).border_color(t::chip_me_border()).text_color(t::text_strong()))
                        .when(i != at, |d| d.bg(t::chip()).border_color(t::chip()).text_color(t::muted()).hover(|s| s.border_color(t::faint())))
                        .child(face)
                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(tab.count.to_string())))
                        .says_tab(guild_core::spoken::reaction(&tab.label, tab.count as u32, false), i == at)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.tab = Some(key.clone());
                            cx.notify();
                        })),
                );
            }
        }
        // As tall as its longest tab needs, so changing tab moves nothing.
        let most = list.tabs.iter().map(|t| t.rows.len()).max().unwrap_or(0) as f32;
        let mut rows = div().id("people-rows").debug_selector(|| "people-rows".into()).h(px((most * 42.).min(320.))).overflow_y_scroll().flex().flex_col().gap_0p5();
        if let Some(tab) = list.tabs.get(at) {
            for (i, row) in tab.rows.iter().enumerate() {
                rows = rows.child(self.row(i, row, tab.reaction.is_none(), cx));
            }
        }
        div().flex().flex_col().when(list.tabs.len() > 1, |d| d.child(strip)).child(rows).into_any_element()
    }
}
