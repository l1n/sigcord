//! The calls as core holds them (`guild_core::calls::GroupCallState`, the
//! phone's too): engine events and button presses go in, and this does
//! what comes back. A 1:1 call, stages, rings, switching voice channels,
//! one call at a time and our mute are decided there, once for both apps
//! (see docs/design/calls.md, One call state).

use super::*;
use guild_core::calls::{Around, CallAction, CallEvent, CallInput, Stage};

impl GuildApp {
    /// What core needs to know that the call doesn't.
    fn call_around(&self) -> Around {
        Around { blocked: self.client.blocked(), dnd: self.do_not_disturb(), ..Default::default() }
    }

    /// The same for an event: a group's ring may be one that the
    /// notification profile that's on holds back.
    fn event_around(&self, ev: &CallEvent) -> Around {
        let held = matches!(ev, CallEvent::GroupRing { group, .. } if !self.client.call_rings(group));
        Around { held, ..self.call_around() }
    }

    /// A button pressed, or the clock.
    pub(super) fn group_input(&mut self, input: CallInput, cx: &mut Context<Self>) {
        self.call.state.me = self.client.me();
        let around = self.call_around();
        let actions = self.call.state.on_input(input, &around, guild_core::ids::now_ms());
        self.do_call_actions(actions, cx);
        cx.notify();
    }

    /// Whether a call link's call can be joined now; if not, core's reason
    /// shows. A 1:1 call only ringing us is declined.
    pub(super) fn may_join_link(&mut self, cx: &mut Context<Self>) -> bool {
        let around = self.call_around();
        let actions = self.call.state.on_input(CallInput::JoinLink, &around, guild_core::ids::now_ms());
        let may = !actions.iter().any(|a| matches!(a, CallAction::Note { .. }));
        self.do_call_actions(actions, cx);
        may
    }

    /// What the engine said, about a call or a ring.
    pub(super) fn group_event(&mut self, ev: &CallEvent, cx: &mut Context<Self>) {
        self.call.state.me = self.client.me();
        let around = self.event_around(ev);
        let actions = self.call.state.on_event(ev, &around, guild_core::ids::now_ms());
        self.do_call_actions(actions, cx);
    }

    /// `g`'s stage, if its channel is one.
    pub(super) fn stage_of(&self, g: &GroupId) -> Option<Stage> {
        self.stage_info(g).map(|i| Stage { speakers: i.speakers.into_iter().map(Aci).collect(), moderator: i.moderator })
    }

    /// The stage we're on changed (someone brought up or taken down, our
    /// moderating): core hears it at once.
    pub(super) fn stage_follow(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.call.state.live.as_ref().map(|l| l.group) else { return };
        let stage = self.stage_of(&g);
        if stage != self.call.state.stage {
            self.group_input(CallInput::StageChanged { stage }, cx);
        }
    }

    /// Whether `who` shows as talking in the group call (not if muted).
    pub(super) fn talking(&self, who: &Aci) -> bool {
        self.call.state.speaking_now().contains(who)
    }

    fn do_call_actions(&mut self, actions: Vec<CallAction>, cx: &mut Context<Self>) {
        for a in actions {
            if let Some(muted) = a.begins() {
                self.engine_do(|e| e.begin(muted));
            }
            match a {
                CallAction::Join { group, .. } => self.engine_join(group, cx),
                CallAction::Leave => self.engine_do(|e| e.leave_group()),
                CallAction::SetMuted { muted } => self.engine_do(|e| e.set_muted(muted)),
                CallAction::SetDeafened { deafened } => self.engine_do(|e| e.set_deafened(deafened)),
                CallAction::RemoteMute { who } => self.engine_do(|e| e.remote_mute(&who)),
                CallAction::RaiseHand { raise } => self.engine_do(|e| e.raise_hand(raise)),
                CallAction::RingGroup => {
                    let n = self.call.state.live.as_ref().and_then(|l| self.ring_size(&l.group)).unwrap_or(0).saturating_sub(1);
                    self.engine_do(|e| e.ring_group());
                    if n > 0 {
                        self.show_call_note(if n == 1 { "Ringing 1 member".to_string() } else { format!("Ringing {n} members") }, cx);
                    }
                }
                CallAction::DeclineRing { group, ring } => self.engine_do(|e| e.decline_ring(&group, ring)),
                CallAction::StopVideo => self.stop_video(cx),
                CallAction::Ringing { group, from } => {
                    self.notify_group_ring(&group, &from, cx);
                    self.ring_sound(cx);
                }
                // The sound stops on its own once nothing rings.
                CallAction::StopRinging => {}
                CallAction::MutedBy { by } => {
                    let name = self.client.display_name(&by);
                    self.show_call_note(format!("{name} muted you"), cx);
                }
                CallAction::Note { text } => self.show_call_note(text, cx),
                CallAction::Over { group, words } => self.group_call_over(group, words, cx),
                CallAction::Place { peer } => self.engine_place(peer, cx),
                CallAction::Accept { call } => self.engine_do(|e| e.accept(call)),
                CallAction::Hangup => self.engine_do(|e| e.hangup()),
                CallAction::Busy { peer, call } => self.engine_do(|e| e.busy(&peer, call)),
                CallAction::IncomingCall { peer, video } => {
                    self.notify_call(&peer, video, cx);
                    self.ring_sound(cx);
                }
                CallAction::AnswerRequest { who, let_in } => self.engine_do(|e| e.answer_request(&who, let_in)),
                CallAction::RemoveFromCall { who, block } => self.engine_do(|e| e.remove_from_call(&who, block)),
                CallAction::DirectOver { .. } => self.call_video_over(cx),
            }
        }
        // A ring that's stopped: its notification goes.
        self.ring_notes_follow(cx);
    }

    /// Ask the engine into `group`'s call.
    fn engine_join(&mut self, g: GroupId, cx: &mut Context<Self>) {
        let Some(engine) = self.call.engine.clone() else { return };
        self.call.group_ended = None;
        let h = self.rt.spawn(async move { engine.join_group(&g).await });
        cx.spawn(async move |this, cx| {
            let err = match h.await {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e),
                Err(e) => Some(e.to_string()),
            };
            if let Some(e) = err {
                let _ = this.update(cx, |app, cx| {
                    app.group_input(CallInput::JoinFailed { group: g }, cx);
                    app.notify_error(format!("Couldn't join the call: {e}"), cx)
                });
            }
        })
        .detach();
    }
}
