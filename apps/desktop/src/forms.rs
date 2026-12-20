//! Admin dialogs (create and edit channels and roles, invite, emoji
//! upload, nicknames, confirmations) and the member management panel.

use crate::app::GuildApp;
use crate::theme as t;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::client::NewEmoji;
use guild_core::views::*;
use guild_core::{Aci, CategoryId, ChannelId, ChannelKind, Contact, Manifest, Permissions, RoleId, ServerId, Visibility};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

pub(crate) fn label(text: &'static str) -> Div {
    div().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(text)
}

pub(crate) fn chip(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded(px(6.))
        .border_1()
        .border_color(if on { t::accent() } else { t::hover_strong() })
        .bg(if on { t::chip_me() } else { t::sidebar() })
        .text_color(if on { t::text_strong() } else { t::muted() })
        .text_xs()
        .cursor_pointer()
        .child(crate::twemoji::line(&text.into(), px(14.)))
}

pub(crate) fn footer(ok: &'static str, on_ok: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .flex()
        .justify_end()
        .gap_2()
        .pt_3()
        .child(Button::new("cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx)))
        .child(Button::new("ok").primary().label(ok).on_click(move |_, w, cx| {
            on_ok(w, cx);
            w.close_dialog(cx);
        }))
}

/// Cancel plus the button that does it: red (`danger`) for things that
/// can't be undone, else the accent colour.
fn ask_footer(ok: SharedString, danger: bool, on_ok: Rc<dyn Fn(&mut Window, &mut App)>) -> impl IntoElement {
    div()
        .flex()
        .justify_end()
        .gap_2()
        .pt_3()
        .child(Button::new("cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx)))
        .child(Button::new("ok").with_variant(if danger { ButtonVariant::Danger } else { ButtonVariant::Primary }).label(ok).on_click(move |_, w, cx| {
            on_ok(w, cx);
            w.close_dialog(cx);
        }))
}

/// Ask before doing something destructive. `quote` shows what is affected
/// (for a message: its author and text).
pub fn confirm(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    quote: Option<(String, String)>,
    ok: impl Into<SharedString>,
    on_ok: impl Fn(&mut Window, &mut App) + 'static,
) {
    ask(window, cx, title.into(), body.into(), quote, ok.into(), true, Rc::new(on_ok));
}

/// Core's question (a Confirm with no Reason field), its button red
/// where core says it deletes or removes.
pub fn confirm_asked(window: &mut Window, cx: &mut App, q: guild_core::admin_view::Confirm, quote: Option<(String, String)>, on_ok: impl Fn(&mut Window, &mut App) + 'static) {
    ask(window, cx, q.title.into(), q.body.into(), quote, q.action.into(), q.danger, Rc::new(on_ok));
}

#[allow(clippy::too_many_arguments)]
fn ask(window: &mut Window, cx: &mut App, title: SharedString, body: SharedString, quote: Option<(String, String)>, ok: SharedString, danger: bool, on_ok: Rc<dyn Fn(&mut Window, &mut App)>) {
    window.open_dialog(cx, move |d, _, _| {
        let quote = quote.clone().map(|(who, text)| {
            div()
                .mt_3()
                .px_3()
                .py_2()
                .rounded(px(6.))
                .bg(t::chat())
                .border_1()
                .border_color(t::border())
                .flex()
                .flex_col()
                .gap_0p5()
                .when(!who.is_empty(), |d| d.child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(who))))
                .child(div().text_color(t::text()).child(crate::twemoji::line(&text.chars().take(200).collect::<String>(), px(16.))))
        });
        d.title(title.clone())
            .w(px(440.))
            .child(div().text_color(t::text()).child(body.clone()))
            .children(quote)
            .footer(ask_footer(ok.clone(), danger, on_ok.clone()))
    });
}

/// Kick's, Ban's or Time Out's question with core's optional Reason
/// field, when it asks for one: `on_ok` gets what was typed, which core
/// cleans. Its button is red where core says (`danger`). Returns the field
/// (for the shots).
pub fn confirm_with_reason(
    window: &mut Window,
    cx: &mut App,
    ask: guild_core::admin_view::Confirm,
    on_ok: impl Fn(String, &mut Window, &mut App) + 'static,
) -> Option<Entity<InputState>> {
    let Some(field) = ask.reason.clone() else {
        confirm_asked(window, cx, ask, None, move |w, cx| on_ok(String::new(), w, cx));
        return None;
    };
    let reason = reason_input(window, cx, &field);
    let on_ok = Rc::new(on_ok);
    let danger = ask.danger;
    let (title, body, ok): (SharedString, SharedString, SharedString) = (ask.title.into(), ask.body.into(), ask.action.into());
    let r = reason.clone();
    window.open_dialog(cx, move |d, _, _| {
        let (r2, on_ok) = (r.clone(), on_ok.clone());
        let go: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |w, cx| on_ok(r2.read(cx).value().to_string(), w, cx));
        d.title(title.clone())
            .w(px(440.))
            .child(div().text_color(t::text()).child(body.clone()))
            .child(reason_field(&field, &r))
            .footer(ask_footer(ok.clone(), danger, go))
    });
    Some(reason)
}

/// A box for a moderator's reason, taking no more than core's limit.
pub(crate) fn reason_input(window: &mut Window, cx: &mut App, field: &guild_core::mod_reason::ReasonField) -> Entity<InputState> {
    let (max, placeholder) = (field.max as usize, field.placeholder.clone());
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).validate(move |s, _| s.chars().count() <= max))
}

/// Core's Reason field under a question: its label, the box, who gets it.
pub(crate) fn reason_field(field: &guild_core::mod_reason::ReasonField, input: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_col()
        .child(div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(SharedString::from(field.label.to_uppercase())))
        .child(Input::new(input))
        .child(div().pt_1().text_xs().text_color(t::faint()).child(SharedString::from(field.hint.clone())))
}

pub(crate) fn input(window: &mut Window, cx: &mut App, placeholder: &'static str, value: &str) -> Entity<InputState> {
    let v = value.to_string();
    cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(placeholder);
        if !v.is_empty() {
            s.set_value(v, window, cx);
        }
        s
    })
}

pub(crate) fn value(e: &Entity<InputState>, cx: &App) -> String {
    e.read(cx).value().trim().to_string()
}

// ---------------------------------------------------------------- server

pub fn open_create_server(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) {
    let name = input(window, cx, "Server name", "");
    let icon = input(window, cx, "Icon emoji (optional)", "🌟");
    window.open_dialog(cx, move |d, _, _| {
        let (name2, icon2, app2) = (name.clone(), icon.clone(), app.clone());
        d.title("Create a server")
            .w(px(440.))
            .child(div().text_color(t::muted()).text_xs().child("Creates a hidden control group and a #general channel, each a real Signal group."))
            .child(label("NAME"))
            .child(Input::new(&name))
            .child(label("ICON"))
            .child(Input::new(&icon))
            .child(
                div().pt_4().flex().items_center().gap_1().text_sm().text_color(t::muted()).child("Starting from a template?").child(
                    div().id("to-template").text_color(t::link()).cursor_pointer().hover(|s| s.underline()).child("Create from Template").on_click({
                        let app = app.clone();
                        move |_, w, cx| {
                            w.close_dialog(cx);
                            crate::templates::open_from_template(app.clone(), None, w, cx);
                        }
                    }),
                ),
            )
            .child(
                div().pt_1().flex().items_center().gap_1().text_sm().text_color(t::muted()).child("Have an invite already?").child(
                    div().id("to-join").text_color(t::link()).cursor_pointer().hover(|s| s.underline()).child("Join a Server").on_click({
                        let app = app.clone();
                        move |_, w, cx| {
                            w.close_dialog(cx);
                            crate::invites::open_join(app.clone(), None, w, cx);
                        }
                    }),
                ),
            )
            .footer(footer("Create", move |_, cx| {
                let n = value(&name2, cx);
                let i = value(&icon2, cx);
                app2.update(cx, |a, cx| {
                    a.run(cx, move |c| async move {
                        c.create_server(&n, (!i.is_empty()).then_some(i.as_str())).await.map(|_| ())
                    })
                });
            }))
    });
}

// --------------------------------------------------------------- channel

/// Discord's slowmode choices, in seconds (0: off).
const SLOWMODES: [(&str, u32); 14] = [
    ("Off", 0),
    ("5s", 5),
    ("10s", 10),
    ("15s", 15),
    ("30s", 30),
    ("1m", 60),
    ("2m", 120),
    ("5m", 300),
    ("10m", 600),
    ("15m", 900),
    ("30m", 1_800),
    ("1h", 3_600),
    ("2h", 7_200),
    ("6h", 21_600),
];


pub struct ChannelForm {
    name: Entity<InputState>,
    topic: Entity<InputState>,
    categories: Vec<CategoryView>,
    pub(crate) category: Option<String>,
    announcement: bool,
    roles: Vec<RoleView>,
    gated: BTreeSet<String>,
    opt_in: bool,
    /// Seconds between a member's messages (0: off).
    slowmode: u32,
    /// A forum: posts with titles and tags, each with its own thread.
    forum: bool,
    /// A media channel: a forum whose posts each carry an image or video.
    media: bool,
    /// A voice channel: its Signal group's call is the room, its chat the
    /// room's chat.
    voice: bool,
    /// A stage channel: a voice channel where only those on the stage
    /// talk; the rest listen and may raise a hand.
    stage: bool,
    /// Members confirm they're 18 or older before seeing it.
    age_restricted: bool,
    /// Announcement channels followed into this one ("Server #channel · by").
    following: Vec<String>,
    /// Editing: a directory channel, where servers list themselves (None
    /// when creating).
    directory: Option<bool>,
    tags: Vec<String>,
    tag_input: Entity<InputState>,
    /// Editing (with manage_roles): the Permissions page, and whether it's open.
    perms: Option<Entity<crate::overrides::ChannelPerms>>,
    perms_page: bool,
}

impl ChannelForm {
    /// Pick Voice (the shots do).
    #[allow(dead_code)]
    pub fn debug_voice(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.voice = true;
        self.stage = false;
        self.announcement = false;
        self.forum = false;
        self.media = false;
        self.name.update(cx, |s, cx| s.set_value(name.to_string(), window, cx));
        cx.notify();
    }

    /// Pick Stage (the shots do).
    #[allow(dead_code)]
    pub fn debug_stage(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.debug_voice(name, window, cx);
        self.voice = false;
        self.stage = true;
    }

    fn kind(&self) -> ChannelKind {
        if self.stage {
            ChannelKind::Stage
        } else if self.voice {
            ChannelKind::Voice
        } else if self.announcement {
            ChannelKind::Announcement
        } else {
            ChannelKind::Text
        }
    }
    fn visibility(&self) -> Visibility {
        if self.gated.is_empty() {
            Visibility::Everyone
        } else {
            Visibility::Roles(self.gated.iter().cloned().map(RoleId).collect())
        }
    }
}

impl Render for ChannelForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut cats = div().flex().flex_wrap().gap_1();
        let none_on = self.category.is_none();
        cats = cats.child(chip("cat-none", "No category", none_on).on_click(cx.listener(|f, _, _, cx| {
            f.category = None;
            cx.notify()
        })));
        for (i, c) in self.categories.iter().enumerate() {
            let Some(id) = c.id.clone() else { continue };
            let on = self.category.as_ref() == Some(&id);
            cats = cats.child(chip(("cat", i), c.name.clone(), on).on_click(cx.listener(move |f, _, _, cx| {
                f.category = Some(id.clone());
                cx.notify()
            })));
        }
        let kinds = div()
            .flex()
            .gap_1()
            .flex_wrap()
            .child(chip("kind-text", "Text", !self.announcement && !self.forum && !self.voice && !self.stage).on_click(cx.listener(|f, _, _, cx| {
                f.announcement = false;
                f.forum = false;
                f.media = false;
                f.voice = false;
                f.stage = false;
                cx.notify()
            })))
            .child(chip("kind-voice", "Voice", self.voice).on_click(cx.listener(|f, _, _, cx| {
                f.voice = true;
                f.stage = false;
                f.announcement = false;
                f.forum = false;
                f.media = false;
                cx.notify()
            })))
            .child(chip("kind-stage", "Stage", self.stage).on_click(cx.listener(|f, _, _, cx| {
                f.stage = true;
                f.voice = false;
                f.announcement = false;
                f.forum = false;
                f.media = false;
                cx.notify()
            })))
            .child(chip("kind-ann", "Announcement (only admins post)", self.announcement).on_click(cx.listener(|f, _, _, cx| {
                f.announcement = true;
                f.forum = false;
                f.media = false;
                f.voice = false;
                f.stage = false;
                cx.notify()
            })))
            .child(chip("kind-forum", "Forum", self.forum && !self.media).on_click(cx.listener(|f, _, _, cx| {
                f.forum = true;
                f.media = false;
                f.announcement = false;
                f.voice = false;
                f.stage = false;
                cx.notify()
            })))
            .child(chip("kind-media", "Media", self.media).on_click(cx.listener(|f, _, _, cx| {
                f.forum = true;
                f.media = true;
                f.announcement = false;
                f.voice = false;
                f.stage = false;
                cx.notify()
            })));
        // A forum's tags: chips with an x, and a box to add one.
        let mut tag_row = div().flex().flex_wrap().items_center().gap_1();
        for (i, tag) in self.tags.clone().into_iter().enumerate() {
            tag_row = tag_row.child(
                div()
                    .id(("tag", i))
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_2()
                    .pr_1()
                    .py_0p5()
                    .rounded(px(10.))
                    .bg(t::hover_strong())
                    .text_xs()
                    .text_color(t::text())
                    .child(crate::twemoji::line(&tag, px(14.)))
                    .child(
                        div()
                            .id(("tag-x", i))
                            .cursor_pointer()
                            .child(crate::twemoji::icon("x", px(12.)).text_color(t::muted()))
                            .on_click(cx.listener(move |f, _, _, cx| {
                                f.tags.retain(|t| *t != tag);
                                cx.notify()
                            })),
                    ),
            );
        }
        if self.tags.is_empty() {
            tag_row = tag_row.child(div().text_xs().text_color(t::faint()).child("No tags yet."));
        }
        let add_tag = div()
            .pt_1()
            .flex()
            .gap_2()
            .child(div().flex_1().child(Input::new(&self.tag_input)))
            .child(Button::new("add-tag").small().label("Add Tag").on_click(cx.listener(|f, _, w, cx| {
                let tag = value(&f.tag_input, cx);
                if !tag.is_empty() && !f.tags.contains(&tag) && f.tags.len() < 20 {
                    f.tags.push(tag);
                }
                f.tag_input.update(cx, |s, cx| s.set_value("", w, cx));
                cx.notify()
            })));
        let mut slow = div().flex().flex_wrap().gap_1();
        for (i, (label, secs)) in SLOWMODES.iter().enumerate() {
            let secs = *secs;
            slow = slow.child(chip(("slow", i), *label, self.slowmode == secs).on_click(cx.listener(move |f, _, _, cx| {
                f.slowmode = secs;
                cx.notify()
            })));
        }
        let mut roles = div().flex().flex_col().gap_1();
        let ent = cx.entity();
        for (i, r) in self.roles.iter().enumerate() {
            let id = r.id.clone();
            let ent = ent.clone();
            let role_label = format!("{}{}", r.emoji.clone().map(|e| e + " ").unwrap_or_default(), r.name);
            roles = roles.child(
                div().flex().items_center().gap_2().child(
                Checkbox::new(("gate", i))
                    .checked(self.gated.contains(&r.id))
                    .on_click(move |v, _, cx| {
                        let id = id.clone();
                        let v = *v;
                        ent.update(cx, |f, cx| {
                            if v {
                                f.gated.insert(id);
                            } else {
                                f.gated.remove(&id);
                            }
                            cx.notify()
                        })
                    }),
                ).child(crate::twemoji::line(&role_label, px(16.))),
            );
        }
        let ent_opt = ent.clone();
        let ent_age = ent.clone();
        let ent_dir = ent.clone();
        let overview = div()
            .flex()
            .flex_col()
            .child(label("CHANNEL NAME"))
            .child(Input::new(&self.name))
            .child(label("TOPIC"))
            .child(Input::new(&self.topic))
            .child(label("CATEGORY"))
            .child(cats)
            .child(label("TYPE"))
            .child(kinds)
            .when(self.voice, |d| {
                d.child(div().pt_1().text_xs().text_color(t::faint()).child(
                    "A room to talk in: click it in the channel list to join its call, and leave whenever. It has a chat too. Calls go through Signal's call servers.",
                ))
            })
            .when(self.stage, |d| {
                d.child(div().pt_1().text_xs().text_color(t::faint()).child(
                    "For talks and events: only people on the stage speak. Everyone else listens and can raise a hand; moderators invite them up.",
                ))
            })
            .when(!self.following.is_empty(), |d| {
                d.child(label("FOLLOWING")).children(self.following.iter().map(|f| {
                    div().flex().items_center().gap_1().text_sm().text_color(t::text()).child(crate::twemoji::emoji("📢", px(14.))).child(crate::twemoji::line(f, px(16.)))
                })).child(div().pt_1().text_xs().text_color(t::faint()).child("Posts there show up here. Remove a follow in Server Settings → Integrations."))
            })
            .when(self.forum, |d| {
                d.child(div().pt_1().text_xs().text_color(t::faint()).child(if self.media {
                    "Each post is a picture or video with a title and tags, shown as a grid, and gets its own thread."
                } else {
                    "Posts have a title and tags, and each gets its own thread. Plain messages aren't posted here."
                }))
                .child(label(if self.media { "POST TAGS" } else { "FORUM TAGS" }))
                    .child(tag_row)
                    .child(add_tag)
            })
            .child(label("SLOWMODE"))
            .child(slow)
            .child(div().pt_1().text_xs().text_color(t::faint()).child(if self.slowmode == 0 {
                "Members can send messages as fast as they like.".to_string()
            } else {
                format!("Members can send one message every {}. People who manage channels aren't held.", guild_core::fmt::long_duration(u64::from(self.slowmode)))
            }))
            .child(label("PRIVATE TO ROLES (none = everyone)"))
            .child(if self.roles.is_empty() { div().text_xs().text_color(t::faint()).child("No roles yet.").into_any_element() } else { roles.into_any_element() })
            .child(div().pt_2().text_xs().text_color(t::faint()).child(
                "Private channels are Signal groups that only hold members with these roles; the server's admins add and remove people as roles change.",
            ))
            .child(label("MEMBERSHIP"))
            .child(Checkbox::new("opt-in").label("Opt-in: only people who follow it are in its Signal group").checked(self.opt_in).on_click(move |v, _, cx| {
                let v = *v;
                ent_opt.update(cx, |f, cx| {
                    f.opt_in = v;
                    cx.notify()
                })
            }))
            .child(div().pt_1().text_xs().text_color(t::faint()).child("For big servers: nobody can be in thousands of Signal groups, so members pick the channels they want."))
            .child(label("AGE RESTRICTION"))
            .child(Checkbox::new("age-restricted").label("Age-restricted channel").checked(self.age_restricted).on_click(move |v, _, cx| {
                let v = *v;
                ent_age.update(cx, |f, cx| {
                    f.age_restricted = v;
                    cx.notify()
                })
            }))
            .child(div().pt_1().text_xs().text_color(t::faint()).child("Members confirm they're 18 or older before they see what's in it. Signal itself can't hide it: the regular app shows the group as usual."))
            .when_some(self.directory.filter(|_| !self.voice && !self.stage), |d, on| {
                d.child(label("DISCOVERY"))
                    .child(Checkbox::new("directory").label("Directory channel").checked(on).on_click(move |v, _, cx| {
                        let v = *v;
                        ent_dir.update(cx, |f, cx| {
                            f.directory = Some(v);
                            cx.notify()
                        })
                    }))
                    .child(div().pt_1().text_xs().text_color(t::faint()).child("Servers post their listings here, and everyone in this server finds them under Discover."))
            });
        let Some(perms) = self.perms.clone() else { return overview.into_any_element() };
        // Discord's Overview / Permissions pages.
        let tab = |id: &'static str, text: &'static str, on: bool| {
            div()
                .id(id)
                .px_3()
                .py_1p5()
                .cursor_pointer()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if on { t::text_strong() } else { t::muted() })
                .border_b_2()
                .border_color(if on { t::accent() } else { transparent_black().into() })
                .hover(|s| s.text_color(t::text_strong()))
                .child(text)
        };
        let page = self.perms_page;
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .mb_2()
                    .border_b_1()
                    .border_color(t::hover_strong())
                    .child(tab("page-overview", "Overview", !page).on_click(cx.listener(|f, _, _, cx| {
                        f.perms_page = false;
                        cx.notify()
                    })))
                    .child(tab("page-perms", "Permissions", page).on_click(cx.listener(|f, _, _, cx| {
                        f.perms_page = true;
                        cx.notify()
                    }))),
            )
            .child(if page { perms.into_any_element() } else { overview.into_any_element() })
            .into_any_element()
    }
}

pub fn open_create_channel(app: Entity<GuildApp>, this: &mut GuildApp, window: &mut Window, cx: &mut Context<GuildApp>) -> Option<Entity<ChannelForm>> {
    let sid = this.server_id()?;
    let categories: Vec<CategoryView> = this.tree().categories.iter().filter(|c| c.id.is_some()).cloned().collect();
    // Core's pick for a new text channel: the first category.
    let cats: Vec<(String, String)> = categories.iter().filter_map(|c| Some((c.id.clone()?, c.name.clone()))).collect();
    let first = guild_core::admin_view::default_category(&cats, ChannelKind::Text).map(String::from);
    let roles = this.members_list().roles.clone();
    let name = input(window, cx, "new-channel", "");
    let topic = input(window, cx, "What's it about? (optional)", "");
    let tag_input = input(window, cx, "New tag, e.g. Question", "");
    let form = cx.new(|_| ChannelForm { name, topic, categories, category: first, announcement: false, roles, gated: BTreeSet::new(), opt_in: false, slowmode: 0, forum: false, media: false, voice: false, stage: false, age_restricted: false, following: vec![], directory: None, tags: vec![], tag_input, perms: None, perms_page: false });
    let shown = form.clone();
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2) = (form.clone(), app.clone(), sid.clone());
        d.title("Create channel").w(px(480.)).child(form.clone()).footer(footer("Create channel", move |_, cx| {
            let f = form2.read(cx);
            let name = value(&f.name, cx);
            let topic = value(&f.topic, cx);
            let category = f.category.clone().map(CategoryId);
            let (kind, vis, opt_in, slowmode) = (f.kind(), f.visibility(), f.opt_in, f.slowmode);
            let (forum, media, age, tags) = (f.forum, f.media, f.age_restricted, f.tags.clone());
            let sid = sid2.clone();
            app2.update(cx, |a, cx| {
                a.run(cx, move |c| async move {
                    // Opt-in from the start: nobody is added and then taken out.
                    let id = c.create_channel_opt_in(&sid, &name, category, kind, vis, opt_in).await?;
                    if !topic.is_empty() || slowmode > 0 || forum || age {
                        let edit = guild_core::client::ChannelEdit {
                            topic: (!topic.is_empty()).then_some(topic),
                            slowmode: (slowmode > 0).then_some(slowmode),
                            forum: forum.then_some(true),
                            media: media.then_some(true),
                            age_restricted: age.then_some(true),
                            tags: forum.then_some(tags),
                            ..Default::default()
                        };
                        c.edit_channel(&sid, &id, edit).await?;
                    }
                    Ok::<_, guild_core::ClientError>(())
                })
            });
        }))
    });
    Some(shown)
}

/// Edit a channel's settings, or delete it.
pub fn open_channel_settings(app: Entity<GuildApp>, this: &mut GuildApp, channel: String, window: &mut Window, cx: &mut Context<GuildApp>) {
    open_channel_settings_page(app, this, channel, false, window, cx)
}

/// Channel settings, on its Permissions page if `perms_page` (and we may).
pub fn open_channel_settings_page(app: Entity<GuildApp>, this: &mut GuildApp, channel: String, perms_page: bool, window: &mut Window, cx: &mut Context<GuildApp>) {
    let Some(sid) = this.server_id() else { return };
    let cid = ChannelId(channel);
    let Some(ch) = this.manifest().and_then(|m| m.channel(&cid)).cloned() else { return };
    let was_directory = this.manifest().is_some_and(|m| m.directories.contains(&cid));
    let categories: Vec<CategoryView> = this.tree().categories.iter().filter(|c| c.id.is_some()).cloned().collect();
    let roles = this.members_list().roles.clone();
    let name = input(window, cx, "channel-name", &ch.name);
    let topic = input(window, cx, "What's it about? (optional)", &ch.topic);
    let gated = match &ch.visibility {
        Visibility::Roles(rs) => rs.iter().map(|r| r.0.clone()).collect(),
        Visibility::Everyone => BTreeSet::new(),
    };
    let tag_input = input(window, cx, "New tag, e.g. Question", "");
    let following: Vec<String> = this.client.channel_follows(&sid).into_iter().filter(|f| f.target == ch.name).map(|f| format!("{} · by {}", f.source, f.by)).collect();
    let perms = this.tree().can.manage_roles.then(|| {
        let (app, sid, cid) = (app.clone(), sid.clone(), cid.clone());
        cx.new(|cx| crate::overrides::ChannelPerms::new(app, sid, cid, cx))
    });
    let form = cx.new(|_| ChannelForm {
        perms_page: perms_page && perms.is_some(),
        perms,
        name,
        topic,
        categories,
        category: ch.category.clone().map(|c| c.0),
        announcement: ch.kind == ChannelKind::Announcement,
        roles,
        gated,
        opt_in: ch.opt_in,
        slowmode: ch.slowmode,
        forum: ch.forum,
        media: ch.media,
        voice: ch.kind == ChannelKind::Voice,
        stage: ch.kind == ChannelKind::Stage,
        age_restricted: ch.age_restricted,
        following,
        directory: (!ch.forum && !ch.media && !matches!(ch.kind, ChannelKind::Voice | ChannelKind::Stage)).then_some(was_directory),
        tags: ch.tags.clone(),
        tag_input,
    });
    let title = format!("#{} settings", ch.name);
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2, cid2) = (form.clone(), app.clone(), sid.clone(), cid.clone());
        let (app3, sid3, cid3, name3) = (app.clone(), sid.clone(), cid.clone(), ch.name.clone());
        let save = Button::new("ok").primary().label("Save Changes").on_click(move |_, w, cx| {
            let f = form2.read(cx);
            let edit = guild_core::client::ChannelEdit {
                name: Some(value(&f.name, cx)),
                topic: Some(value(&f.topic, cx)),
                category: Some(f.category.clone().map(CategoryId)),
                kind: Some(f.kind()),
                visibility: Some(f.visibility()),
                position: None,
                opt_in: Some(f.opt_in),
                slowmode: Some(f.slowmode),
                forum: Some(f.forum || f.media),
                media: Some(f.media),
                age_restricted: Some(f.age_restricted),
                tags: Some(f.tags.clone()),
                ..Default::default()
            };
            let (sid, cid) = (sid2.clone(), cid2.clone());
            let directory = f.directory.filter(|on| *on != was_directory);
            app2.update(cx, |a, cx| {
                a.run(cx, move |c| async move {
                    c.edit_channel(&sid, &cid, edit).await?;
                    match directory {
                        Some(on) => c.set_directory(&sid, &cid, on).await,
                        None => Ok(()),
                    }
                })
            });
            w.close_dialog(cx);
        });
        let delete = Button::new("delete-channel").danger().label("Delete Channel").on_click(move |_, w, cx| {
            confirm_delete_channel(app3.clone(), sid3.clone(), cid3.clone(), name3.clone(), w, cx);
        });
        d.title(title.clone()).w(px(480.)).child(form.clone()).footer(
            div()
                .w_full()
                .flex()
                .justify_between()
                .pt_3()
                .child(delete)
                .child(div().flex().gap_2().child(Button::new("cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx))).child(save)),
        )
    });
}

pub fn confirm_delete_channel(app: Entity<GuildApp>, sid: ServerId, cid: ChannelId, name: String, window: &mut Window, cx: &mut App) {
    confirm_asked(window, cx, guild_core::asks::delete_channel_confirm(&name), None, move |w, cx| {
        // Closes the channel's settings too.
        w.close_all_dialogs(cx);
        let (sid, cid) = (sid.clone(), cid.clone());
        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.delete_channel(&sid, &cid).await }));
    });
}

// -------------------------------------------------------------- category

pub fn open_create_category(app: Entity<GuildApp>, this: &mut GuildApp, window: &mut Window, cx: &mut Context<GuildApp>) {
    let Some(sid) = this.server_id() else { return };
    let name = input(window, cx, "Category name", "");
    window.open_dialog(cx, move |d, _, _| {
        let (name2, app2, sid2) = (name.clone(), app.clone(), sid.clone());
        d.title("Create category").w(px(400.)).child(label("NAME")).child(Input::new(&name)).footer(footer("Create", move |_, cx| {
            let n = value(&name2, cx);
            let sid = sid2.clone();
            app2.update(cx, |a, cx| a.run(cx, move |c| async move { c.create_category(&sid, &n).await.map(|_| ()) }));
        }))
    });
}

// ------------------------------------------------------------------ role

pub struct RoleForm {
    name: Entity<InputState>,
    color: Entity<InputState>,
    emoji: Entity<InputState>,
    perms: u32,
    /// Core's permission list: labels, and which we may change (only what
    /// we hold ourselves).
    choices: Vec<guild_core::admin_view::PermissionChoice>,
    hoist: bool,
    /// Anyone may @mention it (not only people with mention_everyone).
    mentionable: bool,
}

impl Render for RoleForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ent = cx.entity();
        let mut perms = div().flex().flex_col().gap_1();
        for (i, c) in self.choices.iter().enumerate() {
            let bit = permission_bit(&c.key);
            let ent = ent.clone();
            perms = perms.child(Checkbox::new(("perm", i)).label(c.label.clone()).checked(self.perms & bit != 0).disabled(!c.can_change).on_click(move |v, _, cx| {
                let v = *v;
                ent.update(cx, |f, cx| {
                    if v {
                        f.perms |= bit
                    } else {
                        f.perms &= !bit
                    }
                    cx.notify()
                })
            }));
        }
        let (ent2, ent3) = (ent.clone(), ent.clone());
        let swatch = u32::from_str_radix(self.color.read(cx).value().trim().trim_start_matches('#'), 16).unwrap_or(0x99aab5);
        div()
            .flex()
            .flex_col()
            .child(label("ROLE NAME"))
            .child(Input::new(&self.name))
            .child(label("COLOUR (hex)"))
            .child(div().flex().items_center().gap_2().child(div().size(px(24.)).rounded(px(4.)).bg(rgb(swatch))).child(div().flex_1().child(Input::new(&self.color))))
            .child(label("BADGE EMOJI (optional)"))
            .child(Input::new(&self.emoji))
            .child(div().pt_2().child(Checkbox::new("hoist").label("Show members with this role separately").checked(self.hoist).on_click(move |v, _, cx| {
                let v = *v;
                ent2.update(cx, |f, cx| {
                    f.hoist = v;
                    cx.notify()
                })
            })))
            .child(div().pt_1().child(Checkbox::new("mentionable").label("Allow anyone to @mention this role").checked(self.mentionable).on_click(move |v, _, cx| {
                let v = *v;
                ent3.update(cx, |f, cx| {
                    f.mentionable = v;
                    cx.notify()
                })
            })))
            .child(div().pt_0p5().text_xs().text_color(t::faint()).child("People with \"Mention @everyone\" can always mention it."))
            .child(label("PERMISSIONS"))
            .child(perms)
    }
}

/// A permission's bit, from its name in core's list.
fn permission_bit(key: &str) -> u32 {
    Permissions::LABELS.iter().find(|(_, k, _)| *k == key).map(|(p, _, _)| p.0).unwrap_or(0)
}

/// The bits ticked to start with, in core's editor.
fn ticked(editor: &guild_core::admin_view::RoleEditor) -> u32 {
    editor.permissions.iter().filter(|c| c.on).fold(0, |a, c| a | permission_bit(&c.key))
}

pub fn open_create_role(app: Entity<GuildApp>, this: &mut GuildApp, window: &mut Window, cx: &mut Context<GuildApp>) {
    let Some(sid) = this.server_id() else { return };
    // Core's defaults: @everyone's, as far as we may give them.
    let Ok(editor) = this.client.role_editor(&sid, None) else { return };
    let name = input(window, cx, "Role name", "");
    let color = input(window, cx, "#5865F2", "#5865F2");
    let emoji = input(window, cx, "e.g. 🛡️", "");
    let form = cx.new(|cx| {
        cx.observe(&color, |_, _, cx| cx.notify()).detach();
        RoleForm { name, color, emoji, perms: ticked(&editor), choices: editor.permissions, hoist: true, mentionable: false }
    });
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2) = (form.clone(), app.clone(), sid.clone());
        d.title("Create role").w(px(440.)).child(form.clone()).footer(footer("Create role", move |_, cx| {
            let f = form2.read(cx);
            let name = value(&f.name, cx);
            let color = u32::from_str_radix(value(&f.color, cx).trim_start_matches('#'), 16).unwrap_or(0x99aab5);
            let emoji = value(&f.emoji, cx);
            let perms = Permissions(f.perms);
            let (hoist, mentionable) = (f.hoist, f.mentionable);
            let sid = sid2.clone();
            app2.update(cx, |a, cx| {
                a.run(cx, move |c| async move {
                    let id = c.create_role(&sid, &name, color, perms, hoist).await?;
                    if !emoji.is_empty() || mentionable {
                        let edit = guild_core::client::RoleEdit { emoji: (!emoji.is_empty()).then_some(Some(emoji)), mentionable: mentionable.then_some(true), ..Default::default() };
                        c.edit_role(&sid, &id, edit).await?;
                    }
                    Ok::<_, guild_core::ClientError>(())
                })
            });
        }))
    });
}

/// Edit a role (name, colour, badge, permissions, hoist).
pub fn open_edit_role(app: Entity<GuildApp>, this: &mut GuildApp, role: String, window: &mut Window, cx: &mut App) {
    let Some(sid) = this.server_id() else { return };
    let rid = RoleId(role);
    let Some(r) = this.manifest().and_then(|m| m.role(&rid)).cloned() else { return };
    let Ok(editor) = this.client.role_editor(&sid, Some(&rid)) else { return };
    let name = input(window, cx, "Role name", &r.name);
    let hex = format!("#{:06X}", r.color);
    let color = input(window, cx, "#5865F2", &hex);
    let emoji = input(window, cx, "e.g. 🛡️", r.emoji.as_deref().unwrap_or(""));
    let form = cx.new(|cx| {
        cx.observe(&color, |_, _, cx| cx.notify()).detach();
        RoleForm { name, color, emoji, perms: ticked(&editor), choices: editor.permissions, hoist: r.hoist, mentionable: r.mentionable }
    });
    let title = format!("Edit role: {}", r.name);
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2, rid2) = (form.clone(), app.clone(), sid.clone(), rid.clone());
        d.title(title.clone()).w(px(440.)).child(form.clone()).footer(footer("Save Changes", move |_, cx| {
            let f = form2.read(cx);
            let emoji = value(&f.emoji, cx);
            let edit = guild_core::client::RoleEdit {
                name: Some(value(&f.name, cx)),
                color: Some(u32::from_str_radix(value(&f.color, cx).trim_start_matches('#'), 16).unwrap_or(0x99aab5)),
                emoji: Some((!emoji.is_empty()).then_some(emoji)),
                permissions: Some(Permissions(f.perms)),
                hoist: Some(f.hoist),
                mentionable: Some(f.mentionable),
                ..Default::default()
            };
            let (sid, rid) = (sid2.clone(), rid2.clone());
            app2.update(cx, |a, cx| a.run(cx, move |c| async move { c.edit_role(&sid, &rid, edit).await }));
        }))
    });
}

pub fn confirm_delete_role(app: Entity<GuildApp>, this: &mut GuildApp, role: String, window: &mut Window, cx: &mut App) {
    let Some(sid) = this.server_id() else { return };
    let rid = RoleId(role);
    // Core's question, on the role editor: who loses it, and which
    // channels close.
    let Some(ask) = this.client.role_editor(&sid, Some(&rid)).ok().and_then(|e| e.delete).map(|d| d.confirm) else { return };
    confirm_asked(window, cx, ask, None, move |_, cx| {
        let (sid, rid) = (sid.clone(), rid.clone());
        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.delete_role(&sid, &rid).await }));
    });
}

pub fn confirm_remove_emoji(app: Entity<GuildApp>, sid: ServerId, name: String, window: &mut Window, cx: &mut App) {
    confirm_asked(window, cx, guild_core::asks::remove_emoji_confirm(&name), None, move |_, cx| {
        let (sid, name) = (sid.clone(), name.clone());
        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.remove_emoji(&sid, &name).await }));
    });
}

/// Transfer Ownership, after core's question (the phone's too).
pub fn confirm_transfer(app: Entity<GuildApp>, sid: ServerId, who: Aci, name: &str, server: &str, window: &mut Window, cx: &mut App) {
    confirm_asked(window, cx, guild_core::asks::transfer_ownership_confirm(name, server), None, move |_, cx| {
        let (who, sid) = (who.clone(), sid.clone());
        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.transfer_ownership(&sid, &who).await }));
    });
}

// ---------------------------------------------------------------- invite
// ---------------------------------------------------------------- invite

pub struct InviteForm {
    app: Entity<GuildApp>,
    sid: ServerId,
    /// The server when the dialog opened: who's in it or banned.
    manifest: Option<Manifest>,
    contacts: Vec<Contact>,
    loaded: bool,
    invited: BTreeSet<String>,
    sync: bool,
    /// Filters the list by name or number as you type.
    search: Entity<InputState>,
    _sub: Subscription,
}

impl Render for InviteForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ent = cx.entity();
        let mut list = div().flex().flex_col().gap_1();
        if !self.loaded {
            list = list.child(div().text_color(t::muted()).child("Loading contacts…"));
        }
        let query = self.search.read(cx).value().to_string();
        // Core's list: not in the server nor banned, in order, matching.
        let me = self.app.read(cx).client.me();
        let found = self.manifest.as_ref().map(|m| guild_core::admin_view::invite_candidates(m, &me, &self.contacts, &query)).unwrap_or_default();
        let shown = found.len();
        for (i, c) in found.iter().enumerate() {
            let done = self.invited.contains(&c.aci);
            let aci = Aci(c.aci.clone());
            let (app, sid, ent2) = (self.app.clone(), self.sid.clone(), ent.clone());
            let sync = self.sync;
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(div().flex().flex_col().child(div().text_color(t::text_strong()).child(SharedString::from(c.label.clone()))).when_some(c.number.clone(), |d, n| d.child(div().text_xs().text_color(t::faint()).child(SharedString::from(n)))))
                    .child(if done {
                        div().text_xs().text_color(t::green()).child("Invited").into_any_element()
                    } else {
                        Button::new(("inv", i))
                            .small()
                            .primary()
                            .label("Invite")
                            .on_click(move |_, _, cx| {
                                let who = aci.clone();
                                let sid = sid.clone();
                                ent2.update(cx, |f, cx| {
                                    f.invited.insert(who.0.clone());
                                    cx.notify()
                                });
                                app.update(cx, |a, cx| a.run(cx, move |c| async move { c.invite(&sid, &who, sync).await }));
                            })
                            .into_any_element()
                    }),
            );
        }
        let anyone = self.manifest.as_ref().is_some_and(|m| !guild_core::admin_view::invite_candidates(m, &me, &self.contacts, "").is_empty());
        if self.loaded && !anyone {
            list = list.child(div().text_color(t::muted()).child("Everyone you know is already here."));
        } else if self.loaded && shown == 0 {
            list = list.child(div().text_color(t::muted()).child("No one matches."));
        }
        let ent3 = ent.clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(self.loaded && anyone, |d| d.child(Input::new(&self.search)))
            .child(Checkbox::new("sync").label("They use sigcord (add them to the sync group)").checked(self.sync).on_click(move |v, _, cx| {
                let v = *v;
                ent3.update(cx, |f, cx| {
                    f.sync = v;
                    cx.notify()
                })
            }))
            .child(div().text_xs().text_color(t::faint()).child("People on the regular Signal app are added to channel groups only; untick the box for them."))
            .child(div().id("invite-list").max_h(px(320.)).overflow_y_scroll().child(list))
    }
}

pub fn open_invite(app: Entity<GuildApp>, this: &mut GuildApp, window: &mut Window, cx: &mut Context<GuildApp>) {
    let Some(sid) = this.server_id() else { return };
    let manifest = this.client.manifest(&sid);
    let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search contacts"));
    let form = cx.new(|cx| {
        let _sub = cx.subscribe(&search, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify()
            }
        });
        InviteForm { app: app.clone(), sid: sid.clone(), manifest, contacts: vec![], loaded: false, invited: BTreeSet::new(), sync: true, search: search.clone(), _sub }
    });
    let h = {
        let c = this.client.clone();
        this.rt.spawn(async move { c.contacts().await })
    };
    let form2 = form.clone();
    cx.spawn(async move |_, cx| {
        if let Ok(list) = h.await {
            let _ = form2.update(cx, |f, cx| {
                f.contacts = list;
                f.loaded = true;
                cx.notify()
            });
        }
    })
    .detach();
    let link = cx.new(|cx| crate::invites::LinkSection::new(app.clone(), sid.clone(), cx));
    window.open_dialog(cx, move |d, _, _| {
        d.title("Invite People").w(px(480.)).child(form.clone()).child(link.clone()).footer(
            div().flex().justify_end().pt_3().child(Button::new("done").primary().label("Done").on_click(|_, w, cx| w.close_dialog(cx))),
        )
    });
}

// ----------------------------------------------------------------- emoji

pub struct EmojiForm {
    /// File, its bytes, a preview, whether it moves, name, fallback.
    rows: Vec<EmojiRow>,
    /// Files that aren't PNG, APNG or WebP.
    skipped: Vec<String>,
}

struct EmojiRow {
    bytes: Vec<u8>,
    preview: ImageSource,
    animated: bool,
    name: Entity<InputState>,
    fallback: Entity<InputState>,
}

impl Render for EmojiForm {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut col = div().flex().flex_col().gap_2();
        for r in &self.rows {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(img(r.preview.clone()).size(px(32.)))
                    .child(div().flex_1().child(Input::new(&r.name)))
                    .when(r.animated, |d| d.child(div().px_1p5().py_0p5().rounded(px(4.)).bg(t::hover_strong()).text_xs().text_color(t::muted()).child("Animated")))
                    .child(div().w(px(80.)).child(Input::new(&r.fallback))),
            );
        }
        let skipped = (!self.skipped.is_empty()).then(|| {
            div().pt_2().text_xs().text_color(t::danger_text()).child(SharedString::from(format!(
                "Skipped {}: emoji must be PNG, APNG or WebP. Convert a GIF to APNG or animated WebP first.",
                self.skipped.join(", ")
            )))
        });
        div()
            .flex()
            .flex_col()
            .child(div().text_xs().text_color(t::faint()).pb_2().child(
                "Uploaded as one Signal sticker pack. PNG, or APNG and WebP to animate. Names are used as :name: in messages; the emoji on the right is what the regular Signal app shows for reactions.",
            ))
            .child(col)
            .children(skipped)
    }
}

pub fn pick_emoji_files(app: Entity<GuildApp>, this: &mut GuildApp, _window: &mut Window, cx: &mut Context<GuildApp>) {
    let Some(sid) = this.server_id() else { return };
    let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Choose PNG, APNG or WebP images".into()) });
    cx.spawn(async move |_, cx| {
        let Ok(Ok(Some(paths))) = rx.await else { return };
        let _ = cx.update(|cx| {
            let Some(window) = cx.active_window() else { return };
            let _ = window.update(cx, |_, window, cx| open_emoji_dialog(app.clone(), sid.clone(), paths.clone(), window, cx));
        });
    })
    .detach();
}

pub fn open_emoji_dialog(app: Entity<GuildApp>, sid: ServerId, paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let (paths, skipped): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| crate::media::emoji_file_ok(p));
    let skipped: Vec<String> = skipped.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
    let rows: Vec<_> = paths
        .into_iter()
        .map(|p| {
            // Core's name from the file's, and its fallback.
            let stem = guild_core::admin_view::emoji_name_for_file(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            let name = input(window, cx, "name", &stem);
            let fallback = input(window, cx, guild_core::admin_view::EMOJI_FALLBACK, guild_core::admin_view::EMOJI_FALLBACK);
            let bytes = std::fs::read(&p).unwrap_or_default();
            let animated = guild_core::emoji::image_format(&bytes).is_some_and(|f| f.animated());
            EmojiRow { preview: crate::media::emoji_source(bytes.clone()), bytes, animated, name, fallback }
        })
        .collect();
    let form = cx.new(|_| EmojiForm { rows, skipped });
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2) = (form.clone(), app.clone(), sid.clone());
        d.title("Upload emoji").w(px(480.)).child(form.clone()).footer(footer("Upload", move |_, cx| {
            let f = form2.read(cx);
            let mut items = vec![];
            for r in &f.rows {
                items.push(NewEmoji { name: value(&r.name, cx), image: r.bytes.clone(), fallback: value(&r.fallback, cx) });
            }
            let sid = sid2.clone();
            app2.update(cx, |a, cx| a.run(cx, move |c| async move { c.upload_emoji(&sid, items).await.map(|_| ()) }));
        }))
    });
}

// -------------------------------------------------------------- nickname

/// Set a server nickname: your own (anyone may), or someone else's (needs
/// manage_roles, which is what the manifest rules ask for).
pub fn open_nickname(app: Entity<GuildApp>, this: &mut GuildApp, who: Aci, window: &mut Window, cx: &mut App) {
    let Some(sid) = this.server_id() else { return };
    let is_me = who == this.client.me();
    let current = this.manifest().and_then(|m| m.members.get(&who)).and_then(|mm| mm.nickname.clone()).unwrap_or_default();
    // Without a server, display_name is the Signal profile name.
    let signal_name = this.client.display_name(&who);
    let nick = {
        let (placeholder, current) = (signal_name.clone(), current.clone());
        cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(placeholder);
            if !current.is_empty() {
                s.set_value(current, window, cx);
            }
            s
        })
    };
    let server = this.server_name();
    window.open_dialog(cx, move |d, _, _| {
        let (nick2, app2, sid2, who2) = (nick.clone(), app.clone(), sid.clone(), who.clone());
        d.title(if is_me { "Edit Server Profile" } else { "Change Nickname" })
            .w(px(420.))
            .child(div().text_xs().text_color(t::muted()).child(SharedString::from(if is_me {
                format!("How you appear in {server}. Other servers and the regular Signal app keep showing your Signal name.")
            } else {
                format!("How {signal_name} appears to everyone in {server}.")
            })))
            .child(label("NICKNAME"))
            .child(Input::new(&nick))
            .child(div().pt_1().text_xs().text_color(t::faint()).child(SharedString::from(format!("Leave it empty to show the Signal name, {signal_name}."))))
            .footer(footer("Save", move |_, cx| {
                let n = value(&nick2, cx);
                let nickname = (!n.is_empty()).then_some(n);
                let (sid, who) = (sid2.clone(), who2.clone());
                app2.update(cx, |a, cx| {
                    a.run(cx, move |c| async move { c.set_member_nickname(&sid, &who, nickname).await })
                });
            }))
    });
}

// ---------------------------------------------------------- member panel
// ---------------------------------------------------------- member panel

pub fn member_panel(app: &mut GuildApp, mv: &MemberView, cx: &mut Context<GuildApp>) -> AnyElement {
    let Some(sid) = app.server_id() else { return div().into_any_element() };
    let who = Aci(mv.aci.clone());
    // What we may do to them, from core: the roles to show (theirs, and
    // any we could give them), and which we may change.
    let can = app.client.member_actions(&sid, &who);
    let is_me = can.me;
    let toggles = can.roles.iter().any(|r| r.toggle);
    let mut roles = div().flex().flex_wrap().gap_1();
    for (i, r) in can.roles.iter().enumerate() {
        let (has, toggle) = (r.has, r.toggle);
        let (rid, who, sid) = (RoleId(r.id.clone()), who.clone(), sid.clone());
        roles = roles.child(
            div()
                .id(("mrole", i))
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_0p5()
                .rounded(px(10.))
                .border_1()
                .border_color(if has { rgb(r.color) } else { t::hover_strong() })
                .bg(if has { t::rail() } else { t::sidebar() })
                .text_xs()
                .text_color(if has { t::text_strong() } else { t::faint() })
                .child(div().size(px(8.)).rounded_full().bg(rgb(if r.color == 0 { 0x99aab5 } else { r.color })))
                .child(crate::twemoji::line(&format!("{}{}", r.emoji.clone().map(|e| e + " ").unwrap_or_default(), r.name), px(14.)))
                .when(toggle, |d| {
                    d.cursor_pointer().hover(|s| s.border_color(t::accent())).on_click(cx.listener(move |a, _, _, cx| {
                        let (rid, who, sid) = (rid.clone(), who.clone(), sid.clone());
                        a.run(cx, move |c| async move { c.set_role(&sid, &who, &rid, !has).await })
                    }))
                }),
        );
    }
    let (can_kick, can_ban, can_nick, can_transfer) = (can.kick, can.ban, can.nickname, can.transfer);
    // `danger`: a red button; `risky`: plain until hovered, then red.
    let small = |id: &'static str, text: &'static str, danger: bool, risky: bool| {
        div()
            .id(id)
            .px_2()
            .py_1()
            .rounded(px(4.))
            .bg(if danger { t::danger() } else { t::chat() })
            .text_color(if danger { t::on_fill() } else { t::text() })
            .text_xs()
            .cursor_pointer()
            .hover(move |s| if danger { s.opacity(0.85) } else if risky { s.bg(t::danger()).text_color(t::on_fill()) } else { s.bg(t::hover_strong()) })
            .child(text)
    };
    let mut actions = div().flex().flex_wrap().gap_1().pt_2();
    if !is_me {
        let blocked = app.client.blocked().contains(&who);
        let who2 = who.clone();
        actions = actions.child(
            div()
                .id("message")
                .px_2()
                .py_1()
                .rounded(px(4.))
                .bg(t::accent())
                .text_color(t::on_accent())
                .text_xs()
                .cursor_pointer()
                .hover(|s| s.opacity(0.85))
                .child("Message")
                .on_click(cx.listener(move |a, _, _, cx| a.open_dm_with(who2.clone(), cx))),
        );
        let who = who.clone();
        actions = actions.child(small("block", if blocked { "Unblock" } else { "Block" }, false, !blocked).on_click(cx.listener(move |a, _, w, cx| {
            a.set_blocked_ui(who.clone(), !blocked, w, cx);
        })));
    }
    if can_nick {
        let who = who.clone();
        actions = actions.child(small("nick", if is_me { "Edit Server Profile" } else { "Nickname" }, false, false).on_click(cx.listener(move |a, _, w, cx| {
            open_nickname(cx.entity(), a, who.clone(), w, cx);
        })));
    }
    // Kick and Ban ask first, in core's words, with an optional reason
    // for the audit log (as Discord). Red as their questions are
    // (`Confirm::danger`): they remove someone.
    if let Some(ask) = can.kick_confirm.clone() {
        let (who, sid) = (who.clone(), sid.clone());
        actions = actions.child(small("kick", "Kick", ask.danger, !ask.danger).on_click(cx.listener(move |_, _, w, cx| {
            let (who, sid, app) = (who.clone(), sid.clone(), cx.entity());
            confirm_with_reason(w, cx, ask.clone(), move |reason, _, cx| {
                let (who, sid) = (who.clone(), sid.clone());
                app.update(cx, |a, cx| a.run(cx, move |c| async move { c.kick_with_reason(&sid, &who, &reason).await }));
            });
        })));
    }
    if let Some(ask) = can.ban_confirm.clone() {
        let (who, sid) = (who.clone(), sid.clone());
        actions = actions.child(small("ban", "Ban", ask.danger, !ask.danger).on_click(cx.listener(move |_, _, w, cx| {
            let (who, sid, app) = (who.clone(), sid.clone(), cx.entity());
            confirm_with_reason(w, cx, ask.clone(), move |reason, _, cx| {
                let (who, sid) = (who.clone(), sid.clone());
                app.update(cx, |a, cx| a.run(cx, move |c| async move { c.ban_with_reason(&sid, &who, &reason).await }));
            });
        })));
    }
    let timed_out = mv.timed_out_until.filter(|u| *u > crate::app::now_ms_pub());
    let can_timeout = can.timeout || can.untimeout;
    if can_timeout {
        let aci = mv.aci.clone();
        actions = actions.child(small("timeout", if can.untimeout { "Remove Timeout" } else { "Time Out" }, false, true).on_click(cx.listener(move |a, ev: &ClickEvent, _, cx| {
            a.open_member_menu(aci.clone(), ev.position(), cx);
        })));
    }
    if can_transfer {
        let (who, sid, name) = (who.clone(), sid.clone(), mv.name.clone());
        actions = actions.child(small("transfer", "Transfer Ownership", false, true).on_click(cx.listener(move |a, _, w, cx| {
            let (who, sid) = (who.clone(), sid.clone());
            let app = cx.entity();
            confirm_transfer(app, sid, who, &name, &a.server_name(), w, cx);
        })));
    }
    let actions = (!is_me || can_nick || can_kick || can_ban || can_timeout || can_transfer).then_some(actions);
    let timed_line = timed_out.map(|u| {
        div()
            .flex()
            .items_start()
            .gap_1()
            .text_xs()
            .text_color(t::danger())
            .child(div().pt_0p5().flex_none().child(crate::twemoji::icon("clock", px(12.)).text_color(t::danger())))
            .child(div().flex_1().min_w(px(0.)).child(SharedString::from(format!("Timed out until {}", crate::app::fmt_when_pub(u)))))
    });
    div()
        .mb_2()
        .p_3()
        .rounded(px(8.))
        .bg(t::rail())
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .justify_between()
                .child(div().font_weight(FontWeight::BOLD).text_color(t::role_color(mv.color)).child(SharedString::from(mv.name.clone())))
                .child(div().id("close-member").cursor_pointer().text_color(t::muted()).child("✕").on_click(cx.listener(|a, _, _, cx| {
                    a.clear_member_selection();
                    cx.notify();
                }))),
        )
        .child(div().text_xs().text_color(t::faint()).child(SharedString::from(if mv.uses_client {
            "Uses sigcord"
        } else if mv.syncs {
            "Hasn’t started sigcord yet"
        } else {
            "Uses the regular Signal app"
        })))
        .children(timed_line)
        .child(div().pt_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(if toggles { "ROLES (click to toggle)" } else { "ROLES" }))
        .child(roles)
        .children(actions)
        .children(app.render_in_common(&mv.aci, cx))
        .into_any_element()
}
