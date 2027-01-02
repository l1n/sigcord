//! The card about older messages coming in after linking, or that Signal
//! unlinked us: over the chat until it's over, or dismissed. What it says,
//! its percentages and when it changes are core's (history_progress.rs);
//! this draws it, as the phones do.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use guild_core::history_progress::{Card, Do};

impl GuildApp {
    pub(super) fn render_history_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Card { title, detail, fraction, busy, percent, failed, buttons, .. } = self.history_card.clone()?;
        let press = |b: &guild_core::history_progress::Button| {
            let what = b.what;
            let (id, primary) = match what {
                Do::LinkAgain => ("history-link-again", true),
                Do::ImportBackup => ("history-import", false),
                Do::StopImport => ("history-import-stop", false),
                Do::Dismiss => ("history-dismiss", false),
            };
            let b = Button::new(id).small().label(b.label.text());
            if primary { b.primary() } else { b.ghost() }.on_click(cx.listener(move |this, _, w, cx| match what {
                Do::Dismiss => this.client.dismiss_history_card(),
                Do::LinkAgain => this.link_again(w, cx),
                Do::ImportBackup => {
                    crate::backup_import::open(this.client.clone(), this.rt.clone(), w, cx);
                }
                Do::StopImport => this.client.stop_import(),
            }))
        };
        let buttons: Vec<_> = buttons.iter().map(press).collect();
        let bar = (busy || fraction.is_some()).then(|| {
            let track = div().relative().h(px(6.)).w_full().rounded_full().overflow_hidden().bg(t::hover_strong());
            match fraction {
                Some(f) => track.child(div().h_full().w(relative(f.clamp(0., 1.))).rounded_full().bg(t::accent())).into_any_element(),
                // Moving, with no amount to show.
                None => track
                    .child(div().absolute().top_0().h_full().w(relative(0.25)).rounded_full().bg(t::accent()).with_animation(
                        "history-busy",
                        Animation::new(Duration::from_millis(1600)).repeat().with_easing(ease_in_out),
                        |d, at| d.left(relative(at * 1.25 - 0.25)),
                    ))
                    .into_any_element(),
            }
        });
        Some(
            div()
                .id("history-card")
                .flex_none()
                .mx_4()
                .mt_2()
                .px_4()
                .py_3()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(if failed { t::danger() } else { t::border() })
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(title))
                                .child(div().text_sm().text_color(t::muted()).child(detail)),
                        )
                        .children(percent.map(|p| div().text_sm().text_color(t::muted()).child(p))),
                )
                .children(bar)
                .when(!buttons.is_empty(), |d| d.child(div().flex().gap_2().children(buttons)))
                .into_any_element(),
        )
    }

    /// Unlink, then open again, which shows a code (after core's question,
    /// the phone's too).
    pub fn link_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        // With what it means for scheduled messages, if any wait.
        let ask = self.client.scheduled_leaving(guild_core::scheduled::Leaving::Relink).unwrap_or_else(guild_core::asks::link_again_confirm);
        forms::confirm_asked(window, cx, ask, None, move |_, cx| {
            app.update(cx, |a, cx| {
                let c = a.client.clone();
                let done = a.rt.spawn(async move { c.link_again().await });
                cx.spawn(async move |this, cx| {
                    let r = done.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update(cx, |a, cx| match r.and_then(|_| crate::installed::reopen()) {
                        Ok(()) => cx.quit(),
                        Err(e) => a.notify_error(e, cx),
                    });
                })
                .detach();
            })
        });
    }
}
