//! Discord's scheduled events: the Events row atop the channel list, the
//! list (with Interested), the create and edit form, and a green
//! "Happening now" banner on a live event's channel. Times are local, each
//! with the UTC offset it has (crate::local_time), in core's words.

use super::*;
use crate::forms::{chip, input, label, value};
use gpui_kit::component::button::*;
use gpui_kit::component::{Sizable as _, WindowExt as _};
use guild_core::client::EventSpec;
use guild_core::ChannelId;

use crate::local_time::{offset_at, utc_of_local};
use guild_core::when::{days_from_civil, Local};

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
fn parse_time(s: &str) -> Option<(u32, u32)> {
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
fn to_ms(date: &str, time: &str) -> Option<u64> {
    utc_of_local(local_secs(date, time)?).filter(|ms| *ms > 0)
}

/// What the form's date and time boxes start with.
fn date_str(ms: u64, off: i32) -> String {
    let (y, m, d) = Local::new(ms, off).date();
    format!("{y}-{m:02}-{d:02}")
}

fn time_str(ms: u64, off: i32) -> String {
    let s = ((ms / 1000) as i64 + i64::from(off)).rem_euclid(86_400);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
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
        let upcoming = self.events.iter().filter(|e| e.status == "scheduled" || e.status == "live").count();
        let live = self.events.iter().any(|e| e.status == "live");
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
            .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(if upcoming == 1 { "1 Event".to_string() } else if upcoming > 0 { format!("{upcoming} Events") } else { "Events".to_string() }))
            .when(live, |d| d.child(div().px_1p5().rounded(px(8.)).bg(t::green()).text_xs().font_weight(FontWeight::BOLD).text_color(t::on_fill()).child("LIVE")))
            .on_click(cx.listener(|this, _, w, cx| this.open_events(w, cx)))
            .into_any_element()
    }

    pub(super) fn open_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        self.reload_events();
        let app = cx.entity();
        let list = cx.new(|cx| EventsList { _observe: cx.observe(&app, |_, _, cx| cx.notify()), app, sid });
        window.open_dialog(cx, move |d, _, _| d.title("Events").w(px(560.)).child(list.clone()));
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
                .child(div().font_weight(FontWeight::BOLD).text_color(t::green()).child("Happening now"))
                .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).child(tw::line(&e.name, px(16.))))
                .child(div().text_xs().text_color(t::muted()).child(SharedString::from(format!("{} interested", e.interested))))
                .child(Button::new("live-details").small().ghost().label("Details").on_click(cx.listener(|this, _, w, cx| this.open_events(w, cx))))
                .into_any_element(),
        )
    }

    pub(super) fn open_event_form(&mut self, existing: Option<EventView>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        // A new event starts at the next whole hour.
        let start = existing.as_ref().map(|e| e.start).unwrap_or_else(|| (notify::now_ms() / 3_600_000 + 1) * 3_600_000);
        let end = existing.as_ref().and_then(|e| e.end);
        let channels: Vec<(String, String)> =
            self.tree.categories.iter().flat_map(|c| c.channels.iter()).filter(|c| c.kind != "group" && c.kind != "dm").map(|c| (c.id.clone(), c.name.clone())).collect();
        let form = cx.new(|cx| EventForm {
            name: input(window, cx, "What's your event?", existing.as_ref().map(|e| e.name.as_str()).unwrap_or("")),
            description: input(window, cx, "Tell people a little more (optional)", existing.as_ref().map(|e| e.description.as_str()).unwrap_or("")),
            start_date: input(window, cx, "YYYY-MM-DD", &date_str(start, offset_at(start))),
            start_time: input(window, cx, "9:00 PM", &time_str(start, offset_at(start))),
            end_date: input(window, cx, "YYYY-MM-DD (optional)", &end.map(|e| date_str(e, offset_at(e))).unwrap_or_default()),
            end_time: input(window, cx, "HH:MM (optional)", &end.map(|e| time_str(e, offset_at(e))).unwrap_or_default()),
            location: input(window, cx, "Where is it? A place, a link…", existing.as_ref().and_then(|e| e.location.as_deref()).unwrap_or("")),
            channel: existing.as_ref().map(|e| e.channel.clone()).unwrap_or_else(|| channels.first().map(|c| c.0.clone())),
            channels,
            error: None,
        });
        let (app, editing) = (cx.entity(), existing.map(|e| e.id));
        let title = if editing.is_some() { "Edit Event" } else { "Create Event" };
        window.open_dialog(cx, move |d, _, _| {
            let (form2, app2, sid2, editing2) = (form.clone(), app.clone(), sid.clone(), editing.clone());
            let ok = Button::new("event-ok").primary().label(if editing.is_some() { "Save Event" } else { "Create Event" }).on_click(move |_, w, cx| {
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
                div().flex().justify_end().gap_2().pt_3().child(Button::new("event-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx))).child(ok),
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
        let upcoming = events.iter().filter(|e| e.status == "scheduled" || e.status == "live").count();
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
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child("No upcoming events"))
                    .child(div().text_sm().text_color(t::muted()).child(if can_create {
                        "Schedule one for a watch party, a meeting or a game night."
                    } else {
                        "When someone schedules one, it shows up here."
                    })),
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
                    .child(div().text_color(t::muted()).child(SharedString::from(match upcoming {
                        0 => "Nothing coming up".to_string(),
                        1 => "1 upcoming event".to_string(),
                        n => format!("{n} upcoming events"),
                    })))
                    .when(can_create, |d| {
                        d.child(Button::new("create-event").primary().small().label("Create Event").on_click(move |_, w, cx| app.update(cx, |a, cx| a.open_event_form(None, w, cx))))
                    }),
            )
            .child(list)
    }
}

impl EventsList {
    fn card(&self, i: usize, e: EventView, _cx: &mut Context<Self>) -> AnyElement {
        let (status_icon, status_text, status_color): (&str, String, Rgba) = match e.status.as_str() {
            "live" => ("radio", "Happening now".into(), t::green()),
            "ended" => ("calendar-check", format!("Ended · {}", crate::local_time::when_label(e.end.unwrap_or(e.start))), t::faint()),
            "cancelled" => ("calendar-x", "Cancelled".into(), t::danger()),
            _ => ("calendar", crate::local_time::when_label(e.start), t::muted()),
        };
        let place: Option<(&str, String)> = match (&e.channel_name, &e.location) {
            (Some(c), _) => Some(("hash", c.clone())),
            (None, Some(l)) if !l.trim().is_empty() => Some(("map-pin", l.clone())),
            _ => None,
        };
        let active = e.status == "scheduled" || e.status == "live";
        let (app, sid, id, me) = (self.app.clone(), self.sid.clone(), e.id.clone(), e.me_interested);
        let interest = Button::new(("interest", i)).small().label(if me { "✓ Interested" } else { "Interested" });
        let interest = if me { interest.primary() } else { interest.outline() };
        let interest = interest.on_click(move |_, _, cx| {
            let (sid, id) = (sid.clone(), id.clone());
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_interested(&sid, &id, !me).await }));
        });
        let mut manage = div().flex().gap_1();
        if e.can_manage {
            if active {
                let (app, e2) = (self.app.clone(), e.clone());
                manage = manage.child(Button::new(("edit-event", i)).small().ghost().label("Edit").on_click(move |_, w, cx| app.update(cx, |a, cx| a.open_event_form(Some(e2.clone()), w, cx))));
                let (app, sid, id, name) = (self.app.clone(), self.sid.clone(), e.id.clone(), e.name.clone());
                manage = manage.child(Button::new(("cancel-event", i)).small().ghost().label("Cancel Event").on_click(move |_, w, cx| {
                    let (app, sid, id) = (app.clone(), sid.clone(), id.clone());
                    forms::confirm(w, cx, "Cancel Event", format!("Cancel {name}? It stays in the list, marked cancelled, so people know."), None, "Cancel Event", move |_, cx| {
                        let (sid, id) = (sid.clone(), id.clone());
                        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.cancel_event(&sid, &id, false).await }));
                    });
                }));
            }
            let (app, sid, id, name) = (self.app.clone(), self.sid.clone(), e.id.clone(), e.name.clone());
            manage = manage.child(Button::new(("delete-event", i)).small().ghost().label("Delete").on_click(move |_, w, cx| {
                let (app, sid, id) = (app.clone(), sid.clone(), id.clone());
                forms::confirm(w, cx, "Delete Event", format!("Delete {name}? It's removed for everyone."), None, "Delete Event", move |_, cx| {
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
                    .child(SharedString::from(status_text))
                    .child(div().flex_1())
                    .child(div().flex().items_center().gap_1().text_xs().font_weight(FontWeight::NORMAL).text_color(t::muted()).child(tw::icon("users", px(14.)).text_color(t::muted())).child(SharedString::from(format!("{} interested", e.interested)))),
            )
            .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).when(e.status == "cancelled", |d| d.line_through()).child(tw::line(&e.name, px(20.))))
            .when(!e.description.trim().is_empty(), |d| d.child(div().text_sm().text_color(t::text()).line_clamp(3).text_ellipsis().child(SharedString::from(e.description.clone()))))
            .when_some(place, |d, (icon, text)| d.child(div().flex().items_center().gap_1p5().text_sm().text_color(t::muted()).child(tw::icon(icon, px(14.)).text_color(t::muted())).child(tw::line(&text, px(16.)))))
            .child(
                div()
                    .pt_1p5()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.)).text_xs().text_color(t::faint()).child(tw::line(&format!("Created by {}", e.creator_name), px(14.))))
                    .child(manage)
                    .when(active, |d| d.child(interest)),
            )
            .into_any_element()
    }
}

pub struct EventForm {
    name: Entity<InputState>,
    description: Entity<InputState>,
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
        if name.is_empty() {
            return Err("Give the event a name.".into());
        }
        let start = to_ms(&value(&self.start_date, cx), &value(&self.start_time, cx)).ok_or("Start: use a date like 2026-12-20 and a time like 9:00 PM.")?;
        let (ed, et) = (value(&self.end_date, cx), value(&self.end_time, cx));
        let end = match (ed.is_empty(), et.is_empty()) {
            (true, true) => None,
            // Just a time: the same day it starts.
            (true, false) => Some(to_ms(&date_str(start, offset_at(start)), &et).ok_or("End: use a time like 11:00 PM.")?),
            (false, _) => Some(to_ms(&ed, if et.is_empty() { "23:59" } else { &et }).ok_or("End: use a date like 2026-12-20 and a time like 11:00 PM.")?),
        };
        if end.is_some_and(|e| e <= start) {
            return Err("The event has to end after it starts.".into());
        }
        let location = value(&self.location, cx);
        if self.channel.is_none() && location.is_empty() {
            return Err("Say where it is: pick a channel, or type a place.".into());
        }
        Ok(EventSpec {
            name,
            description: value(&self.description, cx),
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
            wheres = wheres.child(chip(("ev-chan", i), format!("#{name}"), on).on_click(cx.listener(move |f, _, _, cx| {
                f.channel = Some(id.clone());
                cx.notify()
            })));
        }
        wheres = wheres.child(chip("ev-elsewhere", "Somewhere else", self.channel.is_none()).on_click(cx.listener(|f, _, _, cx| {
            f.channel = None;
            cx.notify()
        })));
        let pair = |a: &Entity<InputState>, b: &Entity<InputState>| div().flex().gap_2().child(div().flex_1().child(Input::new(a))).child(div().w(px(150.)).child(Input::new(b)));
        div()
            .flex()
            .flex_col()
            .child(label("EVENT TOPIC"))
            .child(Input::new(&self.name))
            .child(label("DESCRIPTION"))
            .child(Input::new(&self.description))
            .child(label("START DATE AND TIME"))
            .child(pair(&self.start_date, &self.start_time))
            .child(label("END DATE AND TIME (OPTIONAL)"))
            .child(pair(&self.end_date, &self.end_time))
            .child(label("WHERE"))
            .child(wheres)
            .when(self.channel.is_none(), |d| d.child(div().pt_2().child(Input::new(&self.location))))
            .child(div().pt_2().text_xs().text_color(t::faint()).child("Times are your local time. Members who mark it Interested get a notification when it starts."))
            .when_some(self.error.clone(), |d, e| d.child(div().pt_2().text_sm().text_color(t::danger_text()).child(SharedString::from(e))))
    }
}

#[cfg(test)]
mod tests {
    use super::{date_str, local_secs, parse_date, parse_time, time_str};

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
        assert_eq!(time_str(ms, -5 * 3600), "21:00");
        assert_eq!(date_str(ms, 0), "2026-12-21");
        // And back, in whatever zone this runs: the boxes read as typed.
        let back = super::to_ms("2026-07-04", "12:00").unwrap();
        assert_eq!((date_str(back, super::offset_at(back)), time_str(back, super::offset_at(back))), ("2026-07-04".into(), "12:00".into()));
    }
}
