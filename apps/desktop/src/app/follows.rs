//! Following an announcement channel into another server (Discord's
//! Follow): the header button and its picker of channels we manage, the
//! source line on posts passed on, and the follows list in settings.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::WindowExt as _;
use guild_core::ChannelId;

/// Where a follow can go: server, channel, "Server #channel".
type Target = (ServerId, ChannelId, String);

impl GuildApp {
    /// "Follow", in an announcement channel's header, when we manage a
    /// channel in some other server to pass its posts on to: core says
    /// where (none for other channels or Home's chats), the phone asks too.
    pub(super) fn render_follow_button(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        let g = group_id(&ch.group).ok()?;
        let targets = self.client.follow_targets(&g);
        if targets.is_empty() {
            return None;
        }
        let name = ch.name.clone();
        Some(
            div()
                .id("follow-btn")
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_0p5()
                .rounded(px(4.))
                .border_1()
                .border_color(t::hover_strong())
                .text_sm()
                .text_color(t::text())
                .cursor_pointer()
                .hover(|st| st.bg(t::hover_strong()).text_color(t::text_strong()))
                .child(tw::icon("rss", px(14.)).text_color(t::muted()))
                .child("Follow")
                .says_tip("Pass this channel's posts on to a channel in another server")
                .on_click(cx.listener(move |this, _, w, cx| this.open_follow(g, name.clone(), targets.clone(), w, cx)))
                .into_any_element(),
        )
    }

    /// Pick the channel to pass posts on to.
    pub(super) fn open_follow(&mut self, source: GroupId, name: String, targets: Vec<Target>, window: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.new(|_| FollowPicker { name: name.clone(), targets, picked: 0 });
        let app = cx.entity();
        window.open_dialog(cx, move |d, _, _| {
            let (p2, app2) = (picker.clone(), app.clone());
            let ok = Button::new("follow-ok").primary().label("Follow").on_click(move |_, w, cx| {
                let Some((sid, cid, _)) = p2.read(cx).targets.get(p2.read(cx).picked).cloned() else { return };
                app2.update(cx, |a, cx| a.run(cx, move |c| async move { c.follow_into(&source, &sid, &cid).await.map(|_| ()) }));
                w.close_dialog(cx);
            });
            d.title(SharedString::from(format!("Follow #{name}"))).w(px(460.)).child(picker.clone()).footer(
                div().flex().justify_end().gap_2().pt_3().child(Button::new("follow-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx))).child(ok),
            )
        });
    }

    /// Above a post passed on from a followed channel: where it's from.
    pub(super) fn crosspost_line(m: &MessageView) -> Option<AnyElement> {
        let src = m.crosspost.as_ref()?;
        Some(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .text_color(t::muted())
                .child(tw::emoji("📢", px(12.)))
                .child(div().min_w(px(0.)).child(tw::line(src, px(14.))))
                .into_any_element(),
        )
    }
}

pub struct FollowPicker {
    name: String,
    targets: Vec<Target>,
    picked: usize,
}

impl Render for FollowPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap_1().pt_2();
        for (i, (_, _, label)) in self.targets.iter().enumerate() {
            let on = self.picked == i;
            list = list.child(
                div()
                    .id(("follow-target", i))
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if on { t::accent() } else { t::border() })
                    .when(on, |d| d.bg(t::selected()))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().size(px(16.)).flex_none().rounded_full().border_2().border_color(if on { t::accent() } else { t::faint() }).when(on, |d| d.p(px(3.)).child(div().size_full().rounded_full().bg(t::accent()))))
                    .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).child(tw::line(label, px(16.))))
                    .says_row(Role::RadioButton, label.clone()).aria_toggled(on.into())
                    .on_click(cx.listener(move |f, _, _, cx| {
                        f.picked = i;
                        cx.notify()
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(div().text_sm().text_color(t::muted()).words(format!(
                "New posts in #{} show up in the channel you pick, headed by where they're from. Your app passes them on, so it does that while it's running. Only posts from now on.",
                self.name
            )))
            .child(div().pt_3().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("POST TO"))
            .child(list)
    }
}
