//! Polls: the card in a message (vote bars, voting, ending) and the
//! "Create Poll" dialog.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::WindowExt as _;
use guild_core::poll_words;
use guild_core::chat_pages::posts::{self, WORDS as W};

/// Signal's limits, as core checks them (guild_core::limits).
const MAX_OPTIONS: usize = guild_core::limits::POLL_MAX_OPTIONS;
const MIN_OPTIONS: usize = guild_core::limits::POLL_MIN_OPTIONS;

impl GuildApp {
    pub(super) fn render_poll(&mut self, ix: usize, m: &MessageView, poll: &PollView, mref: &MessageRef, cx: &mut Context<Self>) -> AnyElement {
        let open = !poll.ended;
        let mut options = div().flex().flex_col().gap_1p5().mt_3();
        for (i, o) in poll.options.iter().enumerate() {
            // Core's share, as the phone shows it.
            let (frac, pct) = (o.percent as f32 / 100., o.percent);
            let tip = o.tip.clone();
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
            // Core's: what this click makes our vote.
            let next = o.vote.clone();
            let (said, voted) = (guild_core::spoken::poll_option(&o.text, o.votes, o.percent as u32), o.me);
            options = options.child(
                div()
                    .id(("poll-opt", ix * 100 + i))
                    .relative()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if o.me { t::accent() } else { t::border() })
                    .bg(t::chat())
                    .overflow_hidden()
                    .tooltip_text(tip)
                    .when(open, |d| {
                        d.cursor_pointer().hover(|s| s.border_color(t::faint())).says_row(if poll.allow_multiple { Role::CheckBox } else { Role::RadioButton }, said).aria_toggled(voted.into()).on_click(cx.listener(move |this, _, _, cx| {
                            let (next, target) = (next.clone(), target.clone());
                            this.run(cx, move |c| async move { c.vote(&target, &next).await });
                        }))
                    })
                    // The vote bar behind the text.
                    .child(div().absolute().left_0().top_0().bottom_0().w(relative(frac)).bg(if o.me { t::mention_pill(false) } else { t::hover_strong() }))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .min_h(px(42.))
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(open || o.me, |d| d.child(indicator))
                            .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).font_weight(FontWeight::MEDIUM).debug_selector(move || format!("poll-option-{i}")).words_rows(&o.text, px(18.)))
                            .child(div().text_sm().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(o.votes.to_string())))
                            .child(div().w(px(40.)).text_right().text_xs().text_color(t::muted()).child(SharedString::from(format!("{pct}%")))),
                    ),
            );
        }

        let words = poll.words.clone();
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
                // Its question's button (core's), the phone's too.
                .child(SharedString::from(guild_core::asks::end_poll_confirm().action))
                .says(guild_core::asks::end_poll_confirm().action)
                .on_click(cx.listener(move |this, _, w, cx| this.confirm_end_poll(target.clone(), w, cx)))
        });
        div()
            .debug_selector(|| "box-poll".into())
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
                    .child(SharedString::from(guild_core::chat_pages::message::WORDS.poll.text().into_owned())),
            )
            // All of it, as on the phone: nowhere else says the rest.
            .child(div().pt_1().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).debug_selector(|| "poll-question".into()).words_rows(&poll.question, px(20.)))
            .child(div().text_xs().text_color(t::muted()).child(SharedString::from(words.hint.clone())))
            .child(options)
            .child(
                div()
                    .mt_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .text_color(t::muted())
                    .child(
                        div()
                            .id(("poll-votes", ix))
                            .child(SharedString::from(words.tally.clone()))
                            // Who voted for what, as Signal's View Votes.
                            .when(poll.voters > 0, |d| {
                                let m = m.clone();
                                d.cursor_pointer()
                                    .text_color(t::link())
                                    .hover(|s| s.underline())
                                    .says(words.tally.clone())
                                    .on_click(cx.listener(move |this, _, w, cx| this.open_people(m.clone(), people::What::Votes, None, w, cx)))
                            }),
                    )
                    .when_some(words.closed.clone(), |d, closed| {
                        d.child("•").child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_color(t::text())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tw::icon("lock", px(12.)).text_color(t::muted()))
                                .child(SharedString::from(closed)),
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
        let (kind, name) = self.current_channel().map(|c| (c.kind.clone(), c.name.clone())).unwrap_or_default();
        let (q0, opts0, multiple) = prefill.unwrap_or_default();
        // Core's words and Signal's lengths (guild_core::poll_words).
        let words = poll_words::form(opts0.len().clamp(MIN_OPTIONS, MAX_OPTIONS), &kind, &name);
        let field = |placeholder: String, max: usize, value: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(placeholder).validate(move |s, _| s.chars().count() <= max);
                if !value.is_empty() {
                    s.set_value(value, window, cx);
                }
                s
            })
        };
        let question = field(words.question_hint.clone(), words.question_max, q0, window, cx);
        let n = opts0.len().clamp(MIN_OPTIONS, MAX_OPTIONS);
        let options: Vec<Entity<InputState>> = (0..n).map(|i| field(words.answer_hint.clone(), words.option_max, opts0.get(i).cloned().unwrap_or_default(), window, cx)).collect();
        let alone = self.poll_reply_line();
        let form = cx.new(|_| PollForm { question: question.clone(), options, multiple, alone, error: None });
        let app = cx.entity();
        window.open_dialog(cx, move |d, _, _| {
            let (form2, app2) = (form.clone(), app.clone());
            d.title(SharedString::from(words.title.clone()))
                .w(px(480.))
                .child(form.clone())
                .footer(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .pt_3()
                        .child(Button::new("cancel").ghost().label(guild_core::button_words::CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx)))
                        .child(Button::new("post").primary().label(SharedString::from(words.send.clone())).on_click(move |_, w, cx| {
                            let (q, opts, multiple) = form2.read_with(cx, |f, cx| f.values(cx));
                            if q.is_empty() {
                                form2.update(cx, |f, cx| f.fail(W.ask.text(), cx));
                                return;
                            }
                            if opts.len() < MIN_OPTIONS {
                                form2.update(cx, |f, cx| f.fail(W.two_answers.text(), cx));
                                return;
                            }
                            app2.update(cx, |a, cx| {
                                a.run(cx, move |c| async move { c.send_poll(&g, &q, &opts, multiple).await });
                                a.to_newest();
                            });
                            w.close_dialog(cx);
                        })),
                )
        });
        // After it opened: it remembers what had the focus before.
        question.update(cx, |s, cx| s.focus(window, cx));
    }
}

pub struct PollForm {
    question: Entity<InputState>,
    options: Vec<Entity<InputState>>,
    multiple: bool,
    /// Written while replying: it goes without the reply.
    alone: Option<String>,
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
        let label = |text: &str| div().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(text.to_string());
        let n = self.options.len();
        let words = poll_words::form(n, "", "");
        let mut answers = div().flex().flex_col().gap_1p5();
        for (i, o) in self.options.iter().enumerate() {
            let ent = ent.clone();
            answers = answers.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(o).aria_label(posts::answer(i + 1))))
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
                                .child(tw::icon("x", px(16.)).text_color(t::muted()))
                                .says_tip(W.remove_answer.text())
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
        if let Some(add) = words.add.clone() {
            let (ent, hint, max) = (ent.clone(), words.answer_hint.clone(), words.option_max);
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
                    .child(SharedString::from(add.clone()))
                    .says(add)
                    .on_click(move |_, w, cx| {
                        ent.update(cx, |f, cx| {
                            let input = cx.new(|cx| InputState::new(w, cx).placeholder(hint.clone()).validate(move |s, _| s.chars().count() <= max));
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
            .child(div().text_sm().text_color(t::muted()).words(words.note.clone()))
            .children(self.alone.clone().map(|line| div().debug_selector(|| "poll-alone".into()).pt_1().text_sm().text_color(t::text()).words(line)))
            .child(label(&W.question.text()))
            .child(Input::new(&self.question).aria_label(W.question_box.text()))
            .child(label(&W.answers.text()))
            .child(answers)
            .child(div().pt_1().text_xs().text_color(t::faint()).words(words.count.clone()))
            .child(div().pt_3().child(Checkbox::new("poll-multiple").label(SharedString::from(words.multiple.clone())).checked(self.multiple).on_click(move |v, _, cx| {
                let v = *v;
                ent2.update(cx, |f, cx| {
                    f.multiple = v;
                    cx.notify()
                })
            })))
            .children(self.error.map(|e| div().pt_2().text_sm().text_color(t::danger_text()).words(e)))
    }
}
