//! Invite links: the link section of Invite People (mode, Copy, Reset),
//! and Join a Server (paste a link or a vanity name, see the server, join
//! or ask to).
//! Join requests are a page in `settings.rs`.

use crate::app::{GuildApp, TooltipText as _};
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::{InviteMode, InvitePreview, ServerId};

fn mode_of(word: &str) -> InviteMode {
    match word {
        "approval" => InviteMode::Approval,
        "open" => InviteMode::Open,
        _ => InviteMode::Off,
    }
}

/// An invite's status line (core's words, then the expiry's time) and
/// whether it's spent.
pub fn status_line(st: &guild_core::admin_view::InviteStatus) -> (String, bool) {
    let line = match st.expires_at {
        Some(t) => format!("{} {}", st.line, crate::app::fmt_when_pub(t)),
        None => st.line.clone(),
    };
    (line, st.spent)
}

/// Under Invite People: the server's link and who it lets in.
pub struct LinkSection {
    app: Entity<GuildApp>,
    sid: ServerId,
    copied: bool,
    /// The "Expire after" choice made here (the tree has only the time).
    expiry: Option<usize>,
    /// In Server Settings: its own heading, no rule above.
    plain: bool,
    _observe: Subscription,
}

impl LinkSection {
    pub fn new(app: Entity<GuildApp>, sid: ServerId, cx: &mut Context<Self>) -> Self {
        // The planner turns the Signal link on a moment after the mode changes.
        let observe = cx.observe(&app, |_, _, cx| cx.notify());
        LinkSection { app, sid, copied: false, expiry: None, plain: false, _observe: observe }
    }

    /// For Server Settings → Invites.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    /// New limits (the count starts again).
    fn set_limits(&mut self, expires_at: Option<u64>, max_uses: Option<u32>, cx: &mut Context<Self>) {
        let sid = self.sid.clone();
        self.app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_invite_limits(&sid, expires_at, max_uses).await }));
        self.copied = false;
        cx.notify();
    }
}

impl Render for LinkSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (mode, link) = self.app.read(cx).invite_state();
        let (expires_at, max_uses, status) = self.app.read(cx).invite_limits();
        // Core's choices; a max set elsewhere stays one of them.
        let choices = guild_core::admin_view::invite_choices(max_uses);
        let mut picker = div().flex().flex_wrap().gap_1();
        for (i, c) in choices.modes.iter().enumerate() {
            let on = mode == c.mode;
            let (app, sid, word) = (self.app.clone(), self.sid.clone(), c.mode.clone());
            picker = picker.child(crate::forms::chip(("invite-mode", i), c.label.clone(), on).on_click(cx.listener(move |f, _, _, cx| {
                if on {
                    return;
                }
                let (sid, m) = (sid.clone(), mode_of(&word));
                app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_invites(&sid, m).await }));
                f.copied = false;
                cx.notify()
            })));
        }
        let meaning = choices.modes.iter().find(|m| m.mode == mode).unwrap_or(&choices.modes[0]).meaning.clone();
        let now = crate::app::now_ms_pub();
        let (status, spent) = status.as_ref().map(status_line).unwrap_or_default();
        // Core's words for a spent link, and for none to share yet.
        let can_set = self.app.read(cx).tree().caps.invites;
        let words = guild_core::invite_words::WORDS;
        // Discord's two pickers: when it expires, and how many may use it.
        let mut expire_row = div().flex().flex_wrap().gap_1();
        for (i, c) in choices.expiries.iter().enumerate() {
            let secs = c.secs;
            let on = self.expiry.map_or(expires_at.is_none() && secs.is_none(), |e| e == i);
            let max = max_uses;
            expire_row = expire_row.child(crate::forms::chip(("invite-expiry", i), c.label.clone(), on).on_click(cx.listener(move |f, _, _, cx| {
                f.expiry = Some(i);
                f.set_limits(secs.map(|s| crate::app::now_ms_pub() + s * 1000), max, cx)
            })));
        }
        let mut uses_row = div().flex().flex_wrap().gap_1();
        for (i, c) in choices.max_uses.iter().enumerate() {
            let max = c.max;
            let on = max_uses == max;
            let expires = expires_at.filter(|t| *t > now + 1000);
            uses_row = uses_row.child(crate::forms::chip(("invite-uses", i), c.label.clone(), on).on_click(cx.listener(move |f, _, _, cx| f.set_limits(expires, max, cx))));
        }
        let small = |s: &'static str| div().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(s);
        let limits_ui = (mode != "off").then(|| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(small("EXPIRE AFTER"))
                .child(expire_row)
                .child(small("MAX USES"))
                .child(uses_row)
                .child(
                    div()
                        .pt_1()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_xs()
                        .text_color(if spent { t::danger_text() } else { t::muted() })
                        .child(tw::icon(if spent { "circle-alert" } else { "clock" }, px(12.)).text_color(if spent { t::danger_text() } else { t::muted() }))
                        .child(SharedString::from(if spent { format!("{status}. {}", guild_core::invite_words::spent_advice(can_set)) } else { status })),
                )
        });
        let link_row: AnyElement = match (&link, mode.as_str()) {
            (_, "off") => div().pt_2().text_sm().text_color(t::muted()).child(words.link_off).into_any_element(),
            (None, _) if spent => div().into_any_element(),
            (None, _) => div().pt_2().flex().items_center().gap_2().text_sm().text_color(t::muted()).child(tw::icon("loader", px(14.)).text_color(t::muted())).child(words.link_coming).into_any_element(),
            (Some(url), _) => {
                let (url2, app, sid) = (url.clone(), self.app.clone(), self.sid.clone());
                div()
                    .pt_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .h(px(36.))
                            .px_3()
                            .flex()
                            .items_center()
                            .rounded(px(4.))
                            .bg(t::input_bg())
                            .text_sm()
                            .text_color(t::text_strong())
                            .child(div().truncate().child(SharedString::from(url.clone()))),
                    )
                    .child(Button::new("copy-link").primary().label(if self.copied { "Copied" } else { "Copy" }).on_click(cx.listener(move |f, _, _, cx| {
                        crate::copied::copy(url2.clone(), crate::copied::What::Link, cx);
                        f.copied = true;
                        cx.notify()
                    })))
                    .child(
                        div()
                            .id("reset-link")
                            .size(px(36.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|s| s.bg(t::hover_strong()))
                            .tooltip_text("Reset link: the old one stops working")
                            .child(tw::icon("refresh-cw", px(16.)).text_color(t::muted()))
                            .on_click(cx.listener(move |_, _, w, cx| {
                                // Core's question, the phone's too: the old link stops working.
                                let (app, sid, this) = (app.clone(), sid.clone(), cx.entity());
                                crate::forms::confirm_asked(w, cx, guild_core::asks::reset_invite_link_confirm(), None, move |_, cx| {
                                    let sid = sid.clone();
                                    app.update(cx, |a, cx| a.run(cx, move |c| async move { c.reset_invite_link(&sid).await }));
                                    this.update(cx, |f, cx| {
                                        f.copied = false;
                                        cx.notify()
                                    });
                                });
                            })),
                    )
                    .into_any_element()
            }
        };
        div()
            .pt_3()
            .when(!self.plain, |d| d.mt_2().border_t_1().border_color(t::hover_strong()))
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(if self.plain { "INVITE LINK" } else { "OR, SEND AN INVITE LINK" }))
            .child(picker)
            .child(div().text_xs().text_color(t::faint()).child(meaning))
            .child(link_row)
            .children(limits_ui)
    }
}

/// Server Settings → Invites → Invites: Discord's list of invites (each a
/// code on the server's link, with its own expiry and uses), and making one.
pub struct CodesSection {
    app: Entity<GuildApp>,
    sid: ServerId,
    expiry: usize,
    uses: usize,
    /// The limits pickers are open.
    making: bool,
    busy: bool,
    /// The code whose link was copied last.
    copied: Option<String>,
    error: Option<String>,
    _observe: Subscription,
}

impl CodesSection {
    pub fn new(app: Entity<GuildApp>, sid: ServerId, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&app, |_, _, cx| cx.notify());
        // Discord's defaults: 7 days, no limit.
        CodesSection { app, sid, expiry: 5, uses: 0, making: false, busy: false, copied: None, error: None, _observe: observe }
    }

    /// Open the limits pickers (the shots do).
    #[allow(dead_code)]
    pub fn debug_making(&mut self, cx: &mut Context<Self>) {
        self.making = true;
        cx.notify();
    }

    /// Make one with the picked limits, and copy its link.
    pub fn create(&mut self, cx: &mut Context<Self>) {
        let choices = guild_core::admin_view::invite_choices(None);
        let (sid, secs, max) = (self.sid.clone(), choices.expiries[self.expiry].secs, choices.max_uses[self.uses].max);
        let h = self.app.update(cx, |a, _| {
            let c = a.client.clone();
            a.rt.spawn(async move { c.create_invite_code(&sid, secs.map(|s| guild_core::ids::now_ms() + s * 1000), max).await })
        });
        self.busy = true;
        self.error = None;
        cx.spawn(async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |f, cx| {
                f.busy = false;
                match r {
                    Ok(Ok(url)) => {
                        f.making = false;
                        crate::copied::copy(url.clone(), crate::copied::What::Link, cx);
                        f.copied = guild_core::invite_code::split(&url).1.map(|c| c.code);
                    }
                    Ok(Err(e)) => f.error = Some(sentence(&e.to_string())),
                    Err(e) => f.error = Some(e.to_string()),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for CodesSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (codes, mode, manage) = {
            let a = self.app.read(cx);
            (a.invite_codes(), a.invite_state().0, a.tree().can.manage_server)
        };
        let choices = guild_core::admin_view::invite_choices(None);
        let small = |s: &'static str| div().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(s);
        let mut expire_row = div().flex().flex_wrap().gap_1();
        for (i, c) in choices.expiries.iter().enumerate() {
            expire_row = expire_row.child(crate::forms::chip(("code-expiry", i), c.label.clone(), self.expiry == i).on_click(cx.listener(move |f, _, _, cx| {
                f.expiry = i;
                cx.notify()
            })));
        }
        let mut uses_row = div().flex().flex_wrap().gap_1();
        for (i, c) in choices.max_uses.iter().enumerate() {
            uses_row = uses_row.child(crate::forms::chip(("code-uses", i), c.label.clone(), self.uses == i).on_click(cx.listener(move |f, _, _, cx| {
                f.uses = i;
                cx.notify()
            })));
        }
        let off = mode == "off";
        let buttons = div()
            .pt_2()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new("code-create")
                    .primary()
                    .label(if self.busy { "Creating…" } else if self.making { "Create and Copy" } else { "Create Invite" })
                    .disabled(self.busy || off)
                    .on_click(cx.listener(|f, _, _, cx| {
                        if f.making {
                            f.create(cx)
                        } else {
                            f.making = true;
                            cx.notify()
                        }
                    })),
            )
            .when(self.making && !self.busy, |d| {
                d.child(Button::new("code-cancel").ghost().label("Cancel").on_click(cx.listener(|f, _, _, cx| {
                    f.making = false;
                    cx.notify()
                })))
            })
            .when(off, |d| d.child(div().text_xs().text_color(t::faint()).child("Turn the invite link on first.")))
            .children(self.error.clone().map(|e| div().text_xs().text_color(t::danger_text()).child(SharedString::from(e))));
        let maker = div()
            .flex()
            .flex_col()
            .gap_1()
            .when(self.making, |d| d.child(small("NEW INVITE EXPIRES AFTER")).child(expire_row).child(small("NEW INVITE MAX USES")).child(uses_row))
            .child(buttons);
        let mut list = div().pt_1().flex().flex_col().gap_1();
        if codes.is_empty() {
            list = list.child(div().text_xs().text_color(t::faint()).child("No invites yet."));
        }
        for (i, c) in codes.iter().enumerate() {
            let (status, spent) = status_line(&c.status);
            let copied = self.copied.as_deref() == Some(c.code.as_str());
            let (url, code, sid, app) = (c.url.clone(), c.code.clone(), self.sid.clone(), self.app.clone());
            list = list.child(
                div()
                    .id(("invite-code", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .rounded(px(4.))
                    .bg(t::input_bg())
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(if spent { t::muted() } else { t::text_strong() }).child(SharedString::from(c.code.clone())))
                                    .child(div().text_xs().text_color(t::faint()).child(SharedString::from(format!("by {}", c.by_name)))),
                            )
                            .child(div().text_xs().text_color(if spent { t::danger_text() } else { t::muted() }).child(SharedString::from(status))),
                    )
                    .when_some(url.filter(|_| !spent), |d, url| {
                        let code = c.code.clone();
                        d.child(Button::new(("code-copy", i)).small().label(if copied { "Copied" } else { "Copy" }).on_click(cx.listener(move |f, _, _, cx| {
                            crate::copied::copy(url.clone(), crate::copied::What::Link, cx);
                            f.copied = Some(code.clone());
                            cx.notify()
                        })))
                    })
                    .when(c.mine || manage, |d| {
                        d.child(
                            div()
                                .id(("code-delete", i))
                                .size(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(|s| s.bg(t::hover_strong()))
                                .tooltip_text("Delete invite")
                                .child(tw::icon("trash", px(14.)).text_color(t::muted()))
                                .on_click(cx.listener(move |_, _, w, cx| {
                                    // Core's question, the phone's too.
                                    let (app, sid, code) = (app.clone(), sid.clone(), code.clone());
                                    crate::forms::confirm_asked(w, cx, guild_core::asks::delete_invite_confirm(&code), None, move |_, cx| {
                                        let (sid, code) = (sid.clone(), code.clone());
                                        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.delete_invite_code(&sid, &code).await }));
                                    });
                                })),
                        )
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_xs().text_color(t::faint()).child(
                "Each invite is the server's link carrying a code, with its own expiry and uses, so you can see who brought whom. People who come with one in our app are let in by its maker's app while it's good, if the link asks first. To Signal's own apps it's the server's ordinary link. Resetting the link retires every invite.",
            ))
            .child(list)
            .child(maker)
    }
}

enum Look {
    Idle,
    /// Asking a vanity name's account for its link (can take seconds).
    Resolving(String),
    Looking,
    Found(InvitePreview),
    Failed(String),
    Joining(InvitePreview),
    /// Asked to join; someone lets us in.
    Asked(InvitePreview),
    Joined(InvitePreview),
}

pub struct JoinForm {
    app: Entity<GuildApp>,
    link: Entity<InputState>,
    look: Look,
    /// The link a vanity name gave us, to join with.
    resolved: Option<String>,
    _enter: Subscription,
}

impl JoinForm {
    #[cfg(test)]
    pub(crate) fn idle(&self) -> bool {
        matches!(self.look, Look::Idle)
    }

    /// Ask Signal what the link is for; a vanity name first asks its
    /// account for the link.
    pub fn look_up(&mut self, cx: &mut Context<Self>) {
        let typed = self.link.read(cx).value().trim().to_string();
        if typed.is_empty() || matches!(self.look, Look::Resolving(_) | Look::Looking) {
            return;
        }
        self.resolved = None;
        // A vanity name ("nightowls.01", "@nightowls.01") or a link: core's rule.
        let vanity = match guild_core::admin_view::join_input(&typed) {
            guild_core::admin_view::JoinInput::Vanity(name) => Some(name),
            guild_core::admin_view::JoinInput::Link(_) => None,
        };
        self.look = match &vanity {
            Some(name) => Look::Resolving(name.clone()),
            None => Look::Looking,
        };
        let h = self.app.update(cx, |a, _| {
            let c = a.client.clone();
            a.rt.spawn(async move {
                let url = match vanity {
                    Some(name) => c.resolve_vanity(&name).await?,
                    None => typed,
                };
                let p = c.preview_invite(&url).await?;
                Ok::<_, guild_core::ClientError>((url, p))
            })
        });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |f, cx| {
                let res = match res {
                    Ok(Ok((url, p))) => {
                        f.resolved = Some(url);
                        Ok(Ok(p))
                    }
                    Ok(Err(e)) => Ok(Err(e)),
                    Err(e) => Err(e),
                };
                f.look = match res {
                    Ok(Ok(p)) if p.requested => Look::Asked(p),
                    Ok(Ok(p)) if p.joined => Look::Joined(p),
                    Ok(Ok(p)) => Look::Found(p),
                    Ok(Err(guild_core::ClientError::Invalid(why))) => Look::Failed(sentence(&why)),
                    Ok(Err(e)) => Look::Failed(not_found(&e.to_string())),
                    Err(e) => Look::Failed(e.to_string()),
                };
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    pub fn join(&mut self, cx: &mut Context<Self>) {
        let Look::Found(p) = std::mem::replace(&mut self.look, Look::Idle) else { return };
        let url = self.resolved.clone().unwrap_or_else(|| self.link.read(cx).value().trim().to_string());
        self.look = Look::Joining(p.clone());
        let h = self.app.update(cx, |a, _| {
            let c = a.client.clone();
            a.rt.spawn(async move { c.join_by_link(&url).await })
        });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |f, cx| {
                f.look = match res {
                    Ok(Ok(q)) if q.requested => Look::Asked(q),
                    // The server shows up by itself once the planner has it.
                    Ok(Ok(q)) => Look::Joined(q),
                    Ok(Err(e)) => Look::Failed(e.to_string()),
                    Err(e) => Look::Failed(e.to_string()),
                };
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    fn joinable(&self) -> bool {
        matches!(self.look, Look::Found(_))
    }

    fn approval(&self) -> bool {
        matches!(&self.look, Look::Found(p) if p.approval)
    }

    /// A plain Signal group's link rather than a server's (core knows).
    fn plain_group(&self) -> bool {
        matches!(&self.look, Look::Found(p) if !p.server)
    }
}

/// A small turning spinner (still, with reduced motion).
pub fn spinner() -> gpui_kit::component::spinner::Spinner {
    use gpui_kit::component::Sizable as _;
    gpui_kit::component::spinner::Spinner::new().color(t::muted().into()).small()
}

/// Core's reasons as a sentence: a capital, and a full stop.
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    let mut out: String = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// Signal's "not found" for a link that's wrong, reset or turned off.
fn not_found(e: &str) -> String {
    if e.contains("not found") {
        "That link doesn't work. It may have been reset or turned off.".into()
    } else {
        e.to_string()
    }
}

fn card(p: &InvitePreview, status: Option<(&'static str, &'static str, Rgba)>) -> Div {
    // Core's line, the phone's too: members, a plain group, who lets you in.
    let facts = guild_core::invite_words::preview_facts(p.member_count, p.server, p.approval);
    div()
        .mt_3()
        .p_4()
        .rounded(px(8.))
        .bg(t::sidebar())
        .flex()
        .items_center()
        .gap_4()
        .child(div().size(px(56.)).flex_none().rounded(px(16.)).bg(t::accent()).flex().items_center().justify_center().text_lg().font_weight(FontWeight::BOLD).text_color(t::on_accent()).child(SharedString::from(guild_core::fmt::initials(&p.title))))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap_0p5()
                .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(tw::line(&p.title, px(22.))))
                .when(!p.description.trim().is_empty(), |d| d.child(div().text_sm().text_color(t::muted()).child(tw::line(&p.description, px(18.)))))
                .child(
                    div()
                        .pt_1()
                        .flex()
                        .items_center()
                        .gap_3()
                        .text_xs()
                        .text_color(t::muted())
                        .child(div().flex().items_center().gap_1().child(div().size(px(8.)).rounded_full().bg(t::faint())).child(SharedString::from(facts))),
                )
                .when_some(status, |d, (icon, text, color)| d.child(div().pt_1().flex().items_center().gap_1p5().text_sm().text_color(color).child(tw::icon(icon, px(14.)).text_color(color)).child(text))),
        )
}

impl Render for JoinForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let result: AnyElement = match &self.look {
            Look::Idle => div().into_any_element(),
            Look::Looking => div().mt_3().text_sm().text_color(t::muted()).child(guild_core::invite_words::WORDS.looking_up).into_any_element(),
            Look::Resolving(name) => div()
                .mt_3()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(t::muted())
                .child(spinner())
                .child(SharedString::from(guild_core::invite_words::resolving(name)))
                .into_any_element(),
            Look::Failed(e) => div().mt_3().text_sm().text_color(t::danger_text()).child(SharedString::from(e.clone())).into_any_element(),
            Look::Found(p) => card(p, None).into_any_element(),
            // Core's words, the phone's too.
            Look::Joining(p) => card(p, Some(("loader", guild_core::invite_words::WORDS.joining, t::muted()))).into_any_element(),
            Look::Asked(p) => card(p, Some(("clock", guild_core::invite_words::WORDS.asked, t::warning()))).into_any_element(),
            Look::Joined(p) => card(p, Some(("circle-check", guild_core::invite_words::joined(p.server), t::green()))).into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .child(div().text_sm().text_color(t::muted()).child("Paste an invite link, or type a server's name, to see the server and join it."))
            .child(div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child("INVITE LINK OR NAME"))
            .child(
                div().flex().gap_2().child(div().flex_1().child(Input::new(&self.link))).child(Button::new("look-up").label("Look Up").on_click(cx.listener(|f, _, _, cx| f.look_up(cx)))),
            )
            .child(div().pt_1().text_xs().text_color(t::faint()).child("Links look like https://signal.group/#CjQKI…; names like nightowls.01"))
            .child(result)
    }
}

/// "Join a Server": paste a link (or come with one), see it, join.
pub fn open_join(app: Entity<GuildApp>, url: Option<String>, window: &mut Window, cx: &mut App) -> Entity<JoinForm> {
    let link = cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder("https://signal.group/#… or nightowls.01");
        if let Some(u) = &url {
            s.set_value(u.clone(), window, cx);
        }
        s
    });
    let form = cx.new(|cx| {
        let enter = cx.subscribe(&link, |f: &mut JoinForm, _, ev: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                f.look_up(cx);
            }
        });
        JoinForm { app, link: link.clone(), look: Look::Idle, resolved: None, _enter: enter }
    });
    if url.is_some() {
        form.update(cx, |f, cx| f.look_up(cx));
    }
    let form2 = form.clone();
    window.open_dialog(cx, move |d, _, cx| {
        let (joinable, approval, group) = {
            let f = form2.read(cx);
            (f.joinable(), f.approval(), f.plain_group())
        };
        let f3 = form2.clone();
        let join = Button::new("join").primary().label(match (approval, group) {
            (true, _) => "Ask to Join",
            (false, true) => "Join Group",
            (false, false) => "Join Server",
        }).disabled(!joinable).on_click(move |_, _, cx| f3.update(cx, |f, cx| f.join(cx)));
        d.title("Join a Server").w(px(480.)).child(form2.clone()).footer(
            div().flex().justify_end().gap_2().pt_3().child(Button::new("join-close").ghost().label("Close").on_click(|_, w, cx| w.close_dialog(cx))).child(join),
        )
    });
    // After it opened: it remembers what had the focus before.
    link.update(cx, |s, cx| s.focus(window, cx));
    form
}
