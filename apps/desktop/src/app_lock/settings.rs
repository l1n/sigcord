//! App lock and hiding sigcord in Privacy & Safety: core's page
//! (`app_lock::words`), drawn.

use super::{lock_now, set, the};
use crate::theme as t;
use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::app_lock::words::{LockRows, Row, LOCK_NOW};
use guild_core::app_lock::{Change, Do};

/// Ask again whether the system can check at all: as the settings open.
pub fn opened(cx: &mut App) {
    if let Some(l) = the(cx) {
        l.update(cx, |l, cx| {
            let able = l.check.able();
            l.tell(Do::Able { able }, cx);
        });
    }
}

fn row(id: &'static str, r: Row, change: fn(bool) -> Change) -> Div {
    div()
        .pt_1()
        .pb_4()
        .flex()
        .items_start()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap_0p5()
                .child(div().text_color(t::text_strong()).child(r.title))
                .child(div().text_sm().text_color(t::muted()).child(SharedString::from(r.note))),
        )
        .child(div().flex_none().debug_selector(move || id.into()).child(Switch::new(id).checked(r.on).disabled(!r.enabled).on_click(move |on: &bool, _, cx| set(change(*on), cx))))
}

/// Shown while App lock is on: when it locks by itself, and "Lock sigcord".
fn when(rows: LockRows) -> Div {
    let mut picks = div().pt_2().flex().flex_wrap().gap_2();
    for (i, c) in rows.after.into_iter().enumerate() {
        let (secs, on) = (c.secs, c.label == rows.after_label);
        picks = picks.child(
            div()
                .id(("app-lock-after", i))
                .debug_selector(move || format!("app-lock-after-{secs}"))
                .role(Role::Button)
                .aria_label(c.label)
                .px_3()
                .py_1()
                .rounded_full()
                .border_1()
                .border_color(if on { t::accent() } else { t::border() })
                .when(on, |d| d.bg(t::accent_tint()))
                .text_sm()
                .text_color(if on { t::text_strong() } else { t::text() })
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(c.label)
                .on_click(move |_, _, cx| set(Change { after: Some(secs), ..Default::default() }, cx)),
        );
    }
    div()
        .pb_4()
        .child(div().text_color(t::text_strong()).child(rows.after_title))
        .child(div().text_sm().text_color(t::muted()).child(rows.after_note))
        .child(picks)
        .child(div().pt_3().flex().debug_selector(|| "app-lock-now".into()).child(Button::new("app-lock-now").small().label(LOCK_NOW).on_click(|_, _, cx| lock_now(cx))))
}

/// The section; nothing in the tests that have no lock.
pub fn settings_section(cx: &App) -> Option<Div> {
    let page = the(cx)?.read(cx).core.page();
    let mut all = div().flex().flex_col().debug_selector(|| "app-lock-settings".into());
    if let Some(l) = page.lock {
        let on = l.switch.on;
        all = all.child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(SharedString::from(l.switch.title.to_uppercase())));
        all = all.child(row("app-lock-on", l.switch.clone(), |on| Change { on: Some(on), ..Default::default() }));
        if on {
            all = all.child(when(l));
        }
    }
    if let Some(why) = page.no_lock {
        all = all.child(div().pb_4().text_sm().text_color(t::muted()).child(why));
    }
    if let Some(h) = page.hide {
        all = all.child(row("app-lock-hide", h, |on| Change { hide: Some(on), ..Default::default() }));
    }
    Some(all)
}
