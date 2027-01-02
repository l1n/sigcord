//! Signal's group rings: someone starts a small group's call and our
//! devices ring (a card with Join and Decline, as for a 1:1 call), and
//! starting a call in a group chat of up to 16 rings its members, unless
//! "Ring members" is turned off first (Signal Desktop's lobby toggle).

use super::*;
use guild_core::chat_pages::calls::WORDS;
use guild_core::calls::words::{place_label, ring_words, Ring};
use guild_core::calls::{Card, CallInput};
use guild_core::soundboard;

/// How often the ring sounds while a call is ringing.
const RING_EVERY: Duration = Duration::from_secs(3);

/// The ring: two rising chimes, under a second, as 16-bit mono samples.
fn ring_pcm() -> Vec<i16> {
    let rate = soundboard::SAMPLE_RATE as f32;
    let len = (rate * 0.9) as usize;
    // E5, then B5 a fifth up.
    let notes = [(0.0f32, 659.25f32), (0.22, 987.77)];
    (0..len)
        .map(|i| {
            let t = i as f32 / rate;
            let mut x = 0.0;
            for (start, f) in notes {
                if t < start {
                    continue;
                }
                let u = t - start;
                let env = (-u * 7.0).exp() * (u * 400.0).min(1.0);
                let w = std::f32::consts::TAU * f * u;
                x += env * (w.sin() + 0.25 * (2.0 * w).sin());
            }
            (x * 0.4).clamp(-1.0, 1.0)
        })
        .map(|x| (x * i16::MAX as f32) as i16)
        .collect()
}

/// Samples as a WAV file (PCM, 16-bit, mono, at the soundboard's rate).
fn wav_of(pcm: &[i16]) -> Vec<u8> {
    let rate = soundboard::SAMPLE_RATE;
    let data_len = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

impl GuildApp {
    /// A group call rings us (core said: not someone blocked, not on Do
    /// Not Disturb): a system notification too, when we post them, in the
    /// words both apps use. It's the ring's own, by its key, and goes when
    /// it stops ringing (ring_note.rs).
    pub(super) fn notify_group_ring(&mut self, group: &GroupId, from: &Aci, cx: &mut Context<Self>) {
        if !self.system_notify {
            return;
        }
        let Some(ring) = self.call.state.rings.iter().find(|r| r.group == *group).map(|r| r.ring) else { return };
        let (place, server, _) = self.call_place(group);
        let w = ring_words(&Ring::Group { from: self.client.display_name(from), place, server });
        self.post_ring(guild_core::calls::session::ring_key(group, ring), group.to_base64(), w, cx);
    }

    /// Each second: while anything rings out loud (core says: a group's
    /// call, or someone calling 1:1, not on Do Not Disturb) the ring
    /// sounds every few seconds. Never in the screenshots or tests.
    pub(super) fn ring_tick(&mut self, _cx: &mut Context<Self>) {
        if !self.call.state.alerting {
            self.call.rang = None;
            return;
        }
        if !self.call.sounds || self.call.rang.is_some_and(|at| at.elapsed() < RING_EVERY) {
            return;
        }
        self.call.rang = Some(Instant::now());
        call_view::play_wav("ring-1.wav", || Some(wav_of(&ring_pcm())));
    }

    /// A ring just came: it sounds now, then every few seconds.
    pub(super) fn ring_sound(&mut self, cx: &mut Context<Self>) {
        self.call.rang = None;
        self.ring_tick(cx);
    }

    /// Members to ring if we start `g`'s call: a group chat (not a
    /// server's channel, a 1:1 or a call link) of 2 to 16.
    pub(super) fn ring_size(&self, g: &GroupId) -> Option<usize> {
        if self.call.links.contains_key(g) || self.client.server_of_group(g).is_some() {
            return None;
        }
        let n = self.client.group_info(g)?.members.len();
        // Core's rule (Signal's 2 to 16), the phone's too.
        guild_core::calls::rings_members(n).then_some(n)
    }

    /// Start a group chat's call: it rings the members once we're in,
    /// unless "Ring members" was turned off.
    pub(super) fn start_group_call(&mut self, g: GroupId, cx: &mut Context<Self>) {
        let ring = self.ring_size(&g).is_some() && !self.call.ring_off.contains(&g.to_base64());
        self.join_group_call_ringing(g, ring, cx);
    }

    pub(super) fn toggle_ring_members(&mut self, g: &GroupId, cx: &mut Context<Self>) {
        let key = g.to_base64();
        if !self.call.ring_off.remove(&key) {
            self.call.ring_off.insert(key);
        }
        cx.notify();
    }

    /// Join the call that's ringing, and go to it.
    pub(super) fn answer_ring(&mut self, group: GroupId, cx: &mut Context<Self>) {
        self.join_group_call(group, cx);
        if !self.call.state.in_group(&group) && self.call.state.switch_to.as_ref().is_none_or(|s| s.group != group) {
            // Not joining after all (in a 1:1 call): stay put.
            return;
        }
        let (_, _, sid) = self.call_place(&group);
        if !self.call.links.contains_key(&group) {
            self.navigate(sid.map(|s| s.0), group.to_base64(), cx);
        }
        if self.call_has_view(&group) {
            self.open_call_view(group, cx);
        }
    }

    fn decline_group_ring(&mut self, group: GroupId, cx: &mut Context<Self>) {
        self.group_input(CallInput::DeclineRing { group }, cx);
    }

    /// The newest ring: who's calling which group, Decline and Join. A 1:1
    /// call ringing goes first (core's card).
    pub(super) fn render_group_ring(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.call.state.card() != Some(Card::Ring) {
            return None;
        }
        let r = self.call.state.ring_card()?;
        let (group, from) = (r.group, r.from.clone());
        let (place, server, _) = self.call_place(&group);
        let name = self.client.display_name(&from);
        let words = ring_words(&Ring::Group { from: name.clone(), place: place.clone(), server: server.clone() });
        let place = place_label(&place, server.as_deref());
        let face = self.face(&from.0, &name, 80., cx);
        let pulse = div().absolute().top(px(-6.)).left(px(-6.)).size(px(92.)).rounded_full().border_2().border_color(t::green());
        let pulse: AnyElement = if burst::reduced_motion() {
            pulse.into_any_element()
        } else {
            pulse.with_animation("group-ring-in", Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.2, 1.0)), |el, d| el.opacity(d)).into_any_element()
        };
        // The group, as a badge on the caller.
        let badge = div()
            .absolute()
            .bottom(px(-4.))
            .right(px(-4.))
            .size(px(30.))
            .rounded_full()
            .border_2()
            .border_color(t::menu())
            .bg(avatar_color(&group.to_base64()))
            .flex()
            .items_center()
            .justify_center()
            .child(tw::icon("users", px(14.)).text_color(t::on_fill()));
        let (join, no) = (group.clone(), group.clone());
        Some(
            call_ui::ring_place()
                .child(
                    div()
                        .id("group-ring")
                        .debug_selector(|| "group-ring".into())
                        .flex_none()
                        .w(px(320.))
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
                        .child(div().relative().size(px(80.)).child(pulse).child(face).child(badge))
                        .child(div().debug_selector(|| "group-ring-name".into()).max_w_full().pt_1().text_xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words_line(&place, px(24.)))
                        .child(
                            div()
                                .debug_selector(|| "group-ring-from".into())
                                .max_w_full()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .text_sm()
                                .text_color(t::muted())
                                .child(div().flex_none().child(tw::icon("phone-incoming", px(14.)).text_color(t::muted())))
                                // (Three lines: enough for nearly any name. More would
                                // push the buttons out of the smallest window.)
                                .child(div().min_w(px(0.)).line_clamp(3).text_ellipsis().words(words.body)),
                        )
                        .child(
                            div()
                                .pt_3()
                                .flex()
                                .gap_10()
                                .child(call_ui::answer_btn("group-ring-decline", "phone-off", WORDS.decline.text(), rgb(0xda373c), rgb(0xa12828)).on_click(cx.listener(move |this, _, _, cx| this.decline_group_ring(no, cx))))
                                .child(call_ui::answer_btn("group-ring-join", "phone", WORDS.join.text(), rgb(0x248046), rgb(0x1a6334)).on_click(cx.listener(move |this, _, _, cx| this.answer_ring(join.clone(), cx)))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// "Ring members", beside Start call in a group chat small enough to
    /// ring.
    pub(super) fn render_ring_toggle(&mut self, g: &GroupId, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.ring_size(g)?;
        let on = !self.call.ring_off.contains(&g.to_base64());
        let does = if on { WORDS.rings } else { WORDS.rings_not }.text();
        // Its name too, where there's no room for it beside the switch.
        let tip = if self.tight_header() { guild_core::lang::facts([WORDS.ring.text(), does]) } else { does.to_string() };
        let g = g.clone();
        Some(
            div()
                .id("ring-members")
                .h(px(28.))
                .px_2()
                .flex_none()
                .flex()
                .items_center()
                .gap_1p5()
                .rounded(px(4.))
                .text_sm()
                .cursor_pointer()
                .text_color(if on { t::text() } else { t::muted() })
                .hover(|s| s.bg(t::hover_strong()))
                .child(tw::icon(if on { "bell-ring" } else { "bell-off" }, px(16.)).text_color(if on { t::text() } else { t::muted() }))
                // (No room for the word: its tip has it.)
                .when(!self.tight_header(), |d| d.child(WORDS.ring.text()))
                .child(
                    // A switch, as Signal's.
                    div()
                        .w(px(26.))
                        .h(px(16.))
                        .flex_none()
                        .rounded_full()
                        .p(px(2.))
                        .bg(if on { rgb(0x248046) } else { rgb(0x4e5058) })
                        .flex()
                        .when(on, |d| d.justify_end())
                        .child(div().size(px(12.)).rounded_full().bg(rgb(0xffffff))),
                )
                .tooltip_text(tip).says_on(WORDS.ring.text(), on)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_ring_members(&g, cx)))
                .into_any_element(),
        )
    }

    /// Decline the newest ring (the shots do).
    #[allow(dead_code)]
    pub fn debug_decline_ring(&mut self, cx: &mut Context<Self>) {
        if let Some(g) = self.call.state.rings.last().map(|r| r.group) {
            self.decline_group_ring(g, cx);
        }
    }

    /// How many calls are ringing us (the shots check).
    #[allow(dead_code)]
    pub fn debug_rings(&self) -> usize {
        self.call.state.rings.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn ring_sound() {
        let pcm = ring_pcm();
        assert!(pcm.len() > 10_000);
        assert!(pcm.iter().any(|s| s.unsigned_abs() > 5_000), "loud enough");
        let wav = wav_of(&pcm);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(wav.len(), 44 + pcm.len() * 2);
    }
}
