//! Slash commands: typing `/` at the start of a message in a server offers
//! the commands its guild-admind bots answer, and sigcord's built-in ones
//! (app/builtin_cmds.rs). Picking one fills in
//! "/name "; sending is an ordinary message the bot's app sees and answers.
//! A command with options then shows what it takes above the box: the
//! options (click one to add "name: "), the one being typed, and its
//! choices.

use super::*;
use guild_core::views::CommandView;

/// The open command list: what's typed after `/`, and the highlighted row.
pub(super) struct SlashPopup {
    pub prefix: String,
    pub selected: usize,
}

/// "/wea" with no space yet: the command being typed.
pub(super) fn typed_command(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('/')?;
    (!rest.contains(char::is_whitespace)).then_some(text)
}

impl GuildApp {
    fn slash_matches(&self, prefix: &str) -> Vec<CommandView> {
        // Message and user commands live in Apps menus, as in Discord. Only
        // those we may use here (a command's roles and channels), and our
        // installed apps' (in any chat, Home's too).
        match self.selected_gid() {
            Some(g) => self.client.commands_at(&g, self.lists_in == ListsIn::Thread, prefix).into_iter().filter(|c| c.kind == "chat" || c.kind.is_empty()).collect(),
            None => vec![],
        }
    }

    /// After the composer changes: open, update or close the list.
    pub(super) fn update_slash(&mut self, cx: &mut Context<Self>) {
        let text = self.list_box().read(cx).value().to_string();
        let next = typed_command(&text).map(str::to_string).filter(|p| !self.slash_matches(p).is_empty());
        self.slash = match (next, self.slash.take()) {
            (Some(prefix), Some(old)) if old.prefix == prefix => Some(old),
            (Some(prefix), _) => Some(SlashPopup { prefix, selected: 0 }),
            (None, _) => None,
        };
        let source = rich::content_to_source(&self.list_box().read(cx).content());
        self.command_hint = if self.slash.is_some() { None } else { self.selected_gid().and_then(|g| self.client.command_hint_at(&g, self.lists_in == ListsIn::Thread, &source)) };
        cx.notify();
    }

    /// Put text at the end of the box (after a space).
    fn append_to_composer(&mut self, text: &str, replace_tail: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.list_box().update(cx, |s, cx| {
            let value = s.value().to_string();
            let len = value.len();
            let start = len.saturating_sub(replace_tail);
            let pad = if replace_tail == 0 && !value.ends_with(char::is_whitespace) { " " } else { "" };
            s.set_selected_range(start..len, cx);
            s.replace(format!("{pad}{text}"), window, cx);
            s.focus(window, cx);
        });
        self.update_slash(cx);
    }

    /// What the command being typed takes.
    pub(super) fn render_command_hint(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let h = self.command_hint.clone()?;
        let mut chips = div().flex().flex_wrap().items_center().gap_1().child(div().mr_1().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(format!("/{}", h.name))));
        for (i, o) in h.hint.options.iter().enumerate() {
            let current = o.name == h.hint.current;
            let name = o.name.clone();
            let addable = !o.filled && !current;
            chips = chips.child(
                div()
                    .id(("option-chip", i))
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.))
                    .text_sm()
                    .bg(if current { t::accent() } else { t::hover_strong() })
                    .text_color(if current { t::on_accent() } else if o.filled { t::muted() } else { t::text() })
                    .when(o.filled && !current, |d| d.child(tw::icon("check", px(12.)).text_color(t::muted())))
                    .child(SharedString::from(o.name.clone()))
                    .when(o.required, |d| d.child(div().text_color(if current { t::on_accent() } else { t::danger_text() }).child("*")))
                    .when(addable, |d| {
                        d.cursor_pointer().hover(|s| s.bg(t::selected())).says(o.name.clone()).on_click(cx.listener(move |this, _, w, cx| this.append_to_composer(&format!("{name}: "), 0, w, cx)))
                    }),
            );
        }
        let detail = h.hint.options.iter().find(|o| o.name == h.hint.current).map(|o| {
            let mut d = div().flex().items_baseline().gap_1().text_sm().child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(o.name.clone()))).child(div().text_color(t::muted()).child(SharedString::from(o.kind.clone())));
            if !o.description.is_empty() {
                d = d.child(div().min_w(px(0.)).truncate().text_color(t::muted()).child(SharedString::from(format!("— {}", o.description))));
            }
            d
        });
        let mut choices = div().flex().flex_col();
        let typed = h.hint.typed.len();
        for (i, c) in h.hint.choices.iter().enumerate() {
            let pick = c.clone();
            choices = choices.child(
                div()
                    .id(("option-choice", i))
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .text_sm()
                    .text_color(t::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(SharedString::from(c.clone()))
                    .says(c.clone())
                    .on_click(cx.listener(move |this, _, w, cx| this.append_to_composer(&format!("{pick} "), typed, w, cx))),
            );
        }
        Some(
            div()
                .w_full()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(chips)
                .children(detail)
                .when(!h.hint.choices.is_empty(), |d| d.child(choices))
                .when(!h.hint.problem.is_empty(), |d| d.child(div().text_xs().text_color(t::faint()).child(SharedString::from(format!("{} · type name: value, or the values in order", h.hint.problem)))))
                .when(!h.app.is_empty(), |d| d.child(app_note(&h.app)))
                .into_any_element(),
        )
    }

    pub(super) fn move_slash(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(prefix) = self.slash.as_ref().map(|p| p.prefix.clone()) else { return };
        let n = self.slash_matches(&prefix).len().max(1) as isize;
        if let Some(p) = self.slash.as_mut() {
            p.selected = ((p.selected as isize + delta).rem_euclid(n)) as usize;
        }
        cx.notify();
    }

    /// Fill in "/name ", ready for its arguments.
    pub(super) fn accept_slash(&mut self, pick: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.slash.take() else { return };
        let cmds = self.slash_matches(&p.prefix);
        let Some(c) = cmds.get(pick.unwrap_or(p.selected)).or(cmds.first()).cloned() else { return };
        self.list_box().update(cx, |s, cx| {
            let len = s.value().len();
            s.set_selected_range(0..len, cx);
            s.replace(format!("/{} ", c.name), window, cx);
            s.focus(window, cx);
        });
        self.slash = None;
        cx.notify();
    }

    /// The list above the composer.
    pub(super) fn render_slash_popup(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.slash.as_ref()?;
        let selected = p.selected;
        let cmds = self.slash_matches(&p.prefix);
        if cmds.is_empty() {
            return None;
        }
        let mut list = div().flex().flex_col().p_1();
        for (i, c) in cmds.into_iter().enumerate() {
            let on = i == selected;
            list = list.child(
                div()
                    .id(("slash-pick", i))
                    .min_h(px(40.))
                    .px_2()
                    .py_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .when(on, |d| d.bg(t::hover_strong()))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(div().size(px(24.)).flex_none().rounded_full().bg(t::accent()).flex().items_center().justify_center().child(tw::icon(if c.builtin { "slash" } else { "bot" }, px(14.)).text_color(t::on_accent())))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .items_baseline()
                            .gap_1p5()
                            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(format!("/{}", c.name))))
                            .when(!c.usage.is_empty(), |d| d.child(div().flex_none().text_sm().text_color(t::muted()).child(SharedString::from(c.usage.clone()))))
                            .when(!c.description.is_empty(), |d| d.child(div().min_w(px(0.)).truncate().text_sm().text_color(t::muted()).child(SharedString::from(format!("— {}", c.description))))),
                    )
                    .child(if c.builtin {
                        builtin_chip()
                    } else if c.app.is_empty() {
                        div().flex_none().text_xs().text_color(t::faint()).child(SharedString::from(c.bot_name.clone())).into_any_element()
                    } else {
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .text_color(t::faint())
                            .child(div().px_1().rounded(px(3.)).bg(t::accent()).font_weight(FontWeight::BOLD).text_color(t::on_accent()).child("APP"))
                            .child(SharedString::from(format!("{} · answers here as you", c.app)))
                            .into_any_element()
                    })
                    .says_row(Role::ListBoxOption, guild_core::spoken::line([format!("/{}", c.name), c.description.clone()])).aria_selected(on)
                    .on_click(cx.listener(move |this, _, w, cx| this.accept_slash(Some(i), w, cx))),
            );
        }
        Some(
            div()
                .w_full()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .flex()
                .flex_col()
                .child(div().px_3().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child("COMMANDS"))
                .child(list)
                .child(
                    div()
                        .px_3()
                        .py_1()
                        .border_t_1()
                        .border_color(t::border())
                        .text_xs()
                        .text_color(t::faint())
                        .child("↑↓ to choose • tab or enter to pick • a bot's app answers while it's running"),
                )
                .into_any_element(),
        )
    }

    /// Type into the composer as if by hand (the shots do).
    #[allow(dead_code)]
    pub fn debug_type(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        message_box::put(&self.composer, text.to_string(), window, cx);
        self.update_lists(ListsIn::Chat, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::typed_command;
    use core::prelude::v1::test;

    #[test]
    fn only_a_command_being_typed() {
        assert_eq!(typed_command("/wea"), Some("/wea"));
        assert_eq!(typed_command("/"), Some("/"));
        assert_eq!(typed_command("/weather Paris"), None);
        assert_eq!(typed_command("hi /weather"), None);
    }
}

/// Beside a built-in command (sigcord's own, as Discord labels its own).
fn builtin_chip() -> AnyElement {
    div()
        .flex_none()
        .px_1()
        .rounded(px(3.))
        .bg(t::hover_strong())
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(t::muted())
        .child("BUILT-IN")
        .into_any_element()
}

/// Under an installed app's command: where the use goes.
fn app_note(app: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .text_xs()
        .text_color(t::muted())
        .child(div().px_1().rounded(px(3.)).bg(t::accent()).font_weight(FontWeight::BOLD).text_color(t::on_accent()).child("APP"))
        .child(SharedString::from(format!("Goes to {app} privately. Its answer is posted here under your name.")))
        .into_any_element()
}

