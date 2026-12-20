//! Super reactions (Discord's burst reactions): the ✨ toggle in the
//! reaction picker, the glowing pill, and a short burst when one lands.

use super::*;

/// macOS's Reduce Motion (Accessibility → Display), read once.
/// `SIGNAL_GUILDS_REDUCE_MOTION=1` (or 0) overrides it.
pub(super) fn reduced_motion() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if let Ok(v) = std::env::var("SIGNAL_GUILDS_REDUCE_MOTION") {
            return v == "1" || v.eq_ignore_ascii_case("true");
        }
        std::process::Command::new("defaults")
            .args(["read", "com.apple.universalaccess", "reduceMotion"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .is_some_and(|s| s.trim() == "1")
    })
}

/// How long a burst plays (the shots slow it down to catch one).
static BURST_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(900);

fn burst_len() -> Duration {
    Duration::from_millis(BURST_MS.load(std::sync::atomic::Ordering::Relaxed))
}

/// The pill's ring: Discord's pink-to-blurple.
fn ring() -> Background {
    linear_gradient(90., linear_color_stop(rgb(0xff73fa), 0.), linear_color_stop(rgb(0x5865f2), 1.))
}

/// "Ada and Grace reacted with 🔥" plus the super ones on their own line.
pub(super) fn reaction_tip(r: &ReactionView) -> String {
    let mut lines = vec![];
    if !r.burst_users.is_empty() {
        lines.push(format!("✨ {} super reacted with {}", r.burst_users.join(", "), r.label));
    }
    if !r.users.is_empty() {
        lines.push(format!("{} reacted with {}", r.users.join(", "), r.label));
    }
    if r.custom.is_some() {
        lines.push(format!("Signal shows {}", r.fallback));
    }
    lines.join("\n")
}

impl GuildApp {
    /// Play bursts slowly enough for an off-screen capture to catch one.
    #[allow(dead_code)]
    pub fn debug_slow_bursts(&self, slow: bool) {
        BURST_MS.store(if slow { 5_000 } else { 900 }, std::sync::atomic::Ordering::Relaxed);
    }

    /// Picking in the reaction picker with ✨ on: a super reaction.
    pub(super) fn super_react(&mut self, target: MessageRef, emoji: ReactionEmoji, add: bool, cx: &mut Context<Self>) {
        self.picker_for = None;
        self.run(cx, move |c| async move { c.super_react(&target, emoji, add).await });
        cx.notify();
    }

    /// Note each message's super reactions; one that's new since we last
    /// drew the message starts a burst. Returns when it started, if it's
    /// still playing.
    pub(super) fn burst_started(&mut self, m: &MessageView, r: &ReactionView) -> Option<Instant> {
        let msg = format!("{}:{}:{}", m.group, m.author, m.sent_at);
        let first_sight = !self.bursts_seen.contains_key(&msg);
        let seen = self.bursts_seen.entry(msg.clone()).or_default();
        let before = seen.insert(r.label.clone(), r.burst_count).unwrap_or(0);
        let key = format!("{msg}:{}", r.label);
        if !first_sight && r.burst_count > before && !reduced_motion() {
            self.bursts_playing.insert(key.clone(), Instant::now());
        }
        let started = *self.bursts_playing.get(&key)?;
        if started.elapsed() > burst_len() {
            self.bursts_playing.remove(&key);
            return None;
        }
        Some(started)
    }

    /// The ✨ toggle beside the picker's search box (reactions in a
    /// server only).
    pub(super) fn render_super_toggle(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let on = self.super_mode;
        div()
            .id(("pick-super", ix))
            .ml_auto()
            .h(px(32.))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(16.))
            .cursor_pointer()
            .when(on, |d| d.bg(ring()))
            .when(!on, |d| d.hover(|s| s.bg(t::hover_strong())))
            .tooltip_text(if on { "Super reaction: on. Pick an emoji to send one." } else { "Super reaction" })
            .child(tw::emoji("✨", px(16.)))
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(if on { t::text_strong() } else { t::muted() }).child("Super"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.super_mode = !this.super_mode;
                cx.notify();
            }))
            .into_any_element()
    }
}

/// A reaction pill with super reactions: a gradient ring and a soft glow.
pub(super) fn ringed(pill: Stateful<Div>) -> Div {
    div()
        .relative()
        .rounded(px(9.5))
        .p(px(1.5))
        .bg(ring())
        .shadow(vec![BoxShadow { color: hsla(0.83, 1., 0.7, 0.45), offset: point(px(0.), px(0.)), blur_radius: px(8.), spread_radius: px(0.), inset: false }])
        .child(pill)
}

/// Sparks flying out of a pill and fading, from `started`.
pub(super) fn burst(key: String, started: Instant) -> AnyElement {
    let id = ElementId::Name(format!("burst-{key}-{}", started.elapsed().as_nanos() / 1_000_000_000).into());
    // Already partway through (a redraw mid-burst): start from there.
    let total = burst_len();
    let left = total.saturating_sub(started.elapsed()).max(Duration::from_millis(1));
    let offset = 1. - left.as_secs_f32() / total.as_secs_f32();
    div()
        .absolute()
        .top(px(-14.))
        .left(px(-14.))
        .right(px(-14.))
        .bottom(px(-14.))
        .with_animation(id, Animation::new(left).with_easing(ease_out_quint()), move |el, delta| {
            let d = offset + (1. - offset) * delta;
            let mut el = el.opacity(1. - d);
            // Eight sparks on a circle that grows.
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.;
                let r = 6. + 16. * d;
                el = el.child(div().absolute().left(relative(0.5)).top(relative(0.5)).ml(px(a.cos() * r * 1.6 - 5.)).mt(px(a.sin() * r - 5.)).child(tw::emoji("✨", px(10.))));
            }
            el
        })
        .into_any_element()
}
