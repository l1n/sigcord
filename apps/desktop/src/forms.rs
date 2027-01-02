//! Admin dialogs (create and edit channels and roles, invite, emoji
//! upload, nicknames, confirmations) and the member management panel.

use crate::app::GuildApp;
use crate::says::{Says as _, Words as _};
use crate::theme as t;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use crate::pictures::{img, Held};
use gpui_kit::*;
use guild_core::button_words::{CANCEL, SAVE, SAVE_CHANGES};
use guild_core::client::NewEmoji;
use guild_core::server_words as sw;
use guild_core::views::*;
use guild_core::{Aci, CategoryId, ChannelId, ChannelKind, Contact, Manifest, Permissions, RoleId, ServerId, Visibility};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

#[track_caller]
pub(crate) fn label(text: impl Into<SharedString>) -> Div {
    div().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(text)
}

pub(crate) fn chip(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let text = text.into();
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
        .child(crate::twemoji::line(&text, px(14.)))
        .says_on(text, on)
}

/// Enter does nothing to a dialog itself. The component library has it
/// close one as OK would, but our dialogs act by their own buttons: it threw
/// away what was typed. A box that wants Enter hears `PressEnter` (a
/// dialog of one box through [`Submit`]), and a button with the focus is
/// still pressed by it.
pub(crate) fn init(cx: &mut App) {
    // Not translated: the component library's name for where the keys go.
    cx.bind_keys([KeyBinding::new("enter", NoAction, Some("Dialog"))]);
}

/// Whether `ev` is Enter in `field` for its row's button (Save, Add): not
/// the one that ends an input method's composition.
pub(crate) fn entered(field: &Entity<InputState>, ev: &InputEvent, cx: &App) -> bool {
    matches!(ev, InputEvent::PressEnter { .. }) && !field.read(cx).is_composing()
}

pub(crate) fn footer(ok: &'static str, on_ok: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .flex()
        .justify_end()
        .gap_2()
        .pt_3()
        .child(Button::new("cancel").ghost().label(CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx)))
        .child(Button::new("ok").primary().label(ok).on_click(move |_, w, cx| {
            on_ok(w, cx);
            w.close_dialog(cx);
        }))
}

/// What a dialog's main button does, for the button and for Enter in the
/// dialog's box alike: Discord's Enter submits a dialog whose only text
/// box is one line. Not one with a red button, nor a form of several
/// boxes, where Enter is too easily pressed on the way.
#[derive(Clone)]
pub(crate) struct Submit {
    ready: Rc<dyn Fn(&App) -> bool>,
    go: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl Submit {
    pub(crate) fn new(go: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Submit { ready: Rc::new(|_| true), go: Rc::new(go) }
    }

    /// Does `go`, then closes the dialog.
    pub(crate) fn closing(go: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self::new(move |w, cx| {
            go(w, cx);
            w.close_dialog(cx);
        })
    }

    /// Only while `ready`: the button is disabled else, and Enter does
    /// nothing.
    pub(crate) fn when(self, ready: impl Fn(&App) -> bool + 'static) -> Self {
        Submit { ready: Rc::new(ready), ..self }
    }

    pub(crate) fn press(&self, window: &mut Window, cx: &mut App) {
        if (self.ready)(cx) {
            (self.go)(window, cx)
        }
    }

    /// `button`, doing this.
    pub(crate) fn on(&self, button: Button, cx: &App) -> Button {
        let me = self.clone();
        // Spoken: the button's own label.
        button.disabled(!(self.ready)(cx)).on_click(move |_, w, cx| me.press(w, cx))
    }

    /// Enter in `field` presses it, while what this returns is kept (by the
    /// dialog's builder, so it goes with the dialog). The Enter that ends
    /// an input method's composition is the input method's.
    pub(crate) fn on_enter(&self, field: &Entity<InputState>, window: &mut Window, cx: &mut App) -> Subscription {
        let me = self.clone();
        window.subscribe(field, cx, move |field, ev: &InputEvent, w, cx| {
            if entered(&field, ev, cx) {
                me.press(w, cx)
            }
        })
    }

    /// Cancel, and the button, called `ok`.
    pub(crate) fn footer(&self, ok: impl Into<SharedString>, cx: &App) -> Div {
        div()
            .flex()
            .justify_end()
            .gap_2()
            .pt_3()
            .child(Button::new("cancel").ghost().label(CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx)))
            .child(self.on(Button::new("ok").primary().label(ok.into()), cx))
    }
}

/// Cancel plus the button that does it: red (`danger`) for things that
/// can't be undone, else the accent colour.
fn ask_footer(ok: SharedString, danger: bool, on_ok: Rc<dyn Fn(&mut Window, &mut App)>) -> impl IntoElement {
    div()
        .flex()
        .justify_end()
        .gap_2()
        .pt_3()
        .child(Button::new("cancel").ghost().label(CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx)))
        .child(div().debug_selector(|| "ask-ok".into()).child(Button::new("ok").with_variant(if danger { ButtonVariant::Danger } else { ButtonVariant::Primary }).label(ok).on_click(move |_, w, cx| {
            on_ok(w, cx);
            w.close_dialog(cx);
        })))
}

/// Ask before doing something hard to undo: core's question (a Confirm
/// with no Reason field, `guild_core::asks`), its button red where core
/// says it deletes or removes. `quote` shows what is affected (for a
/// message: its author and text).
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
                .when(!who.is_empty(), |d| d.child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(who)))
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
        .child(div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(guild_core::lang::capitals(&field.label).into_owned()))
        .child(Input::new(input).aria_label(field.label.clone()))
        .child(div().pt_1().text_xs().text_color(t::faint()).words(field.hint.clone()))
}

pub(crate) fn input(window: &mut Window, cx: &mut App, placeholder: impl Into<SharedString>, value: &str) -> Entity<InputState> {
    let (v, placeholder) = (value.to_string(), placeholder.into());
    cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(placeholder);
        if !v.is_empty() {
            s.set_value(v, window, cx);
        }
        s
    })
}

/// A box of several lines, as `input`: Enter starts one, and it grows from
/// `rows.0` to `rows.1`, then scrolls.
pub(crate) fn lines(window: &mut Window, cx: &mut App, placeholder: impl Into<SharedString>, value: &str, rows: (usize, usize)) -> Entity<TextareaState> {
    let (v, placeholder) = (value.to_string(), placeholder.into());
    cx.new(|cx| {
        let mut s = TextareaState::new(window, cx).placeholder(placeholder).auto_grow(rows.0, rows.1);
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
    let w = sw::overview::WORDS;
    let name = input(window, cx, w.name.text(), "");
    let icon = input(window, cx, w.icon_optional.text(), w.new_icon);
    window.open_dialog(cx, move |d, _, _| {
        let (name2, icon2, app2) = (name.clone(), icon.clone(), app.clone());
        d.title(w.create_title.text())
            .w(px(440.))
            .child(div().text_color(t::muted()).text_xs().words(w.create_note.text()))
            .child(label(w.name_heading.text()))
            .child(Input::new(&name).aria_label(w.name.text()))
            .child(label(w.icon_heading.text()))
            .child(Input::new(&icon).aria_label(w.icon.text()))
            .child(
                div().pt_4().flex().items_center().gap_1().text_sm().text_color(t::muted()).words(w.from_template_ask.text()).child(
                    div().id("to-template").text_color(t::link()).cursor_pointer().hover(|s| s.underline()).child(sw::template::WORDS.create_title.text()).says(sw::template::WORDS.create_title.text()).on_click({
                        let app = app.clone();
                        move |_, w, cx| {
                            w.close_dialog(cx);
                            crate::templates::open_from_template(app.clone(), None, w, cx);
                        }
                    }),
                ),
            )
            .child(
                div().pt_1().flex().items_center().gap_1().text_sm().text_color(t::muted()).words(w.have_invite_ask.text()).child(
                    div().id("to-join").text_color(t::link()).cursor_pointer().hover(|s| s.underline()).child(sw::invites::WORDS.join_title.text()).says(sw::invites::WORDS.join_title.text()).on_click({
                        let app = app.clone();
                        move |_, w, cx| {
                            w.close_dialog(cx);
                            crate::invites::open_join(app.clone(), None, w, cx);
                        }
                    }),
                ),
            )
            .footer(footer(w.create.text(), move |_, cx| {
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


pub struct ChannelForm {
    name: Entity<InputState>,
    topic: Entity<InputState>,
    categories: Vec<CategoryView>,
    pub(crate) category: Option<String>,
    /// Creating, and no category was picked yet: what core picks one from,
    /// again whenever the kind changes.
    shelves: Option<Vec<guild_core::admin_view::Shelf>>,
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
        self.set_key("voice");
        self.name.update(cx, |s, cx| s.set_value(name.to_string(), window, cx));
        cx.notify();
    }

    /// Pick Stage (the shots do).
    #[allow(dead_code)]
    pub fn debug_stage(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.debug_voice(name, window, cx);
        self.set_key("stage");
    }

    /// The kind picked, as core's editor names it.
    pub(crate) fn key(&self) -> String {
        let kind = if self.stage {
            "stage"
        } else if self.voice {
            "voice"
        } else if self.announcement {
            "announcement"
        } else {
            "text"
        };
        guild_core::channel_editor::kind_key(kind, self.forum, self.media)
    }

    /// Pick a kind: what core says it saves.
    pub(crate) fn set_key(&mut self, key: &str) {
        let p = guild_core::channel_editor::kind_parts(key);
        (self.forum, self.media) = (p.forum, p.media);
        (self.announcement, self.voice, self.stage) = (p.kind == "announcement", p.kind == "voice", p.kind == "stage");
        if let Some(shelves) = &self.shelves {
            self.category = guild_core::admin_view::default_category(shelves, self.kind()).map(String::from);
        }
    }

    /// Pick a category: it stays, whatever the kind is then.
    pub(crate) fn set_category(&mut self, id: Option<String>) {
        (self.category, self.shelves) = (id, None);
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
        let w = sw::channel::WORDS;
        let mut cats = div().flex().flex_wrap().gap_1();
        let none_on = self.category.is_none();
        cats = cats.child(chip("cat-none", w.no_category.text(), none_on).on_click(cx.listener(|f, _, _, cx| {
            f.set_category(None);
            cx.notify()
        })));
        for (i, c) in self.categories.iter().enumerate() {
            let Some(id) = c.id.clone() else { continue };
            let on = self.category.as_ref() == Some(&id);
            cats = cats.child(chip(("cat", i), c.name.clone(), on).on_click(cx.listener(move |f, _, _, cx| {
                f.set_category(Some(id.clone()));
                cx.notify()
            })));
        }
        // Discord's kinds, one at a time, from core (the phone's too).
        let key = self.key();
        let choices = guild_core::channel_editor::kind_choices(&key);
        let help = choices.iter().find(|c| c.key == key).map(|c| c.help.clone()).unwrap_or_default();
        let mut kinds = div().flex().gap_1().flex_wrap();
        for (i, c) in choices.into_iter().enumerate() {
            let k = c.key.clone();
            kinds = kinds.child(chip(("kind", i), c.label, c.key == key).on_click(cx.listener(move |f, _, _, cx| {
                f.set_key(&k);
                cx.notify()
            })));
        }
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
                            .says(guild_core::spoken::does(guild_core::spoken::Does::Remove, &tag))
                            .on_click(cx.listener(move |f, _, _, cx| {
                                f.tags.retain(|t| *t != tag);
                                cx.notify()
                            })),
                    ),
            );
        }
        if self.tags.is_empty() {
            tag_row = tag_row.child(div().text_xs().text_color(t::faint()).words(w.no_tags.text()));
        }
        let add_tag = div()
            .pt_1()
            .flex()
            .gap_2()
            .child(div().flex_1().child(Input::new(&self.tag_input).aria_label(w.new_tag.text())))
            .child(Button::new("add-tag").small().label(w.add_tag.text()).on_click(cx.listener(|f, _, w, cx| {
                let tag = value(&f.tag_input, cx);
                if !tag.is_empty() && !f.tags.contains(&tag) && f.tags.len() < guild_core::limits::MAX_FORUM_TAGS {
                    f.tags.push(tag);
                }
                f.tag_input.update(cx, |s, cx| s.set_value("", w, cx));
                cx.notify()
            })));
        let mut slow = div().flex().flex_wrap().gap_1();
        // Discord's lengths, from core (the phone's too), with one set
        // elsewhere kept among them.
        for (i, c) in guild_core::choices::slowmode_choices(u64::from(self.slowmode)).into_iter().enumerate() {
            let (label, secs) = (c.label, c.secs.unwrap_or(0) as u32);
            slow = slow.child(chip(("slow", i), label, self.slowmode == secs).on_click(cx.listener(move |f, _, _, cx| {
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
                    .accessibility_label(role_label.clone())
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
            .child(label(w.name_heading.text()))
            .child(Input::new(&self.name).aria_label(w.name.text()))
            .child(label(w.topic_heading.text()))
            .child(Input::new(&self.topic).aria_label(w.topic.text()))
            .child(label(w.category_heading.text()))
            .child(cats)
            .child(label(w.type_heading.text()))
            .child(kinds)
            .when(!help.is_empty(), |d| d.child(div().pt_1().text_xs().text_color(t::faint()).words(help)))
            .when(!self.following.is_empty(), |d| {
                d.child(label(w.following_heading.text())).children(self.following.iter().map(|f| {
                    div().flex().items_center().gap_1().text_sm().text_color(t::text()).child(crate::twemoji::emoji("📢", px(14.))).child(crate::twemoji::line(f, px(16.)))
                })).child(div().pt_1().text_xs().text_color(t::faint()).words(w.following_note.text()))
            })
            .when(self.forum, |d| {
                d.child(label(if self.media { w.post_tags_heading } else { w.forum_tags_heading }.text()))
                    .child(tag_row)
                    .child(add_tag)
            })
            .child(label(w.slowmode_heading.text()))
            .child(slow)
            .child(div().pt_1().text_xs().text_color(t::faint()).child(sw::channel::slowmode(u64::from(self.slowmode))))
            .child(label(w.private_heading.text()))
            .child(if self.roles.is_empty() { div().text_xs().text_color(t::faint()).words(sw::roles::WORDS.none.text()).into_any_element() } else { roles.into_any_element() })
            .child(div().pt_2().text_xs().text_color(t::faint()).child(w.private_note.text()))
            .child(label(w.membership_heading.text()))
            .child(Checkbox::new("opt-in").label(w.opt_in.text()).checked(self.opt_in).on_click(move |v, _, cx| {
                let v = *v;
                ent_opt.update(cx, |f, cx| {
                    f.opt_in = v;
                    cx.notify()
                })
            }))
            .child(div().pt_1().text_xs().text_color(t::faint()).words(w.opt_in_note.text()))
            .child(label(w.age_heading.text()))
            .child(Checkbox::new("age-restricted").label(w.age.text()).checked(self.age_restricted).on_click(move |v, _, cx| {
                let v = *v;
                ent_age.update(cx, |f, cx| {
                    f.age_restricted = v;
                    cx.notify()
                })
            }))
            .child(div().pt_1().text_xs().text_color(t::faint()).words(w.age_note.text()))
            // Core's rule, the phone's too: a text or announcement chat.
            .when_some(self.directory.filter(|_| guild_core::channel_editor::directory_ok(&self.key())), |d, on| {
                d.child(label(w.discovery_heading.text()))
                    .child(Checkbox::new("directory").label(w.directory.text()).checked(on).on_click(move |v, _, cx| {
                        let v = *v;
                        ent_dir.update(cx, |f, cx| {
                            f.directory = Some(v);
                            cx.notify()
                        })
                    }))
                    .child(div().pt_1().text_xs().text_color(t::faint()).words(w.directory_note.text()))
            });
        let Some(perms) = self.perms.clone() else { return overview.into_any_element() };
        // Discord's Overview / Permissions pages.
        let tab = |id: &'static str, key: &'static str, text: &'static str, on: bool| {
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
                .when(on, |d| d.debug_selector(move || format!("channel-page-open-{key}")))
                .child(text)
                .says_tab(text, on)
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
                    .child(tab("page-overview", "overview", w.overview.text(), !page).on_click(cx.listener(|f, _, _, cx| {
                        f.perms_page = false;
                        cx.notify()
                    })))
                    .child(tab("page-perms", "permissions", guild_core::menu_words::PERMISSIONS.text(), page).on_click(cx.listener(|f, _, _, cx| {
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
    let shelves: Vec<_> = categories.iter().filter_map(guild_core::admin_view::Shelf::of).collect();
    // Core's pick for a new text channel: the first category.
    let first = guild_core::admin_view::default_category(&shelves, ChannelKind::Text).map(String::from);
    let roles = this.members_list().roles.clone();
    let name = input(window, cx, sw::channel::WORDS.new_name.text(), "");
    let topic = input(window, cx, sw::channel::WORDS.topic_hint.text(), "");
    let tag_input = input(window, cx, sw::channel::WORDS.tag_hint.text(), "");
    let form = cx.new(|_| ChannelForm { name, topic, categories, category: first, shelves: Some(shelves), announcement: false, roles, gated: BTreeSet::new(), opt_in: false, slowmode: 0, forum: false, media: false, voice: false, stage: false, age_restricted: false, following: vec![], directory: None, tags: vec![], tag_input, perms: None, perms_page: false });
    let shown = form.clone();
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2) = (form.clone(), app.clone(), sid.clone());
        d.title(guild_core::menu_words::CREATE_CHANNEL.text()).w(px(480.)).child(form.clone()).footer(footer(guild_core::menu_words::CREATE_CHANNEL.text(), move |_, cx| {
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
    let name = input(window, cx, sw::channel::WORDS.name_hint.text(), &ch.name);
    let topic = input(window, cx, sw::channel::WORDS.topic_hint.text(), &ch.topic);
    let gated = match &ch.visibility {
        Visibility::Roles(rs) => rs.iter().map(|r| r.0.clone()).collect(),
        Visibility::Everyone => BTreeSet::new(),
    };
    let tag_input = input(window, cx, sw::channel::WORDS.tag_hint.text(), "");
    let following: Vec<String> = this.client.channel_follows(&sid).into_iter().filter(|f| f.target == ch.name).map(|f| sw::channel::followed(&f.source, &f.by)).collect();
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
        shelves: None,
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
        directory: Some(was_directory),
        tags: ch.tags.clone(),
        tag_input,
    });
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2, cid2) = (form.clone(), app.clone(), sid.clone(), cid.clone());
        let (app3, sid3, cid3, name3) = (app.clone(), sid.clone(), cid.clone(), ch.name.clone());
        let save = Button::new("ok").primary().label(SAVE_CHANGES.text()).on_click(move |_, w, cx| {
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
            // A kind that can't be a directory isn't one any more.
            let directory = f.directory.map(|on| on && guild_core::channel_editor::directory_ok(&f.key())).filter(|on| *on != was_directory);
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
        let delete = Button::new("delete-channel").danger().label(guild_core::menu_words::DELETE_CHANNEL.text()).on_click(move |_, w, cx| {
            confirm_delete_channel(app3.clone(), sid3.clone(), cid3.clone(), name3.clone(), w, cx);
        });
        d.title(guild_core::menu_words::EDIT_CHANNEL.text()).w(px(480.)).child(form.clone()).footer(
            div()
                .w_full()
                .flex()
                .justify_between()
                .pt_3()
                .child(delete)
                .child(div().flex().gap_2().child(Button::new("cancel").ghost().label(CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx))).child(save)),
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
    let name = input(window, cx, guild_core::menu_words::CATEGORY_NAME.text(), "");
    let name2 = name.clone();
    let submit = Submit::closing(move |_, cx| {
        let (n, sid) = (value(&name2, cx), sid.clone());
        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.create_category(&sid, &n).await.map(|_| ()) }));
    });
    let enter = submit.on_enter(&name, window, cx);
    window.open_dialog(cx, move |d, _, cx| {
        let _ = &enter;
        d.title(guild_core::menu_words::CREATE_CATEGORY.text()).w(px(400.)).child(label(guild_core::lang::capitals(guild_core::menu_words::CATEGORY_NAME.text()))).child(Input::new(&name).aria_label(guild_core::menu_words::CATEGORY_NAME.text())).footer(submit.footer(sw::overview::WORDS.create.text(), cx))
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
    /// Core's swatches (the phone's too), the role's own first.
    colors: Vec<u32>,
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
        let w = sw::roles::WORDS;
        let swatch = parse_color(&self.color.read(cx).value());
        let mut swatches = div().flex().flex_wrap().gap_1p5().pb_1();
        for (i, c) in self.colors.iter().copied().enumerate() {
            swatches = swatches.child(
                div()
                    .id(("swatch", i))
                    .size(px(22.))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(rgb(c))
                    .when(c == swatch, |d| d.border_2().border_color(t::text_strong()))
                    .says_tab(guild_core::spoken::color(c), c == swatch)
                    .on_click(cx.listener(move |f, _, w, cx| f.color.update(cx, |s, cx| s.set_value(format!("#{c:06X}"), w, cx)))),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(label(w.name_heading.text()))
            .child(Input::new(&self.name).aria_label(w.name.text()))
            .child(label(w.colour_heading.text()))
            .child(swatches)
            .child(div().flex().items_center().gap_2().child(div().size(px(24.)).rounded(px(4.)).bg(rgb(swatch))).child(div().flex_1().child(Input::new(&self.color).aria_label(w.colour.text()))))
            .child(label(w.badge_heading.text()))
            .child(Input::new(&self.emoji).aria_label(w.badge.text()))
            .child(div().pt_2().child(Checkbox::new("hoist").label(w.hoist.text()).checked(self.hoist).on_click(move |v, _, cx| {
                let v = *v;
                ent2.update(cx, |f, cx| {
                    f.hoist = v;
                    cx.notify()
                })
            })))
            .child(div().pt_1().child(Checkbox::new("mentionable").label(w.mentionable.text()).checked(self.mentionable).on_click(move |v, _, cx| {
                let v = *v;
                ent3.update(cx, |f, cx| {
                    f.mentionable = v;
                    cx.notify()
                })
            })))
            .child(div().pt_0p5().text_xs().text_color(t::faint()).words(sw::roles::mention_note()))
            .child(label(w.permissions_heading.text()))
            .child(perms)
    }
}

/// The colour box's hex, or core's no-colour grey.
fn parse_color(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim().trim_start_matches('#'), 16).unwrap_or(guild_core::admin_view::NO_ROLE_COLOR)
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
    // Core's start (the phone's too): the first swatch, shown apart.
    let start = editor.start.clone();
    let hex = format!("#{:06X}", start.color);
    let name = input(window, cx, sw::roles::WORDS.name.text(), &start.name);
    let color = input(window, cx, "#5865F2", &hex);
    let emoji = input(window, cx, sw::overview::example("🛡️"), &start.emoji);
    let form = cx.new(|cx| {
        cx.observe(&color, |_, _, cx| cx.notify()).detach();
        RoleForm { name, color, emoji, perms: ticked(&editor), choices: editor.permissions, hoist: start.hoist, mentionable: start.mentionable, colors: editor.colors }
    });
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2) = (form.clone(), app.clone(), sid.clone());
        d.title(sw::roles::WORDS.create.text()).w(px(440.)).child(form.clone()).footer(footer(sw::roles::WORDS.create.text(), move |_, cx| {
            let f = form2.read(cx);
            let name = value(&f.name, cx);
            let color = parse_color(&value(&f.color, cx));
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
    let Ok(editor) = this.client.role_editor(&sid, Some(&rid)) else { return };
    // Core's start: the role as it is (the phone's too).
    let start = editor.start.clone();
    let name = input(window, cx, sw::roles::WORDS.name.text(), &start.name);
    let hex = format!("#{:06X}", start.color);
    let color = input(window, cx, "#5865F2", &hex);
    let emoji = input(window, cx, sw::overview::example("🛡️"), &start.emoji);
    let form = cx.new(|cx| {
        cx.observe(&color, |_, _, cx| cx.notify()).detach();
        RoleForm { name, color, emoji, perms: ticked(&editor), choices: editor.permissions, hoist: start.hoist, mentionable: start.mentionable, colors: editor.colors }
    });
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2, rid2) = (form.clone(), app.clone(), sid.clone(), rid.clone());
        d.title(sw::roles::WORDS.edit.text()).w(px(440.)).child(form.clone()).footer(footer(SAVE_CHANGES.text(), move |_, cx| {
            let f = form2.read(cx);
            let emoji = value(&f.emoji, cx);
            let edit = guild_core::client::RoleEdit {
                name: Some(value(&f.name, cx)),
                color: Some(parse_color(&value(&f.color, cx))),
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
    /// What the last invite said, and whether it failed.
    said: Option<(String, bool)>,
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
            list = list.child(div().text_color(t::muted()).words(sw::invites::WORDS.loading.text()));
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
                    .child(div().flex().flex_col().child(div().text_color(t::text_strong()).words(c.label.clone())).when_some(c.number.clone(), |d, n| d.child(div().text_xs().text_color(t::faint()).words(n))))
                    .child(if done {
                        div().text_xs().text_color(t::green()).words(sw::invites::WORDS.invited.text()).into_any_element()
                    } else {
                        let label = c.label.clone();
                        let invite = Button::new(("inv", i))
                            .small()
                            .primary()
                            .label(sw::invites::WORDS.invite.text())
                            .accessibility_label(guild_core::spoken::does(guild_core::spoken::Does::Invite, &c.label))
                            .on_click(move |_, _, cx| {
                                let (who, sid) = (aci.clone(), sid.clone());
                                let h = {
                                    let a = app.read(cx);
                                    let (c, who) = (a.client.clone(), who.clone());
                                    a.rt.spawn(async move { c.invite_told(&sid, &who, sync).await })
                                };
                                ent2.update(cx, |f, cx| {
                                    f.invited.insert(who.0.clone());
                                    cx.notify();
                                    // Here, as the dialog covers the app's notices.
                                    cx.spawn(async move |this, cx| {
                                        let res = h.await;
                                        let _ = this.update(cx, |f, cx| {
                                            let (text, bad) = match crate::outcome::of(res) {
                                                Ok(said) => (said, false),
                                                Err(why) => (why, true),
                                            };
                                            if bad {
                                                f.invited.remove(&who.0);
                                            }
                                            f.said = Some((text, bad));
                                            cx.notify()
                                        });
                                    })
                                    .detach();
                                });
                            });
                        div().debug_selector(move || format!("invite-{label}")).child(invite).into_any_element()
                    }),
            );
        }
        let anyone = self.manifest.as_ref().is_some_and(|m| !guild_core::admin_view::invite_candidates(m, &me, &self.contacts, "").is_empty());
        if self.loaded && !anyone {
            list = list.child(div().text_color(t::muted()).words(sw::invites::WORDS.all_here.text()));
        } else if self.loaded && shown == 0 {
            list = list.child(div().text_color(t::muted()).words(sw::invites::WORDS.no_match.text()));
        }
        let ent3 = ent.clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when_some(self.said.clone(), |d, (text, bad)| {
                let bg = if bad { t::danger_tint() } else { t::chip_me() };
                d.child(div().debug_selector(|| "invite-said".into()).px_3().py_2().rounded(px(6.)).bg(bg).text_xs().text_color(t::text_strong()).words(text))
            })
            .when(self.loaded && anyone, |d| d.child(Input::new(&self.search)))
            .child(Checkbox::new("sync").label(sw::invites::WORDS.on_sigcord.text()).checked(self.sync).on_click(move |v, _, cx| {
                let v = *v;
                ent3.update(cx, |f, cx| {
                    f.sync = v;
                    cx.notify()
                })
            }))
            .child(div().text_xs().text_color(t::faint()).words(sw::invites::WORDS.on_sigcord_note.text()))
            .child(div().id("invite-list").max_h(px(320.)).overflow_y_scroll().child(list))
    }
}

pub fn open_invite(app: Entity<GuildApp>, this: &mut GuildApp, window: &mut Window, cx: &mut Context<GuildApp>) {
    let Some(sid) = this.server_id() else { return };
    let manifest = this.client.manifest(&sid);
    let search = cx.new(|cx| InputState::new(window, cx).placeholder(sw::invites::WORDS.search.text()));
    let form = cx.new(|cx| {
        let _sub = cx.subscribe(&search, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify()
            }
        });
        InviteForm { app: app.clone(), sid: sid.clone(), manifest, contacts: vec![], loaded: false, invited: BTreeSet::new(), said: None, sync: true, search: search.clone(), _sub }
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
        d.title(guild_core::app_words::INVITE_PEOPLE.text()).w(px(480.)).child(form.clone()).child(link.clone()).footer(
            div().flex().justify_end().pt_3().child(Button::new("done").primary().label(guild_core::button_words::DONE.text()).on_click(|_, w, cx| w.close_dialog(cx))),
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
    preview: Held,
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
                    .child(div().flex_1().child(Input::new(&r.name).aria_label(sw::emoji::WORDS.name.text())))
                    .when(r.animated, |d| d.child(div().px_1p5().py_0p5().rounded(px(4.)).bg(t::hover_strong()).text_xs().text_color(t::muted()).words(sw::emoji::WORDS.animated.text())))
                    .child(div().w(px(80.)).child(Input::new(&r.fallback).aria_label(sw::emoji::WORDS.signal_shows.text()))),
            );
        }
        let skipped = (!self.skipped.is_empty()).then(|| {
            div().pt_2().text_xs().text_color(t::danger_text()).words(sw::emoji::skipped(&self.skipped))
        });
        div()
            .flex()
            .flex_col()
            .child(div().text_xs().text_color(t::faint()).pb_2().child(sw::emoji::WORDS.upload_note.text()))
            .child(col)
            .children(skipped)
    }
}

pub fn pick_emoji_files(app: Entity<GuildApp>, this: &mut GuildApp, _window: &mut Window, cx: &mut Context<GuildApp>) {
    let Some(sid) = this.server_id() else { return };
    let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(sw::emoji::WORDS.choose.text().into()) }, cx);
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
            let name = input(window, cx, sw::emoji::WORDS.name_hint.text(), &stem);
            let fallback = input(window, cx, guild_core::admin_view::EMOJI_FALLBACK, guild_core::admin_view::EMOJI_FALLBACK);
            let bytes = std::fs::read(&p).unwrap_or_default();
            let animated = guild_core::emoji::image_format(&bytes).is_some_and(|f| f.animated());
            EmojiRow { preview: Held::of(std::sync::Arc::new(bytes.clone())), bytes, animated, name, fallback }
        })
        .collect();
    let form = cx.new(|_| EmojiForm { rows, skipped });
    window.open_dialog(cx, move |d, _, _| {
        let (form2, app2, sid2) = (form.clone(), app.clone(), sid.clone());
        d.title(sw::emoji::WORDS.upload.text()).w(px(480.)).child(form.clone()).footer(footer(sw::emoji::WORDS.upload_go.text(), move |_, cx| {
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
    // Core's form (the phone's too): its words, their nickname alone in
    // the box, and their Signal name as its placeholder.
    let Some(form) = this.client.member_actions(&sid, &who).nickname_form else { return };
    let nick = {
        let (placeholder, current) = (form.placeholder.clone(), form.current.clone());
        cx.new(|cx| {
            // Core's most (limits.rs), the phone's too.
            let mut s = InputState::new(window, cx).placeholder(placeholder).validate(|s, _| s.chars().count() <= guild_core::limits::MAX_NICKNAME);
            if !current.is_empty() {
                s.set_value(current, window, cx);
            }
            s
        })
    };
    let nick2 = nick.clone();
    let submit = Submit::closing(move |_, cx| {
        let n = value(&nick2, cx);
        let nickname = (!n.is_empty()).then_some(n);
        let (sid, who) = (sid.clone(), who.clone());
        app.update(cx, |a, cx| {
            a.run(cx, move |c| async move { c.set_member_nickname(&sid, &who, nickname).await })
        });
    });
    let enter = submit.on_enter(&nick, window, cx);
    window.open_dialog(cx, move |d, _, cx| {
        let _ = &enter;
        d.title(form.title.clone())
            .w(px(420.))
            .child(div().text_xs().text_color(t::muted()).words(form.body.clone()))
            .child(label(guild_core::lang::capitals(&form.label).into_owned()))
            .child(Input::new(&nick).aria_label(form.label.clone()))
            .child(div().pt_1().text_xs().text_color(t::faint()).words(form.hint.clone()))
            .footer(submit.footer(SAVE.text(), cx))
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
                .max_w_full()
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
                .child(div().size(px(8.)).rounded_full().bg(rgb(if r.color == 0 { guild_core::admin_view::NO_ROLE_COLOR } else { r.color })))
                .child(crate::twemoji::line(&format!("{}{}", r.emoji.clone().map(|e| e + " ").unwrap_or_default(), r.name), px(14.)))
                .when(toggle, |d| {
                    d.cursor_pointer().hover(|s| s.border_color(t::accent())).says_on(r.name.clone(), has).on_click(cx.listener(move |a, _, _, cx| {
                        let (rid, who, sid) = (rid.clone(), who.clone(), sid.clone());
                        a.run(cx, move |c| async move { c.set_role(&sid, &who, &rid, !has).await })
                    }))
                }),
        );
    }
    let (can_kick, can_ban, can_nick, can_transfer) = (can.kick, can.ban, can.nickname, can.transfer);
    // `danger`: a red button; `risky`: plain until hovered, then red.
    let small = |id: &'static str, text: SharedString, danger: bool, risky: bool| {
        div()
            .id(id)
            .max_w_full()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .bg(if danger { t::danger() } else { t::chat() })
            .text_color(if danger { t::on_fill() } else { t::text() })
            .text_xs()
            .cursor_pointer()
            .hover(move |s| if danger { s.opacity(0.85) } else if risky { s.bg(t::danger()).text_color(t::on_fill()) } else { s.bg(t::hover_strong()) })
            .child(text.clone())
            .says(text)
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
                .child(guild_core::menu_words::MESSAGE.text())
                .says(guild_core::menu_words::MESSAGE.text())
                .on_click(cx.listener(move |a, _, _, cx| a.open_dm_with(who2.clone(), cx))),
        );
        let who = who.clone();
        actions = actions.child(small("block", guild_core::dm_words::block_label(blocked).into(), false, !blocked).on_click(cx.listener(move |a, _, w, cx| {
            a.set_blocked_ui(who.clone(), !blocked, w, cx);
        })));
    }
    if can_nick {
        let who = who.clone();
        actions = actions.child(small("nick", can.labels.nickname.clone().into(), false, false).on_click(cx.listener(move |a, _, w, cx| {
            open_nickname(cx.entity(), a, who.clone(), w, cx);
        })));
    }
    // Kick and Ban ask first, in core's words, with an optional reason
    // for the audit log (as Discord). Red as their questions are
    // (`Confirm::danger`): they remove someone.
    if let Some(ask) = can.kick_confirm.clone() {
        let (who, sid) = (who.clone(), sid.clone());
        actions = actions.child(small("kick", can.labels.kick.clone().into(), ask.danger, !ask.danger).on_click(cx.listener(move |_, _, w, cx| {
            let (who, sid, app) = (who.clone(), sid.clone(), cx.entity());
            confirm_with_reason(w, cx, ask.clone(), move |reason, _, cx| {
                let (who, sid) = (who.clone(), sid.clone());
                app.update(cx, |a, cx| a.run(cx, move |c| async move { c.kick_with_reason(&sid, &who, &reason).await }));
            });
        })));
    }
    if let Some(ask) = can.ban_confirm.clone() {
        let (who, sid) = (who.clone(), sid.clone());
        actions = actions.child(small("ban", can.labels.ban.clone().into(), ask.danger, !ask.danger).on_click(cx.listener(move |_, _, w, cx| {
            let (who, sid, app) = (who.clone(), sid.clone(), cx.entity());
            confirm_with_reason(w, cx, ask.clone(), move |reason, _, cx| {
                let (who, sid) = (who.clone(), sid.clone());
                app.update(cx, |a, cx| a.run(cx, move |c| async move { c.ban_with_reason(&sid, &who, &reason).await }));
            });
        })));
    }
    let can_timeout = can.timeout || can.untimeout;
    if can_timeout {
        let aci = mv.aci.clone();
        actions = actions.child(small("timeout", (if can.untimeout { can.labels.remove_timeout.clone() } else { can.labels.time_out.clone() }).into(), false, true).on_click(cx.listener(move |a, ev: &ClickEvent, _, cx| {
            a.open_member_menu(aci.clone(), true, ev.position(), cx);
        })));
    }
    if can_transfer {
        let (who, sid, name) = (who.clone(), sid.clone(), mv.name.clone());
        actions = actions.child(small("transfer", can.labels.transfer.clone().into(), false, true).on_click(cx.listener(move |a, _, w, cx| {
            let (who, sid) = (who.clone(), sid.clone());
            let app = cx.entity();
            confirm_transfer(app, sid, who, &name, &a.server_name(), w, cx);
        })));
    }
    let actions = (!is_me || can_nick || can_kick || can_ban || can_timeout || can_transfer).then_some(actions);
    // Core's words and check (menu_words::timed_out_line).
    let timed_line = mv.timed_out_until.and_then(crate::local_time::timed_out_line).map(|line| {
        div()
            .flex()
            .items_start()
            .gap_1()
            .text_xs()
            .text_color(t::danger())
            .child(div().pt_0p5().flex_none().child(crate::twemoji::icon("clock", px(12.)).text_color(t::danger())))
            .child(div().flex_1().min_w(px(0.)).words(line))
    });
    div()
        .mb_2()
        .p_3()
        .rounded(px(8.))
        .bg(t::rail())
        .flex()
        .flex_col()
        .gap_1()
        .child(crate::popup::beside(SharedString::from(format!("card-{who:?}"))))
        .child(
            div()
                .flex()
                .justify_between()
                .child(div().font_weight(FontWeight::BOLD).text_color(t::role_color(mv.color)).words(mv.name.clone()))
                .child(div().id("close-member").cursor_pointer().child(crate::twemoji::icon("x", px(16.)).text_color(t::muted())).says(guild_core::spoken::does(guild_core::spoken::Does::Close, &mv.name)).on_click(cx.listener(|a, _, _, cx| {
                    a.clear_member_selection();
                    cx.notify();
                }))),
        )
        .child(div().text_xs().text_color(t::faint()).words(mv.client_line.clone()))
        .children(timed_line)
        .child(div().pt_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(if toggles { sw::roles::WORDS.toggle_heading } else { sw::roles::WORDS.heading }.text()))
        .child(roles)
        .children(actions)
        .children(app.render_map_buttons(&who, cx))
        .children(app.render_in_common(&mv.aci, cx))
        .into_any_element()
}
