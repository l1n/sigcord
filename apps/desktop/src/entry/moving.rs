//! The picture that moves (guild_core::entry::moving), played: core says
//! where each part is in each frame, and this draws it. Each frame asks for
//! the next, so a window nobody can see (which isn't drawn) costs nothing;
//! with Reduce Motion it stands still, and a press shows the next step.

use super::{paint, Look};
use crate::says::Says as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use guild_core::entry::moving::{scene, Name, Scene};
use guild_core::entry::Moving;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub struct MovingPicture {
    name: Name,
    scene: Rc<Scene>,
    since: Instant,
    /// Standing still: at this step.
    step: usize,
    waiting: bool,
    pub width: f32,
    look: Look,
    /// Standing still whatever the system's setting (the shots').
    pub held: bool,
}

/// Reduce Motion, here or in the system's settings (burst.rs).
pub fn still(cx: &App) -> bool {
    crate::app::burst::reduced_motion() || (std::env::var_os("SIGNAL_GUILDS_REDUCE_MOTION").is_none() && cx.reduce_motion())
}

impl MovingPicture {
    pub fn new(m: Moving, width: f32, look: Look) -> Self {
        MovingPicture { name: m.scene, scene: Rc::new(scene(m.scene, m.from)), since: Instant::now(), step: 0, waiting: false, width, look, held: false }
    }

    pub fn set_look(&mut self, look: Look) {
        self.look = look;
    }

    /// The frame to draw, and whether it moves.
    fn frame(&self, cx: &App) -> (usize, bool) {
        if self.held || still(cx) {
            return (self.scene.phases[self.step].still, false);
        }
        let n = self.since.elapsed().as_millis() as usize * self.scene.fps as usize / 1000;
        (n % self.scene.frames, true)
    }

    /// The next frame, once this one has been drawn and has had its time.
    fn next(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.waiting, true) {
            return;
        }
        let each = Duration::from_micros(1_000_000 / self.scene.fps as u64);
        let into = Duration::from_micros(self.since.elapsed().as_micros() as u64 % each.as_micros() as u64);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(each - into).await;
            let _ = this.update(cx, |t, cx| {
                t.waiting = false;
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(test)]
    pub fn is_waiting(&self) -> bool {
        self.waiting
    }
}

impl Render for MovingPicture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (frame, moves) = self.frame(cx);
        if moves {
            self.next(cx);
        }
        let (scene, look, scale) = (self.scene.clone(), self.look, self.width / self.scene.size.0);
        let on = if moves { scene.phase_at(frame) } else { self.step };
        let steps = scene.phases.len();
        let picture = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let fade = if moves { scene.fade[frame] } else { 1. };
                for part in &scene.parts {
                    let pose = part.at(frame);
                    if pose.alpha * fade > 0. && pose.scale > 0. {
                        for p in &part.paths {
                            paint(p, &pose, pose.alpha * fade, scale, b.origin, &look, window);
                        }
                    }
                }
            },
        )
        .size_full();
        let dots = (0..steps).map(|i| div().h(px(6.)).rounded_full().map(|d| if i == on { d.w(px(20.)).bg(look.accent()) } else { d.w(px(6.)).bg(look.rule()) }));
        div()
            .id(("moving", self.name as usize))
            .debug_selector(|| "moving".into())
            .w(px(self.width))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(div().w(px(self.width)).h(px(self.scene.size.1 * scale)).rounded(px(20.)).bg(look.stage()).overflow_hidden().child(picture))
            .child(div().flex().gap(px(6.)).children(dots))
            .map(|d| {
                // One description, said once: what's going round isn't news.
                if moves {
                    return d.role(Role::Image).aria_label(self.scene.describes).into_any_element();
                }
                d.cursor_pointer()
                    .says(self.scene.describes)
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.step = (t.step + 1) % steps;
                        cx.notify();
                    }))
                    .into_any_element()
            })
    }
}
