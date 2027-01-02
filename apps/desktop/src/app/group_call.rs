//! Group calls and voice channels (Discord's): a voice channel's Signal
//! group has a call that's always there to join, and clicking the channel
//! joins it; who's in it shows under the channel. Other Signal groups
//! (group chats like "Family") get a Start / Join call button. One call at
//! a time; clicking another voice channel switches, as Discord does.

use super::*;
use guild_core::chat_pages::calls::WORDS;
use guild_core::calls::words::place_label;
use guild_core::calls::{CallInput, CallPerson, GroupCallPhase, VideoFrom};

/// How often a server's voice channels are looked into (each look is a
/// request to Signal's call server).
pub(super) const PEEK_EVERY: Duration = Duration::from_millis(guild_core::calls::PEEK_EVERY_MS);

/// A group call that ended other than by our leaving: why, for a moment.
pub(super) struct GroupEnded {
    pub group: GroupId,
    pub text: String,
    pub at: Instant,
}

impl GuildApp {
    /// A call's on: a 1:1 call (ringing us too) or a group's.
    pub(super) fn in_any_call(&self) -> bool {
        self.call.state.direct.live.is_some() || self.call.state.live.is_some()
    }

    /// The channel (and server) or group a group call is for.
    pub(super) fn call_place(&self, g: &GroupId) -> (String, Option<String>, Option<ServerId>) {
        // A call link's room: no group, just the link's name.
        if let Some(l) = self.call.links.get(g) {
            return (guild_core::calls::words::link_title(&l.name), None, None);
        }
        if let Some(sid) = self.client.server_of_group(g) {
            if let Some(m) = self.client.manifest(&sid) {
                if let Some(ch) = m.channels.iter().find(|c| c.group.id == *g) {
                    return (ch.name.clone(), Some(m.name.clone()), Some(sid));
                }
            }
        }
        let title = self.client.group_info(g).map(|i| i.title).filter(|t| !t.is_empty()).unwrap_or_else(|| place_label("", None));
        (title, None, None)
    }

    /// Our group call is over (core said): its view and video go, why it
    /// ended shows for a moment, and we look at who's left in it.
    pub(super) fn group_call_over(&mut self, group: GroupId, words: Option<String>, cx: &mut Context<Self>) {
        if self.call.view == Some(group) {
            self.call.view = None;
        }
        self.call_video_over(cx);
        if let Some(text) = words {
            self.call.group_ended = Some(GroupEnded { group, text, at: Instant::now() });
        }
        // A call link's room isn't a group to look into.
        if !self.call.links.contains_key(&group) {
            self.peek_groups(vec![group], cx);
        }
    }

    /// Who's in the group call changed: video turned off (or gone) loses
    /// its last picture.
    pub(super) fn on_group_people(&mut self, people: &[CallPerson]) {
        let showing: HashSet<u32> = people.iter().filter(|p| p.video).map(|p| p.demux).collect();
        self.call.video.forget(|f| matches!(f, video::Feed::Them(VideoFrom::Device(d)) if !showing.contains(d)));
    }

    /// Whether a call has a view of its own (a voice or stage channel's, or
    /// a call link's), rather than showing at the top of a chat.
    pub(super) fn call_has_view(&self, g: &GroupId) -> bool {
        if self.call.links.contains_key(g) {
            return true;
        }
        let Some(m) = self.client.server_of_group(g).and_then(|sid| self.client.manifest(&sid)) else { return false };
        m.channels.iter().find(|c| c.group.id == *g).is_some_and(|c| matches!(c.kind, guild_core::ChannelKind::Voice | guild_core::ChannelKind::Stage))
    }

    /// Join a group's call: a voice channel's, or a group chat's (`ring`:
    /// ring its members once we're in). In another group call, core
    /// leaves it first (Discord's switch); a stage's audience joins muted.
    pub(super) fn join_group_call_ringing(&mut self, g: GroupId, ring: bool, cx: &mut Context<Self>) {
        if self.call.engine.is_none() {
            return;
        }
        let stage = self.stage_of(&g);
        self.group_input(CallInput::Join { group: g, stage, ring }, cx);
    }

    pub(super) fn join_group_call(&mut self, g: GroupId, cx: &mut Context<Self>) {
        self.join_group_call_ringing(g, false, cx);
    }

    pub(super) fn leave_group_call(&mut self, cx: &mut Context<Self>) {
        self.group_input(CallInput::Leave, cx);
    }

    /// Mute in a group call (a stage's audience can't unmute: core says so).
    pub(super) fn toggle_group_mute(&mut self, cx: &mut Context<Self>) {
        self.group_input(CallInput::ToggleMute, cx);
    }

    /// Look into groups' calls (who's there), one request each, skipping
    /// any already being asked, the call we're in, and any whose looks
    /// keep failing until their wait is over.
    pub(super) fn peek_groups(&mut self, groups: Vec<GroupId>, cx: &mut Context<Self>) {
        let Some(engine) = self.call.engine.clone() else { return };
        for g in groups {
            let key = g.to_base64();
            let resting = self.call.peek_failed.get(&key).is_some_and(|(n, at)| at.elapsed() < Duration::from_millis(guild_core::calls::peek_wait_ms(*n)));
            if resting || self.call.state.live.as_ref().is_some_and(|l| l.group == g) || !self.call.peeking.insert(key.clone()) {
                continue;
            }
            let e = engine.clone();
            let h = self.rt.spawn(async move { e.peek_group(&g).await });
            cx.spawn(async move |this, cx| {
                let r = h.await;
                let _ = this.update(cx, |app, cx| {
                    app.call.peeking.remove(&key);
                    match r {
                        Ok(Ok(people)) => {
                            app.call.peek_failed.remove(&key);
                            app.call.seen.insert(key, people);
                        }
                        // Not ours to see (or the server didn't say): as it was.
                        Ok(Err(e)) => {
                            tracing::debug!("peek at a group call failed: {e}");
                            let failed = app.call.peek_failed.entry(key).or_insert((0, Instant::now()));
                            *failed = (failed.0.saturating_add(1), Instant::now());
                        }
                        Err(_) => {}
                    }
                    cx.notify()
                });
            })
            .detach();
        }
    }

    /// The voice channels of the server in view.
    fn voice_groups_here(&self) -> Vec<GroupId> {
        if self.selected_server == HOME {
            return vec![];
        }
        self.tree.categories.iter().flat_map(|c| c.channels.iter()).filter(|c| matches!(c.kind.as_str(), "voice" | "stage") && c.joined).filter_map(|c| group_id(&c.group).ok()).collect()
    }

    /// Each second: look into the server's voice channels when it opens and
    /// every 30 s while the window's in front; the same for an open group
    /// chat.
    pub(super) fn group_call_tick(&mut self, cx: &mut Context<Self>) {
        if self.call.group_ended.as_ref().is_some_and(|e| e.at.elapsed() >= Duration::from_secs(3)) {
            self.call.group_ended = None;
            cx.notify();
        }
        if self.call.engine.is_none() {
            return;
        }
        let due = |last: &Option<(String, Instant)>, key: &str, active: bool| match last {
            Some((k, at)) if k == key => active && at.elapsed() >= PEEK_EVERY,
            _ => true,
        };
        if self.selected_server != HOME {
            let key = self.selected_server.clone();
            if due(&self.call.peeked, &key, self.window_active) {
                self.call.peeked = Some((key, Instant::now()));
                let groups = self.voice_groups_here();
                self.peek_groups(groups, cx);
            }
        }
        let chat = self.current_channel().filter(|c| c.kind == "group" && c.joined).map(|c| c.group.clone());
        if let Some(key) = chat {
            if due(&self.call.peeked_chat, &key, self.window_active) {
                self.call.peeked_chat = Some((key.clone(), Instant::now()));
                if let Ok(g) = group_id(&key) {
                    self.peek_groups(vec![g], cx);
                }
            }
        }
    }

    /// Who's in a voice channel's call, under it in the sidebar: live
    /// while we're in it (us first), else as last looked.
    pub(super) fn render_voice_people(&mut self, group_b64: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let me = self.client.me();
        // Who, muted, camera on, sharing a screen, hand up.
        let local = self.call.local.as_ref().map(|l| l.screen);
        // Deafened: only ever us (Signal's calls don't say it of others).
        let mut deaf = None;
        let people: Vec<(Aci, bool, bool, bool, bool)> = match self.call.state.live.as_ref().filter(|l| l.group.to_base64() == group_b64) {
            Some(l) => {
                deaf = l.mute.deafened().then(|| me.clone());
                std::iter::once((me.clone(), l.mute.mic_off(), local == Some(false), local == Some(true), self.call.state.hands.contains(&me)))
                    .chain(l.people.iter().filter(|p| p.who != me).map(|p| (p.who.clone(), p.muted, p.video && !p.presenting, p.presenting, self.call.state.hands.contains(&p.who))))
                    .collect()
            }
            None => self.call.seen.get(group_b64).map(|v| v.iter().map(|a| (a.clone(), false, false, false, false)).collect()).unwrap_or_default(),
        };
        if people.is_empty() {
            return None;
        }
        let mut list = div().flex().flex_col().pb_1();
        for (who, muted, camera, live, hand) in people {
            let name = if who == me { self.client.display_name(&me) } else { self.client.display_name(&who) };
            // Talking: Discord's green ring around them.
            let talking = self.talking(&who) && self.call.state.live.as_ref().is_some_and(|l| l.group.to_base64() == group_b64);
            let face = div()
                .relative()
                .flex_none()
                .child(self.face(&who.0, &name, 22., cx))
                .when(talking, |d| d.child(div().absolute().top(px(-3.)).left(px(-3.)).size(px(28.)).rounded_full().border_2().border_color(t::green())));
            list = list.child(
                div()
                    .h(px(30.))
                    .pl(px(36.))
                    .pr_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(face)
                    .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::muted()).words_line(&name, px(14.)))
                    .when(hand, |d| d.child(tw::emoji("✋", px(14.))))
                    .when(live, |d| d.child(call_view::live_badge(true)))
                    .when(camera, |d| d.child(tw::icon("video", px(14.)).text_color(t::muted())))
                    .when(muted, |d| d.child(tw::icon("mic-off", px(14.)).text_color(t::danger_text())))
                    .when(deaf.as_ref() == Some(&who), |d| d.child(tw::icon("headphone-off", px(14.)).text_color(t::danger_text()))),
            );
        }
        Some(list.into_any_element())
    }

    /// A group chat's (or a voice channel's chat's) header button: Start
    /// call, Join call when someone's in it, In call when we are. None once
    /// its Signal group has ended.
    pub(super) fn render_group_call_button(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !matches!(ch.kind.as_str(), "group" | "voice" | "stage") || !ch.joined || ch.request || ch.blocked || ch.ended {
            return None;
        }
        if self.call.engine.is_none() {
            return self.render_calls_gap(cx);
        }
        let g = group_id(&ch.group).ok()?;
        let here = self.call.state.live.as_ref().is_some_and(|l| l.group == g);
        let busy = self.in_any_call() && !here;
        // Core's words, tip and what it does (the phone's too), with who's
        // in its call that we know of.
        let people = self.call.seen.get(&ch.group).map_or(0, |p| p.len());
        let b = guild_core::stage_words::call_button(&ch.kind, &ch.name, here, people, busy);
        let icon = match (here, ch.kind.as_str()) {
            (true, _) => "audio-lines",
            (false, "voice") => "volume-2",
            (false, "stage") => "radio-tower",
            _ => "phone",
        };
        let (label, tip, green) = (b.label, b.tip, b.green);
        let said = label.clone();
        let btn = div()
            .id("group-call-btn")
            .debug_selector(move || format!("call-button-{said}"))
            .h(px(28.))
            .px_2p5()
            .flex_none()
            .flex()
            .items_center()
            .gap_1p5()
            .rounded(px(4.))
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .when(green, |d| d.bg(rgb(0x248046)).text_color(t::on_fill()).hover(|s| s.bg(rgb(0x1a6334))))
            .when(!green && !here, |d| d.bg(t::hover_strong()).text_color(t::text()).hover(|s| s.bg(t::selected())))
            .when(here, |d| d.text_color(t::green()))
            .tooltip_text(tip)
            .child(tw::icon(icon, px(16.)).text_color(if green { t::on_fill() } else if here { t::green() } else { t::muted() }))
            .when(!self.tight_header(), |d| d.child(label.clone()));
        // Starting a group chat's call: it can ring the members.
        let start = b.action == "start";
        let toggle = if start { self.render_ring_toggle(&g, cx) } else { None };
        let btn = match b.action {
            "none" => btn.opacity(0.4).into_any_element(),
            "start" => btn.cursor_pointer().says(label).on_click(cx.listener(move |this, _, _, cx| this.start_group_call(g.clone(), cx))).into_any_element(),
            // Back to the call's view.
            "open" => btn.cursor_pointer().says(label).on_click(cx.listener(move |this, _, _, cx| this.open_call_view(g.clone(), cx))).into_any_element(),
            _ => btn.cursor_pointer().says(label).on_click(cx.listener(move |this, _, _, cx| this.join_group_call(g.clone(), cx))).into_any_element(),
        };
        Some(match toggle {
            Some(t) => div().flex().items_center().gap_1().child(t).child(btn).into_any_element(),
            None => btn,
        })
    }

    /// The panel above your name in a group call: "Voice connected", where,
    /// Mute and Leave.
    pub(super) fn render_group_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = || div().px_2().py_2().bg(t::panel()).border_b_1().border_color(t::border()).flex().flex_col().gap_1();
        if let Some(l) = self.call.state.live.as_ref() {
            let (g, muted, deaf) = (l.group.clone(), l.mute.mic_off(), l.mute.deafened());
            let status = guild_core::calls::screen::group_status(&l.phase);
            let color = if l.phase == GroupCallPhase::Joined { t::green() } else { t::warning() };
            let (channel, server, sid) = self.call_place(&g);
            let place = place_label(&channel, server.as_deref());
            let ctl = |id: &'static str, icon: &'static str, tip: &'static str, on: bool| {
                div()
                    .id(id)
                    .size(px(32.))
                    .flex_none()
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(on, |d| d.bg(rgba(0xda373c33)).hover(|s| s.bg(rgba(0xda373c55))))
                    .when(!on, |d| d.hover(|s| s.bg(t::hover_strong())))
                    .says_tip(tip)
                    .child(tw::icon(icon, px(18.)).text_color(if on { t::danger_text() } else { t::text() }))
            };
            // A voice or stage channel, or a call link: the call view opens;
            // a group chat: the chat, with the call at its top.
            let has_view = self.call_has_view(&g);
            let open = (sid.map(|s| s.0), g.to_base64(), g.clone());
            let video_row = self.render_panel_video(cx);
            let asking = self.render_asking_line(cx);
            let deafen_btn = self.can_deafen().then(|| {
                let (icon, tip) = deafen::deafen_look(deaf);
                ctl("group-deafen", icon, tip, deaf).on_click(cx.listener(|this, _, _, cx| this.toggle_deafen(cx)))
            });
            return Some(
                panel()
                    // A line of its own, as in a 1:1 call's panel: beside
                    // three buttons it doesn't fit.
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color)
                            .child(div().flex_none().child(tw::icon("audio-lines", px(16.)).text_color(color)))
                            .child(div().flex_1().min_w(px(0.)).child(status)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .id("group-call-place")
                                            .min_w(px(0.))
                                            .text_xs()
                                            .text_color(t::muted())
                                            .cursor_pointer()
                                            .hover(|s| s.underline().text_color(t::text()))
                                            .child(tw::line(&place, px(14.)))
                                            .says_tip(if has_view { guild_core::stage_words::OPEN_CALL.text() } else { WORDS.open_chat.text() })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if !this.call.links.contains_key(&open.2) {
                                                    this.navigate(open.0.clone(), open.1.clone(), cx);
                                                }
                                                if has_view {
                                                    this.open_call_view(open.2.clone(), cx);
                                                }
                                            })),
                                    ),
                            )
                            .child(ctl("group-mute", if muted { "mic-off" } else { "mic" }, if muted { WORDS.unmute.text() } else { WORDS.mute.text() }, muted).on_click(cx.listener(|this, _, _, cx| this.toggle_group_mute(cx))))
                            .children(deafen_btn)
                            .child(
                                div()
                                    .id("group-leave")
                                    .size(px(32.))
                                    .flex_none()
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t::hover_strong()))
                                    .child(tw::icon("phone-off", px(18.)).text_color(t::text()))
                                    .says_tip(WORDS.leave.text())
                                    .on_click(cx.listener(|this, _, _, cx| this.leave_group_call(cx))),
                            ),
                    )
                    .children(asking)
                    .children(video_row)
                    .into_any_element(),
            );
        }
        let e = self.call.group_ended.as_ref()?;
        let (channel, server, _) = self.call_place(&e.group);
        Some(
            panel()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t::danger_text())
                        .child(tw::icon("phone-off", px(16.)).text_color(t::danger_text()))
                        .words(e.text.clone()),
                )
                .child(div().text_xs().text_color(t::faint()).words_line(&place_label(&channel, server.as_deref()), px(14.)))
                .into_any_element(),
        )
    }

    /// Join a channel's call by its name (the shots do).
    #[allow(dead_code)]
    pub fn debug_join_voice(&mut self, channel: &str, cx: &mut Context<Self>) {
        if let Some(g) = self.debug_group_of(channel) {
            self.join_group_call(g, cx);
        }
    }
    #[allow(dead_code)]
    pub fn debug_leave_voice(&mut self, cx: &mut Context<Self>) {
        self.leave_group_call(cx);
    }
    /// Look into the server's voice channels and the open group chat now.
    #[allow(dead_code)]
    pub fn debug_peek_now(&mut self, cx: &mut Context<Self>) {
        self.call.peeked = None;
        self.call.peeked_chat = None;
        self.group_call_tick(cx);
    }
    #[allow(dead_code)]
    pub fn debug_group_call_phase(&self) -> Option<String> {
        self.call.state.live.as_ref().map(|l| format!("{:?}", l.phase))
    }
}
