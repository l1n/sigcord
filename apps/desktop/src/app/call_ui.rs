//! 1:1 voice calls: the phone in a 1:1 chat's header, the card when
//! someone calls, and the panel above your name while a call is on
//! (Discord's "Voice Connected"). The call itself is held in core
//! (`GroupCallState::direct`, see call_state.rs): this draws it and sends
//! it the presses. The engine is RingRTC on real Signal (`guild-calls`)
//! or the demo acting calls out; both are a [`CallControl`]. Group calls
//! and voice channels are in `group_call`.

use super::*;
use guild_core::chat_pages::calls::{self, WORDS};
use guild_core::calls::words::{ring_words, Ring};
use guild_core::calls::{Card, CallControl, CallEvent, CallInput, VideoFrom};

#[derive(Default)]
pub(super) struct CallUi {
    /// None: this build or account can't call (signal-cli, or the engine
    /// didn't start), so there's no call button.
    pub engine: Option<Arc<dyn CallControl>>,
    /// The calls we're in, as core holds them (call_state.rs): a 1:1 call
    /// (`direct`), the group call (a voice channel's, or a group chat's),
    /// its hands and who's talking, a switch under way, and the group
    /// calls ringing us.
    pub state: guild_core::calls::GroupCallState,
    pub group_ended: Option<group_call::GroupEnded>,
    /// Who was in each group's call when we last looked (by group).
    pub seen: HashMap<String, Vec<Aci>>,
    /// Looks under way.
    pub peeking: HashSet<String>,
    /// Groups whose looks keep failing: how many in a row, and when the
    /// last did. The next waits longer (`calls::peek_wait_ms`).
    pub peek_failed: HashMap<String, (u32, Instant)>,
    /// When the server in view (and the group chat open) were looked into.
    pub peeked: Option<(String, Instant)>,
    pub peeked_chat: Option<(String, Instant)>,
    /// Where our video comes from (the demo's is made up).
    pub capture: video::Capture,
    /// The soundboard plays out loud (never in the screenshots).
    pub sounds: bool,
    /// The newest frame of each video, and its picture.
    pub video: Arc<video::VideoStore>,
    pub frames: HashMap<video::Feed, Arc<RenderImage>>,
    /// Our camera or screen, on.
    pub local: Option<video::Local>,
    /// The camera check in settings.
    pub test: Option<video::Source>,
    /// Which screen to share, asked.
    pub picker: Option<Vec<guild_core::capture::ShareChoice>>,
    /// The activity tray's lists, read when it opened: what we may start
    /// in the call's chat, and what's running there.
    pub shelf: (Vec<guild_core::views::ActivityView>, Vec<guild_core::views::RunningActivityView>),
    /// Our camera and screen.
    pub own: own_video::OwnVideo,
    /// The call view open in the main area: a voice or stage channel's
    /// call, or a call link's.
    pub view: Option<GroupId>,
    /// The reaction bar or soundboard, open.
    pub tray: Option<call_view::Tray>,
    /// Reactions floating up.
    pub reactions: Vec<call_view::Floating>,
    /// A word about the call, for a moment ("Ada muted you").
    pub note: Option<(String, Instant)>,
    pub reaction_seq: u64,
    /// Call links made or looked up here, by the room their call goes by.
    pub links: HashMap<GroupId, guild_core::calls::CallLinkInfo>,
    /// The Call links dialog, while it's open.
    pub links_open: Option<WeakEntity<call_links::CallLinks>>,
    /// When the ring last sounded.
    pub rang: Option<Instant>,
    /// The rings' system notifications up, by the ring's key (core's), with
    /// the chat each is for (ring_note.rs).
    pub ring_notes: Vec<(String, String)>,
    /// Group chats whose "Ring members" is off (by group).
    pub ring_off: HashSet<String>,
}

/// Where a ringing call's card goes, in a place as big as the window: in the
/// middle, a little under the top, and higher in a window too short for that.
pub(super) fn ring_place() -> Div {
    div().size_full().pb_2().flex().flex_col().items_center().child(div().flex_shrink(1.).h(px(72.)))
}

/// A round answer button with its label under it (Decline, Accept, Join).
pub(super) fn answer_btn(id: &'static str, icon: &'static str, label: &'static str, bg: Rgba, hover: Rgba) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .group(id)
        .flex()
        .flex_col()
        .items_center()
        .gap_1p5()
        .cursor_pointer()
        .child(
            div()
                .size(px(52.))
                .rounded_full()
                .bg(bg)
                .flex()
                .items_center()
                .justify_center()
                .group_hover(id, move |s| s.bg(hover))
                .child(tw::icon(icon, px(24.)).text_color(t::text_strong())),
        )
        .child(div().text_xs().text_color(t::muted()).child(label))
        .says(label)
}

impl GuildApp {
    /// Follow the engine's events (from tokio) on the UI thread.
    pub(super) fn watch_calls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(engine) = self.call.engine.clone() else { return };
        let mut rx = engine.events();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(ev) = rx.recv().await {
                if this.update(cx, |app, cx| app.on_call_event(ev, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn on_call_event(&mut self, ev: CallEvent, cx: &mut Context<Self>) {
        match ev {
            CallEvent::Reactions { group, reactions } => self.on_call_reactions(group, reactions, cx),
            // The calls, their stage's hands and mutes, who's talking, and
            // rings: core's to follow (call_state.rs).
            CallEvent::GroupPeople { group, people } => {
                self.on_group_people(&people);
                self.group_event(&CallEvent::GroupPeople { group, people }, cx);
            }
            CallEvent::RemoteVideo { peer, on } => {
                if !on {
                    self.call.video.forget(|f| *f == video::Feed::Them(VideoFrom::Peer(peer.clone())));
                }
                self.group_event(&CallEvent::RemoteVideo { peer, on }, cx);
            }
            ev => self.group_event(&ev, cx),
        }
        cx.notify();
    }

    /// Someone's calling (core said: not blocked, not on Do Not Disturb,
    /// not while another call has us): a system notification too, when we
    /// post them, in the words both apps use. It's the call's own, by its
    /// key, and goes when it stops ringing (ring_note.rs).
    pub(super) fn notify_call(&mut self, peer: &Aci, video: bool, cx: &mut Context<Self>) {
        if !self.system_notify {
            return;
        }
        let Some(g) = guild_core::ids::dm_group(peer) else { return };
        let Some(call) = self.call.state.direct.live.as_ref().filter(|l| l.ringing_us()).map(|l| l.call) else { return };
        let w = ring_words(&Ring::Direct { name: self.client.display_name(peer), video });
        self.post_ring(guild_core::calls::session::call_key(call), g.to_base64(), w, cx);
    }

    /// The second's tick: the timer moves, an ended note goes.
    pub(super) fn call_tick(&mut self, cx: &mut Context<Self>) {
        if self.call.state.direct.live.as_ref().is_some_and(|l| l.connected_at.is_some()) {
            cx.notify();
        }
        if self.call.note.as_ref().is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(4)) {
            self.call.note = None;
            cx.notify();
        }
        self.expire_reactions(cx);
        self.stage_follow(cx);
        if self.call.state.wants_tick() {
            self.group_input(CallInput::Tick, cx);
        }
        self.ring_tick(cx);
        self.group_call_tick(cx);
    }

    pub(super) fn place_call(&mut self, peer: Aci, cx: &mut Context<Self>) {
        if self.call.engine.is_some() {
            self.group_input(CallInput::Place { peer }, cx);
        }
    }

    /// Ask the engine to call `peer`; if it can't, core hears why (the
    /// panel says it).
    pub(super) fn engine_place(&mut self, peer: Aci, cx: &mut Context<Self>) {
        let Some(engine) = self.call.engine.clone() else { return };
        let to = peer.clone();
        let h = self.rt.spawn(async move { engine.place(&to).await });
        cx.spawn(async move |this, cx| {
            let err = match h.await {
                Ok(Ok(_)) => None,
                Ok(Err(e)) => Some(e),
                Err(e) => Some(e.to_string()),
            };
            if let Some(why) = err {
                let _ = this.update(cx, |app, cx| app.group_input(CallInput::PlaceFailed { peer, why }, cx));
            }
        })
        .detach();
    }

    /// Tell the engine something, inside tokio (it spawns there).
    pub(super) fn engine_do(&self, f: impl FnOnce(&dyn CallControl)) {
        if let Some(e) = &self.call.engine {
            let _in_rt = self.rt.handle().enter();
            f(e.as_ref());
        }
    }

    pub(super) fn accept_call(&mut self, cx: &mut Context<Self>) {
        self.group_input(CallInput::Accept, cx);
    }

    /// Hang up, or decline a call that's ringing.
    pub(super) fn hang_up(&mut self, cx: &mut Context<Self>) {
        self.group_input(CallInput::Hangup, cx);
    }

    /// Mute: core gives it to the 1:1 call once it's ours.
    pub(super) fn toggle_call_mute(&mut self, cx: &mut Context<Self>) {
        self.group_input(CallInput::ToggleMute, cx);
    }

    /// Why this build has no calls, in core's words (Windows:
    /// docs/design/desktop-platforms.md). None where it has them, and with
    /// signal-cli, which has none anywhere.
    pub(super) fn calls_gap(&self) -> Option<String> {
        if self.call.engine.is_some() {
            return None;
        }
        video::capture_gap(guild_core::desktop_os::Feature::Calls)
    }

    /// Where a call button would be in a build without calls: a resting
    /// phone whose tip and click say why.
    pub(super) fn render_calls_gap(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let why = self.calls_gap()?;
        let btn = Self::icon_btn("call-btn", "phone", why.clone(), false).debug_selector(|| "calls-gap".into());
        Some(btn.opacity(0.4).cursor_default().on_click(cx.listener(move |this, _, _, cx| this.show_call_note(why.clone(), cx))).into_any_element())
    }

    /// The phone in a 1:1 chat's header: not for groups, Note to Self,
    /// message requests or someone blocked (core's `can_call`); resting
    /// while a call is on.
    pub(super) fn render_call_button(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !ch.can_call {
            return None;
        }
        if self.call.engine.is_none() {
            return self.render_calls_gap(cx);
        }
        let peer = dm::dm_peer(&ch.group)?;
        let busy = self.in_any_call();
        let btn = Self::icon_btn("call-btn", "phone", if busy { guild_core::stage_words::BUSY.text().to_string() } else { calls::call(&ch.name) }, false);
        Some(if busy { btn.opacity(0.4).cursor_default().into_any_element() } else { btn.on_click(cx.listener(move |this, _, _, cx| this.place_call(peer.clone(), cx))).into_any_element() })
    }

    /// Someone's calling: who, and Decline / Accept (core's card on top).
    pub(super) fn render_incoming_call(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.call.state.card() != Some(Card::Incoming) {
            return None;
        }
        let l = self.call.state.direct.live.as_ref()?;
        let peer = l.peer.clone();
        let status = l.status(guild_core::ids::now_ms());
        let name = self.client.display_name(&peer);
        let face = self.face(&peer.0, &name, 80., cx);
        // The ring around them breathes, unless motion is reduced.
        let ring = div().absolute().top(px(-6.)).left(px(-6.)).size(px(92.)).rounded_full().border_2().border_color(t::green());
        let ring: AnyElement = if burst::reduced_motion() {
            ring.into_any_element()
        } else {
            ring.with_animation("call-ring-in", Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.2, 1.0)), |el, d| el.opacity(d)).into_any_element()
        };
        let open = peer.clone();
        Some(
            ring_place()
                .child(
                    div()
                        .id("incoming-call")
                        .debug_selector(|| "incoming-call".into())
                        .flex_none()
                        .w(px(300.))
                        .p_6()
                        .rounded(px(12.))
                        .bg(t::menu())
                        .border_1()
                        .border_color(t::border())
                        .shadow_lg()
                        .occlude()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .child(div().relative().size(px(80.)).child(ring).child(face))
                        .child(
                            div()
                                .id("incoming-name")
                                .debug_selector(|| "incoming-name".into())
                                .max_w_full()
                                .pt_1()
                                .text_xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(t::text_strong())
                                .cursor_pointer()
                                .hover(|s| s.underline())
                                .child(tw::line(&name, px(24.)))
                                .says(name.clone())
                                .on_click(cx.listener(move |this, _, _, cx| this.open_dm(open.clone(), cx))),
                        )
                        .child(div().max_w_full().flex().items_center().gap_1p5().text_sm().text_color(t::muted()).child(div().flex_none().child(tw::icon("phone-incoming", px(14.)).text_color(t::muted()))).child(div().min_w(px(0.)).words(status)))
                        .child(
                            div()
                                .pt_3()
                                .flex()
                                .gap_10()
                                .child(answer_btn("call-decline", "phone-off", WORDS.decline.text(), rgb(0xda373c), rgb(0xa12828)).on_click(cx.listener(|this, _, _, cx| this.hang_up(cx))))
                                .child(answer_btn("call-accept", "phone", WORDS.accept.text(), rgb(0x248046), rgb(0x1a6334)).on_click(cx.listener(|this, _, _, cx| this.accept_call(cx)))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Above your name while a call is on: who, how it's going, mute and
    /// hang up; then, for a moment, why it ended.
    pub(super) fn render_call_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = || div().px_2().py_2().bg(t::panel()).border_b_1().border_color(t::border()).flex().flex_col().gap_1p5();
        if let Some(l) = self.call.state.direct.live.as_ref().filter(|l| l.ours()) {
            let (peer, mute, remote_muted) = (l.peer.clone(), l.mute, l.remote_muted);
            let (muted, deaf) = (mute.mic_off(), mute.deafened());
            let connected = l.connected_at.is_some();
            let status = l.status(guild_core::ids::now_ms());
            let name = self.client.display_name(&peer);
            let face = self.face(&peer.0, &name, 32., cx);
            let open = peer.clone();
            let video_row = if connected { self.render_panel_video(cx) } else { None };
            let can_deafen = self.can_deafen();
            let ctl = |id: &'static str, icon: &'static str, tip: &'static str, on: bool, danger: bool| {
                div()
                    .id(id)
                    .size(px(32.))
                    .flex_none()
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(danger, |d| d.bg(rgb(0xda373c)).hover(|s| s.bg(rgb(0xa12828))))
                    .when(!danger && on, |d| d.bg(rgba(0xda373c33)).hover(|s| s.bg(rgba(0xda373c55))))
                    .when(!danger && !on, |d| d.hover(|s| s.bg(t::hover_strong())))
                    .says_tip(tip)
                    .child(tw::icon(icon, px(18.)).text_color(if on && !danger { t::danger_text() } else if danger { t::on_fill() } else { t::text() }))
            };
            let deafen_btn = can_deafen.then(|| {
                let (icon, tip) = deafen::deafen_look(deaf);
                ctl("call-deafen", icon, tip, deaf, false).on_click(cx.listener(|this, _, _, cx| this.toggle_deafen(cx)))
            });
            return Some(
                panel()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if connected { t::green() } else { t::muted() })
                            .child(div().flex_none().child(tw::icon(if connected { "audio-lines" } else { "phone-outgoing" }, px(16.)).text_color(if connected { t::green() } else { t::muted() })))
                            // In two rows where there's no room: the time is last.
                            .child(div().flex_1().min_w(px(0.)).debug_selector(|| "call-status".into()).words(status)),
                    )
                    .child(
                        div()
                            .flex()
                            // In the narrowest sidebar the buttons go below.
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .relative()
                                    .flex_none()
                                    .child(face)
                                    // Their microphone is off: a red badge on them.
                                    .when(remote_muted, |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .bottom(px(-3.))
                                                .right(px(-3.))
                                                .size(px(16.))
                                                .rounded_full()
                                                .bg(rgb(0xda373c))
                                                .border_2()
                                                .border_color(t::panel())
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(tw::icon("mic-off", px(9.)).text_color(t::on_fill())),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(60.))
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .id("call-peer")
                                            .debug_selector(|| "call-peer".into())
                                            .min_w(px(0.))
                                            .text_color(t::text_strong())
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .cursor_pointer()
                                            .hover(|s| s.underline())
                                            .child(tw::line(&name, px(16.)))
                                            .says_tip(WORDS.open_chat.text())
                                            .on_click(cx.listener(move |this, _, _, cx| this.open_dm(open.clone(), cx))),
                                    )
                                    .when(remote_muted, |d| {
                                        // (The microphone is on their picture, right beside it.)
                                        d.child(div().id("call-peer-muted").text_xs().text_color(t::danger_text()).child(tw::line(WORDS.muted.text(), px(16.))).says(WORDS.muted.text()))
                                    }),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .ml_auto()
                                    .flex()
                                    .gap_2()
                                    .child(ctl("call-mute", if muted { "mic-off" } else { "mic" }, if muted { WORDS.unmute.text() } else { WORDS.mute.text() }, muted, false).on_click(cx.listener(|this, _, _, cx| this.toggle_call_mute(cx))))
                                    .children(deafen_btn)
                                    .child(ctl("call-hangup", "phone-off", WORDS.hang_up.text(), false, true).on_click(cx.listener(|this, _, _, cx| this.hang_up(cx)))),
                            ),
                    )
                    .children(video_row)
                    .into_any_element(),
            );
        }
        if let Some(p) = self.render_group_panel(cx) {
            return Some(p);
        }
        let e = self.call.state.direct.ended.as_ref()?;
        let name = self.client.display_name(&e.peer);
        let w = e.words(&name);
        let color = if w.bad { t::danger_text() } else { t::muted() };
        Some(
            panel()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color)
                        .child(tw::icon("phone-off", px(16.)).text_color(color))
                        .words(w.text),
                )
                .child(div().text_xs().text_color(t::faint()).words_line(&name, px(14.)))
                .into_any_element(),
        )
    }

    /// Call the person whose 1:1 chat is open (the shots do).
    #[allow(dead_code)]
    pub fn debug_call_here(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.current_channel().and_then(|c| dm::dm_peer(&c.group)) {
            self.place_call(p, cx);
        }
    }
    #[allow(dead_code)]
    pub fn debug_call_mute(&mut self, cx: &mut Context<Self>) {
        self.toggle_call_mute(cx);
    }
    #[allow(dead_code)]
    pub fn debug_hang_up(&mut self, cx: &mut Context<Self>) {
        self.hang_up(cx);
    }
    #[allow(dead_code)]
    pub fn debug_call_phase(&self) -> Option<String> {
        self.call.state.direct.live.as_ref().map(|l| format!("{:?}", l.phase))
    }
}
