//! A bot's buttons under its message, styled like Discord's. Pressing one
//! tells the bot (it answers in the channel); the button rests for a moment
//! so a double click doesn't press twice. Select menus sit above them
//! (their choices open in apps.rs).

use super::*;

/// How long a pressed button stays disabled.
const REST: Duration = Duration::from_secs(2);

/// Discord's button colours: background, background on hover, and text.
/// Primary follows the theme's accent.
fn colors(style: &str) -> (Rgba, Rgba, Rgba) {
    match style {
        "primary" => (t::accent(), t::accent_hover(), t::on_accent()),
        "success" => (rgb(0x248046), rgb(0x1a6334), t::on_fill()),
        "danger" => (rgb(0xda373c), rgb(0xa12828), t::on_fill()),
        _ => (rgb(0x4e5058), rgb(0x6d6f78), t::on_fill()),
    }
}

impl GuildApp {
    /// The row of buttons under message `ix`, if its bot gave it any.
    pub(super) fn render_buttons(&mut self, ix: usize, m: &MessageView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if m.buttons.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().gap_2().mt_2();
        let mut menus = div().flex().flex_col().gap_2().mt_2();
        for (bi, b) in m.buttons.iter().enumerate().filter(|(_, b)| b.is_select()) {
            // A select menu: its placeholder (or what's picked) and a chevron.
            let (group, author, sent_at, menu) = (m.group.clone(), m.author.clone(), m.sent_at, b.clone());
            let open = self.select_popup.as_ref().is_some_and(|s| s.sent_at == m.sent_at && s.bot == m.author && s.menu.id == b.id);
            menus = menus.child(
                div()
                    .id(("bot-select", ix * 16 + bi))
                    .w(px(400.))
                    .max_w_full()
                    .h(px(40.))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(4.))
                    .bg(t::input_bg())
                    .border_1()
                    .border_color(if open { t::accent() } else { t::border() })
                    .text_color(t::muted())
                    .cursor_pointer()
                    .hover(|s| s.border_color(t::faint()))
                    .child(tw::line(&b.label, px(16.)))
                    .child(tw::icon(if open { "chevron-up" } else { "chevron-down" }, px(16.)).text_color(t::muted()))
                    .says_row(Role::ComboBox, b.label.clone()).aria_expanded(open)
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        let at = ev.position();
                        this.open_select(group.clone(), author.clone(), sent_at, menu.clone(), at, cx)
                    })),
            );
        }
        for (bi, b) in m.buttons.iter().enumerate().filter(|(_, b)| !b.is_select()) {
            let key = (m.author.clone(), m.sent_at, b.id.clone());
            let resting = self.buttons_pressed.get(&key).is_some_and(|at| at.elapsed() < REST);
            let (bg, hover, fg) = colors(&b.style);
            let (group, author, sent_at, id) = (m.group.clone(), m.author.clone(), m.sent_at, b.id.clone());
            row = row.child(
                div()
                    .id(("bot-button", ix * 16 + bi))
                    .h(px(32.))
                    .min_w(px(60.))
                    .px_4()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .bg(bg)
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(tw::line(&b.label, px(16.)))
                    .when(resting, |d| d.opacity(0.5).cursor_not_allowed())
                    .when(!resting, |d| {
                        d.cursor_pointer().hover(move |s| s.bg(hover)).says(b.label.clone()).on_click(cx.listener(move |this, _, _, cx| {
                            this.press_button(group.clone(), author.clone(), sent_at, id.clone(), cx)
                        }))
                    }),
            );
        }
        Some(div().flex().flex_col().child(menus).child(row).into_any_element())
    }

    fn press_button(&mut self, group: String, author: String, sent_at: u64, id: String, cx: &mut Context<Self>) {
        let Ok(g) = group_id(&group) else { return };
        self.buttons_pressed.retain(|_, at| at.elapsed() < REST);
        self.buttons_pressed.insert((author.clone(), sent_at, id.clone()), Instant::now());
        let bot = Aci(author);
        self.run(cx, move |c| async move { c.press_button(&g, &bot, sent_at, &id).await });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    /// Press the newest button with that label (the shots do).
    #[allow(dead_code)]
    pub fn debug_press_button(&mut self, label: &str, cx: &mut Context<Self>) {
        let hit = self.messages.iter().rev().find_map(|m| m.buttons.iter().find(|b| b.label == label).map(|b| (m.group.clone(), m.author.clone(), m.sent_at, b.id.clone())));
        if let Some((group, author, sent_at, id)) = hit {
            self.press_button(group, author, sent_at, id, cx);
        }
    }
}
