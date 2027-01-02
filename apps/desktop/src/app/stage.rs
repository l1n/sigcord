//! Stage channels (Discord's): a voice channel where only those on the
//! stage talk. Who's on it is kept in the server's manifest; everyone else
//! in its call listens, muted, and may raise a hand. Moderators invite
//! people up, move them to the audience and end the stage, and their app
//! asks any listener who talks to mute.

use super::*;
use guild_core::chat_pages::calls::WORDS;
use guild_core::stage_words as sw;
use guild_core::calls::CallInput;
use guild_core::{ChannelId, ChannelKind, Visibility};

/// A stage channel, as its server says now.
pub(super) struct StageInfo {
    pub server: ServerId,
    pub channel: ChannelId,
    /// On the stage (ACIs).
    pub speakers: Vec<String>,
    /// We may invite people up and move them down.
    pub moderator: bool,
}

/// A stage's buttons in place of the call's: a hand to raise, and Mute
/// (which listeners can't use).
pub(super) struct StageButtons {
    pub hand: Option<AnyElement>,
    pub mute: AnyElement,
    pub leave: AnyElement,
}

impl GuildApp {
    /// The stage channel whose call `g` is (None: not a stage).
    pub(super) fn stage_info(&self, g: &GroupId) -> Option<StageInfo> {
        let sid = self.client.server_of_group(g)?;
        let gb = g.to_base64();
        let find = |tree: &ChannelTree| tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.group == gb).cloned();
        let ch = if self.server_id().as_ref() == Some(&sid) { find(&self.tree) } else { find(&self.client.channels(&sid.0)) }?;
        (ch.kind == "stage").then(|| StageInfo { server: sid, channel: ChannelId(ch.id.clone()), speakers: ch.speakers.clone(), moderator: ch.stage_moderator })
    }

    pub(super) fn stage_kind(&self, g: &GroupId) -> bool {
        self.stage_info(g).is_some()
    }

    /// The stage we're on, if the call we're in is one, and whether we're
    /// speaking.
    fn our_stage(&self) -> Option<(StageInfo, bool)> {
        let info = self.stage_info(&self.call.state.live.as_ref()?.group)?;
        let speaking = info.speakers.contains(&self.client.me().0);
        Some((info, speaking))
    }

    /// A word about the call, for a moment.
    pub(super) fn show_call_note(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.call.note = Some((text.into(), Instant::now()));
        cx.notify();
    }

    fn toggle_hand(&mut self, cx: &mut Context<Self>) {
        self.group_input(CallInput::ToggleHand, cx);
    }

    /// Onto the stage, or down to the audience.
    fn set_speaker(&mut self, who: Aci, on: bool, cx: &mut Context<Self>) {
        let Some((info, _)) = self.our_stage() else { return };
        let (sid, ch) = (info.server, info.channel);
        self.run(cx, move |c| async move { c.set_speaker(&sid, &ch, &who, on).await });
    }

    /// End Stage asks first (core's question, the phone's too), then ends
    /// it and leaves the call, as Discord's disconnects everyone (we can
    /// only take ourselves out); the phone hung up and the desktop stayed.
    fn end_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((info, _)) = self.our_stage() else { return };
        let (sid, ch, app) = (info.server, info.channel, cx.entity());
        crate::forms::confirm_asked(window, cx, guild_core::asks::end_stage_confirm(), None, move |_, cx| {
            let (sid, ch) = (sid.clone(), ch.clone());
            app.update(cx, |a, cx| {
                a.run(cx, move |c| async move { c.end_stage(&sid, &ch).await });
                a.leave_group_call(cx);
            });
        });
    }

    /// A stage's buttons: listeners raise a hand and can't unmute.
    pub(super) fn stage_controls(&mut self, cx: &mut Context<Self>) -> Option<StageButtons> {
        let (_, speaking) = self.our_stage()?;
        let muted = self.call.state.live.as_ref().is_some_and(|l| l.mute.mic_off());
        let up = self.call.state.hands.contains(&self.client.me());
        let round = |id: &'static str, icon: &'static str, lit: bool, off: bool| {
            let (bg, hover, fg) = if lit {
                (rgb(0xf2f3f5), rgb(0xdbdee1), rgb(0x111214))
            } else if off {
                (rgb(0x3a1f22), rgb(0x4a2629), rgb(0xf23f43))
            } else {
                (rgb(0x2b2d31), rgb(0x3a3c42), rgb(0xf2f3f5))
            };
            div().id(id).size(px(48.)).flex_none().rounded_full().bg(bg).flex().items_center().justify_center().cursor_pointer().hover(move |s| s.bg(hover)).child(tw::icon(icon, px(22.)).text_color(fg))
        };
        let hand = (!speaking).then(|| {
            round("stage-hand", "hand", up, false).says_tip(if up { sw::LOWER_HAND.text() } else { sw::RAISE_HAND.text() }).on_click(cx.listener(|this, _, _, cx| this.toggle_hand(cx))).into_any_element()
        });
        let mute = if speaking {
            round("call-mic", if muted { "mic-off" } else { "mic" }, false, muted).says_tip(if muted { WORDS.unmute.text() } else { WORDS.mute.text() }).on_click(cx.listener(|this, _, _, cx| this.toggle_group_mute(cx))).into_any_element()
        } else {
            div()
                .id("call-mic")
                .size(px(48.))
                .flex_none()
                .rounded_full()
                .bg(rgb(0x2b2d31))
                .opacity(0.4)
                .flex()
                .items_center()
                .justify_center()
                .tooltip_text(sw::AUDIENCE_NOTE.text())
                .child(tw::icon("mic-off", px(22.)).text_color(rgb(0xf2f3f5)))
                .into_any_element()
        };
        let leave = div()
            .id("call-leave")
            .size(px(48.))
            .flex_none()
            .rounded_full()
            .bg(rgb(0xda373c))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0xa12828)))
            .child(tw::icon("phone-off", px(22.)).text_color(rgb(0xffffff)))
            .says_tip(sw::LEAVE.text())
            .on_click(cx.listener(|this, _, _, cx| this.leave_group_call(cx)))
            .into_any_element();
        Some(StageButtons { hand, mute, leave })
    }

    /// The call view's header on a stage: step down, and (moderators) End
    /// Stage.
    pub(super) fn render_stage_header_tools(&mut self, g: &GroupId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let info = self.stage_info(g)?;
        let me = self.client.me();
        let speaking = info.speakers.contains(&me.0);
        let pill = |id: &'static str, label: &'static str, danger: bool| {
            div()
                .id(id)
                .h(px(30.))
                .px_2p5()
                .flex()
                .items_center()
                .rounded(px(4.))
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(danger, |d| d.border_1().border_color(rgb(0xda373c)).text_color(t::danger_text()).hover(|s| s.bg(rgba(0xda373c33))))
                .when(!danger, |d| d.bg(t::hover_strong()).text_color(t::text()).hover(|s| s.bg(t::selected())))
                .child(label)
                .says(label)
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(speaking, |d| d.child(pill("stage-step-down", sw::MOVE_TO_AUDIENCE.text(), false).on_click(cx.listener(move |this, _, _, cx| this.set_speaker(me.clone(), false, cx)))))
                .when(info.moderator, |d| d.child(pill("stage-end", sw::END_STAGE.text(), true).on_click(cx.listener(|this, _, w, cx| this.end_stage(w, cx)))))
                .into_any_element(),
        )
    }

    /// A stage's people: speakers as tiles, then the audience (hands up
    /// first, with Invite to Speak for moderators).
    pub(super) fn render_stage_people(&mut self, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some((info, _)) = self.our_stage() else { return div().into_any_element() };
        let me = self.client.me();
        // Core's order (the phone's too): speakers, then the audience with
        // hands up first, in the order they went up.
        let s = &self.call.state;
        let row = |who: Aci| {
            let muted = if who == me { s.live.as_ref().is_some_and(|l| l.mute.mic_off()) } else { s.live.as_ref().is_some_and(|l| l.people.iter().any(|p| p.who == who && p.muted)) };
            let hand = s.hands.contains(&who);
            (who, muted, hand)
        };
        let (on, off) = s.stage_order();
        let speakers: Vec<(Aci, bool, bool)> = on.into_iter().map(row).collect();
        let audience: Vec<(Aci, bool, bool)> = off.into_iter().map(row).collect();
        let heading = |text: String| div().w_full().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(text);
        // Speakers: the call's tiles, only theirs.
        let top_h = (h * 0.58).max(120.);
        let mut stage = div().w(px(w)).flex().flex_col().items_center().gap(px(8.));
        // Core's headings and empty stage, the phone's too.
        let lines = sw::lines(speakers.len(), audience.len(), audience.iter().filter(|a| a.2).count(), info.moderator);
        stage = stage.child(heading(lines.speakers));
        if speakers.is_empty() {
            stage = stage.child(div().h(px(top_h - 24.)).flex().items_center().text_sm().text_color(t::muted()).words(lines.empty));
        } else {
            let (cols, tw, th) = call_view::fit_tiles(speakers.len(), w, top_h - 24., 8.);
            let local = self.call.local.as_ref().map(|l| l.screen);
            let people = self.call.state.live.as_ref().map(|l| l.people.clone()).unwrap_or_default();
            for row in speakers.chunks(cols) {
                let mut r = div().flex().gap(px(8.)).justify_center();
                for (who, muted, _) in row {
                    let (feed, presenting) = if *who == me {
                        (local.map(|_| video::Feed::Mine), local == Some(true))
                    } else {
                        let p = people.iter().find(|p| &p.who == who);
                        (p.filter(|p| p.video).map(|p| video::Feed::Them(guild_core::calls::VideoFrom::Device(p.demux))), p.is_some_and(|p| p.presenting))
                    };
                    let tile = self.render_speaker_tile(who, *muted, feed, presenting, tw, th, info.moderator, cx);
                    r = r.child(tile);
                }
                stage = stage.child(r);
            }
        }
        // The audience.
        let mut crowd = div().w(px(w)).flex().flex_wrap().justify_center().gap_3();
        for (i, (who, _, hand)) in audience.iter().enumerate() {
            let name = self.client.display_name(who);
            let face = self.face(&who.0, &name, 48., cx);
            let invite = (info.moderator && *hand).then(|| {
                let label = sw::move_label(false, *who == me);
                let who = who.clone();
                div()
                    .id(("stage-invite", i))
                    .mt_1()
                    .whitespace_nowrap()
                    .px_2()
                    .py_0p5()
                    .rounded(px(4.))
                    .bg(rgb(0x248046))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(0xffffff))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0x1a6334)))
                    .child(label)
                    .says(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_speaker(who.clone(), true, cx)))
            });
            crowd = crowd.child(
                div()
                    // Wider where its button's words are.
                    .min_w(px(112.))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(div().relative().child(face).when(*hand, |d| d.child(div().absolute().top(px(-6.)).right(px(-8.)).child(tw::emoji("✋", px(20.))))))
                    .child(div().max_w(px(92.)).text_xs().text_color(t::text()).words_line(&name, px(14.)))
                    .children(invite),
            );
        }
        let listeners = lines.audience;
        div()
            .w(px(w))
            .h(px(h))
            .flex()
            .flex_col()
            .gap_4()
            .child(stage)
            .child(div().w(px(w)).flex().flex_col().items_center().child(heading(listeners)).child(crowd))
            .into_any_element()
    }

    /// A speaker's tile; moderators can move them to the audience.
    #[allow(clippy::too_many_arguments)]
    fn render_speaker_tile(&mut self, who: &Aci, muted: bool, feed: Option<video::Feed>, presenting: bool, w: f32, h: f32, moderator: bool, cx: &mut Context<Self>) -> AnyElement {
        let pic = feed.as_ref().and_then(|f| self.picture(f));
        let name = self.client.display_name(who);
        let tint = avatar_color(&who.0);
        let dark = Rgba { r: tint.r * 0.42, g: tint.g * 0.42, b: tint.b * 0.42, a: 1.0 };
        let face = self.face(&who.0, &name, (h * 0.38).clamp(24., 96.), cx);
        let inner = div().absolute().top_0().left_0().size_full().rounded(px(8.)).overflow_hidden().flex().items_center().justify_center();
        let inner = match pic {
            Some(p) => inner.bg(rgb(0x000000)).child(img(p).size_full().object_fit(if presenting { ObjectFit::Contain } else { ObjectFit::Cover })),
            None => inner.bg(dark).child(face),
        };
        let down = (moderator && *who != self.client.me()).then(|| {
            let who = who.clone();
            let gid: SharedString = format!("stage-down-{}", who.0).into();
            div()
                .id(gid)
                .absolute()
                .top(px(6.))
                .right(px(6.))
                .px_1p5()
                .py_0p5()
                .rounded(px(4.))
                .bg(rgba(0x000000b0))
                .text_xs()
                .text_color(rgb(0xffffff))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0x000000e0)))
                .child(sw::MOVE_TO_AUDIENCE.text())
                .says(sw::MOVE_TO_AUDIENCE.text())
                .on_click(cx.listener(move |this, _, _, cx| this.set_speaker(who.clone(), false, cx)))
        });
        let label = div()
            .absolute()
            .left(px(6.))
            .bottom(px(6.))
            .h(px(24.))
            .px_1p5()
            .rounded(px(4.))
            .bg(rgba(0x000000a6))
            .flex()
            .items_center()
            .gap_1()
            .text_xs()
            .text_color(rgb(0xffffff))
            .when(muted, |d| d.child(tw::icon("mic-off", px(12.)).text_color(rgb(0xf23f43))))
            .when(*who == self.client.me() && self.deafened(), |d| d.child(tw::icon("headphone-off", px(12.)).text_color(rgb(0xf23f43))))
            .words_line(&name, px(14.));
        let floats = self.render_floats(who, (h * 0.8).max(110.), cx);
        let ring = self.talking(who).then(call_view::speaking_ring);
        div().relative().flex_none().w(px(w)).h(px(h)).child(inner).children(ring).child(label).children(down).children(floats).into_any_element()
    }

    /// Make a stage channel in the server's Voice category (the shots do).
    #[allow(dead_code)]
    pub fn debug_create_stage(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let cat = self.manifest.as_ref().and_then(|m| m.categories.iter().find(|c| c.name == "Voice").map(|c| c.id.clone()));
        let name = name.to_string();
        self.run(cx, move |c| async move { c.create_channel(&sid, &name, cat, ChannelKind::Stage, Visibility::Everyone).await });
    }
    /// Mute or unmute in the group call (the shots do).
    #[allow(dead_code)]
    pub fn debug_group_mute(&mut self, cx: &mut Context<Self>) {
        self.toggle_group_mute(cx);
    }
    #[allow(dead_code)]
    pub fn debug_raise_hand(&mut self, cx: &mut Context<Self>) {
        self.toggle_hand(cx);
    }
    /// Bring someone onto the stage we're in (the shots do).
    #[allow(dead_code)]
    pub fn debug_set_speaker(&mut self, who: Aci, on: bool, cx: &mut Context<Self>) {
        self.set_speaker(who, on, cx);
    }
}
