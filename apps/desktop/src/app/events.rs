//! Discord's scheduled events: the Events row atop the channel list, the
//! list (with Interested), the create and edit form, and a green
//! "Happening now" banner on a live event's channel. Times are local, each
//! with the UTC offset it has (crate::local_time), in core's words.

use super::*;
use guild_core::event_rules as ev;
use crate::forms::{chip, input, label, value};
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{Sizable as _, WindowExt as _};
use guild_core::client::EventSpec;
use guild_core::ChannelId;

use crate::local_time::{offset_at, utc_of_local};
use guild_core::when::{days_from_civil, Local};
use guild_core::chat_pages::posts;

/// "2026-12-20" or "12/20/2026".
fn parse_date(s: &str) -> Option<(i64, u32, u32)> {
    let s = s.trim();
    let (y, m, d) = if let Some((y, rest)) = s.split_once('-') {
        let (m, d) = rest.split_once('-')?;
        (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)
    } else {
        let mut p = s.split('/');
        let (m, d, y) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
        (y, m, d)
    };
    ((1..=12).contains(&m) && (1..=31).contains(&d) && y > 1970).then_some((y, m, d))
}

/// "21:00", "9:00 PM", "9pm".
pub(super) fn parse_time(s: &str) -> Option<(u32, u32)> {
    let s = s.trim().to_lowercase().replace(' ', "");
    let (num, pm) = if let Some(n) = s.strip_suffix("pm") {
        (n.to_string(), Some(true))
    } else if let Some(n) = s.strip_suffix("am") {
        (n.to_string(), Some(false))
    } else {
        (s.clone(), None)
    };
    let (h, m) = match num.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None => (num.parse::<u32>().ok()?, 0),
    };
    let h = match pm {
        Some(_) if !(1..=12).contains(&h) => return None,
        Some(true) => h % 12 + 12,
        Some(false) => h % 12,
        None => h,
    };
    (h < 24 && m < 60).then_some((h, m))
}

/// A date and a time typed, as seconds on the local clock since 1970.
fn local_secs(date: &str, time: &str) -> Option<i64> {
    let (y, m, d) = parse_date(date)?;
    let (h, mi) = parse_time(time)?;
    Some(days_from_civil(y, m, d) * 86_400 + i64::from(h * 3600 + mi * 60))
}

/// A date and a time typed, in UTC ms, with the offset that day has.
pub(super) fn to_ms(date: &str, time: &str) -> Option<u64> {
    utc_of_local(local_secs(date, time)?).filter(|ms| *ms > 0)
}

/// A box taking no more than `max` characters (core's cap), as `input`.
pub(super) fn capped(window: &mut Window, cx: &mut App, placeholder: impl Into<SharedString>, value: &str, max: usize) -> Entity<InputState> {
    let (v, placeholder) = (value.to_string(), placeholder.into());
    cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(placeholder).validate(move |t, _| t.chars().count() <= max);
        if !v.is_empty() {
            s.set_value(v, window, cx);
        }
        s
    })
}

/// What the form's date and time boxes start with.
pub(super) fn date_str(ms: u64, off: i32) -> String {
    let (y, m, d) = Local::new(ms, off).date();
    format!("{y}-{m:02}-{d:02}")
}

pub(super) fn time_str(ms: u64, off: i32) -> String {
    time_on(ms, off, crate::local_time::clock24())
}

/// On the person's own clock, as every time is said; [`parse_time`] takes
/// either. It's for a box that's read again: "PM" in every language.
fn time_on(ms: u64, off: i32, clock24: bool) -> String {
    guild_core::lang::english(|| guild_core::when::time_of_day(Local::new(ms, off), clock24))
}

/// An hour as a time box's example, on the clock its own time is on.
pub(super) fn like(hour: u64) -> String {
    time_str(hour * 3_600_000, 0)
}

impl GuildApp {
    pub(super) fn can_manage_events(&self) -> bool {
        self.tree.can.manage_events
    }

    pub(super) fn reload_events(&mut self) -> bool {
        let events = if self.selected_server == HOME { vec![] } else { self.client.events(&self.selected_server) };
        let changed = events != self.events;
        self.events = events;
        changed
    }

    /// Atop the channel list: "Events", and how many are coming up.
    pub(super) fn render_events_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // Core's count and words, the phone's too.
        let sum = guild_core::event_rules::summary(&self.events.iter().map(|e| e.status.as_str()).collect::<Vec<_>>());
        div()
            .id("events-row")
            .h(px(34.))
            .px_2()
            .mb_1()
            .flex()
            .items_center()
            .gap_1p5()
            .rounded(px(4.))
            .text_color(t::muted())
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()).text_color(t::text()))
            .child(div().w(px(20.)).flex().justify_center().child(tw::icon("calendar", px(18.)).text_color(t::faint())))
            .child(div().flex_1().min_w(px(0.)).truncate().font_weight(FontWeight::MEDIUM).child(sum.label.clone()))
            .when(sum.live, |d| d.child(div().px_1p5().rounded(px(8.)).bg(t::green_fill()).text_xs().font_weight(FontWeight::BOLD).text_color(t::on_fill()).child(SharedString::from(guild_core::chat_pages::message::WORDS.live.text().into_owned()))))
            .says(guild_core::spoken::line([sum.label.to_string(), if sum.live { "live".into() } else { String::new() }]))
            .on_click(cx.listener(|this, _, w, cx| this.open_events(w, cx)))
            .into_any_element()
    }

    pub(super) fn open_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        self.reload_events();
        let app = cx.entity();
        let list = cx.new(|cx| EventsList { _observe: cx.observe(&app, |_, _, cx| cx.notify()), app, sid });
        window.open_dialog(cx, move |d, _, _| d.title(ev::words().events).w(px(560.)).child(list.clone()));
    }

    /// On a live event's channel, under the header.
    pub(super) fn render_live_banner(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        let e = self.events.iter().find(|e| e.status == "live" && e.channel.as_deref() == Some(ch.id.as_str()))?.clone();
        Some(
            div()
                .mx_4()
                .mt_2()
                .px_3()
                .py_2()
                .rounded(px(6.))
                .bg(t::green_tint())
                .border_1()
                .border_color(t::green())
                .flex()
                .items_center()
                .gap_2()
                .child(tw::icon("radio", px(18.)).text_color(t::green()))
                .child(div().font_weight(FontWeight::BOLD).text_color(t::green()).child(ev::words().live))
                .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).words_line(&e.name, px(16.)))
                .children(ev::interested_line(e.interested).map(|n| div().text_xs().text_color(t::muted()).words(n)))
                .child(Button::new("live-details").small().ghost().label(ev::words().details).on_click(cx.listener(|this, _, w, cx| this.open_events(w, cx))))
                .into_any_element(),
        )
    }

    pub(super) fn open_event_form(&mut self, existing: Option<EventView>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        // Core's: a new event starts at the next whole hour here, in a
        // channel an event may be in (the phone's too).
        let start = existing.as_ref().map(|e| e.start).unwrap_or_else(|| guild_core::event_rules::default_start(crate::local_time::local(notify::now_ms())));
        let end = existing.as_ref().and_then(|e| e.end);
        let picks: Vec<guild_core::event_rules::ChannelPick> = self
            .tree
            .categories
            .iter()
            .flat_map(|c| c.channels.iter())
            .map(|c| guild_core::event_rules::ChannelPick { id: c.id.clone(), name: c.name.clone(), kind: c.kind.clone(), locked: c.locked, ..Default::default() })
            .collect();
        // Core's picks, each named as core says: "#general", "Lounge".
        let channels: Vec<(String, String)> = guild_core::event_rules::channels(&picks).into_iter().map(|c| (c.id, c.label)).collect();
        // Core's words, the phone's too.
        let w = ev::words();
        let form = cx.new(|cx| EventForm {
            name: capped(window, cx, w.topic_hint, existing.as_ref().map(|e| e.name.as_str()).unwrap_or(""), guild_core::event_rules::NAME_MAX),
            // Core's cap is said on Save: a box of lines can't refuse a key.
            description: crate::forms::lines(window, cx, w.description_hint, existing.as_ref().map(|e| e.description.as_str()).unwrap_or(""), (2, 4)),
            start_date: input(window, cx, posts::WORDS.date.text(), &date_str(start, offset_at(start))),
            start_time: input(window, cx, like(21), &time_str(start, offset_at(start))),
            end_date: input(window, cx, posts::WORDS.date_optional.text(), &end.map(|e| date_str(e, offset_at(e))).unwrap_or_default()),
            end_time: input(window, cx, posts::time_optional(&like(23)), &end.map(|e| time_str(e, offset_at(e))).unwrap_or_default()),
            location: capped(window, cx, w.location_hint, existing.as_ref().and_then(|e| e.location.as_deref()).unwrap_or(""), guild_core::event_rules::LOCATION_MAX),
            channel: existing.as_ref().map(|e| e.channel.clone()).unwrap_or_else(|| channels.first().map(|c| c.0.clone())),
            channels,
            error: None,
        });
        let (app, editing) = (cx.entity(), existing.map(|e| e.id));
        let title = if editing.is_some() { w.edit_title } else { w.create };
        window.open_dialog(cx, move |d, _, _| {
            let (form2, app2, sid2, editing2) = (form.clone(), app.clone(), sid.clone(), editing.clone());
            let ok = Button::new("event-ok").primary().label(if editing.is_some() { w.save } else { w.create }).on_click(move |_, w, cx| {
                let spec = match form2.update(cx, |f, cx| f.spec(cx)) {
                    Ok(spec) => spec,
                    Err(e) => {
                        form2.update(cx, |f, cx| {
                            f.error = Some(e);
                            cx.notify()
                        });
                        return;
                    }
                };
                let (sid, editing) = (sid2.clone(), editing2.clone());
                app2.update(cx, |a, cx| {
                    a.run(cx, move |c| async move {
                        match editing {
                            Some(id) => c.edit_event(&sid, &id, spec).await,
                            None => c.create_event(&sid, spec).await.map(|_| ()),
                        }
                    })
                });
                w.close_dialog(cx);
            });
            d.title(title).w(px(520.)).child(form.clone()).footer(
                div().flex().justify_end().gap_2().pt_3().child(Button::new("event-cancel").ghost().label(guild_core::button_words::CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx))).child(ok),
            )
        });
    }
}

pub struct EventsList {
    app: Entity<GuildApp>,
    sid: guild_core::ServerId,
    _observe: Subscription,
}

impl Render for EventsList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (events, can_create) = {
            let a = self.app.read(cx);
            (a.client.events(&self.sid.0), a.can_manage_events())
        };
        // Core's words and lines, the phone's too.
        let w = ev::words();
        let lines = ev::list_lines(ev::summary(&events.iter().map(|e| e.status.as_str()).collect::<Vec<_>>()).upcoming, can_create);
        let mut list = div().id("events-list").max_h(px(460.)).overflow_y_scroll().flex().flex_col().gap_2().pt_3();
        for (i, e) in events.iter().cloned().enumerate() {
            list = list.child(self.card(i, e, cx));
        }
        if events.is_empty() {
            list = list.child(
                div()
                    .py_10()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(tw::icon("calendar", px(40.)).text_color(t::faint()))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(w.empty))
                    .child(div().text_sm().text_color(t::muted()).words(lines.empty)),
            );
        }
        let app = self.app.clone();
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_color(t::muted()).words(lines.line))
                    .when(can_create, |d| {
                        d.child(Button::new("create-event").primary().small().label(w.create).on_click(move |_, w, cx| app.update(cx, |a, cx| a.open_event_form(None, w, cx))))
                    }),
            )
            .child(list)
    }
}

impl EventsList {
    fn card(&self, i: usize, e: EventView, _cx: &mut Context<Self>) -> AnyElement {
        // Core's line, the phone's too.
        let lt = crate::local_time::local;
        let status_text = guild_core::event_rules::status_line(&e.status, lt(e.start), e.end.map(lt), lt(notify::now_ms()), crate::local_time::clock24());
        let (status_icon, status_color): (&str, Rgba) = match e.status.as_str() {
            "live" => ("radio", t::green()),
            "ended" => ("calendar-check", t::faint()),
            "cancelled" => ("calendar-x", t::danger()),
            _ => ("calendar", t::muted()),
        };
        let active = e.status == "scheduled" || e.status == "live";
        // Core's lines, the phone's too: who's interested, who made it,
        // and where with when it ends.
        let w = ev::words();
        let where_ = e.channel_name.clone().or_else(|| e.location.clone()).unwrap_or_default();
        let lines = ev::card_lines(e.interested, &e.creator_name, &where_, e.end.map(lt), !active, lt(notify::now_ms()), crate::local_time::clock24());
        let place: Option<(&str, String)> = match (&e.channel_name, &e.location) {
            // Its kind's icon, as the channel list draws it: no "#" for a
            // voice channel or a stage.
            (Some(_), _) => Some((super::in_common::kind_icon(e.channel_kind.as_deref().unwrap_or("text")), lines.place.clone())),
            _ if !lines.place.is_empty() => Some(("map-pin", lines.place.clone())),
            _ => None,
        };
        let (app, sid, id, me) = (self.app.clone(), self.sid.clone(), e.id.clone(), e.me_interested);
        // Core's word; the tick is drawing, as the phone's check icon.
        let interest = Button::new(("interest", i)).small().label(if me { format!("✓ {}", w.interested) } else { w.interested.to_string() });
        let interest = if me { interest.primary() } else { interest.outline() };
        let interest = interest.on_click(move |_, _, cx| {
            let (sid, id) = (sid.clone(), id.clone());
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_interested(&sid, &id, !me).await }));
        });
        let mut manage = div().flex().gap_1();
        if e.can_manage {
            if active {
                let (app, e2) = (self.app.clone(), e.clone());
                manage = manage.child(Button::new(("edit-event", i)).small().ghost().label(w.edit).on_click(move |_, w, cx| app.update(cx, |a, cx| a.open_event_form(Some(e2.clone()), w, cx))));
                let (app, sid, id, name) = (self.app.clone(), self.sid.clone(), e.id.clone(), e.name.clone());
                manage = manage.child(Button::new(("cancel-event", i)).small().ghost().label(w.cancel).on_click(move |_, w, cx| {
                    let (app, sid, id) = (app.clone(), sid.clone(), id.clone());
                    forms::confirm_asked(w, cx, guild_core::asks::cancel_event_confirm(&name), None, move |_, cx| {
                        let (sid, id) = (sid.clone(), id.clone());
                        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.cancel_event(&sid, &id, false).await }));
                    });
                }));
            }
            let (app, sid, id, name) = (self.app.clone(), self.sid.clone(), e.id.clone(), e.name.clone());
            manage = manage.child(Button::new(("delete-event", i)).small().ghost().label(w.delete).on_click(move |_, w, cx| {
                let (app, sid, id) = (app.clone(), sid.clone(), id.clone());
                forms::confirm_asked(w, cx, guild_core::asks::delete_event_confirm(&name), None, move |_, cx| {
                    let (sid, id) = (sid.clone(), id.clone());
                    app.update(cx, |a, cx| a.run(cx, move |c| async move { c.cancel_event(&sid, &id, true).await }));
                });
            }));
        }
        div()
            .p_4()
            .rounded(px(8.))
            .bg(t::chat())
            .border_1()
            .border_color(if e.status == "live" { t::green() } else { t::border() })
            .when(!active, |d| d.opacity(0.7))
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(status_color)
                    .child(tw::icon(status_icon, px(16.)).text_color(status_color))
                    .words(status_text)
                    .child(div().flex_1())
                    .children(lines.interested.map(|n| {
                        div().flex().items_center().gap_1().text_xs().font_weight(FontWeight::NORMAL).text_color(t::muted()).child(tw::icon("users", px(14.)).text_color(t::muted())).words(n)
                    })),
            )
            .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).when(e.status == "cancelled", |d| d.line_through()).words_line(&e.name, px(20.)))
            .when(!e.description.trim().is_empty(), |d| d.child(div().text_sm().text_color(t::text()).line_clamp(3).text_ellipsis().words(e.description.clone())))
            .when_some(place, |d, (icon, text)| d.child(div().flex().items_center().gap_1p5().text_sm().text_color(t::muted()).child(tw::icon(icon, px(14.)).text_color(t::muted())).words_line(&text, px(16.))))
            .child(
                div()
                    .pt_1p5()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    // On a line of its own where the buttons leave it no room.
                    .child(div().flex_auto().min_w(px(0.)).text_xs().text_color(t::faint()).words_line(&lines.created_by, px(14.)))
                    .child(manage)
                    .when(active, |d| d.child(interest)),
            )
            .into_any_element()
    }
}

pub struct EventForm {
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    start_date: Entity<InputState>,
    start_time: Entity<InputState>,
    end_date: Entity<InputState>,
    end_time: Entity<InputState>,
    location: Entity<InputState>,
    /// In this channel, or (None) at `location`.
    channel: Option<String>,
    channels: Vec<(String, String)>,
    error: Option<String>,
}

impl EventForm {
    fn spec(&self, cx: &App) -> Result<EventSpec, String> {
        let name = value(&self.name, cx);
        let start = to_ms(&value(&self.start_date, cx), &value(&self.start_time, cx)).ok_or_else(|| posts::start_typed(&like(21)))?;
        let (ed, et) = (value(&self.end_date, cx), value(&self.end_time, cx));
        let end = match (ed.is_empty(), et.is_empty()) {
            (true, true) => None,
            // Just a time: the same day it starts.
            (true, false) => Some(to_ms(&date_str(start, offset_at(start)), &et).ok_or_else(|| posts::end_typed(false, &like(23)))?),
            (false, _) => Some(to_ms(&ed, if et.is_empty() { "23:59" } else { &et }).ok_or_else(|| posts::end_typed(true, &like(23)))?),
        };
        let (location, description) = (value(&self.location, cx), self.description.read(cx).value().trim().to_string());
        // Core's rule and words, the phone's too (what typed dates mean is ours).
        if let Some(why) = guild_core::event_rules::problem(&name, &description, start, end, self.channel.as_deref(), &location) {
            return Err(why);
        }
        Ok(EventSpec {
            name,
            description,
            start,
            end,
            channel: self.channel.clone().map(ChannelId),
            location: self.channel.is_none().then_some(location),
        })
    }
}

impl Render for EventForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut wheres = div().flex().flex_wrap().gap_1();
        for (i, (id, name)) in self.channels.iter().cloned().enumerate() {
            let on = self.channel.as_ref() == Some(&id);
            wheres = wheres.child(chip(("ev-chan", i), name, on).on_click(cx.listener(move |f, _, _, cx| {
                f.channel = Some(id.clone());
                cx.notify()
            })));
        }
        // Core's words, drawn as this app's labels are: capitals.
        let w = ev::words();
        wheres = wheres.child(chip("ev-elsewhere", w.elsewhere, self.channel.is_none()).on_click(cx.listener(|f, _, _, cx| {
            f.channel = None;
            cx.notify()
        })));
        let pair = |of: &str, a: &Entity<InputState>, b: &Entity<InputState>| {
            div().flex().gap_2().child(div().flex_1().child(Input::new(a).aria_label(posts::date_box(of)))).child(div().flex_none().w(px(190.)).child(Input::new(b).aria_label(posts::time_box(of))))
        };
        div()
            .flex()
            .flex_col()
            .child(label(guild_core::lang::capitals(w.topic).to_string()))
            .child(Input::new(&self.name).aria_label(w.topic))
            .child(label(guild_core::lang::capitals(w.description).to_string()))
            .child(div().debug_selector(|| "event-description".into()).child(Textarea::new(&self.description).aria_label(w.description)))
            .child(label(guild_core::lang::capitals(w.start).to_string()))
            .child(pair(w.start, &self.start_date, &self.start_time))
            .child(label(guild_core::lang::capitals(w.end).to_string()))
            .child(pair(w.end, &self.end_date, &self.end_time))
            .child(label(guild_core::lang::capitals(w.where_).to_string()))
            .child(wheres)
            .when(self.channel.is_none(), |d| d.child(div().pt_2().child(Input::new(&self.location).aria_label(w.where_))))
            .child(div().pt_2().text_xs().text_color(t::faint()).words(w.note))
            .when_some(self.error.clone(), |d, e| d.child(div().pt_2().text_sm().text_color(t::danger_text()).words(e)))
    }
}

#[cfg(test)]
mod tests {
    use super::{date_str, local_secs, parse_date, parse_time, time_on, to_ms};

    #[test]
    fn dates_round_trip() {
        assert_eq!(parse_time("9:00 PM"), Some((21, 0)));
        assert_eq!(parse_time("12am"), Some((0, 0)));
        assert_eq!(parse_time("21:30"), Some((21, 30)));
        assert_eq!(parse_time("13pm"), None);
        assert_eq!(parse_date("12/20/2026"), Some((2026, 12, 20)));
        assert_eq!(parse_date("2026-12-20"), Some((2026, 12, 20)));
        // UTC-5: 9 PM local on Dec 20 is 02:00 UTC on Dec 21.
        let ms = (local_secs("2026-12-20", "9:00 PM").unwrap() + 5 * 3600) as u64 * 1000;
        assert_eq!(date_str(ms, -5 * 3600), "2026-12-20");
        assert_eq!(time_on(ms, -5 * 3600, true), "21:00");
        assert_eq!(time_on(ms, -5 * 3600, false), "9:00 PM");
        assert_eq!(date_str(ms, 0), "2026-12-21");
        // And back, in whatever zone this runs: the boxes read as typed.
        for (h, m) in [(0, 0), (0, 5), (9, 7), (12, 0), (12, 30), (23, 59)] {
            let ms = to_ms("2026-07-04", &format!("{h}:{m}")).unwrap();
            let off = super::offset_at(ms);
            assert_eq!(date_str(ms, off), "2026-07-04");
            for clock24 in [true, false] {
                assert_eq!(parse_time(&time_on(ms, off, clock24)), Some((h, m)));
            }
        }
    }
}
