//! Where reactions to our own messages notify (docs/design/
//! notifications.md, Reactions to your messages): the setting, in core's
//! words. Which ones notify, and what they say, is core's
//! (`engine/reaction_notes.rs`); notify.rs shows them.

use super::*;
use guild_core::engine::reaction_notes::{NOTE, TITLE};

/// `choices`: `Client::reaction_notify_choices`.
pub fn settings_section(app: Entity<GuildApp>, choices: Vec<guild_core::engine::reaction_notes::Choice>) -> Div {
    let mut rows = div().pt_1().flex().flex_col();
    for (i, c) in choices.into_iter().enumerate() {
        let app = app.clone();
        rows = rows.child(
            div()
                .id(("reaction-notify", i))
                .debug_selector(move || format!("reaction-notify-{}", c.label))
                .py_1()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .child(reports::radio(c.on))
                .child(div().text_color(t::text_strong()).child(c.label))
                .says_row(Role::RadioButton, c.label).aria_toggled(c.on.into())
                .on_click(move |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.client.set_reaction_notify(c.id);
                        cx.notify();
                    })
                }),
        );
    }
    div()
        .pb_4()
        .flex()
        .flex_col()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(guild_core::chat_pages::message::WORDS.notifications.text()))
        .child(div().pt_1().text_color(t::text_strong()).child(TITLE.text()))
        .child(div().text_sm().text_color(t::muted()).child(NOTE.text()))
        .child(rows)
}
