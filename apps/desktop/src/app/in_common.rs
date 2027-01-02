//! Groups in common (see DESIGN.md, Groups in common): what we share with
//! someone, as Discord's Mutual Servers and Signal's "groups in common".
//! On the profile card and the member panel, the friend map's card (the
//! summary first, the list on a click), and at the top of a 1:1 chat
//! (Signal's "Member of …"). Each entry opens its server, channel or group.
//! Those show core's few, then "Show all 71", which opens the whole list
//! with a search ([`show_all`]).

use super::*;
use gpui_kit::component::input::Input;
use gpui_kit::component::WindowExt as _;
use guild_core::engine::in_common::InCommon;
use guild_core::lang;
use std::rc::Rc;

/// What a click on an entry opens: (server, its chat). A plain group has
/// no server; a server whose channels we don't share opens on its own.
pub type Open = Rc<dyn Fn(Option<String>, Option<String>, &mut Window, &mut App)>;

/// Opens the whole list.
pub type All = Rc<dyn Fn(&mut Window, &mut App)>;

/// The whole list's dialog, for `who`: core's words, order and search. A
/// click on an entry closes it, and any dialog under it (the friend map).
pub fn show_all(app: WeakEntity<GuildApp>, client: Client, who: Aci) -> All {
    Rc::new(move |window, cx| {
        let ic = client.groups_in_common(&who);
        let Some(words) = ic.search else { return };
        let _ = app.update(cx, |a, cx| {
            a.user_card = None;
            cx.notify();
        });
        let search = forms::input(window, cx, words.placeholder, "");
        let app = app.clone();
        let open: Open = Rc::new(move |server, group, window, cx| {
            window.close_all_dialogs(cx);
            let _ = app.update(cx, |a, cx| a.open_in_common(server, group, cx));
        });
        let (client, who) = (client.clone(), who.clone());
        let list = cx.new(|cx| {
            let sub = cx.subscribe(&search, |_: &mut AllInCommon, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            });
            AllInCommon { client, who, search: search.clone(), open, _sub: sub }
        });
        window.open_dialog(cx, move |d, _, _| d.title(SharedString::from(ic.summary.clone())).w(px(460.)).child(list.clone()));
        search.update(cx, |s, cx| s.focus(window, cx));
    })
}

struct AllInCommon {
    client: Client,
    who: Aci,
    search: Entity<InputState>,
    open: Open,
    _sub: Subscription,
}

impl Render for AllInCommon {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = self.client.groups_in_common(&self.who);
        let found = all.matching(self.search.read(cx).value().as_ref());
        let empty = (found.count() == 0).then(|| all.search.map(|w| w.empty)).flatten();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.search))
            .child(
                div()
                    .id("in-common-all")
                    .debug_selector(|| "in-common-all".into())
                    .h(px(420.))
                    .overflow_y_scroll()
                    .children(empty.map(|e| div().py_6().flex().justify_center().text_color(t::muted()).words(e)))
                    .child(list(&found, self.open.clone(), None)),
            )
    }
}

/// "Show all 71", or a server's "+9 more": the way to the whole list.
fn more(d: Stateful<Div>, label: &str, all: &All) -> Stateful<Div> {
    let all = all.clone();
    d.cursor_pointer().text_color(t::link()).hover(|s| s.underline()).child(SharedString::from(label.to_string())).says(label.to_string()).on_click(move |_, w, cx| all(w, cx))
}

/// A channel kind's icon (a channel editor key): core's, as the channel
/// list draws it.
pub(crate) fn kind_icon(kind: &str) -> &'static str {
    super::channel_icons::of(kind, false)
}

/// Where a server's own entry goes: its first channel we share, else the
/// server.
fn server_target(s: &guild_core::engine::in_common::CommonServer) -> (Option<String>, Option<String>) {
    (Some(s.id.clone()), s.channels.first().map(|c| c.group.clone()))
}

/// A server's icon: its emoji, else its initials.
fn badge(icon: Option<&str>, name: &str, size: f32) -> Div {
    let d = div().size(px(size)).flex_none().rounded(px(size * 0.3)).bg(t::hover_strong()).flex().items_center().justify_center();
    match icon {
        Some(e) => d.child(tw::emoji(e, px(size * 0.65))),
        None => d.text_size(px(size * 0.42)).font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(initials(name))),
    }
}

/// "1 server and 1 group in common", with a chevron when there's a list
/// to open or close.
pub fn summary(id: &'static str, ic: &InCommon, open: bool) -> Stateful<Div> {
    let any = ic.count() > 0;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_1p5()
        .text_sm()
        .text_color(t::text())
        .when(any, |d| d.cursor_pointer().hover(|s| s.text_color(t::text_strong())))
        .child(tw::icon("users", px(14.)).text_color(t::muted()))
        // Read with the button below, when there's something to open.
        .child(if any { div().flex_1().min_w(px(0.)).child(SharedString::from(ic.summary.clone())) } else { div().flex_1().min_w(px(0.)).words(ic.summary.clone()) })
        .when(any, |d| d.child(tw::icon(if open { "chevron-down" } else { "chevron-right" }, px(14.)).text_color(t::muted())).says(ic.summary.clone()).aria_expanded(open))
}

/// Each server (with the channels we share under it, as chips) and each
/// plain group, every one a link. With `all`, a card's: core's few, and
/// the ways to the rest.
pub fn list(ic: &InCommon, open: Open, all: Option<All>) -> Div {
    let few = |n: usize| if all.is_some() { n } else { usize::MAX };
    let mut col = div().flex().flex_col().gap_1();
    for (i, s) in ic.servers.iter().take(few(ic.few_servers)).enumerate() {
        let (sid, first) = server_target(s);
        let o = open.clone();
        let head = div()
            .id(("in-common-server", i))
            .debug_selector(move || format!("in-common-server-{i}"))
            .flex()
            .items_center()
            .gap_2()
            .px_1()
            .py_0p5()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(badge(s.icon_emoji.as_deref(), &s.name, 20.))
            .child(div().min_w(px(0.)).text_sm().font_weight(FontWeight::MEDIUM).text_color(t::text_strong()).child(tw::line(&s.name, px(16.))))
            .children(s.nickname.as_deref().map(|n| div().min_w(px(0.)).text_xs().text_color(t::muted()).child(tw::line(&guild_core::chat_pages::message::named_there(n), px(14.)))))
            .says(s.name.clone())
            .on_click(move |_, w, cx| o(sid.clone(), first.clone(), w, cx));
        let mut chips = div().flex().flex_wrap().gap_1().pl(px(32.));
        for (j, c) in s.channels.iter().take(few(s.few_channels)).enumerate() {
            let (sid, group, o) = (s.id.clone(), c.group.clone(), open.clone());
            chips = chips.child(
                div()
                    .id(("in-common-channel", i * 1000 + j))
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.))
                    .bg(t::hover_strong())
                    .text_xs()
                    .text_color(t::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(t::selected()).text_color(t::text_strong()))
                    .child(tw::icon(kind_icon(&c.kind), px(11.)).text_color(t::muted()))
                    .child(SharedString::from(c.name.clone()))
                    .says(c.name.clone())
                    .on_click(move |_, w, cx| o(Some(sid.clone()), Some(group.clone()), w, cx)),
            );
        }
        if let (Some(all), Some(label)) = (&all, &s.more_channels) {
            chips = chips.child(more(div().id(("in-common-more", i)).debug_selector(move || format!("in-common-more-{i}")).px_1p5().py_0p5().text_xs(), label, all));
        }
        col = col.child(head).when(!s.channels.is_empty(), |d| d.child(chips));
    }
    for (i, g) in ic.groups.iter().take(few(ic.few_groups)).enumerate() {
        let (group, o) = (g.group.clone(), open.clone());
        col = col.child(
            div()
                .id(("in-common-group", i))
                .debug_selector(move || format!("in-common-group-{i}"))
                .flex()
                .items_center()
                .gap_2()
                .px_1()
                .py_0p5()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(div().size(px(20.)).flex_none().rounded_full().bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("users", px(12.)).text_color(t::text())))
                .child(div().min_w(px(0.)).text_sm().text_color(t::text_strong()).child(tw::line(&g.name, px(16.))))
                .says(g.name.clone())
                .on_click(move |_, w, cx| o(None, Some(group.clone()), w, cx)),
        );
    }
    if let (Some(all), Some(label)) = (&all, &ic.show_all) {
        col = col.child(more(div().id("in-common-show-all").debug_selector(|| "in-common-show-all".into()).px_1().py_0p5().text_sm(), label, all));
    }
    col
}

/// Signal's line at the top of a 1:1 chat ("Member of Night Owls and Book
/// Club", or none in common), with core's few of them as chips to open.
fn intro(ic: &InCommon, request: bool, open: Open, all: All) -> Div {
    // Signal's caution under a stranger's request: core's (InCommon::caution).
    let caution = ic.caution(request);
    let line = match (&ic.member_of, caution) {
        (Some(m), _) => m.clone(),
        (None, Some(c)) => lang::sentences([lang::ended(&ic.summary), c.to_string()]),
        (None, None) => ic.summary.clone(),
    };
    let mut chips = div().flex().flex_wrap().gap_1();
    let chip = |id: ElementId, lead: AnyElement, name: &str, server: Option<String>, group: Option<String>, open: Open| {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_0p5()
            .rounded(px(12.))
            .bg(t::hover_strong())
            .text_sm()
            .text_color(t::text())
            .cursor_pointer()
            .hover(|s| s.bg(t::selected()).text_color(t::text_strong()))
            .child(lead)
            .child(tw::line(name, px(16.)))
            .says(name.to_string())
            .on_click(move |_, w, cx| open(server.clone(), group.clone(), w, cx))
    };
    for (i, s) in ic.servers.iter().take(ic.few_servers).enumerate() {
        let (sid, first) = server_target(s);
        chips = chips.child(chip(("in-common-intro-server", i).into(), badge(s.icon_emoji.as_deref(), &s.name, 16.).into_any_element(), &s.name, sid, first, open.clone()));
    }
    for (i, g) in ic.groups.iter().take(ic.few_groups).enumerate() {
        let lead = tw::icon("users", px(12.)).text_color(t::muted()).into_any_element();
        chips = chips.child(chip(("in-common-intro-group", i).into(), lead, &g.name, None, Some(g.group.clone()), open.clone()));
    }
    if let Some(label) = &ic.show_all {
        chips = chips.child(more(div().id("in-common-intro-all").debug_selector(|| "in-common-intro-all".into()).px_2().py_0p5().text_sm(), label, &all));
    }
    let warn = caution.is_some();
    let color = if warn { t::warning() } else { t::muted() };
    div()
        .pt_1()
        .flex()
        .flex_col()
        .gap_1p5()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .text_sm()
                .text_color(color)
                .child(tw::icon(if warn { "triangle-alert" } else { "users" }, px(14.)).text_color(color))
                .words(line),
        )
        .when(ic.count() > 0, |d| d.child(chips))
}

impl GuildApp {
    /// Open what an entry names, closing the card it was on. Public for
    /// the friend map, which it leaves.
    pub fn open_in_common(&mut self, server: Option<String>, group: Option<String>, cx: &mut Context<Self>) {
        self.user_card = None;
        match (server, group) {
            (server, Some(group)) => self.navigate(server, group, cx),
            (Some(server), None) => {
                if server != self.selected_server {
                    self.select_server(server, cx);
                }
                self.leave_map(cx);
            }
            (None, None) => {}
        }
        cx.notify();
    }

    /// An entry's click, for lists drawn in this view.
    fn in_common_opener(&self, cx: &mut Context<Self>) -> Open {
        let app = cx.entity().downgrade();
        Rc::new(move |server, group, _, cx| {
            let _ = app.update(cx, |a, cx| a.open_in_common(server.clone(), group.clone(), cx));
        })
    }

    /// The profile card's and member panel's section: a heading, the
    /// summary (a click folds the list away) and the list. Nothing for
    /// ourselves.
    pub fn render_in_common(&mut self, aci: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let who = Aci(aci.to_string());
        if who == self.client.me() {
            return None;
        }
        let ic = self.client.groups_in_common(&who);
        let open = ic.count() > 0 && !self.faces.in_common_closed.contains(aci);
        let key = aci.to_string();
        let head = summary("in-common-summary", &ic, open).on_click(cx.listener(move |this, _, _, cx| {
            if !this.faces.in_common_closed.remove(&key) {
                this.faces.in_common_closed.insert(key.clone());
            }
            cx.notify();
        }));
        let opener = self.in_common_opener(cx);
        let all = show_all(cx.entity().downgrade(), self.client.clone(), who);
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(guild_core::chat_pages::message::WORDS.in_common.text()))
                .child(head)
                .when(open, |d| d.child(list(&ic, opener, Some(all))))
                .into_any_element(),
        )
    }

    /// Under a 1:1 chat's name: where else the two of us are (not for
    /// Note to Self).
    pub(super) fn render_dm_in_common(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if ch.kind != "dm" {
            return None;
        }
        let peer = dm::dm_peer(&ch.group).filter(|p| p != &self.client.me())?;
        let ic = self.client.groups_in_common(&peer);
        let all = show_all(cx.entity().downgrade(), self.client.clone(), peer);
        Some(intro(&ic, ch.request, self.in_common_opener(cx), all).into_any_element())
    }

    #[allow(dead_code)]
    pub fn debug_close_user_card(&mut self, cx: &mut Context<Self>) {
        self.user_card = None;
        cx.notify();
    }

    /// The shots: Ada's 1:1 chat, opened as the user card's Message does.
    #[allow(dead_code)]
    pub fn debug_open_dm_with(&mut self, name: &str, cx: &mut Context<Self>) {
        let who = self.members.sections.iter().flat_map(|s| s.members.iter()).find(|m| m.name == name).map(|m| Aci(m.aci.clone()));
        if let Some(who) = who {
            self.open_dm(who, cx);
        }
    }

    /// For screenshots: everything in common with `who`, as Show All opens it.
    #[allow(dead_code)]
    pub fn debug_in_common_all(&mut self, who: &Aci, window: &mut Window, cx: &mut Context<Self>) {
        let open = show_all(cx.entity().downgrade(), self.client.clone(), who.clone());
        // It updates the app, which is being updated now.
        window.defer(cx, move |window, cx| open(window, cx));
    }

    /// The shots: open what someone's first entry of this kind names, as a
    /// click would ("server", "channel" or "group").
    #[allow(dead_code)]
    pub fn debug_open_in_common(&mut self, aci: &str, what: &str, cx: &mut Context<Self>) {
        let ic = self.client.groups_in_common(&Aci(aci.to_string()));
        let (server, group) = match what {
            "server" => ic.servers.first().map(server_target).unwrap_or((None, None)),
            "channel" => ic.servers.first().and_then(|s| s.channels.last().map(|c| (Some(s.id.clone()), Some(c.group.clone())))).unwrap_or((None, None)),
            _ => (None, ic.groups.first().map(|g| g.group.clone())),
        };
        self.open_in_common(server, group, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{kind_icon, server_target};
    use core::prelude::v1::test;
    use guild_core::engine::in_common::{CommonChannel, CommonServer};

    #[test]
    fn a_server_opens_its_first_shared_channel() {
        let mut s = CommonServer { id: "s".into(), name: "Night Owls".into(), ..Default::default() };
        assert_eq!(server_target(&s), (Some("s".into()), None));
        s.channels = vec![
            CommonChannel { id: "c1".into(), group: "g1".into(), name: "general".into(), kind: "text".into() },
            CommonChannel { id: "c2".into(), group: "g2".into(), name: "Lounge".into(), kind: "voice".into() },
        ];
        assert_eq!(server_target(&s), (Some("s".into()), Some("g1".into())));
        assert_eq!(kind_icon("voice"), "volume-2");
        assert_eq!(kind_icon("text"), "hash");
    }

    /// The avatar colour and initials drawn here (and elsewhere): core's
    /// pick of the theme's colours, the same as the phone's
    /// (docs/design/shared-logic.md).
    #[test]
    fn avatars_match_the_shared_vectors() {
        use super::super::{avatar_color, initials};
        let colors: serde_json::Value = serde_json::from_str(include_str!("../../../../crates/guild-core/tests/vectors/avatar_index.json")).unwrap();
        for c in colors["cases"].as_array().unwrap() {
            let want = crate::theme::AVATAR_COLORS[c["out"].as_u64().unwrap() as usize];
            assert_eq!(avatar_color(c["in"]["seed"].as_str().unwrap()), gpui_kit::rgb(want), "{c}");
        }
        let names: serde_json::Value = serde_json::from_str(include_str!("../../../../crates/guild-core/tests/vectors/initials.json")).unwrap();
        for c in names["cases"].as_array().unwrap() {
            assert_eq!(initials(c["in"]["name"].as_str().unwrap()), c["out"].as_str().unwrap(), "{c}");
        }
    }
}
