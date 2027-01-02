//! A friend's card, in the panel while the map stays with them: what
//! they're doing, a message, something to throw, and the rest of what can
//! be done from the map. The words and lines are core's.

use crate::says::{Says as _, Words as _};
use super::panel::row;
use super::pins::{battery, doing_icon, ring_color, ringed};
use super::*;
use gpui_kit::component::input::Textarea;
use guild_core::friend_map::shape::AskKind;
use guild_core::map_stage::look::{self, WORDS};

/// A card line's icon, for core's name for it (friend_map::words::Fact).
pub(super) fn fact_icon(icon: &str) -> &'static str {
    match icon {
        "place" => "map-pin",
        "approximate" => "circle-dashed",
        "frozen" => "snowflake",
        "ghost" => "ghost",
        "distance" => "ruler",
        "updated" => "clock",
        "charging" => "battery-charging",
        "battery" => "battery-medium",
        "speed" => "gauge",
        "weather" => "thermometer",
        "trip" => "navigation",
        "together" => "users",
        "listening" => "music",
        _ => "info",
    }
}

/// A round button with its word under it.
fn action(id: &'static str, icon: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .w(px(72.))
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .py_1()
        .rounded(px(10.))
        .cursor_pointer()
        .hover(|s| s.bg(t::hover_strong()))
        .child(div().size(px(38.)).rounded_full().bg(t::chip()).flex().items_center().justify_center().child(tw::icon(icon, px(18.)).text_color(t::text_strong())))
        .child(div().text_xs().text_center().text_color(t::text()).child(label))
        .says(label)
}

impl MapScreen {
    /// The box is for whoever's card is open: what was half written to
    /// someone else waits for them.
    pub(super) fn message_for(&mut self, who: &Aci, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.message_to.as_ref() == Some(who) {
            return;
        }
        let left = self.message.read(cx).value().to_string();
        if let Some(old) = self.message_to.replace(who.clone()) {
            self.drafts.insert(old, left);
        }
        let text = self.drafts.remove(who).unwrap_or_default();
        self.message.update(cx, |i, cx| {
            i.set_placeholder(look::message_hint(name), window, cx);
            i.set_value(text, window, cx);
        });
    }

    /// To our 1:1 chat, as if written there.
    pub(super) fn send_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.message.read(cx).value().trim().to_string();
        let Some(who) = self.selected.clone().filter(|w| self.message_to.as_ref() == Some(w)) else { return };
        if text.is_empty() {
            return;
        }
        let chat = match self.client.open_dm(&who) {
            Ok(g) => g,
            Err(e) => return self.say(e.user_text(guild_core::ids::now_ms())),
        };
        self.message.update(cx, |i, cx| i.set_value("", window, cx));
        let (c, said) = (self.client.clone(), look::messaged(&self.client.display_name(&who)));
        self.run(cx, async move { c.start_text(&chat, &text, None).await }, move |s, _, _| s.say(said));
    }

    /// The box to write to them in.
    pub(super) fn render_message(&self, cx: &mut Context<Self>) -> Div {
        let send = div()
            .id("map-message-send")
            .debug_selector(|| "map-message-send".into())
            .size(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(t::accent())
            .cursor_pointer()
            .child(tw::icon("send-horizontal", px(14.)).text_color(t::on_accent()))
            .says_tip(WORDS.message.text())
            .on_click(cx.listener(|s, _, window, cx| s.send_message(window, cx)));
        let field = message_box::frame(Textarea::new(&self.message).small());
        div().flex().items_end().gap_1().debug_selector(|| "map-message".into()).child(div().flex_1().min_w_0().child(field)).child(send)
    }

    pub(super) fn render_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let who = self.selected.clone()?;
        let f = self.view.friends.iter().find(|f| f.aci == who)?.clone();
        self.message_for(&f.aci, &f.name, window, cx);
        let l = look::friend(&f, guild_core::ids::now_ms());
        let face = self.face(&f.aci, &f.name, 52.0, cx);
        let step = |id: &'static str, icon: &'static str, tip: &'static str| {
            div().id(id).debug_selector(move || id.into()).size(px(28.)).flex().items_center().justify_center().rounded(px(6.)).cursor_pointer().hover(|s| s.bg(t::hover_strong())).says_tip(tip).child(tw::icon(icon, px(16.)).text_color(t::muted()))
        };
        let nav = div()
            .flex()
            .items_center()
            .child(step("map-card-previous", "chevron-left", WORDS.previous.text()).on_click(cx.listener(|s, _, _, cx| s.step(-1, cx))))
            .child(step("map-card-next", "chevron-right", WORDS.next.text()).on_click(cx.listener(|s, _, _, cx| s.step(1, cx))))
            .child(div().flex_1())
            .child(step("map-card-close", "x", WORDS.close.text()).on_click(cx.listener(|s, _, _, cx| s.select(None, cx))));
        // What they're doing and since when, then how far and how fresh.
        let status = f.status.as_ref().map(|s| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_color(t::text())
                .child(tw::icon(doing_icon(s.icon), px(13.)).text_color(t::muted()))
                .child(div().min_w_0().words(l.doing.as_ref().map(|d| d.plain()).unwrap_or_default()))
        });
        let head = div()
            .flex()
            .items_center()
            .gap_3()
            .child(ringed(face, ring_color(&f)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().min_w_0().truncate().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(f.name.clone()))
                            .children(l.battery.as_ref().map(battery)),
                    )
                    .children(status)
                    .children(f.status.as_ref().and_then(|s| s.aside.clone()).map(note))
                    .when(!l.near.is_empty(), |d| d.child(div().text_xs().text_color(t::muted()).words(l.near.clone()))),
            );
        let looking = f.looking.clone().map(|line| div().flex().items_center().gap_1p5().child(tw::icon("eye", px(14.)).text_color(t::green())).child(note(line)));
        // It's the player's while a story plays over the map.
        let message = self.player.is_none().then(|| self.render_message(cx));
        let throw = self.render_throw(&f, cx);

        let words = self.view.play_words;
        let mut actions = div().flex().flex_wrap();
        if self.can_call {
            let who = f.aci.clone();
            actions = actions.child(action("map-call", "phone", WORDS.call.text()).on_click(cx.listener(move |s, _, _, cx| {
                let who = who.clone();
                let _ = s.app.update(cx, |a, cx| a.call_from_map(who, cx));
            })));
        }
        let (a, name) = (f.aci.clone(), f.name.clone());
        actions = actions.child(action("map-omw-friend", "navigation", WORDS.on_my_way.text()).on_click(cx.listener(move |s, _, _, cx| {
            s.trip_pick = Some((TripDest::Friend { aci: a.clone(), name: name.clone() }, BTreeSet::from([a.clone()])));
            cx.notify();
        })));
        for (id, icon, word, kind, may) in [("map-ask-hang", "hand", words.hang.text(), AskKind::Hang, f.play.ask_hang), ("map-ask-location", "map-pin", words.ask_location.text(), AskKind::Location, f.play.ask_location)] {
            if may {
                let who = f.aci.clone();
                actions = actions.child(action(id, icon, word).on_click(cx.listener(move |s, _, _, cx| s.ask(who.clone(), kind, cx))));
            }
        }
        let (a, name) = (f.aci.clone(), f.name.clone());
        actions = actions.child(action("map-sticker-friend", "sticker", WORDS.sticker.text()).on_click(cx.listener(move |s, _, _, cx| s.put_sticker(At::Friend(a.clone()), Some(name.clone()), cx))));

        // What the top doesn't say already; the icons are ours.
        let mut facts = div().flex().flex_col().gap_1();
        for x in &look::rest(&f, &l) {
            facts = facts.child(div().flex().items_center().gap_2().child(tw::icon(fact_icon(x.icon), px(14.)).text_color(t::muted())).child(div().flex_1().min_w_0().text_sm().words(x.text.clone())));
            if let Some((text, url)) = x.credit {
                facts = facts.child(credit(text, url).pl(px(22.)).text_xs());
            }
        }
        let story = self.render_story(&f, cx);
        let common = self.render_in_common(&f.aci, cx);
        let compare = self.render_compare(&f.aci, cx);
        let a = f.aci.clone();
        let seen = row("map-card-seen", "eye", words.seen_as.text()).on_click(cx.listener(move |s, _, _, cx| s.see_as(&a, cx)));
        let share = self.view.shares.iter().find(|s| s.aci == f.aci).cloned();
        let label = share.as_ref().map(|s| words::share_label(&s.mode, s.until, guild_core::ids::now_ms())).unwrap_or_else(|| words::share_label("off", None, 0));
        let (a, muted) = (f.aci.clone(), f.play.muted);
        let sharing = row("map-card-sharing", "share-2", WORDS.sharing.text()).child(note(label).flex_none().max_w(relative(super::panel::BESIDE)).text_right()).on_click(cx.listener(move |s, _, _, cx| {
            if s.view.source {
                s.share_with(&a, cx);
            } else {
                s.to_page(Tab::Sharing, cx);
            }
        }));
        let a = f.aci.clone();
        let rules = &self.view.burst_rules;
        let mute = row("map-card-mute", if muted { "bell-ring" } else { "bell-off" }, if muted { rules.unmute } else { rules.mute }).on_click(cx.listener(move |s, _, _, cx| {
            s.client.map_mute(&a, !muted);
            s.reload(cx);
        }));
        Some(div().debug_selector(|| "map-card".into()).flex().flex_col().gap_3().child(nav).child(head).children(looking).children(message).children(throw).child(actions).child(facts).children(story).child(common).children(compare).child(div().flex().flex_col().child(sharing).child(seen).child(mute)))
    }

    /// Their last 24 hours, folded away until asked for, or played on the
    /// map (player.rs), from a line there or from the start.
    fn render_story(&mut self, f: &FriendView, cx: &mut Context<Self>) -> Option<Div> {
        if f.story.count == 0 {
            return None;
        }
        let open = self.story.as_ref().filter(|s| s.aci.as_ref() == Some(&f.aci)).cloned();
        let title = open.as_ref().map(|s| s.title.clone()).unwrap_or_else(|| self.client.map_story(Some(&f.aci)).title);
        let (who, shown) = (f.aci.clone(), open.is_some());
        let head = div()
            .id("map-card-story")
            .debug_selector(|| "map-card-story".into())
            .flex()
            .items_center()
            .gap_1p5()
            .cursor_pointer()
            .hover(|s| s.text_color(t::text_strong()))
            .child(tw::icon("clock", px(14.)).text_color(if f.story.unseen > 0 { t::accent() } else { t::muted() }))
            .child(div().flex_1().min_w_0().child(SharedString::from(title.clone())))
            .child(tw::icon(if shown { "chevron-down" } else { "chevron-right" }, px(14.)).text_color(t::muted()))
            .says(title).aria_expanded(shown)
            .on_click(cx.listener(move |s, _, _, cx| {
                s.story = if shown { None } else { Some(s.client.map_story(Some(&who))) };
                if !shown {
                    s.client.map_story_seen(&who, None);
                }
                s.reload(cx);
            }));
        let who = f.aci.clone();
        let play = div()
            .id("map-card-play")
            .debug_selector(|| "map-card-play".into())
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(t::chip())
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(tw::icon("play", px(12.)).text_color(t::text_strong()))
            .says(P.play.text())
            .on_click(cx.listener(move |s, _, _, cx| {
                let story = s.client.map_story(Some(&who));
                s.play(story, None, cx);
            }));
        let head = div().flex().items_center().gap_2().child(div().flex_1().min_w_0().child(head)).child(play);
        let list = open.map(|s| {
            let whole = s.clone();
            let mut col = div().flex().flex_col().gap_1().children(s.empty.clone().map(note));
            for (i, x) in s.items.iter().enumerate() {
                let whole = whole.clone();
                let line = guild_core::lang::facts([x.when.clone(), x.detail.clone().unwrap_or_default()]);
                col = col.child(
                    div()
                        .id(("map-story", i))
                        .flex()
                        .items_center()
                        .gap_2()
                        .p_1()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon(doing_icon(x.kind), px(14.)).text_color(t::muted()))
                        .child(div().flex_1().min_w_0().child(div().text_sm().text_color(t::text_strong()).child(SharedString::from(x.line.clone()))).child(note(line)))
                        .says(guild_core::spoken::line([x.line.clone(), x.when.clone(), x.detail.clone().unwrap_or_default()]))
                        .on_click(cx.listener(move |s, _, _, cx| s.play(whole.clone(), Some(i), cx))),
                );
            }
            col.child(note(s.note))
        });
        Some(div().flex().flex_col().gap_1().child(head).children(list))
    }

    /// "2 servers in common" on the card; a click lists them, and a click
    /// on one opens it in the app, which leaves the map (DESIGN.md, Groups
    /// in common).
    fn render_in_common(&mut self, who: &Aci, cx: &mut Context<Self>) -> Div {
        use crate::app::in_common;
        let ic = self.client.groups_in_common(who);
        let open = self.in_common_open && ic.count() > 0;
        let app = self.app.clone();
        let all = in_common::show_all(app.clone(), self.client.clone(), who.clone());
        let opener: in_common::Open = Rc::new(move |server, group, _, cx| {
            let _ = app.update(cx, |a, cx| a.open_in_common(server.clone(), group.clone(), cx));
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(in_common::summary("map-in-common", &ic, open).on_click(cx.listener(|s, _, _, cx| {
                s.in_common_open = !s.in_common_open;
                cx.notify();
            })))
            .when(open, |d| d.child(in_common::list(&ic, opener, Some(all))))
    }
}

#[cfg(test)]
mod tests {
    use super::fact_icon;
    use core::prelude::v1::test;

    #[test]
    fn words() {
        // Every line core gives a card has an icon here.
        for icon in ["place", "approximate", "frozen", "ghost", "distance", "updated", "charging", "battery", "speed", "weather", "trip", "together", "listening"] {
            assert_ne!(fact_icon(icon), "info", "{icon}");
        }
    }
}
