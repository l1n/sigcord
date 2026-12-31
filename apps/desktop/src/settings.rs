//! Server settings: overview (name, description, icon), roles, emoji and
//! sticker packs, AutoMod, rules screening, bans, the audit log, and the
//! owner's Delete Server. Each tab only shows to people whose permissions
//! let them use it; the core checks again when the edit is published.

use crate::app::GuildApp;
use crate::forms;
use crate::popup::Closes as _;
use crate::says::{Says as _, Words as _};
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::{Aci, Client, Manifest, PackRef, Permissions, RoleId, ServerId};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Overview,
    Roles,
    Emoji,
    AutoMod,
    Rules,
    Onboarding,
    Invites,
    Discovery,
    Integrations,
    Requests,
    Bans,
    Template,
    Audit,
}

pub(crate) const TABS: [Tab; 13] = [
    Tab::Overview,
    Tab::Roles,
    Tab::Emoji,
    Tab::AutoMod,
    Tab::Rules,
    Tab::Onboarding,
    Tab::Invites,
    Tab::Requests,
    Tab::Discovery,
    Tab::Integrations,
    Tab::Bans,
    Tab::Template,
    Tab::Audit,
];

/// Whether this tab shows: core's `caps`, exactly what the manifest rules
/// let us change on it (Join Requests: a link that asks, or someone still
/// waiting, since everyone may invite by default).
fn shown(app: &GuildApp, tab: Tab) -> bool {
    shown_in(&app.tree().caps, tab)
}

fn shown_in(c: &guild_core::admin_view::ServerCaps, tab: Tab) -> bool {
    match tab {
        Tab::Overview => c.overview,
        Tab::Roles => c.roles,
        Tab::Emoji => c.emoji,
        Tab::AutoMod => c.automod,
        Tab::Rules => c.rules,
        Tab::Onboarding => c.onboarding,
        Tab::Invites => c.invites,
        Tab::Requests => c.join_requests,
        Tab::Discovery => c.discovery,
        // Webhooks need their own permission, follows channels'.
        Tab::Integrations => c.webhooks || c.follows,
        Tab::Bans => c.bans,
        Tab::Template => c.template,
        Tab::Audit => c.audit,
    }
}

impl Tab {
    /// Its page's key in core (`server_pages`, `ServerCaps`).
    fn key(self) -> &'static str {
        match self {
            Tab::Overview => "overview",
            Tab::Roles => "roles",
            Tab::Emoji => "emoji",
            Tab::AutoMod => "automod",
            Tab::Rules => "rules",
            Tab::Requests => "join_requests",
            Tab::Template => "template",
            Tab::Onboarding => "onboarding",
            Tab::Invites => "invites",
            Tab::Discovery => "discovery",
            Tab::Integrations => "integrations",
            Tab::Bans => "bans",
            Tab::Audit => "audit",
        }
    }
    /// Core's name for it, Discord's (the phone's rows too).
    fn label(self) -> &'static str {
        page(self.key())
    }
    fn icon(self) -> &'static str {
        match self {
            Tab::Overview => "settings",
            Tab::Roles => "shield",
            Tab::Emoji => "face-slightly-smiling",
            Tab::AutoMod => "shield-alert",
            Tab::Rules => "list-checks",
            Tab::Requests => "door-open",
            Tab::Template => "layout-template",
            Tab::Onboarding => "signpost",
            Tab::Invites => "link",
            Tab::Discovery => "compass",
            Tab::Integrations => "plug",
            Tab::Bans => "gavel",
            Tab::Audit => "scroll-text",
        }
    }
}

pub struct ServerSettings {
    app: Entity<GuildApp>,
    sid: ServerId,
    tab: Tab,
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    icon: Entity<InputState>,
    pack_link: Entity<InputState>,
    pack_title: Entity<InputState>,
    /// The audit log's kind filter, and whether its menu is open.
    audit_filter: Option<&'static str>,
    audit_menu: bool,
    /// Unsaved AutoMod changes (None: as saved), and the add-word box.
    am_words: Option<Vec<String>>,
    am_exempt: Option<BTreeSet<RoleId>>,
    /// Unsaved AutoMod actions (None: as saved).
    am_actions: Option<AmActions>,
    am_input: Entity<InputState>,
    /// Unsaved preset lists, allowed words and spam switch (None: as saved),
    /// and the add-allowed-word box.
    am_filters: Option<AmFilters>,
    am_allow_input: Entity<InputState>,
    /// Unsaved rules (None: as saved), and the add-rule box.
    rules: Option<Vec<String>>,
    rule_input: Entity<InputState>,
    /// The template was just copied.
    tpl_copied: bool,
    /// Unsaved onboarding questions (None: as saved).
    ob: Option<Vec<guild_core::OnboardingQuestion>>,
    /// The command whose roles and channels are being picked, and the picks.
    cmd_access: Option<(String, BTreeSet<RoleId>, BTreeSet<guild_core::ChannelId>)>,
    scroll: ScrollHandle,
    /// The Invites and Discovery pages, made when first shown.
    invites_page: Option<Entity<crate::discovery::InvitesPage>>,
    discovery_page: Option<Entity<crate::discovery::DiscoveryPage>>,
    _observe: Subscription,
}

fn input(window: &mut Window, cx: &mut App, placeholder: &'static str, value: &str) -> Entity<InputState> {
    let v = value.to_string();
    cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(placeholder);
        if !v.is_empty() {
            s.set_value(v, window, cx);
        }
        s
    })
}

fn value(e: &Entity<InputState>, cx: &App) -> String {
    e.read(cx).value().trim().to_string()
}

#[track_caller]
fn heading(text: impl Into<SharedString>) -> Div {
    div().text_base().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(text)
}

#[track_caller]
fn section(text: impl Into<SharedString>) -> Div {
    div().pt_4().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(text)
}

/// A page's (or a part's) name, from core.
fn page(key: &str) -> &'static str {
    guild_core::server_pages::label(key)
}

#[track_caller]
fn note(text: impl Into<SharedString>) -> Div {
    div().text_xs().text_color(t::faint()).words(text)
}

fn icon_button(id: impl Into<ElementId>, icon: &'static str, tip: &'static str, danger: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(t::hover_strong()))
        .tooltip(move |_, cx| cx.new(|_| Tip(tip)).into())
        .child(tw::icon(icon, px(16.)).text_color(if danger { t::danger_text() } else { t::muted() }))
        .says(tip)
}

struct Tip(&'static str);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px_2().py_1().rounded(px(4.)).bg(t::menu()).text_color(t::text_strong()).text_xs().child(self.0)
    }
}

/// A chip with an x, for word and tag lists.
fn removable(id: impl Into<ElementId>, text: &str, on_remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    let id: ElementId = id.into();
    div()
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
        .words_line(text, px(14.))
        .child(div().id(id).cursor_pointer().child(tw::icon("x", px(12.)).text_color(t::muted())).says(guild_core::spoken::words().remove.replace("{}", text)).on_click(on_remove))
}

/// Discord's "Careful — you have unsaved changes" bar.
fn save_bar(id: &'static str, on_reset: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, on_save: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    div()
        .mt_4()
        .px_3()
        .py_2()
        .rounded(px(6.))
        .bg(t::input_bg())
        .flex()
        .items_center()
        .gap_2()
        .child(div().flex_1().text_sm().text_color(t::text_strong()).words("Careful — you have unsaved changes!"))
        .child(Button::new((id, 0usize)).ghost().small().label("Reset").on_click(on_reset))
        .child(Button::new((id, 1usize)).primary().small().label("Save Changes").on_click(on_save))
}

/// AutoMod's preset word lists, the words they let through, and the spam
/// rule, as edited.
#[derive(Clone, PartialEq)]
struct AmFilters {
    presets: BTreeSet<String>,
    allow: Vec<String>,
    spam: bool,
}

impl AmFilters {
    fn of(m: &Manifest) -> Self {
        let a = &m.automod;
        AmFilters { presets: a.presets.clone(), allow: a.allow.clone(), spam: a.spam }
    }
}

/// AutoMod's actions, as edited.
#[derive(Clone, PartialEq)]
struct AmActions {
    mention_limit: Option<u32>,
    alert_channel: Option<guild_core::ChannelId>,
    timeout_secs: Option<u32>,
    responder: Option<Aci>,
}

impl AmActions {
    fn of(m: &Manifest) -> Self {
        let a = &m.automod;
        AmActions { mention_limit: a.mention_limit, alert_channel: a.alert_channel.clone(), timeout_secs: a.timeout_secs, responder: a.responder.clone() }
    }
}

fn row() -> Div {
    div().flex().items_center().gap_3().px_2().py_1p5().rounded(px(4.)).hover(|s| s.bg(t::hover_strong()))
}

/// Open the settings on `tab` (or the first one we may use).
/// Whether we may change anything Server Settings shows: core's
/// `caps.settings`, the phone's too.
pub fn available(app: &GuildApp) -> bool {
    available_in(&app.tree().caps)
}

/// The same for any server, by its tree's `caps` (a server's right-click
/// on the rail, open or not).
pub fn available_in(caps: &guild_core::admin_view::ServerCaps) -> bool {
    caps.settings
}

pub fn open(app: Entity<GuildApp>, this: &mut GuildApp, tab: Option<Tab>, window: &mut Window, cx: &mut Context<GuildApp>) {
    open_settings(app, this, tab, window, cx);
}

/// Open the settings, and hand them back (the shots scroll them).
pub fn open_settings(app: Entity<GuildApp>, this: &mut GuildApp, tab: Option<Tab>, window: &mut Window, cx: &mut Context<GuildApp>) -> Option<Entity<ServerSettings>> {
    let sid = this.server_id()?;
    let m = this.manifest().cloned()?;
    let allowed: Vec<Tab> = TABS.iter().copied().filter(|t| shown(this, *t)).collect();
    let Some(tab) = tab.filter(|t| allowed.contains(t)).or(allowed.first().copied()) else {
        this.notify_error("You don't have permission to change this server's settings", cx);
        return None;
    };
    let name = input(window, cx, "Server name", &m.name);
    let description = forms::lines(window, cx, "What's this server about? (optional)", &m.description, (2, 5));
    let icon = input(window, cx, "e.g. 🦉", m.icon_emoji.as_deref().unwrap_or(""));
    let pack_link = input(window, cx, "https://signal.art/addstickers/#pack_id=…&pack_key=…", "");
    let pack_title = input(window, cx, "Pack name", "");
    let am_input = input(window, cx, "Add words or phrases, separated by commas", "");
    let am_allow_input = input(window, cx, "Words the lists shouldn't catch, separated by commas", "");
    // Core's longest rule (Discord's 300 characters), the phone's box's too.
    let rule_input = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Be kind. No harassment or hate speech.").validate(|s, _| s.chars().count() <= guild_core::limits::MAX_RULE_CHARS));
    let app2 = app.clone();
    let form = cx.new(|cx| {
        // Redraw as the server changes (a role deleted, an unban landing).
        let observe = cx.observe(&app2, |_, _, cx| cx.notify());
        cx.observe(&icon, |_, _, cx| cx.notify()).detach();
        // Enter in either box is the row's Add.
        for field in [&pack_link, &pack_title] {
            cx.subscribe_in(field, window, |f: &mut ServerSettings, field, ev: &InputEvent, window, cx| {
                if forms::entered(field, ev, cx) {
                    f.add_pack(window, cx)
                }
            })
            .detach();
        }
        ServerSettings {
            app: app2,
            sid,
            tab,
            name,
            description,
            icon,
            pack_link,
            pack_title,
            audit_filter: None,
            audit_menu: false,
            am_words: None,
            am_exempt: None,
            am_actions: None,
            am_input,
            am_filters: None,
            am_allow_input,
            rules: None,
            rule_input,
            tpl_copied: false,
            ob: None,
            cmd_access: None,
            scroll: ScrollHandle::new(),
            invites_page: None,
            discovery_page: None,
            _observe: observe,
        }
    });
    let f = form.clone();
    window.open_dialog(cx, move |d, _, _| {
        d.title(guild_core::app_words::SERVER_SETTINGS).w(px(780.)).child(f.clone()).footer(
            div().flex().justify_end().pt_3().child(Button::new("done").primary().label("Done").on_click(|_, w, cx| w.close_dialog(cx))),
        )
    });
    Some(form)
}

#[cfg(test)]
impl ServerSettings {
    /// The Emoji page's sticker pack link and name.
    pub(crate) fn pack_boxes(&self) -> (Entity<InputState>, Entity<InputState>) {
        (self.pack_link.clone(), self.pack_title.clone())
    }
    pub(crate) fn invites_page(&self) -> Option<Entity<crate::discovery::InvitesPage>> {
        self.invites_page.clone()
    }
}

impl ServerSettings {
    /// Scroll the page down (the shots show what's below the fold).
    #[allow(dead_code)]
    pub fn debug_scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.scroll.scroll_to_bottom();
        cx.notify();
    }
    /// Open Discovery's "Post listing to…" menu (the shots do).
    #[allow(dead_code)]
    pub fn debug_post_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &self.discovery_page {
            p.update(cx, |p, cx| p.debug_menu(cx));
        }
    }
    #[allow(dead_code)]
    pub fn debug_scroll_down(&mut self, by: f32, cx: &mut Context<Self>) {
        self.scroll.set_offset(point(px(0.), px(-by)));
        cx.notify();
    }
    /// Filter the audit log to one of core's groups (the shots do).
    #[allow(dead_code)]
    pub fn debug_audit_filter(&mut self, key: &str, cx: &mut Context<Self>) {
        self.audit_filter = AUDIT_GROUPS.iter().find(|g| g.0 == key).map(|g| g.0);
        cx.notify();
    }
}

impl Render for ServerSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (m, client, allowed, members_bans, delete) = {
            let a = self.app.read(cx);
            (a.manifest().cloned(), a.client.clone(), TABS.iter().copied().filter(|t| shown(a, *t)).collect::<Vec<_>>(), a.members_list().bans.clone(), a.tree().caps.delete)
        };
        let Some(m) = m else {
            return div().p_4().text_color(t::muted()).words("You're no longer in this server.").into_any_element();
        };
        if !allowed.contains(&self.tab) {
            if let Some(first) = allowed.first() {
                self.tab = *first;
            }
        }
        // A low window has less of it: the tabs and the page scroll, each on
        // its own.
        let height = (window.viewport_size().height - px(170.)).clamp(px(200.), px(500.));
        let mut nav = div().id("settings-nav").w(px(190.)).h_full().flex_none().overflow_y_scroll().flex().flex_col().gap_0p5().pr_3().border_r_1().border_color(t::hover_strong());
        nav = nav.child(div().flex_none().px_2().pb_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).truncate().words(m.name.to_uppercase()));
        for (i, tab) in allowed.iter().copied().enumerate() {
            let on = tab == self.tab;
            nav = nav.child(
                div()
                    .id(("settings-tab", i))
                    .h(px(32.))
                    .flex_none()
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_color(if on { t::text_strong() } else { t::muted() })
                    .when(on, |d| d.bg(t::selected()))
                    .hover(|s| s.bg(t::hover_strong()).text_color(t::text()))
                    .child(tw::icon(tab.icon(), px(16.)).text_color(if on { t::text_strong() } else { t::muted() }))
                    .child(tab.label())
                    .says_tab(tab.label(), on)
                    .on_click(cx.listener(move |f, _, _, cx| {
                        f.tab = tab;
                        cx.notify()
                    })),
            );
        }
        // Last, in red, as in Discord: the owner's alone (app/delete_server.rs).
        if delete {
            let app = self.app.clone();
            nav = nav.child(div().h(px(1.)).mx_2().my_1().bg(t::hover_strong())).child(
                div()
                    .id("settings-delete-server")
                    .h(px(32.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_color(t::danger_text())
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("trash", px(16.)).text_color(t::danger_text()))
                    .child("Delete Server")
                    .says("Delete Server")
                    .on_click(move |_, w, cx| {
                        w.close_dialog(cx);
                        app.update(cx, |a, cx| {
                            a.confirm_delete_server(w, cx);
                        });
                    }),
            );
        }
        let content = match self.tab {
            Tab::Overview => self.overview(&m, &client, cx).into_any_element(),
            Tab::Roles => self.roles(&m, &client, cx).into_any_element(),
            Tab::Emoji => self.emoji(&m, &client, cx).into_any_element(),
            Tab::AutoMod => self.automod(&m, &client, cx).into_any_element(),
            Tab::Rules => self.rules_page(&m, cx).into_any_element(),
            Tab::Requests => self.requests(&client, cx).into_any_element(),
            Tab::Template => self.template(&m, cx).into_any_element(),
            Tab::Onboarding => self.onboarding(&m, cx).into_any_element(),
            Tab::Invites => {
                let (app, sid) = (self.app.clone(), self.sid.clone());
                self.invites_page.get_or_insert_with(|| cx.new(|cx| crate::discovery::InvitesPage::new(app, sid, window, cx))).clone().into_any_element()
            }
            Tab::Discovery => {
                let (app, sid) = (self.app.clone(), self.sid.clone());
                self.discovery_page.get_or_insert_with(|| cx.new(|cx| crate::discovery::DiscoveryPage::new(app, sid, window, cx))).clone().into_any_element()
            }
            Tab::Integrations => self.integrations(&m, &client, cx).into_any_element(),
            Tab::Bans => self.bans(&client, members_bans, cx).into_any_element(),
            Tab::Audit => self.audit(&client, cx).into_any_element(),
        };
        div()
            .h(height)
            .flex()
            .flex_row()
            .child(nav)
            .child(div().id("settings-content").flex_1().min_w(px(0.)).h_full().overflow_y_scroll().track_scroll(&self.scroll).pl_4().pr_1().child(content))
            .into_any_element()
    }
}

impl ServerSettings {
    fn overview(&mut self, m: &Manifest, client: &Client, cx: &mut Context<Self>) -> impl IntoElement {
        let icon_now = value(&self.icon, cx);
        let preview: AnyElement = if guild_core::emoji::is_emoji_grapheme(&icon_now) {
            tw::emoji(&icon_now, px(48.))
        } else {
            let initials: String = m.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
            div().text_size(px(28.)).font_weight(FontWeight::BOLD).child(SharedString::from(initials)).into_any_element()
        };
        let owner = client.display_name(&m.owner);
        let members = m.members.len();
        let (app, sid) = (self.app.clone(), self.sid.clone());
        let (name, description, icon) = (self.name.clone(), self.description.clone(), self.icon.clone());
        let (old_name, old_desc, old_icon) = (m.name.clone(), m.description.clone(), m.icon_emoji.clone());
        div()
            .flex()
            .flex_col()
            .child(heading("Server Overview"))
            .child(
                div()
                    .pt_3()
                    .flex()
                    .gap_4()
                    .items_start()
                    .child(div().size(px(88.)).flex_none().rounded_full().bg(t::accent()).text_color(t::on_accent()).flex().items_center().justify_center().child(preview))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(section("SERVER NAME"))
                            .child(Input::new(&self.name).aria_label("Server name"))
                            .child(section("ICON"))
                            .child(Input::new(&self.icon).aria_label("Icon, one emoji"))
                            .child(div().pt_1().child(note("One emoji. Leave it empty to show the server's initials."))),
                    ),
            )
            .child(section("DESCRIPTION"))
            .child(div().debug_selector(|| "server-description".into()).child(Textarea::new(&self.description).aria_label("Description")))
            .child(div().pt_1().child(note(format!("Owned by {owner} · {members} members. The name and description are also the titles of the server's Signal groups."))))
            .child(
                div().pt_4().flex().justify_end().child(div().debug_selector(|| "save-server".into()).child(Button::new("save-server").primary().label("Save Changes").on_click(move |_, _, cx| {
                    let (n, d, i) = (value(&name, cx), description.read(cx).value().trim().to_string(), value(&icon, cx));
                    if n.is_empty() {
                        app.update(cx, |a, cx| a.notify_error("The server needs a name", cx));
                        return;
                    }
                    let i = (!i.is_empty()).then_some(i);
                    let name = (n != old_name).then_some(n);
                    let desc = (d != old_desc).then_some(d);
                    let icon = (i != old_icon).then_some(i);
                    if name.is_none() && desc.is_none() && icon.is_none() {
                        return;
                    }
                    let sid = sid.clone();
                    app.update(cx, |a, cx| a.run(cx, move |c| async move { c.edit_server(&sid, name, desc, icon).await }));
                }))),
            )
    }

    fn roles(&mut self, m: &Manifest, client: &Client, _cx: &mut Context<Self>) -> impl IntoElement {
        let me = client.me();
        let app = self.app.clone();
        let mut list = div().flex().flex_col().gap_0p5().pt_2();
        for (i, r) in m.sorted_roles().into_iter().enumerate() {
            let holders = m.members.values().filter(|mm| mm.roles.contains(&r.id)).count();
            let editable = guild_core::admin_view::role_editable(m, &me, r);
            let label = format!("{}{}", r.emoji.clone().map(|e| e + " ").unwrap_or_default(), r.name);
            let mut line = row()
                .child(div().size(px(12.)).flex_none().rounded_full().bg(rgb(if r.color == 0 { guild_core::admin_view::NO_ROLE_COLOR } else { r.color })))
                .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).words_line(&label, px(16.)))
                .child(div().w(px(90.)).text_xs().text_color(t::muted()).words(match holders {
                    1 => "1 member".to_string(),
                    n => format!("{n} members"),
                }));
            if editable {
                let (a1, a2, id1, id2) = (app.clone(), app.clone(), r.id.0.clone(), r.id.0.clone());
                line = line
                    .child(icon_button(("role-edit", i), "pencil", "Edit Role", false).aria_label(crate::says::of("Edit Role", &r.name)).on_click(move |_, w, cx| {
                        let ent = a1.clone();
                        a1.update(cx, |a, cx| forms::open_edit_role(ent, a, id1.clone(), w, cx));
                    }))
                    .child(icon_button(("role-delete", i), "trash", "Delete Role", true).aria_label(crate::says::of("Delete Role", &r.name)).on_click(move |_, w, cx| {
                        let ent = a2.clone();
                        a2.update(cx, |a, cx| forms::confirm_delete_role(ent, a, id2.clone(), w, cx));
                    }));
            } else {
                line = line.child(icon_button(("role-locked", i), "lock", "At or above your highest role", false).cursor_default());
            }
            // Developer Mode's id, a role having no menu (app/copy_ids.rs).
            let target = guild_core::engine::copy_ids::CopyTarget::Role { server: self.sid.0.clone(), role: r.id.0.clone() };
            for (k, item) in client.copy_items(&target).into_iter().enumerate() {
                let text = item.text;
                line = line.child(Button::new(("role-copy", i * 8 + k)).small().ghost().label(item.label).on_click(move |_, _, cx| crate::copied::copy(text.clone(), crate::copied::What::Text, cx)));
            }
            list = list.child(line);
        }
        if m.roles.is_empty() {
            list = list.child(div().py_4().text_color(t::muted()).words("No roles yet."));
        }
        let app2 = self.app.clone();
        div()
            .flex()
            .flex_col()
            .child(
                div().flex().items_center().justify_between().child(heading(format!("{} — {}", page("roles"), m.roles.len()))).child(Button::new("create-role").primary().small().label("Create Role").on_click(move |_, w, cx| {
                    let ent = app2.clone();
                    app2.update(cx, |a, cx| forms::open_create_role(ent, a, w, cx));
                })),
            )
            .child(div().pt_1().child(note("Members take the colour of their highest role. You can change or delete roles below your own highest role.")))
            .child(list)
    }

    fn emoji(&mut self, m: &Manifest, client: &Client, cx: &mut Context<Self>) -> impl IntoElement {
        let can_upload = client.capabilities().sticker_upload;
        let mut list = div().flex().flex_col().gap_0p5().pt_2();
        let animated = client.animated_emoji(&self.sid);
        for (i, e) in m.emoji.iter().enumerate() {
            let seg = guild_core::emoji::custom_segment(e);
            let face = self.app.update(cx, |a, cx| a.emoji_el(&seg, px(32.), cx));
            let (app, sid, name) = (self.app.clone(), self.sid.clone(), e.name.clone());
            list = list.child(
                row()
                    .child(div().size(px(36.)).flex_none().flex().items_center().justify_center().child(face))
                    .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).words(format!(":{}:", e.name)))
                    .when(animated.contains(&e.name), |d| d.child(div().px_1p5().py_0p5().rounded(px(4.)).bg(t::hover_strong()).text_xs().text_color(t::muted()).words("Animated")))
                    .child(div().flex().items_center().gap_1().text_xs().text_color(t::muted()).words("Signal app shows").child(tw::emoji(&e.fallback, px(16.))))
                    .child(icon_button(("emoji-remove", i), "trash", "Remove Emoji", true).aria_label(crate::says::of("Remove Emoji", &e.name)).on_click(move |_, w, cx| forms::confirm_remove_emoji(app.clone(), sid.clone(), name.clone(), w, cx))),
            );
        }
        if m.emoji.is_empty() {
            list = list.child(div().py_2().text_color(t::muted()).words("No custom emoji yet."));
        }
        let mut packs = div().flex().flex_col().gap_0p5().pt_1();
        for p in &m.sticker_packs {
            let kind = if m.emoji.iter().any(|e| e.pack == p.pack) { "holds server emoji" } else { "sticker pack" };
            packs = packs.child(
                row()
                    .child(tw::icon("sticker", px(20.)).text_color(t::muted()))
                    .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).truncate().words(p.title.clone()))
                    .child(div().text_xs().text_color(t::faint()).words(format!("{kind} · {}…", p.pack.pack_id.chars().take(8).collect::<String>()))),
            );
        }
        let app_up = self.app.clone();
        div()
            .flex()
            .flex_col()
            .child(
                div().flex().items_center().justify_between().child(heading(format!("Emoji — {}", m.emoji.len()))).when(can_upload, |d| {
                    d.child(Button::new("upload-emoji").primary().small().label("Upload Emoji").on_click(move |_, w, cx| {
                        let ent = app_up.clone();
                        app_up.update(cx, |a, cx| forms::pick_emoji_files(ent, a, w, cx));
                    }))
                }),
            )
            .child(div().pt_1().child(note("Use them as :name: in messages and reactions. They're a Signal sticker pack, so they can be sent as stickers too.")))
            .child(list)
            .child(section("STICKER PACKS"))
            .child(note("Packs added here show in everyone's sticker picker."))
            .child(packs)
            .child(section("ADD A SIGNAL STICKER PACK"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.pack_link).aria_label("The sticker pack's link")))
                    .child(div().w(px(150.)).child(Input::new(&self.pack_title)))
                    .child(Button::new("add-pack").label("Add").on_click(cx.listener(|f, _, window, cx| f.add_pack(window, cx)))),
            )
            .child(div().pt_1().child(note("Copy the link from Signal's sticker pack share button or signal.art.")))
    }

    /// Add, and Enter in its boxes: the linked pack, for everyone here.
    fn add_pack(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (app, sid) = (self.app.clone(), self.sid.clone());
        let Some(pack) = PackRef::from_link(&value(&self.pack_link, cx)) else {
            app.update(cx, |a, cx| a.notify_error("That isn't a Signal sticker pack link (https://signal.art/addstickers/#pack_id=…&pack_key=…)", cx));
            return;
        };
        let t = value(&self.pack_title, cx);
        let t = if t.is_empty() { "Stickers".to_string() } else { t };
        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.add_sticker_pack(&sid, pack, &t).await }));
        for field in [&self.pack_link, &self.pack_title] {
            field.update(cx, |s, cx| s.set_value("", window, cx));
        }
    }

    /// Mention spam, alerts, timeouts and who acts on them.
    fn automod_actions(&mut self, m: &Manifest, client: &Client, cx: &mut Context<Self>) -> Div {
        let saved = AmActions::of(m);
        let a = self.am_actions.clone().unwrap_or_else(|| saved.clone());
        let edit = move |f: &mut Self, change: &dyn Fn(&mut AmActions)| {
            change(f.am_actions.get_or_insert_with(|| saved.clone()));
        };
        let (e1, e2, e3, e4, e5, e6) = (edit.clone(), edit.clone(), edit.clone(), edit.clone(), edit.clone(), edit.clone());
        // Mention spam: off, or more than N; core's words and range, the
        // phone's too.
        let limit = a.mention_limit;
        let row = guild_core::automod_mentions::mention_limit(limit);
        let n = row.value;
        let (min, max) = (row.min, row.max);
        let stepper = |id: &'static str, icon: &'static str, enabled: bool| {
            div()
                .id(id)
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .bg(t::hover_strong())
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(t::accent())))
                .when(!enabled, |d| d.opacity(0.4))
                .child(tw::icon(icon, px(14.)).text_color(t::text_strong()))
        };
        let mentions = div()
            .flex()
            .items_center()
            .gap_3()
            .child(gpui_kit::component::switch::Switch::new("am-mention-on").accessibility_label(row.title.clone()).checked(limit.is_some()).on_click(cx.listener(move |f, on: &bool, _, cx| {
                let on = *on;
                e1(f, &|x| x.mention_limit = on.then_some(n));
                cx.notify()
            })))
            .child(div().text_color(t::text_strong()).words(row.title))
            .when(limit.is_some(), |d| {
                d.child(stepper("am-mention-down", "minus", n > min).says("Fewer").on_click(cx.listener(move |f, _, _, cx| {
                    e2(f, &|x| x.mention_limit = Some(guild_core::automod_mentions::clamp(n as i64 - 1)));
                    cx.notify()
                })))
                .child(div().w(px(24.)).text_center().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(n.to_string()))
                .child(stepper("am-mention-up", "plus", n < max).says("More").on_click(cx.listener(move |f, _, _, cx| {
                    e3(f, &|x| x.mention_limit = Some(guild_core::automod_mentions::clamp(n as i64 + 1)));
                    cx.notify()
                })))
            });
        let mentions = div().flex().flex_col().gap_1().child(mentions).child(div().text_sm().text_color(t::muted()).words(row.summary));
        // Alerts: a channel, or none.
        let mut alerts = div().flex().flex_wrap().gap_1().pt_1();
        alerts = alerts.child(forms::chip("am-alert-none", "Don't send alerts", a.alert_channel.is_none()).on_click(cx.listener({
            let e = e4.clone();
            move |f, _, _, cx| {
                e(f, &|x| x.alert_channel = None);
                cx.notify()
            }
        })));
        for (i, c) in m.channels.iter().filter(|c| !c.forum && !c.media).enumerate() {
            let id = c.id.clone();
            let e = e4.clone();
            alerts = alerts.child(forms::chip(("am-alert", i), format!("#{}", c.name), a.alert_channel.as_ref() == Some(&c.id)).on_click(cx.listener(move |f, _, _, cx| {
                let id = id.clone();
                e(f, &move |x| x.alert_channel = Some(id.clone()));
                cx.notify()
            })));
        }
        // Timeout: off or one of Discord's lengths, from core (the phone's
        // too), with one set elsewhere kept among them.
        let mut timeouts = div().flex().flex_wrap().gap_1().pt_1();
        for (i, c) in guild_core::choices::automod_timeout_choices(a.timeout_secs.map(u64::from)).into_iter().enumerate() {
            let (label, secs) = (c.label, c.secs.map(|s| s as u32));
            let e = e5.clone();
            timeouts = timeouts.child(forms::chip(("am-timeout", i), label, a.timeout_secs == secs).on_click(cx.listener(move |f, _, _, cx| {
                e(f, &|x| x.timeout_secs = secs);
                cx.notify()
            })));
        }
        // Responder: the owner by default; guild-admind accounts (webhook
        // hosts, slash-command bots) are always on, so suggested first.
        let admind: BTreeSet<Aci> = client.webhook_hosts(&self.sid).into_iter().map(|h| Aci(h.aci)).chain(m.commands.iter().map(|c| c.bot.clone())).collect();
        let mut who: Vec<(Aci, String, bool)> = m
            .members
            .keys()
            .filter(|x| **x != m.owner && (admind.contains(*x) || m.permissions_of(x).contains(Permissions::MODERATE_MEMBERS)))
            .map(|x| (x.clone(), client.display_name(x), admind.contains(x)))
            .collect();
        who.sort_by_key(|(_, name, bot)| (!bot, name.to_lowercase()));
        let mut responders = div().flex().flex_wrap().gap_1().pt_1();
        let owner = format!("{} (owner, default)", client.display_name(&m.owner));
        responders = responders.child(forms::chip("am-resp-owner", owner, a.responder.is_none() || a.responder.as_ref() == Some(&m.owner)).on_click(cx.listener({
            let e = e6.clone();
            move |f, _, _, cx| {
                e(f, &|x| x.responder = None);
                cx.notify()
            }
        })));
        for (i, (aci, name, bot)) in who.into_iter().enumerate() {
            let e = e6.clone();
            let label = if bot { format!("{name} · guild-admind, suggested") } else { name };
            responders = responders.child(forms::chip(("am-resp", i), label, a.responder.as_ref() == Some(&aci)).on_click(cx.listener(move |f, _, _, cx| {
                let aci = aci.clone();
                e(f, &move |x| x.responder = Some(aci.clone()));
                cx.notify()
            })));
        }
        div()
            .flex()
            .flex_col()
            .child(section("MENTION SPAM"))
            .child(mentions)
            .child(section("SEND ALERTS TO"))
            .child(alerts)
            .child(section("TIME OUT THE SENDER FOR"))
            .child(timeouts)
            .child(section("RESPONDER"))
            .child(note(
                "Whose app posts alerts and times people out when a flagged message arrives from Signal's own app (this app never sends one). Pick an account running guild-admind: it's always on.",
            ))
            .child(responders)
    }

    /// Preset word lists, the words they let through, and the spam rule.
    fn automod_filters(&mut self, m: &Manifest, cx: &mut Context<Self>) -> Div {
        let saved = AmFilters::of(m);
        let f = self.am_filters.clone().unwrap_or_else(|| saved.clone());
        let mut presets = div().flex().flex_col().gap_2().pt_1();
        for (i, (id, label, count)) in Client::automod_presets().into_iter().enumerate() {
            let (on, saved) = (f.presets.contains(&id), saved.clone());
            presets = presets.child(Checkbox::new(("am-preset", i)).label(format!("{label} ({count} words)")).checked(on).on_click(cx.listener(move |me, v: &bool, _, cx| {
                let set = &mut me.am_filters.get_or_insert_with(|| saved.clone()).presets;
                if *v {
                    set.insert(id.clone());
                } else {
                    set.remove(&id);
                }
                cx.notify()
            })));
        }
        let mut allowed = div().flex().flex_wrap().items_center().gap_1().pt_1();
        for (i, w) in f.allow.iter().cloned().enumerate() {
            let saved = saved.clone();
            let shown = w.clone();
            allowed = allowed.child(removable(("am-allow", i), &shown, cx.listener(move |me, _, _, cx| {
                me.am_filters.get_or_insert_with(|| saved.clone()).allow.retain(|x| *x != w);
                cx.notify()
            })));
        }
        if f.allow.is_empty() {
            allowed = allowed.child(note("None: the lists catch every word on them."));
        }
        let (s_add, s_spam) = (saved.clone(), saved.clone());
        let add = div()
            .pt_2()
            .flex()
            .gap_2()
            .child(div().flex_1().child(Input::new(&self.am_allow_input).aria_label("Allowed server")))
            .child(Button::new("am-allow-add").label("Add").on_click(cx.listener(move |me, _, w, cx| {
                let typed = value(&me.am_allow_input, cx);
                // Core's rule: commas or new lines, lowercased, no repeats.
                let list = &mut me.am_filters.get_or_insert_with(|| s_add.clone()).allow;
                *list = guild_core::admin_view::automod_words(list, &typed);
                me.am_allow_input.update(cx, |s, cx| s.set_value("", w, cx));
                cx.notify()
            })));
        let spam = div()
            .pt_1()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().text_sm().text_color(t::text_strong()).words("Block suspected spam"))
                    .child(note("Flooding, the same message in several channels, and links from people who joined in the last 10 minutes")),
            )
            .child(div().flex_none().child(gpui_kit::component::switch::Switch::new("am-spam").accessibility_label("Block suspected spam").checked(f.spam).on_click(cx.listener(move |me, on: &bool, _, cx| {
                me.am_filters.get_or_insert_with(|| s_spam.clone()).spam = *on;
                cx.notify()
            }))));
        div()
            .flex()
            .flex_col()
            .child(section("COMMONLY FLAGGED WORDS"))
            .child(presets)
            .child(section("ALLOWED WORDS"))
            .child(allowed)
            .child(add)
            .child(div().pt_1().child(note("The lists above let these through. Your own blocked words still apply.")))
            .child(section("SPAM"))
            .child(spam)
    }

    fn automod(&mut self, m: &Manifest, client: &Client, cx: &mut Context<Self>) -> impl IntoElement {
        let words = self.am_words.clone().unwrap_or_else(|| m.automod.words.clone());
        let exempt = self.am_exempt.clone().unwrap_or_else(|| m.automod.exempt_roles.clone());
        let filter_dirty = self.am_words.as_ref().is_some_and(|w| *w != m.automod.words) || self.am_exempt.as_ref().is_some_and(|e| *e != m.automod.exempt_roles);
        let actions_dirty = self.am_actions.as_ref().is_some_and(|a| *a != AmActions::of(m));
        let lists = self.am_filters.clone().filter(|f| *f != AmFilters::of(m));
        let dirty = filter_dirty || actions_dirty || lists.is_some();
        let on = !words.is_empty() || self.am_filters.clone().unwrap_or_else(|| AmFilters::of(m)) != AmFilters { presets: BTreeSet::new(), allow: vec![], spam: false };
        let filters = self.automod_filters(m, cx);
        let actions = self.automod_actions(m, client, cx);
        let mut chips = div().flex().flex_wrap().items_center().gap_1().pt_1();
        for (i, w) in words.iter().cloned().enumerate() {
            let saved = m.automod.words.clone();
            let shown = w.clone();
            chips = chips.child(removable(("am-word", i), &shown, cx.listener(move |f, _, _, cx| {
                f.am_words.get_or_insert_with(|| saved.clone()).retain(|x| *x != w);
                cx.notify()
            })));
        }
        if words.is_empty() {
            chips = chips.child(note(if on { "No words of your own yet." } else { "No words yet, so AutoMod is off." }));
        }
        let saved = m.automod.words.clone();
        let add = div()
            .pt_2()
            .flex()
            .gap_2()
            .child(div().flex_1().child(Input::new(&self.am_input).aria_label("Blocked word")))
            .child(Button::new("am-add").label("Add").on_click(cx.listener(move |f, _, w, cx| {
                let typed = value(&f.am_input, cx);
                let list = f.am_words.get_or_insert_with(|| saved.clone());
                *list = guild_core::admin_view::automod_words(list, &typed);
                f.am_input.update(cx, |s, cx| s.set_value("", w, cx));
                cx.notify()
            })));
        let mut roles = div().flex().flex_wrap().gap_1().pt_1();
        for (i, r) in m.sorted_roles().into_iter().enumerate() {
            let on = exempt.contains(&r.id);
            let (id, saved) = (r.id.clone(), m.automod.exempt_roles.clone());
            roles = roles.child(forms::chip(("am-role", i), r.name.clone(), on).on_click(cx.listener(move |f, _, _, cx| {
                let set = f.am_exempt.get_or_insert_with(|| saved.clone());
                if on {
                    set.remove(&id);
                } else {
                    set.insert(id.clone());
                }
                cx.notify()
            })));
        }
        if m.roles.is_empty() {
            roles = roles.child(note("No roles yet."));
        }
        let save_bar = dirty.then(|| {
            let (app, sid) = (self.app.clone(), self.sid.clone());
            let (w2, e2, act) = (words.clone(), exempt.clone(), self.am_actions.clone().filter(|_| actions_dirty));
            // What it says once saved, in core's sentence (the phone's too).
            let after = self.am_filters.clone().unwrap_or_else(|| AmFilters::of(m));
            let limit = self.am_actions.as_ref().map_or(m.automod.mention_limit, |a| a.mention_limit);
            let saved = guild_core::automod_notice::saved(after.presets.len(), words.len(), after.spam, limit);
            save_bar(
                "am",
                cx.listener(|f, _, _, cx| {
                    f.am_words = None;
                    f.am_exempt = None;
                    f.am_actions = None;
                    f.am_filters = None;
                    cx.notify()
                }),
                cx.listener(move |f, _, _, cx| {
                    let (sid, words, exempt, act, lists, saved) = (sid.clone(), w2.clone(), e2.clone(), act.clone(), lists.clone(), saved.clone());
                    app.update(cx, |a, cx| {
                        let c = a.client.clone();
                        let h = a.rt.spawn(async move {
                            if filter_dirty {
                                c.set_automod(&sid, words, exempt).await?;
                            }
                            if let Some(l) = lists {
                                c.set_automod_filters(&sid, l.presets, l.allow, l.spam).await?;
                            }
                            match act {
                                Some(x) => c.set_automod_actions(&sid, x.mention_limit, x.alert_channel, x.timeout_secs, x.responder).await,
                                None => Ok(()),
                            }
                        });
                        cx.spawn(async move |this, cx| {
                            let said = match h.await {
                                Ok(Ok(())) => saved,
                                Ok(Err(e)) => e.user_text(crate::local_time::now_ms()),
                                Err(e) => e.to_string(),
                            };
                            let _ = this.update(cx, |a, cx| a.notify_error(said, cx));
                        })
                        .detach();
                    });
                    f.am_words = None;
                    f.am_exempt = None;
                    f.am_actions = None;
                    f.am_filters = None;
                    cx.notify()
                }),
            )
        });
        div()
            .flex()
            .flex_col()
            .child(heading("AutoMod"))
            .child(div().pt_1().child(note(
                "This app won't send a message with one of these words; it says so, and keeps the text. Signal's own apps don't filter, so what they send still arrives, hidden until clicked.",
            )))
            .child(section("BLOCKED WORDS"))
            .child(chips)
            .child(add)
            .child(div().pt_1().child(note("Whole words, any case. A * at either end is a wildcard (owl* catches owlet); phrases work too.")))
            .child(filters)
            .child(section("EXEMPT ROLES"))
            .child(roles)
            .child(div().pt_1().child(note("People who manage the server are always exempt.")))
            .child(actions)
            .children(save_bar)
    }

    fn rules_page(&mut self, m: &Manifest, cx: &mut Context<Self>) -> impl IntoElement {
        let rules = self.rules.clone().unwrap_or_else(|| m.rules.clone());
        let dirty = self.rules.as_ref().is_some_and(|r| *r != m.rules);
        let mut list = div().flex().flex_col().gap_1().pt_1();
        for (i, r) in rules.iter().enumerate() {
            let saved = m.rules.clone();
            let (s_up, s_down) = (saved.clone(), saved.clone());
            let n = rules.len();
            list = list.child(
                row()
                    .child(div().size(px(24.)).flex_none().rounded_full().bg(t::accent()).flex().items_center().justify_center().text_xs().font_weight(FontWeight::BOLD).text_color(t::on_accent()).words((i + 1).to_string()))
                    .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::text_strong()).words_line(r, px(18.)))
                    .when(i > 0, |d| {
                        d.child(icon_button(("rule-up", i), "arrow-up", "Move Up", false).on_click(cx.listener(move |f, _, _, cx| {
                            f.rules.get_or_insert_with(|| s_up.clone()).swap(i, i - 1);
                            cx.notify()
                        })))
                    })
                    .when(i + 1 < n, |d| {
                        d.child(icon_button(("rule-down", i), "arrow-down", "Move Down", false).on_click(cx.listener(move |f, _, _, cx| {
                            f.rules.get_or_insert_with(|| s_down.clone()).swap(i, i + 1);
                            cx.notify()
                        })))
                    })
                    .child(icon_button(("rule-remove", i), "trash", "Remove Rule", true).on_click(cx.listener(move |f, _, _, cx| {
                        f.rules.get_or_insert_with(|| saved.clone()).remove(i);
                        cx.notify()
                    }))),
            );
        }
        if rules.is_empty() {
            list = list.child(
                div().py_6().flex().flex_col().items_center().gap_2().text_color(t::muted()).child(tw::icon("list-checks", px(40.)).text_color(t::faint())).words("No rules, so members can post right away."),
            );
        }
        let saved = m.rules.clone();
        // Core's most (limits.rs), the phone's too.
        let full = rules.len() >= guild_core::limits::MAX_RULES;
        let add = div()
            .pt_2()
            .flex()
            .gap_2()
            .child(div().flex_1().child(Input::new(&self.rule_input).aria_label("New rule")))
            .child(Button::new("rule-add").label("Add Rule").disabled(full).on_click(cx.listener(move |f, _, w, cx| {
                let typed = value(&f.rule_input, cx);
                if !typed.is_empty() && !full {
                    f.rules.get_or_insert_with(|| saved.clone()).push(typed);
                }
                f.rule_input.update(cx, |s, cx| s.set_value("", w, cx));
                cx.notify()
            })));
        let save_bar = dirty.then(|| {
            let (app, sid, r2) = (self.app.clone(), self.sid.clone(), rules.clone());
            save_bar(
                "rules",
                cx.listener(|f, _, _, cx| {
                    f.rules = None;
                    cx.notify()
                }),
                cx.listener(move |f, _, _, cx| {
                    let (sid, rules) = (sid.clone(), r2.clone());
                    app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_rules(&sid, rules).await }));
                    f.rules = None;
                    cx.notify()
                }),
            )
        });
        // Managers don't have to agree, so they aren't counted.
        let needs: Vec<&Aci> = m.members.keys().filter(|a| !m.permissions_of(a).contains(Permissions::MANAGE_SERVER)).collect();
        let agreed = needs.iter().filter(|a| !m.must_agree(a)).count();
        div()
            .flex()
            .flex_col()
            .child(heading(format!("Rules Screening — {}", rules.len())))
            .child(div().pt_1().child(note("New members read these and agree before they can post. Changing them asks everyone to agree again. People who manage the server don't have to.")))
            .when(!m.rules.is_empty(), |d| d.child(div().pt_1().child(note(format!("{agreed} of {} members have agreed to the current rules.", needs.len())))))
            .child(section("RULES"))
            .child(list)
            .child(add)
            .children(save_bar)
    }

    fn onboarding(&mut self, m: &Manifest, cx: &mut Context<Self>) -> impl IntoElement {
        let qs = self.ob.clone().unwrap_or_else(|| m.onboarding.clone());
        let dirty = self.ob.as_ref().is_some_and(|q| *q != m.onboarding);
        // Only roles without powers beyond @everyone's may be handed out.
        let roles: Vec<(RoleId, String, u32)> = m.sorted_roles().into_iter().filter(|r| m.self_assignable(&r.id)).map(|r| (r.id.clone(), r.name.clone(), r.color)).collect();
        let channels: Vec<(guild_core::ChannelId, String)> = m.channels.iter().filter(|c| c.opt_in).map(|c| (c.id.clone(), c.name.clone())).collect();
        let ent = cx.entity();
        let editor = |idx: Option<usize>, saved: Vec<guild_core::OnboardingQuestion>| -> std::rc::Rc<dyn Fn(guild_core::OnboardingQuestion, &mut App)> {
            let ent = ent.clone();
            std::rc::Rc::new(move |q, cx: &mut App| {
                ent.update(cx, |f, cx| {
                    let list = f.ob.get_or_insert_with(|| saved.clone());
                    match idx {
                        Some(i) if i < list.len() => list[i] = q,
                        _ => list.push(q),
                    }
                    cx.notify()
                })
            })
        };
        let mut list = div().flex().flex_col().gap_2().pt_2();
        let n = qs.len();
        for (i, q) in qs.iter().enumerate() {
            let saved = m.onboarding.clone();
            let (s_up, s_down, s_rm) = (saved.clone(), saved.clone(), saved.clone());
            let on_save = editor(Some(i), saved);
            let (q2, r2, c2) = (q.clone(), roles.clone(), channels.clone());
            let mut answers = div().flex().flex_wrap().gap_1();
            for o in &q.options {
                answers = answers.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_0p5()
                        .rounded(px(10.))
                        .bg(t::hover_strong())
                        .text_xs()
                        .text_color(t::text())
                        .when_some(o.emoji.clone(), |d, e| d.child(tw::emoji(&e, px(12.))))
                        .words(o.label.clone())
                        .when(!o.roles.is_empty() || !o.channels.is_empty(), |d| {
                            d.child(div().text_color(t::faint()).words(format!("· {} role{}, {} channel{}", o.roles.len(), if o.roles.len() == 1 { "" } else { "s" }, o.channels.len(), if o.channels.len() == 1 { "" } else { "s" })))
                        }),
                );
            }
            list = list.child(
                div()
                    .p_3()
                    .rounded(px(8.))
                    .bg(t::sidebar())
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().size(px(22.)).flex_none().rounded_full().bg(t::accent()).flex().items_center().justify_center().text_xs().font_weight(FontWeight::BOLD).text_color(t::on_accent()).words((i + 1).to_string()))
                            .child(div().flex_1().min_w(px(0.)).font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words_line(&q.title, px(16.)))
                            .child(div().text_xs().text_color(t::muted()).words(format!("{}{}", if q.multiple { "Any number" } else { "Pick one" }, if q.required { " · Required" } else { "" })))
                            .child(icon_button(("ob-edit", i), "pencil", "Edit Question", false).on_click(move |_, w, cx| {
                                crate::onboarding::open_question_editor(Some(q2.clone()), r2.clone(), c2.clone(), on_save.clone(), w, cx)
                            }))
                            .when(i > 0, |d| {
                                d.child(icon_button(("ob-up", i), "arrow-up", "Move Up", false).on_click(cx.listener(move |f, _, _, cx| {
                                    f.ob.get_or_insert_with(|| s_up.clone()).swap(i, i - 1);
                                    cx.notify()
                                })))
                            })
                            .when(i + 1 < n, |d| {
                                d.child(icon_button(("ob-down", i), "arrow-down", "Move Down", false).on_click(cx.listener(move |f, _, _, cx| {
                                    f.ob.get_or_insert_with(|| s_down.clone()).swap(i, i + 1);
                                    cx.notify()
                                })))
                            })
                            .child(icon_button(("ob-remove", i), "trash", "Remove Question", true).on_click(cx.listener(move |f, _, _, cx| {
                                f.ob.get_or_insert_with(|| s_rm.clone()).remove(i);
                                cx.notify()
                            }))),
                    )
                    .child(answers),
            );
        }
        if qs.is_empty() {
            list = list.child(
                div().py_6().flex().flex_col().items_center().gap_2().text_color(t::muted()).child(tw::icon("signpost", px(40.)).text_color(t::faint())).words("No questions, so new members go straight in."),
            );
        }
        let add_save = editor(None, m.onboarding.clone());
        let (r3, c3) = (roles.clone(), channels.clone());
        let add = div().pt_2().child(
            Button::new("ob-add").label("Add Question").disabled(qs.len() >= crate::onboarding::MAX_QUESTIONS).on_click(move |_, w, cx| {
                crate::onboarding::open_question_editor(None, r3.clone(), c3.clone(), add_save.clone(), w, cx)
            }),
        );
        let save_bar = dirty.then(|| {
            let (app, sid, q2) = (self.app.clone(), self.sid.clone(), qs.clone());
            save_bar(
                "onboarding",
                cx.listener(|f, _, _, cx| {
                    f.ob = None;
                    cx.notify()
                }),
                cx.listener(move |f, _, _, cx| {
                    let (sid, qs) = (sid.clone(), q2.clone());
                    app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_onboarding(&sid, qs).await }));
                    f.ob = None;
                    cx.notify()
                }),
            )
        });
        let required = qs.iter().filter(|q| q.required).count();
        div()
            .flex()
            .flex_col()
            .child(heading("Onboarding"))
            .child(div().pt_1().child(note(
                "Questions new members answer when they join. Each answer can give roles and follow opt-in channels, so people land in the right places. Members can change their answers from the server menu: Channels & Roles.",
            )))
            .child(div().pt_1().child(note(if required > 0 {
                format!("{required} required: members answer those before they can post. People who manage the server aren't asked.")
            } else {
                "None required: members are offered the questions once, and can skip them.".to_string()
            })))
            .when(roles.is_empty(), |d| d.child(div().pt_1().child(note("Answers can only give roles with no permissions beyond @everyone's (sending and reacting aside). None qualify yet."))))
            .child(list)
            .child(add)
            .children(save_bar)
    }

    fn integrations(&mut self, m: &Manifest, client: &Client, cx: &mut Context<Self>) -> impl IntoElement {
        let (hooks_ok, follows_ok) = {
            let a = self.app.read(cx);
            (a.tree().caps.webhooks, a.tree().caps.follows)
        };
        let webhooks = hooks_ok.then(|| {
            let hooks = client.webhooks(&self.sid);
            let hosts = client.webhook_hosts(&self.sid);
            // Core's rule, the phone's too: a channel with a chat.
            use guild_core::channel_editor::{key_of, webhook_channels};
            let picks: Vec<_> = m.channels.iter().map(|c| guild_core::event_rules::ChannelPick { id: c.id.0.clone(), name: c.name.clone(), kind: key_of(c), ..Default::default() }).collect();
            let channels: Vec<(guild_core::ChannelId, String)> = webhook_channels(&picks).into_iter().map(|c| (guild_core::ChannelId(c.id), c.label)).collect();
            let (app, sid) = (self.app.clone(), self.sid.clone());
            div()
                .flex()
                .flex_col()
                .child(div().flex().items_center().child(div().flex_1().child(section(page("webhooks").to_uppercase()))).child(div().pt_3().child(Button::new("webhook-new").small().primary().label("New Webhook").on_click(
                    move |_, w, cx| {
                        crate::webhooks::open_new(app.clone(), sid.clone(), channels.clone(), hosts.clone(), w, cx);
                    },
                ))))
                .child(note(if client.webhook_hosts(&self.sid).is_empty() {
                    format!("Other services can post into a channel through a webhook URL. {}.", crate::webhooks::NO_HOSTS)
                } else {
                    "Other services can post into a channel through a webhook URL. A member's always-on guild-admind takes the posts and passes them on.".to_string()
                }))
                .child(div().pt_2().child(crate::webhooks::list(&self.app, &self.sid, &hooks, cx)))
        });
        let commands = self.commands(client, hooks_ok, cx);
        let follows = follows_ok.then(|| self.follows(client, cx));
        div().flex().flex_col().child(heading(page("integrations"))).children(webhooks).child(commands).children(follows)
    }

    /// Slash commands, by the bot that answers them. Bots register their
    /// own (guild-admind --command); we can take a bot's away, and say who
    /// may use each command, and where.
    fn commands(&mut self, client: &Client, can_remove: bool, cx: &mut Context<Self>) -> Div {
        let manifest = client.manifest(&self.sid);
        let mut by_bot: Vec<(String, String, Vec<guild_core::views::CommandView>)> = vec![];
        for c in client.commands(&self.sid, "") {
            match by_bot.iter_mut().find(|b| b.0 == c.bot) {
                Some(b) => b.2.push(c),
                None => by_bot.push((c.bot.clone(), c.bot_name.clone(), vec![c])),
            }
        }
        let mut list = div().flex().flex_col().gap_2().pt_1();
        if by_bot.is_empty() {
            list = list.child(div().py_2().text_sm().text_color(t::muted()).words("No commands yet."));
        }
        for (i, (bot, name, cmds)) in by_bot.into_iter().enumerate() {
            let (app, sid) = (self.app.clone(), self.sid.clone());
            // Core's question, the phone's too.
            let ask = guild_core::asks::remove_commands_confirm(&name, cmds.len());
            let mut rows = div().flex().flex_col().gap_0p5().pl(px(40.));
            for (ci, c) in cmds.iter().enumerate() {
                let editing = self.cmd_access.as_ref().is_some_and(|a| a.0 == c.name);
                let access = {
                    let name = c.name.clone();
                    let (roles, channels) = manifest.as_ref().and_then(|m| m.commands.iter().find(|x| x.name == c.name)).map(|x| (x.roles.clone(), x.channels.clone())).unwrap_or_default();
                    div()
                        .id(("cmd-access", i * 100 + ci))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .px_1()
                        .rounded(px(3.))
                        .text_xs()
                        .text_color(if c.roles.is_empty() && c.channels.is_empty() { t::muted() } else { t::text_strong() })
                        .child(tw::icon("lock", px(11.)).text_color(t::faint()))
                        .map(|d| if can_remove { d.child(SharedString::from(c.access.clone())) } else { d.words(c.access.clone()) })
                        .when(can_remove, |d| {
                            d.cursor_pointer().hover(|s| s.bg(t::hover_strong())).child(tw::icon("chevron-down", px(11.)).text_color(t::faint())).says(c.access.clone()).aria_expanded(editing).on_click(cx.listener(move |f, _, _, cx| {
                                f.cmd_access = if f.cmd_access.as_ref().is_some_and(|a| a.0 == name) { None } else { Some((name.clone(), roles.clone(), channels.clone())) };
                                cx.notify()
                            }))
                        })
                };
                rows = rows.child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap_1p5()
                        .text_sm()
                        .child(div().flex_none().font_family(crate::theme::MONO).text_color(t::text_strong()).words(format!("/{}", c.name)))
                        .when(c.kind == "message" || c.kind == "user", |d| {
                            d.child(div().flex_none().px_1().rounded(px(3.)).bg(t::hover_strong()).text_xs().text_color(t::muted()).child(if c.kind == "message" { "on messages" } else { "on members" }))
                        })
                        .when(!c.usage.is_empty(), |d| d.child(div().flex_none().font_family(crate::theme::MONO).text_color(t::muted()).words(c.usage.clone())))
                        .when(!c.description.is_empty(), |d| d.child(div().min_w(px(0.)).text_color(t::muted()).words(format!("— {}", c.description))))
                        .child(div().flex_1())
                        .child(access),
                );
                if editing {
                    if let Some(m) = &manifest {
                        rows = rows.child(self.command_access_editor(m, cx));
                    }
                }
            }
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        row()
                            .child(div().size(px(32.)).flex_none().rounded_full().bg(t::accent()).flex().items_center().justify_center().child(tw::icon("bot", px(16.)).text_color(t::on_accent())))
                            .child(div().flex_1().min_w(px(0.)).flex().items_center().gap_1p5().child(div().text_color(t::text_strong()).font_weight(FontWeight::MEDIUM).words_line(&name, px(16.))).child(crate::webhooks::app_tag()).child(div().text_xs().text_color(t::muted()).words(format!("{} command{}", cmds.len(), if cmds.len() == 1 { "" } else { "s" }))))
                            .when(can_remove, |d| {
                                d.child(Button::new(("commands-remove", i)).small().danger().label("Remove Commands").on_click(move |_, w, cx| {
                                    let (app, sid, bot) = (app.clone(), sid.clone(), bot.clone());
                                    forms::confirm_asked(w, cx, ask.clone(), None, move |_, cx| {
                                        let (sid, bot) = (sid.clone(), Aci(bot.clone()));
                                        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.register_commands(&sid, &bot, vec![]).await }));
                                    });
                                }))
                            }),
                    )
                    .child(rows),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(section(page("commands").to_uppercase()))
            .child(note("Typing / in a message offers these. A member's guild-admind registers and answers them (guild-admind --command NAME=PROGRAM), while it runs."))
            .child(list)
    }

    /// Who may use the command being edited, and where (Discord's
    /// per-command permissions).
    fn command_access_editor(&mut self, m: &Manifest, cx: &mut Context<Self>) -> Div {
        let Some((name, roles, channels)) = self.cmd_access.clone() else { return div() };
        let mut role_chips = div().flex().flex_wrap().gap_1().pt_1();
        for (i, r) in m.sorted_roles().into_iter().enumerate() {
            let (on, id) = (roles.contains(&r.id), r.id.clone());
            role_chips = role_chips.child(forms::chip(("cmd-role", i), r.name.clone(), on).on_click(cx.listener(move |f, _, _, cx| {
                if let Some(a) = f.cmd_access.as_mut() {
                    if on {
                        a.1.remove(&id);
                    } else {
                        a.1.insert(id.clone());
                    }
                }
                cx.notify()
            })));
        }
        if m.roles.is_empty() {
            role_chips = role_chips.child(note("No roles yet."));
        }
        let mut channel_chips = div().flex().flex_wrap().gap_1().pt_1();
        for (i, ch) in m.channels.iter().enumerate() {
            let (on, id) = (channels.contains(&ch.id), ch.id.clone());
            channel_chips = channel_chips.child(forms::chip(("cmd-channel", i), format!("#{}", ch.name), on).on_click(cx.listener(move |f, _, _, cx| {
                if let Some(a) = f.cmd_access.as_mut() {
                    if on {
                        a.2.remove(&id);
                    } else {
                        a.2.insert(id.clone());
                    }
                }
                cx.notify()
            })));
        }
        let (app, sid) = (self.app.clone(), self.sid.clone());
        div()
            .mt_1()
            .mb_2()
            .p_3()
            .rounded(px(6.))
            .bg(t::input_bg())
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("ROLES"))
            .child(note(if roles.is_empty() { "Everyone can use it. Pick roles to allow only them." } else { "Only these roles can use it, and whoever can manage commands." }))
            .child(role_chips)
            .child(div().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("CHANNELS"))
            .child(note(if channels.is_empty() { "Usable in every channel. Pick channels to allow only them." } else { "Only in these channels." }))
            .child(channel_chips)
            .child(
                div()
                    .pt_2()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(Button::new("cmd-access-cancel").small().ghost().label("Cancel").on_click(cx.listener(|f, _, _, cx| {
                        f.cmd_access = None;
                        cx.notify()
                    })))
                    .child(Button::new("cmd-access-save").small().primary().label("Save").on_click(cx.listener(move |f, _, _, cx| {
                        f.cmd_access = None;
                        let (sid, name, roles, channels) = (sid.clone(), name.clone(), roles.clone(), channels.clone());
                        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_command_access(&sid, &name, roles, channels).await }));
                        cx.notify()
                    }))),
            )
    }

    /// Open the editor for a command's roles and channels (screenshots).
    #[allow(dead_code)]
    pub fn debug_command_access(&mut self, name: &str, cx: &mut Context<Self>) {
        let m = self.app.read(cx).client.manifest(&self.sid);
        if let Some(c) = m.and_then(|m| m.commands.iter().find(|c| c.name == name).cloned()) {
            self.cmd_access = Some((c.name, c.roles, c.channels));
        }
        cx.notify()
    }

    fn follows(&mut self, client: &Client, cx: &mut Context<Self>) -> Div {
        let follows = client.channel_follows(&self.sid);
        let mut list = div().flex().flex_col().gap_1().pt_2();
        for (i, f) in follows.iter().enumerate() {
            let (app, sid, id) = (self.app.clone(), self.sid.clone(), f.id.clone());
            let ask = guild_core::asks::stop_following_confirm(&f.source, &f.target);
            list = list.child(
                row()
                    .child(div().size(px(32.)).flex_none().rounded_full().bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("megaphone", px(16.)).text_color(t::muted())))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().flex().items_center().gap_1().text_color(t::text_strong()).words_line(&f.source, px(16.)).child(tw::icon("arrow-right", px(12.)).text_color(t::faint())).words_line(&format!("#{}", f.target), px(16.)))
                            .child(div().text_xs().text_color(t::muted()).words(if f.mine { "Passed on by your app".to_string() } else { format!("Passed on by {}'s app", f.by) })),
                    )
                    .child(Button::new(("follow-remove", i)).small().danger().label("Remove").on_click(move |_, w, cx| {
                        // Core's question, the phone's too.
                        let (app, sid, id) = (app.clone(), sid.clone(), id.clone());
                        forms::confirm_asked(w, cx, ask.clone(), None, move |_, cx| {
                            let (sid, id) = (sid.clone(), id.clone());
                            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.unfollow(&sid, &id).await }));
                        });
                    })),
            );
        }
        if follows.is_empty() {
            list = list.child(
                div().py_6().flex().flex_col().items_center().gap_2().text_color(t::muted()).child(tw::icon("rss", px(40.)).text_color(t::faint())).words("No followed channels. Follow an announcement channel from another server with Follow in its header."),
            );
        }
        let _ = cx;
        div()
            .flex()
            .flex_col()
            .child(section(page("follows").to_uppercase()))
            .child(div().child(note(
                "Announcement channels from other servers whose posts show up here. The app of whoever followed passes each post on, headed by where it's from.",
            )))
            .child(list)
    }

    fn template(&mut self, m: &Manifest, cx: &mut Context<Self>) -> impl IntoElement {
        let (body, json) = crate::templates::settings_body(&self.app, &self.sid, cx);
        let (j1, j2, name) = (json.clone(), json, m.name.clone());
        div()
            .flex()
            .flex_col()
            .child(heading(page("template")))
            .child(div().pt_1().child(note(
                "A template is this server's shape: channels, categories, roles, permissions, AutoMod and rules. Not its members, messages or emoji. Anyone can make a new server from it with + → Create from template.",
            )))
            .child(
                div()
                    .pt_3()
                    .pb_3()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Button::new("tpl-copy").primary().label(if self.tpl_copied { "Copied" } else { "Copy Template" }).on_click(cx.listener(move |f, _, _, cx| {
                        if let Some(j) = &j1 {
                            crate::copied::copy(j.clone(), crate::copied::What::Text, cx);
                            f.tpl_copied = true;
                            cx.notify()
                        }
                    })))
                    .child(Button::new("tpl-save").label("Save as File…").on_click(move |_, _, cx| {
                        if let Some(j) = &j2 {
                            crate::templates::save_as(j.clone(), &name, cx);
                        }
                    })),
            )
            .child(body)
    }

    fn requests(&mut self, client: &Client, cx: &mut Context<Self>) -> impl IntoElement {
        let list = client.join_requests(&self.sid.0);
        let (mode, _) = self.app.read(cx).invite_state();
        let mut rows = div().flex().flex_col().gap_0p5().pt_2();
        for (i, r) in list.iter().enumerate() {
            let who = Aci(r.aci.clone());
            let initials: String = r.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
            let act = |label: &'static str, id: usize, f: fn(Client, ServerId, Aci) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), guild_core::ClientError>> + Send>>| {
                let (app, sid, who) = (self.app.clone(), self.sid.clone(), who.clone());
                Button::new(("req", i * 3 + id)).small().label(label).on_click(move |_, _, cx| {
                    let (sid, who) = (sid.clone(), who.clone());
                    app.update(cx, |a, cx| a.run(cx, move |c| f(c, sid, who)));
                })
            };
            rows = rows.child(
                row()
                    .child(div().size(px(32.)).flex_none().rounded_full().bg(t::hover_strong()).text_color(t::text_strong()).text_xs().font_weight(FontWeight::BOLD).flex().items_center().justify_center().child(SharedString::from(initials)))
                    .child(div().flex_1().min_w(px(0.)).flex().flex_col().child(div().text_color(t::text_strong()).words_line(&r.name, px(16.))).child(note("Asked through the invite link")))
                    .child(act("Let in", 0, |c, s, w| Box::pin(async move { c.approve_join(&s, &w, true).await })).primary())
                    .child(act("Let in (Signal app only)", 1, |c, s, w| Box::pin(async move { c.approve_join(&s, &w, false).await })).outline())
                    .child(act("Turn down", 2, |c, s, w| Box::pin(async move { c.deny_join(&s, &w).await })).ghost()),
            );
        }
        if list.is_empty() {
            rows = rows.child(
                div()
                    .py_8()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .text_color(t::muted())
                    .child(tw::icon("door-open", px(40.)).text_color(t::faint()))
                    .child(if mode == "approval" { "Nobody's waiting. People who ask through the link show up here." } else { "Nobody's waiting. Set the link to \"Ask me first\" to choose who joins." }),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(heading(format!("{} — {}", page("join_requests"), list.len())))
            .child(div().pt_1().child(note(
                "People who asked to join through the invite link. \"Let in\" adds them everywhere, for people on sigcord; \"Signal app only\" adds them to the channels but not the hidden sync group, for people on the official Signal app.",
            )))
            .child(rows)
    }

    fn bans(&mut self, client: &Client, bans: Vec<String>, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap_0p5().pt_2();
        for (i, aci) in bans.iter().enumerate() {
            let who = Aci(aci.clone());
            let name = client.display_name(&who);
            let (app, sid) = (self.app.clone(), self.sid.clone());
            let initials: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
            list = list.child(
                row()
                    .child(div().size(px(32.)).flex_none().rounded_full().bg(t::hover_strong()).text_color(t::text_strong()).text_xs().font_weight(FontWeight::BOLD).flex().items_center().justify_center().child(SharedString::from(initials)))
                    .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).words_line(&name, px(16.)))
                    .child(Button::new(("unban", i)).small().label("Unban").on_click(move |_, w, cx| {
                        // Core's question, the phone's too.
                        let (app, who, sid) = (app.clone(), who.clone(), sid.clone());
                        forms::confirm_asked(w, cx, guild_core::asks::unban_confirm(&name), None, move |_, cx| {
                            let (who, sid) = (who.clone(), sid.clone());
                            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.unban(&sid, &who).await }));
                        });
                    })),
            );
        }
        if bans.is_empty() {
            list = list.child(
                div().py_8().flex().flex_col().items_center().gap_2().text_color(t::muted()).child(tw::icon("gavel", px(40.)).text_color(t::faint())).words("No bans. Banned people show up here."),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(heading(format!("{} — {}", page("bans"), bans.len())))
            .child(div().pt_1().child(note("Banned people are taken out of every channel's Signal group and can't be invited back. Unbanning lets them be invited again; it doesn't add them back.")))
            .child(list)
    }

    fn audit(&mut self, client: &Client, cx: &mut Context<Self>) -> impl IntoElement {
        let all = client.audit_log(&self.sid.0);
        // Core's words and groups; the icon is ours.
        let shown: Vec<_> = all.iter().filter(|e| self.audit_filter.is_none_or(|f| e.group == f)).collect();
        let mut list = div().flex().flex_col().gap_0p5().pt_2();
        for (i, e) in shown.iter().enumerate() {
            let icon = audit_icon(&e.kind);
            let verb = SharedString::from(e.verb.clone());
            let target = (!e.target_label.is_empty()).then(|| e.target_label.clone());
            // A moderator's reason ends the line, right after its target.
            let reason = (!e.reason_label.is_empty()).then(|| SharedString::from(e.reason_label.clone()));
            let detail = match e.detail_time {
                Some(t) => format!("{} {}", e.detail_label, crate::app::fmt_when_pub(t)),
                None => e.detail_label.clone(),
            };
            list = list.child(
                div()
                    .id(("audit", i))
                    .px_2()
                    .py_2()
                    .rounded(px(4.))
                    .flex()
                    .items_start()
                    .gap_3()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(div().size(px(32.)).flex_none().rounded_full().bg(t::chat()).flex().items_center().justify_center().child(tw::icon(icon, px(16.)).text_color(t::muted())))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .text_color(t::text())
                                    .child(div().mr_1().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(e.by_name.clone()))
                                    .child(div().mr_1().child(verb))
                                    .children(target.map(|tg| div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(tg)))
                                    .children(reason.map(|r| div().child(r))),
                            )
                            .when(!detail.trim().is_empty(), |d| d.child(div().text_xs().text_color(t::muted()).words(detail))),
                    )
                    .child(div().flex_none().text_xs().text_color(t::faint()).words(crate::app::fmt_when_pub(e.at))),
            );
        }
        if shown.is_empty() {
            list = list.child(
                div().py_8().flex().flex_col().items_center().gap_2().text_color(t::muted()).child(tw::icon("scroll-text", px(40.)).text_color(t::faint())).child(guild_core::server_pages::audit_empty(!all.is_empty())),
            );
        }
        let label = self.audit_filter.and_then(|f| AUDIT_GROUPS.iter().find(|g| g.0 == f)).map(|g| g.1).unwrap_or(guild_core::server_pages::AUDIT_ALL);
        let menu = self.audit_menu.then(|| {
            let mut m = div()
                .id("audit-filter-menu")
                .occlude()
                .absolute()
                .top(px(36.))
                .right_0()
                .w(px(200.))
                .p_1()
                .rounded(px(6.))
                .bg(t::menu())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .flex()
                .flex_col()
                .closes(cx.listener(|f, _, _, cx| {
                    f.audit_menu = false;
                    cx.notify()
                }));
            let mut opts: Vec<(Option<&'static str>, &'static str)> = vec![(None, guild_core::server_pages::AUDIT_ALL)];
            opts.extend(AUDIT_GROUPS.iter().map(|g| (Some(g.0), g.1)));
            for (i, (key, text)) in opts.into_iter().enumerate() {
                let on = self.audit_filter == key;
                m = m.child(
                    div()
                        .id(("audit-opt", i))
                        .h(px(30.))
                        .px_2()
                        .flex()
                        .items_center()
                        .justify_between()
                        .rounded(px(4.))
                        .text_sm()
                        .text_color(if on { t::text_strong() } else { t::text() })
                        .cursor_pointer()
                        .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                        .child(text)
                        .when(on, |d| d.child(tw::icon("check", px(14.)).text_color(t::text_strong())))
                        .says_tab(text, on)
                        .on_click(cx.listener(move |f, _, _, cx| {
                            f.audit_filter = key;
                            f.audit_menu = false;
                            cx.notify()
                        })),
                );
            }
            m
        });
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .child(heading(page("audit")))
                    .child(
                        div()
                            .id("audit-filter")
                            .h(px(30.))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .rounded(px(4.))
                            .bg(t::rail())
                            .text_sm()
                            .text_color(t::text())
                            .cursor_pointer()
                            .hover(|s| s.bg(t::hover_strong()))
                            .child(tw::icon("list-filter", px(14.)).text_color(t::muted()))
                            .child(SharedString::from(format!("Filter: {label}")))
                            .child(tw::icon("chevron-down", px(14.)).text_color(t::muted()))
                            .says(format!("Filter: {label}"))
                            .on_click(cx.listener(|f, _, _, cx| {
                                f.audit_menu = !f.audit_menu;
                                cx.notify()
                            })),
                    )
                    .children(menu),
            )
            .child(div().pt_1().child(note("What's been changed, and by whom. Every member's app keeps this from the server's history, so nobody can quietly rewrite it.")))
            .child(list)
    }
}

use guild_core::admin_view::AUDIT_GROUPS;

/// An audit entry's icon.
fn audit_icon(kind: &str) -> &'static str {
    match kind {
        "server_update" | "onboarding_update" => "settings",
        "owner_transfer" => "crown",
        "channel_create" | "channel_update" | "channel_delete" => "hash",
        "category_create" | "category_update" | "category_delete" => "folder",
        "role_create" | "role_update" | "role_delete" => "shield",
        "member_add" => "user-plus",
        "member_leave" => "log-out",
        "member_kick" => "user-minus",
        "member_ban" | "member_unban" => "gavel",
        "member_role_add" => "shield-plus",
        "member_role_remove" => "shield-minus",
        "member_nickname" => "pencil",
        "member_timeout" | "member_timeout_remove" => "clock",
        "emoji_create" | "emoji_delete" => "face-slightly-smiling",
        "sticker_update" => "sticker",
        "event_create" | "event_update" | "event_cancel" | "event_delete" => "calendar",
        "thread_create" | "thread_update" | "thread_delete" => "messages-square",
        "thread_archive" => "archive",
        "thread_unarchive" => "archive-restore",
        "automod_update" => "shield-alert",
        "rules_update" => "list-checks",
        "invites_update" | "invite_limits_update" | "invite_create" | "invite_delete" => "link",
        "vanity_update" => "at-sign",
        "listing_update" | "directory_create" | "directory_delete" => "compass",
        "follow_create" | "follow_delete" => "megaphone",
        "webhook_create" | "webhook_delete" => "plug",
        _ => "activity",
    }
}


#[cfg(test)]
mod tests {
    /// Core's `caps.settings` (the menus' Server Settings) counts a page
    /// only where we have a tab for it: else the menu would offer settings
    /// that open on nothing.
    #[test]
    fn cores_settings_pages_are_our_tabs() {
        use guild_core::admin_view::ServerCaps;
        let none = serde_json::to_value(ServerCaps::default()).unwrap();
        for key in none.as_object().unwrap().keys().filter(|k| *k != "settings") {
            let mut v = none.clone();
            v[key] = true.into();
            // Core's pages without a tab of their own always come with one
            // that has it: commands with webhooks (both manage_webhooks),
            // channels with follows (manage_channels), delete with overview.
            if let Some(with) = [("commands", "webhooks"), ("channels", "follows"), ("delete", "overview")].iter().find(|(k, _)| *k == key.as_str()).map(|(_, w)| *w) {
                v[with] = true.into();
            }
            let caps: ServerCaps = serde_json::from_value(v).unwrap();
            assert!(super::TABS.iter().any(|t| super::shown_in(&caps, *t)), "core counts {key} as a settings page; we have no tab for it");
        }
        assert!(!super::available_in(&ServerCaps::default()));
    }

    /// Each tab has core's name (server_pages), the phone's rows' too.
    #[test]
    fn each_tab_is_named_by_core() {
        for t in super::TABS {
            assert!(!t.label().is_empty(), "{}", t.key());
        }
        assert_eq!(super::Tab::Rules.label(), "Rules Screening");
        assert_eq!(super::Tab::Audit.label(), "Audit Log");
    }
}
