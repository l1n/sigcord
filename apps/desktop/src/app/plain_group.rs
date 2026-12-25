//! A plain Signal group's settings, as Signal's own apps have them (see
//! DESIGN.md, Plain Signal groups): Invite people, Copy group link and
//! Group settings (core's words) in its right-click menu and the chat's header, and the
//! settings dialog with its people, link, requests, permissions, details,
//! photo and Leave. Everything comes from core's `plain_group` view: what
//! we may do, its words, and the questions before the hard-to-undo ones.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use guild_core::admin_view::InviteCandidate;
use guild_core::backend::WhoMay;
use guild_core::plain_group::{self as plain, GroupMemberView, Permission, PlainGroupView};
use std::rc::Rc;

/// A row of the chat's right-click menu.
fn menu_item(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.))
        .px_2()
        .flex()
        .items_center()
        .rounded(px(4.))
        .text_color(t::text())
        .cursor_pointer()
        .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
        .child(label)
}

fn header_button(id: &'static str, icon: &'static str, tip: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(32.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(t::hover_strong()))
        .tooltip_text(tip)
        .child(tw::icon(icon, px(20.)).text_color(t::muted()))
}

impl GuildApp {
    /// The plain group `group` (base64) as its settings show it; None for
    /// anything else (a 1:1 chat, a server's channel).
    fn plain_view(&self, group: &str) -> Option<PlainGroupView> {
        let g = group_id(group).ok()?;
        self.client.is_plain_group(&g).then(|| self.client.plain_group(&g).ok()).flatten()
    }

    /// Its right-click menu's own rows: Invite people (if we may add),
    /// Copy group link (if it's on and ours to share), Group settings.
    pub(super) fn plain_group_menu_items(&mut self, group: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(v) = self.plain_view(group) else { return vec![] };
        let mut out = vec![div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()).into_any_element()];
        if v.powers.add {
            let g = group.to_string();
            out.push(
                menu_item("chan-menu-group-invite", plain::INVITE_PEOPLE)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.chan_menu = None;
                        this.open_add_people(g.clone(), w, cx);
                    }))
                    .into_any_element(),
            );
        }
        if v.link.on && !v.link.url.is_empty() {
            let g = group.to_string();
            out.push(
                menu_item("chan-menu-group-link", plain::COPY_GROUP_LINK)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.chan_menu = None;
                        this.copy_group_link(&g, cx);
                    }))
                    .into_any_element(),
            );
        }
        let g = group.to_string();
        out.push(
            menu_item("chan-menu-group-settings", plain::GROUP_SETTINGS)
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.chan_menu = None;
                    this.open_group_settings(g.clone(), w, cx);
                }))
                .into_any_element(),
        );
        out
    }

    /// The chat header's Invite people and Group settings buttons, in a
    /// plain group.
    pub(super) fn render_plain_group_buttons(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(v) = self.plain_view(&ch.group) else { return vec![] };
        let mut out = vec![];
        if v.powers.add {
            let g = ch.group.clone();
            out.push(header_button("group-invite-btn", "user-plus", plain::INVITE_PEOPLE).on_click(cx.listener(move |this, _, w, cx| {
                this.open_add_people(g.clone(), w, cx);
            }))
            .into_any_element());
        }
        let g = ch.group.clone();
        out.push(header_button("group-settings-btn", "settings", plain::GROUP_SETTINGS).on_click(cx.listener(move |this, _, w, cx| {
            this.open_group_settings(g.clone(), w, cx);
        }))
        .into_any_element());
        out
    }

    pub(super) fn copy_group_link(&mut self, group: &str, cx: &mut Context<Self>) {
        match group_id(group).map_err(|e| e.to_string()).and_then(|g| self.client.group_link(&g).map_err(|e| moderation::error_text(&e))) {
            Ok(url) => {
                crate::copied::copy(url, crate::copied::What::Link, cx);
                self.notify_error("Group link copied.", cx);
            }
            Err(e) => self.notify_error(e, cx),
        }
    }

    pub(super) fn open_group_settings(&mut self, group: String, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<GroupSettings>> {
        let v = self.plain_view(&group)?;
        let (app, client, rt) = (cx.entity(), self.client.clone(), self.rt.clone());
        let name = forms::input(window, cx, "Group name (required)", &v.title);
        let about = forms::input(window, cx, "Description", &v.description);
        let settings = cx.new(|cx| {
            let sub = cx.observe(&app, |_, _, cx| cx.notify());
            GroupSettings { app: app.clone(), client: client.clone(), rt: rt.clone(), group: group.clone(), name, about, photo: None, photo_key: None, said: None, busy: 0, _sub: sub }
        });
        let s2 = settings.clone();
        window.open_dialog(cx, move |d, _, _| {
            d.title(plain::GROUP_SETTINGS).w(px(520.)).child(s2.clone()).footer(
                div().flex().justify_end().pt_3().child(Button::new("group-settings-done").primary().label("Done").on_click(|_, w, cx| w.close_dialog(cx))),
            )
        });
        Some(settings)
    }

    pub(super) fn open_add_people(&mut self, group: String, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<AddPeople>> {
        let v = self.plain_view(&group)?;
        let (client, rt) = (self.client.clone(), self.rt.clone());
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search contacts"));
        let form = cx.new(|cx| {
            let sub = cx.subscribe(&search, |f: &mut AddPeople, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    f.load(cx);
                }
            });
            let mut f = AddPeople { client, rt, group: group.clone(), search: search.clone(), found: vec![], loaded: false, added: vec![], said: None, _sub: sub };
            f.load(cx);
            f
        });
        let f2 = form.clone();
        let title = format!("Add people to {}", if v.title.is_empty() { "the group" } else { &v.title });
        window.open_dialog(cx, move |d, _, _| {
            d.title(SharedString::from(title.clone())).w(px(460.)).child(f2.clone()).footer(
                div().flex().justify_end().pt_3().child(Button::new("add-people-done").primary().label("Done").on_click(|_, w, cx| w.close_dialog(cx))),
            )
        });
        Some(form)
    }

    // ---- the shots and UI tests

    #[allow(dead_code)]
    pub fn debug_group_settings(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<GroupSettings>> {
        let g = self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == chat)?.group.clone();
        self.open_group_settings(g, window, cx)
    }

    #[allow(dead_code)]
    pub fn debug_add_people(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<AddPeople>> {
        let g = self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == chat)?.group.clone();
        self.open_add_people(g, window, cx)
    }
}

/// The settings dialog's body: it reads core's view on every draw, so
/// what others change shows at once.
pub struct GroupSettings {
    app: Entity<GuildApp>,
    /// The client and runtime as values: this is made, and its listeners
    /// run, inside the app's update, where reading the app would panic
    /// (docs/design/desktop-structure.md, One update at a time).
    client: Client,
    rt: crate::bridge::Rt,
    group: String,
    name: Entity<InputState>,
    about: Entity<InputState>,
    photo: Option<Arc<Image>>,
    /// The photo key `photo` was loaded for.
    photo_key: Option<String>,
    /// The last change's notice or error (core's words), and whether it
    /// was an error.
    said: Option<(String, bool)>,
    busy: usize,
    _sub: Subscription,
}

/// Each change in the dialog: core's notice, if it has one.
type Did = Result<Option<String>, guild_core::ClientError>;

impl GroupSettings {
    fn gid(&self) -> Option<GroupId> {
        group_id(&self.group).ok()
    }

    /// Run a change; its notice or error shows at the top of the dialog
    /// (the chat's notice line is under it).
    fn act<F>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(Client, GroupId) -> F)
    where
        F: std::future::Future<Output = Did> + Send + 'static,
    {
        let Some(g) = self.gid() else { return };
        let h = self.rt.spawn(f(self.client.clone(), g));
        self.busy += 1;
        self.said = None;
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |s, cx| {
                s.busy -= 1;
                s.said = match res {
                    Ok(Ok(notice)) => notice.map(|n| (n, false)),
                    Ok(Err(e)) => Some((moderation::error_text(&e), true)),
                    Err(e) => Some((e.to_string(), true)),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Core's question first, then the change.
    fn ask_then<F>(&self, q: guild_core::admin_view::Confirm, window: &mut Window, cx: &mut Context<Self>, f: impl Fn(Client, GroupId) -> F + 'static)
    where
        F: std::future::Future<Output = Did> + Send + 'static,
    {
        let me = cx.entity();
        let f = Rc::new(f);
        forms::confirm_asked(window, cx, q, None, move |_, cx| {
            let f = f.clone();
            me.update(cx, |s, cx| s.act(cx, move |c, g| f(c, g)));
        });
    }

    fn load_photo(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.photo_key.as_deref() == Some(key) {
            return;
        }
        self.photo_key = Some(key.to_string());
        self.photo = None;
        let Some(g) = self.gid() else { return };
        if key.is_empty() {
            return;
        }
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.group_photo(&g).await });
        let key = key.to_string();
        cx.spawn(async move |this, cx| {
            let Ok(Some(bytes)) = h.await else { return };
            let _ = this.update(cx, |s, cx| {
                if s.photo_key.as_deref() == Some(&key) {
                    s.photo = media::image_format(&bytes).map(|f| Arc::new(Image::from_bytes(f, bytes.to_vec())));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn pick_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose a group photo".into()) }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let path = path.to_string_lossy().into_owned();
            let _ = this.update(cx, |s, cx| s.act(cx, move |c, g| async move { c.set_group_photo(&g, Some(&path)).await.map(|_| None) }));
        })
        .detach();
    }

    fn photo_badge(&self, title: &str) -> AnyElement {
        match &self.photo {
            Some(img_) => img(img_.clone()).size(px(64.)).rounded_full().into_any_element(),
            None => div()
                .size(px(64.))
                .flex_none()
                .rounded_full()
                .bg(t::accent())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(24.))
                .font_weight(FontWeight::BOLD)
                .text_color(t::on_accent())
                .child(SharedString::from(initials(title)))
                .into_any_element(),
        }
    }

    fn person_row(&self, ix: usize, m: &GroupMemberView, chips: Vec<&'static str>, buttons: Vec<AnyElement>) -> AnyElement {
        div()
            .id(("group-person", ix))
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .hover(|s| s.bg(t::hover_strong()))
            .child(
                div()
                    .size(px(28.))
                    .flex_none()
                    .rounded_full()
                    .bg(t::hover_strong())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t::text_strong())
                    .child(SharedString::from(initials(&m.name))),
            )
            .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).child(tw::line(&m.name, px(16.))))
            .children(chips.into_iter().map(|c| div().px_1p5().rounded(px(3.)).bg(t::hover_strong()).text_xs().text_color(t::muted()).child(c)))
            .children(buttons)
            .into_any_element()
    }
}

impl Render for GroupSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(v) = self.gid().and_then(|g| self.client.plain_group(&g).ok()) else {
            return div().text_color(t::muted()).child("You're no longer in this group.").into_any_element();
        };
        self.load_photo(&v.photo, cx);
        let me = cx.entity();
        let p = v.powers;

        // Photo, name and description.
        let mut details = div().flex().items_start().gap_3().child(self.photo_badge(&v.title));
        let mut fields = div().flex_1().flex().flex_col().gap_1();
        if p.edit_details {
            let (m1, m2, m3) = (me.clone(), me.clone(), me.clone());
            fields = fields
                .child(Input::new(&self.name))
                .child(Input::new(&self.about))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Button::new("group-save-details").small().primary().label("Save").on_click(move |_, _, cx| {
                            m1.update(cx, |s, cx| {
                                let (name, about) = (forms::value(&s.name, cx), forms::value(&s.about, cx));
                                s.act(cx, move |c, g| async move { c.edit_group_details(&g, Some(&name), Some(&about)).await.map(|_| None) });
                            })
                        }))
                        .child(Button::new("group-photo").small().ghost().label("Change photo").on_click(move |_, w, cx| m2.update(cx, |s, cx| s.pick_photo(w, cx))))
                        .when(!v.photo.is_empty(), |d| {
                            d.child(Button::new("group-photo-remove").small().ghost().label("Remove photo").on_click(move |_, _, cx| {
                                m3.update(cx, |s, cx| s.act(cx, |c, g| async move { c.set_group_photo(&g, None).await.map(|_| None) }))
                            }))
                        }),
                );
        } else {
            fields = fields
                .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(tw::line(&v.title, px(20.))))
                .when(!v.description.is_empty(), |d| d.child(div().text_sm().text_color(t::text()).child(SharedString::from(v.description.clone()))))
                .child(div().text_xs().text_color(t::faint()).child("Only admins can change this group's name, description or photo."));
        }
        details = details.child(fields);

        // People: members, then those invited, then requests (admins').
        let mut people = div().flex().flex_col();
        for (i, m) in v.members.iter().enumerate() {
            let mut chips = vec![];
            if m.me {
                chips.push("You");
            }
            if m.admin {
                chips.push("Admin");
            }
            let mut buttons = vec![];
            if m.can_make_admin {
                let (me2, who) = (me.clone(), Aci(m.aci.clone()));
                buttons.push(
                    Button::new(("group-make-admin", i))
                        .small()
                        .ghost()
                        .label("Make admin")
                        .on_click(move |_, _, cx| {
                            let who = who.clone();
                            me2.update(cx, |s, cx| s.act(cx, move |c, g| async move { c.set_group_admin(&g, &who, true).await.map(|_| None) }))
                        })
                        .into_any_element(),
                );
            }
            if let Some(q) = m.remove_admin.clone().filter(|_| m.can_remove_admin) {
                let (me2, who) = (me.clone(), Aci(m.aci.clone()));
                buttons.push(
                    Button::new(("group-remove-admin", i))
                        .small()
                        .ghost()
                        .label("Remove as admin")
                        .on_click(move |_, w, cx| {
                            let who = who.clone();
                            me2.update(cx, |s, cx| s.ask_then(q.clone(), w, cx, move |c, g| {
                                let who = who.clone();
                                async move { c.set_group_admin(&g, &who, false).await.map(|_| None) }
                            }))
                        })
                        .into_any_element(),
                );
            }
            if let Some(q) = m.remove.clone().filter(|_| m.can_remove) {
                let (me2, who) = (me.clone(), Aci(m.aci.clone()));
                buttons.push(
                    Button::new(("group-remove", i))
                        .small()
                        .danger()
                        .label("Remove")
                        .on_click(move |_, w, cx| {
                            let who = who.clone();
                            me2.update(cx, |s, cx| s.ask_then(q.clone(), w, cx, move |c, g| {
                                let who = who.clone();
                                async move { c.remove_from_group(&g, &who).await.map(|_| None) }
                            }))
                        })
                        .into_any_element(),
                );
            }
            people = people.child(self.person_row(i, m, chips, buttons));
        }
        let base = v.members.len();
        for (i, m) in v.invited.iter().enumerate() {
            let mut buttons = vec![];
            if let Some(q) = m.remove.clone().filter(|_| m.can_remove) {
                let (me2, who) = (me.clone(), Aci(m.aci.clone()));
                buttons.push(
                    Button::new(("group-uninvite", i))
                        .small()
                        .ghost()
                        .label("Cancel invite")
                        .on_click(move |_, w, cx| {
                            let who = who.clone();
                            me2.update(cx, |s, cx| s.ask_then(q.clone(), w, cx, move |c, g| {
                                let who = who.clone();
                                async move { c.remove_from_group(&g, &who).await.map(|_| None) }
                            }))
                        })
                        .into_any_element(),
                );
            }
            people = people.child(self.person_row(base + i, m, vec!["Invited"], buttons));
        }
        let mut requests = div().flex().flex_col();
        for (i, m) in v.requesting.iter().enumerate() {
            let answer = |approve: bool, id: (&'static str, usize), label: &'static str| {
                let (me2, who) = (me.clone(), Aci(m.aci.clone()));
                let b = Button::new(id).small().label(label);
                let b = if approve { b.primary() } else { b.ghost() };
                b.on_click(move |_, _, cx| {
                    let who = who.clone();
                    me2.update(cx, |s, cx| s.act(cx, move |c, g| async move { c.answer_group_request(&g, &who, approve).await.map(|_| None) }))
                })
                .into_any_element()
            };
            let buttons = vec![answer(true, ("group-approve", i), "Approve"), answer(false, ("group-deny", i), "Deny")];
            requests = requests.child(self.person_row(base + v.invited.len() + i, m, vec![], buttons));
        }

        // The group link.
        let l = &v.link;
        let mut link = div().flex().flex_col().gap_1().child(div().text_sm().text_color(t::text()).child(SharedString::from(l.line.clone())));
        if l.can_change {
            let (m1, m2) = (me.clone(), me.clone());
            let on = l.on;
            link = link.child(Checkbox::new("group-link-on").label("Share a link that adds people to this group").checked(on).on_click(move |v, _, cx| {
                let v = *v;
                m1.update(cx, |s, cx| s.act(cx, move |c, g| async move { c.set_group_link(&g, v).await.map(|_| None) }))
            }));
            if on {
                link = link.child(Checkbox::new("group-link-approval").label("Approve new members (an admin lets them in)").checked(l.approval).on_click(move |v, _, cx| {
                    let v = *v;
                    m2.update(cx, |s, cx| s.act(cx, move |c, g| async move { c.set_group_link_approval(&g, v).await.map(|_| None) }))
                }));
            }
        }
        if l.on && !l.url.is_empty() {
            let (url, reset, m3) = (l.url.clone(), l.reset.clone(), me.clone());
            link = link.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().id("group-link-url").flex_1().min_w(px(0.)).px_2().py_1().rounded(px(4.)).bg(t::chat()).text_xs().text_color(t::text()).truncate().child(SharedString::from(url.clone())))
                    .child(Button::new("group-link-copy").small().ghost().label("Copy").on_click(move |_, _, cx| {
                        crate::copied::copy(url.clone(), crate::copied::What::Link, cx);
                    }))
                    .when(l.can_change, |d| {
                        d.child(Button::new("group-link-reset").small().ghost().label("Reset link").on_click(move |_, w, cx| {
                            m3.update(cx, |s, cx| s.ask_then(reset.clone(), w, cx, |c, g| async move { c.reset_group_link(&g).await.map(|_| None) }))
                        }))
                    }),
            );
        }

        // Who may do what.
        let mut perms = div().flex().flex_col().gap_2();
        for (i, pv) in v.permissions.iter().enumerate() {
            let mut row = div().flex().items_center().gap_2().child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().text_sm().text_color(t::text_strong()).child(SharedString::from(pv.title.clone())))
                    .child(div().text_xs().text_color(t::faint()).child(SharedString::from(pv.description.clone()))),
            );
            if pv.can_change {
                // Core's answers, in Signal's words (the phone's too).
                for (j, c) in pv.choices.iter().enumerate() {
                    let who = if c.value == "members" { WhoMay::Members } else { WhoMay::Admins };
                    let (me2, key) = (me.clone(), pv.key.clone());
                    row = row.child(forms::chip(("group-perm", i * 2 + j), c.label.clone(), c.on).on_click(move |_, _, cx| {
                        let Some(perm) = Permission::by_key(&key) else { return };
                        me2.update(cx, |s, cx| s.act(cx, move |c, g| async move { c.set_group_permission(&g, perm, who).await.map(|_| None) }))
                    }));
                }
            } else {
                row = row.child(div().text_sm().text_color(t::muted()).child(SharedString::from(pv.label.clone())));
            }
            perms = perms.child(row);
        }

        // Leave, with core's question; the only admin is told what first.
        let leave_q = v.leave.clone();
        let blocked = !v.leave_first.is_empty();
        let leave = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(Button::new("group-leave").small().danger().label("Leave group").disabled(blocked).on_click(move |_, w, cx| {
                let app = me.read(cx).app.clone();
                let g = me.read(cx).group.clone();
                forms::confirm_asked(w, cx, leave_q.clone(), None, move |w, cx| {
                    let g = g.clone();
                    w.close_all_dialogs(cx);
                    app.update(cx, |a, cx| a.run(cx, move |c| async move { c.leave_plain_group(&group_id(&g).map_err(|e| guild_core::ClientError::Invalid(e.to_string()))?).await }));
                })
            }))
            .when(blocked, |d| d.child(div().text_xs().text_color(t::faint()).child(SharedString::from(v.leave_first.clone()))));

        let _ = window;
        div()
            .id("group-settings")
            .max_h(px(560.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .when_some(self.said.clone(), |d, (text, bad)| {
                d.child(div().px_3().py_2().rounded(px(6.)).bg(if bad { t::danger_tint() } else { t::chip_me() }).text_xs().text_color(t::text_strong()).child(SharedString::from(text)))
            })
            .when(self.busy > 0, |d| d.child(div().text_xs().text_color(t::faint()).child("Saving…")))
            .child(details)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(forms::label("MEMBERS"))
                    .child(div().pl_2().pt_1().text_xs().text_color(t::faint()).child(SharedString::from(v.member_line.clone())))
                    .child(div().flex_1())
                    .when(p.add, |d| {
                        let app = self.app.clone();
                        let g = self.group.clone();
                        d.child(Button::new("group-add-people").small().ghost().label("Add people").on_click(move |_, w, cx| {
                            let g = g.clone();
                            app.update(cx, |a, cx| {
                                a.open_add_people(g, w, cx);
                            })
                        }))
                    }),
            )
            .child(people)
            .when(!v.requesting.is_empty(), |d| d.child(forms::label("REQUESTS TO JOIN")).child(requests))
            .child(forms::label("GROUP LINK"))
            .child(link)
            .child(forms::label("PERMISSIONS"))
            .child(perms)
            .child(div().h(px(1.)).my_2().bg(t::hover_strong()))
            .child(leave)
            .into_any_element()
    }
}

/// Add people: contacts not in the group, asked of core as the search
/// changes; each added at once, with core's notice.
pub struct AddPeople {
    /// As values, as GroupSettings keeps them.
    client: Client,
    rt: crate::bridge::Rt,
    group: String,
    search: Entity<InputState>,
    found: Vec<InviteCandidate>,
    loaded: bool,
    added: Vec<String>,
    said: Option<(String, bool)>,
    _sub: Subscription,
}

impl AddPeople {
    fn load(&mut self, cx: &mut Context<Self>) {
        let Ok(g) = group_id(&self.group) else { return };
        let query = self.search.read(cx).value().to_string();
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.plain_group_candidates(&g, &query).await });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |f, cx| {
                f.loaded = true;
                match res {
                    Ok(Ok(list)) => f.found = list,
                    Ok(Err(e)) => f.said = Some((moderation::error_text(&e), true)),
                    Err(e) => f.said = Some((e.to_string(), true)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add(&mut self, who: Aci, cx: &mut Context<Self>) {
        let Ok(g) = group_id(&self.group) else { return };
        let h = {
            let (c, who) = (self.client.clone(), who.clone());
            self.rt.spawn(async move { c.add_to_group(&g, &[who]).await })
        };
        self.added.push(who.0.clone());
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |f, cx| {
                f.said = Some(match res {
                    Ok(Ok(notice)) => (notice, false),
                    Ok(Err(e)) => {
                        f.added.retain(|a| a != &who.0);
                        (moderation::error_text(&e), true)
                    }
                    Err(e) => (e.to_string(), true),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for AddPeople {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let mut list = div().flex().flex_col().gap_1();
        if !self.loaded {
            list = list.child(div().text_color(t::muted()).child("Loading contacts…"));
        } else if self.found.is_empty() {
            let typed = !self.search.read(cx).value().trim().is_empty();
            list = list.child(div().text_color(t::muted()).child(if typed { "No one matches." } else { "Everyone you know is already here." }));
        }
        for (i, c) in self.found.iter().enumerate() {
            let done = self.added.contains(&c.aci);
            let (me2, who) = (me.clone(), Aci(c.aci.clone()));
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_color(t::text_strong()).child(SharedString::from(c.label.clone())))
                            .when_some(c.number.clone(), |d, n| d.child(div().text_xs().text_color(t::faint()).child(SharedString::from(n)))),
                    )
                    .child(if done {
                        div().text_xs().text_color(t::green()).child("Added").into_any_element()
                    } else {
                        Button::new(("group-add", i)).small().primary().label("Add").on_click(move |_, _, cx| me2.update(cx, |f, cx| f.add(who.clone(), cx))).into_any_element()
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when_some(self.said.clone(), |d, (text, bad)| {
                d.child(div().px_3().py_2().rounded(px(6.)).bg(if bad { t::danger_tint() } else { t::chip_me() }).text_xs().text_color(t::text_strong()).child(SharedString::from(text)))
            })
            .child(Input::new(&self.search))
            .child(div().text_xs().text_color(t::faint()).child("Signal adds them at once, or invites them if it can't yet."))
            .child(div().id("add-people-list").max_h(px(320.)).overflow_y_scroll().child(list))
    }
}

impl GroupSettings {
    /// What the dialog shows (the UI tests read it).
    #[allow(dead_code)]
    pub fn debug_view(&self) -> Option<PlainGroupView> {
        group_id(&self.group).ok().and_then(|g| self.client.plain_group(&g).ok())
    }
}
