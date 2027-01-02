//! A call on a link we made: people ask to join and we let them in or
//! refuse them, and anyone in it can be removed. Who's asking and whether
//! we may are core's (`GroupCallState::requests`, `can_remove`), its words
//! too (guild_core::calls::links); only the link's admin sees any of it.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{Sizable as _, WindowExt as _};
use guild_core::calls::links::{remove_ask, requests_line, WORDS};
use guild_core::calls::CallInput;

/// A tile, for what shows while the mouse is on it.
pub(super) const TILE: &str = "call-tile";

impl GuildApp {
    fn asking(&self) -> Vec<(Aci, String)> {
        self.call.state.requests.iter().flatten().map(|a| (a.clone(), self.client.display_name(a))).collect()
    }

    pub(super) fn answer_asking(&mut self, who: Vec<Aci>, let_in: bool, cx: &mut Context<Self>) {
        self.group_input(CallInput::AnswerRequests { who, let_in }, cx);
    }

    /// Everyone asking, under the call view's header.
    pub(super) fn render_requests(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let asking = self.asking();
        if asking.is_empty() {
            return None;
        }
        let names: Vec<String> = asking.iter().map(|(_, n)| n.clone()).collect();
        let pair = |ix: usize, who: Vec<Aci>, no: &'static str, yes: &'static str, cx: &mut Context<Self>| {
            let them = who.clone();
            div()
                .flex_none()
                .flex()
                .gap_2()
                .child(div().debug_selector(move || format!("call-refuse-{ix}")).child(Button::new(("call-refuse", ix)).small().label(no).on_click(cx.listener(move |a, _, _, cx| a.answer_asking(who.clone(), false, cx)))))
                .child(div().debug_selector(move || format!("call-let-in-{ix}")).child(Button::new(("call-let-in", ix)).small().primary().label(yes).on_click(cx.listener(move |a, _, _, cx| a.answer_asking(them.clone(), true, cx)))))
        };
        let row = || div().w_full().flex().items_center().gap_3();
        let mut rows = div().id("call-asking").w_full().max_h(px(168.)).overflow_y_scroll().flex().flex_col().gap_2();
        let one = asking.len() == 1;
        for (i, (who, name)) in asking.iter().enumerate() {
            let face = self.face(&who.0, name, 32., cx);
            let text = if one { requests_line(&names) } else { name.clone() };
            rows = rows.child(row().child(face).child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).words_line(&text, px(16.))).child(pair(i + 1, vec![who.clone()], WORDS.refuse.text(), WORDS.let_in.text(), cx)));
        }
        let all = (!one).then(|| {
            row()
                .child(div().flex_1().min_w(px(0.)).font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(requests_line(&names)))
                .child(pair(0, asking.iter().map(|(a, _)| a.clone()).collect(), WORDS.refuse_all.text(), WORDS.let_all_in.text(), cx))
        });
        Some(div().flex_none().flex().justify_center().px_4().pt_2().child(div().w_full().max_w(px(560.)).p_3().rounded(px(8.)).bg(t::menu()).border_1().border_color(t::border()).flex().flex_col().gap_2().children(all).child(rows)).into_any_element())
    }

    /// In the panel above our name, seen from any chat: opens the call.
    pub(super) fn render_asking_line(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let names: Vec<String> = self.asking().into_iter().map(|(_, n)| n).collect();
        let g = self.call.state.live.as_ref()?.group;
        (!names.is_empty() && !self.call_view_open()).then(|| {
            div()
                .id("call-asking-line")
                .debug_selector(|| "call-asking-line".into())
                .px_2()
                .py_1()
                .rounded(px(4.))
                .bg(t::hover_strong())
                .text_sm()
                .text_color(t::text_strong())
                .cursor_pointer()
                .hover(|s| s.bg(t::selected()))
                .child(tw::line(&requests_line(&names), px(14.)))
                .says(requests_line(&names))
                .on_click(cx.listener(move |a, _, _, cx| a.open_call_view(g, cx)))
                .into_any_element()
        })
    }

    /// On someone's tile, with the mouse on it: put them out.
    pub(super) fn remove_button(&mut self, who: &Aci, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.call.state.can_remove(who) {
            return None;
        }
        let (who, id) = (who.clone(), SharedString::from(format!("call-remove-{}", who.0)));
        Some(
            div()
                .id(id)
                .debug_selector(|| "call-remove".into())
                .absolute()
                .top(px(6.))
                .right(px(6.))
                .size(px(30.))
                .rounded(px(6.))
                .bg(rgba(0x000000a6))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .shows_over(TILE)
                .child(tw::icon("user-minus", px(16.)).text_color(rgb(0xffffff)))
                .says_tip(WORDS.remove_person.text())
                .on_click(cx.listener(move |a, _, w, cx| a.ask_remove(who.clone(), w, cx)))
                .into_any_element(),
        )
    }

    /// Remove, or keep them out: core's question.
    pub(super) fn ask_remove(&mut self, who: Aci, window: &mut Window, cx: &mut Context<Self>) {
        let (ask, app) = (remove_ask(&self.client.display_name(&who)), cx.entity());
        window.open_dialog(cx, move |d, _, _| {
            let press = |block: bool| {
                let (app, who) = (app.clone(), who.clone());
                move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
                    app.update(cx, |a, cx| a.group_input(CallInput::RemoveFromCall { who: who.clone(), block }, cx));
                    w.close_dialog(cx);
                }
            };
            d.title(ask.title.clone()).w(px(440.)).child(div().text_color(t::text()).words(ask.body.clone())).footer(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_3()
                    .child(Button::new("cancel").ghost().label(guild_core::button_words::CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx)))
                    .child(Button::new("block").danger().label(ask.block).on_click(press(true)))
                    .child(Button::new("ok").primary().label(ask.remove).on_click(press(false))),
            )
        });
    }
}
