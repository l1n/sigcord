//! Polls: the card in a message (vote bars, voting, ending) and the
//! "Create Poll" dialog.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::WindowExt as _;

/// Signal's limits.
const MAX_OPTIONS: usize = 10;
const MIN_OPTIONS: usize = 2;

/// What a click on option `i` makes our vote: one choice replaces it, and
/// clicking it again withdraws it; several choices toggle.
pub(super) fn next_vote(poll: &PollView, i: usize) -> Vec<u32> {
    let mine: Vec<u32> = poll.options.iter().enumerate().filter(|(_, o)| o.me).map(|(k, _)| k as u32).collect();
    let i = i as u32;
    if poll.allow_multiple {
        if mine.contains(&i) {
            mine.into_iter().filter(|k| *k != i).collect()
        } else {
            let mut v = mine;
            v.push(i);
            v.sort_unstable();
            v
        }
    } else if mine == [i] {
        vec![]
    } else {
        vec![i]
    }
}

impl GuildApp {
    pub(super) fn render_poll(&mut self, ix: usize, m: &MessageView, poll: &PollView, mref: &MessageRef, cx: &mut Context<Self>) -> AnyElement {
        let open = !poll.ended;
        let mut options = div().flex().flex_col().gap_1p5().mt_3();
        for (i, o) in poll.options.iter().enumerate() {
            // Core's share, as the phone shows it.
            let (frac, pct) = (o.percent as f32 / 100., o.percent);
            let tip = if o.voters.is_empty() { "No votes yet".to_string() } else { o.voters.join(", ") };
            let indicator = div()
                .size(px(18.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .when(poll.allow_multiple, |d| d.rounded(px(4.)))
                .when(!poll.allow_multiple, |d| d.rounded_full())
                .border_2()
                .border_color(if o.me { t::accent() } else { t::faint() })
                .when(o.me, |d| d.bg(t::accent()).child(tw::icon("check", px(12.)).text_color(t::on_accent())));
            let target = mref.clone();
            let poll2 = poll.clone();
            options = options.child(
                div()
                    .id(("poll-opt", ix * 100 + i))
                    .relative()
                    .h(px(44.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if o.me { t::accent() } else { t::border() })
                    .bg(t::chat())
                    .overflow_hidden()
                    .tooltip_text(tip)
                    .when(open, |d| {
                        d.cursor_pointer().hover(|s| s.border_color(t::faint())).on_click(cx.listener(move |this, _, _, cx| {
                            let next = next_vote(&poll2, i);
                            let target = target.clone();
                            this.run(cx, move |c| async move { c.vote(&target, &next).await });
                        }))
                    })
                    // The vote bar behind the text.
                    .child(div().absolute().left_0().top_0().bottom_0().w(relative(frac)).bg(if o.me { t::mention_pill(false) } else { t::hover_strong() }))
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(open || o.me, |d| d.child(indicator))
                            .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).font_weight(FontWeight::MEDIUM).child(tw::line(&o.text, px(18.))))
                            .child(div().text_sm().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(o.votes.to_string())))
                            .child(div().w(px(40.)).text_right().text_xs().text_color(t::muted()).child(SharedString::from(format!("{pct}%")))),
                    ),
            );
        }

        let votes = match poll.voters {
            1 => "1 vote".to_string(),
            n => format!("{n} votes"),
        };
        let end_btn = (open && m.is_me).then(|| {
            let target = mref.clone();
            div()
                .id(("poll-end", ix))
                .px_2()
                .py_0p5()
                .rounded(px(4.))
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t::text())
                .bg(t::hover_strong())
                .cursor_pointer()
                .hover(|s| s.bg(t::danger()).text_color(t::on_fill()))
                .child("End Poll")
                .on_click(cx.listener(move |this, _, w, cx| this.confirm_end_poll(target.clone(), w, cx)))
        });
        div()
            .w(px(440.))
            .max_w_full()
            .mt_1()
            .p_4()
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t::muted())
                    .child(tw::icon("chart-bar", px(14.)).text_color(t::muted()))
                    .child("POLL"),
            )
            .child(div().pt_1().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(tw::line(&poll.question, px(20.))))
            .child(div().text_xs().text_color(t::muted()).child(if !open {
                "Voting has ended"
            } else if poll.allow_multiple {
                "Select one or more answers"
            } else {
                "Select one answer"
            }))
            .child(options)
            .child(
                div()
                    .mt_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .text_color(t::muted())
                    .child(SharedString::from(votes))
                    .when(!open, |d| {
                        d.child("•").child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_color(t::text())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tw::icon("lock", px(12.)).text_color(t::muted()))
                                .child("Poll closed"),
                        )
                    })
                    .child(div().flex_1())
                    .children(end_btn),
            )
            .into_any_element()
    }

    pub(crate) fn confirm_end_poll(&mut self, target: MessageRef, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        // Core's question, the phone's too; not red: the results stay.
        forms::confirm_asked(window, cx, guild_core::asks::end_poll_confirm(), None, move |_, cx| {
            let target = target.clone();
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.end_poll(&target.group, target.sent_at).await }));
        });
    }

    /// Discord's "Create Poll" dialog.
    pub(super) fn open_create_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_poll_dialog(None, window, cx);
    }

    /// The dialog, optionally filled in (question, answers, multiple).
    pub(super) fn open_poll_dialog(&mut self, prefill: Option<(String, Vec<String>, bool)>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.selected_gid() else { return };
        self.composer_picker = None;
        let channel = self.current_channel().map(|c| if c.kind == "group" { c.name.clone() } else { format!("#{}", c.name) }).unwrap_or_default();
        let (q0, opts0, multiple) = prefill.unwrap_or_default();
        let field = |placeholder: &'static str, value: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(placeholder);
                if !value.is_empty() {
                    s.set_value(value, window, cx);
                }
                s
            })
        };
        let question = field("What question do you want to ask?", q0, window, cx);
        let n = opts0.len().clamp(MIN_OPTIONS, MAX_OPTIONS);
        let options: Vec<Entity<InputState>> = (0..n).map(|i| field("Type your answer", opts0.get(i).cloned().unwrap_or_default(), window, cx)).collect();
        let form = cx.new(|_| PollForm { question: question.clone(), options, multiple, error: None });
        question.update(cx, |s, cx| s.focus(window, cx));
        let app = cx.entity();
        window.open_dialog(cx, move |d, _, _| {
            let (form2, app2) = (form.clone(), app.clone());
            d.title(SharedString::from(format!("Create a Poll in {channel}")))
                .w(px(480.))
                .child(form.clone())
                .footer(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .pt_3()
                        .child(Button::new("cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx)))
                        .child(Button::new("post").primary().label("Post").on_click(move |_, w, cx| {
                            let (q, opts, multiple) = form2.read_with(cx, |f, cx| f.values(cx));
                            if q.is_empty() {
                                form2.update(cx, |f, cx| f.fail("Ask a question.", cx));
                                return;
                            }
                            if opts.len() < MIN_OPTIONS {
                                form2.update(cx, |f, cx| f.fail("A poll needs at least two answers.", cx));
                                return;
                            }
                            app2.update(cx, |a, cx| {
                                a.run(cx, move |c| async move { c.send_poll(&g, &q, &opts, multiple).await });
                                a.scroll.scroll_to_bottom();
                            });
                            w.close_dialog(cx);
                        })),
                )
        });
    }
}

pub struct PollForm {
    question: Entity<InputState>,
    options: Vec<Entity<InputState>>,
    multiple: bool,
    error: Option<&'static str>,
}

impl PollForm {
    fn values(&self, cx: &App) -> (String, Vec<String>, bool) {
        let q = self.question.read(cx).value().trim().to_string();
        let opts = self.options.iter().map(|o| o.read(cx).value().trim().to_string()).filter(|o| !o.is_empty()).collect();
        (q, opts, self.multiple)
    }
    fn fail(&mut self, why: &'static str, cx: &mut Context<Self>) {
        self.error = Some(why);
        cx.notify();
    }
}

impl Render for PollForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ent = cx.entity();
        let label = |text: &'static str| div().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(text);
        let n = self.options.len();
        let mut answers = div().flex().flex_col().gap_1p5();
        for (i, o) in self.options.iter().enumerate() {
            let ent = ent.clone();
            answers = answers.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(o)))
                    .when(n > MIN_OPTIONS, |d| {
                        d.child(
                            div()
                                .id(("poll-remove", i))
                                .size(px(28.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(|s| s.bg(t::hover_strong()))
                                .tooltip_text("Remove answer")
                                .child(tw::icon("x", px(16.)).text_color(t::muted()))
                                .on_click(move |_, _, cx| {
                                    ent.update(cx, |f, cx| {
                                        f.options.remove(i);
                                        cx.notify();
                                    })
                                }),
                        )
                    }),
            );
        }
        if n < MAX_OPTIONS {
            let ent = ent.clone();
            answers = answers.child(
                div()
                    .id("poll-add")
                    .h(px(36.))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t::hover_strong())
                    .text_color(t::muted())
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()).text_color(t::text()))
                    .child(tw::icon("plus", px(16.)).text_color(t::muted()))
                    .child("Add another answer")
                    .on_click(move |_, w, cx| {
                        ent.update(cx, |f, cx| {
                            let input = cx.new(|cx| InputState::new(w, cx).placeholder("Type your answer"));
                            input.update(cx, |s, cx| s.focus(w, cx));
                            f.options.push(input);
                            cx.notify();
                        })
                    }),
            );
        }
        let ent2 = ent.clone();
        div()
            .flex()
            .flex_col()
            .child(label("QUESTION"))
            .child(Input::new(&self.question))
            .child(label("ANSWERS"))
            .child(answers)
            .child(div().pt_1().text_xs().text_color(t::faint()).child(SharedString::from(format!("{n} of {MAX_OPTIONS} answers"))))
            .child(div().pt_3().child(Checkbox::new("poll-multiple").label("Allow multiple answers").checked(self.multiple).on_click(move |v, _, cx| {
                let v = *v;
                ent2.update(cx, |f, cx| {
                    f.multiple = v;
                    cx.notify()
                })
            })))
            .children(self.error.map(|e| div().pt_2().text_sm().text_color(t::danger_text()).child(e)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    fn poll(multi: bool, mine: &[usize]) -> PollView {
        PollView {
            question: "q".into(),
            allow_multiple: multi,
            ended: false,
            options: (0..3).map(|i| PollOptionView { text: format!("o{i}"), me: mine.contains(&i), ..Default::default() }).collect(),
            voters: 0,
        }
    }

    #[test]
    fn single_choice_votes() {
        assert_eq!(next_vote(&poll(false, &[]), 1), vec![1]);
        assert_eq!(next_vote(&poll(false, &[0]), 1), vec![1]);
        // Clicking your only choice again withdraws it.
        assert_eq!(next_vote(&poll(false, &[1]), 1), Vec::<u32>::new());
    }

    #[test]
    fn multiple_choice_toggles() {
        assert_eq!(next_vote(&poll(true, &[0]), 2), vec![0, 2]);
        assert_eq!(next_vote(&poll(true, &[0, 2]), 0), vec![2]);
        assert_eq!(next_vote(&poll(true, &[2]), 2), Vec::<u32>::new());
    }
}
