//! Groups in common (see DESIGN.md, Groups in common): what we share with
//! someone, as Discord's Mutual Servers and Signal's "groups in common".
//! On the profile card and the member panel, the friend map's card (the
//! summary first, the list on a click), and at the top of a 1:1 chat
//! (Signal's "Member of …"). Each entry opens its server, channel or group.

use super::*;
use guild_core::engine::in_common::InCommon;
use std::rc::Rc;

/// What a click on an entry opens: (server, its chat). A plain group has
/// no server; a server whose channels we don't share opens on its own.
pub type Open = Rc<dyn Fn(Option<String>, Option<String>, &mut Window, &mut App)>;

fn kind_icon(kind: &str) -> &'static str {
    match kind {
        "announcement" => "megaphone",
        "forum" => "message-square-text",
        "media" => "image",
        "voice" => "volume-2",
        "stage" => "radio-tower",
        _ => "hash",
    }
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
        .child(div().flex_1().min_w(px(0.)).child(SharedString::from(ic.summary.clone())))
        .when(any, |d| d.child(tw::icon(if open { "chevron-down" } else { "chevron-right" }, px(14.)).text_color(t::muted())))
}

/// Each server (with the channels we share under it, as chips) and each
/// plain group, every one a link.
pub fn list(ic: &InCommon, open: Open) -> Div {
    let mut col = div().flex().flex_col().gap_1();
    for (i, s) in ic.servers.iter().enumerate() {
        let (sid, first) = server_target(s);
        let o = open.clone();
        let head = div()
            .id(("in-common-server", i))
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
            .children(s.nickname.as_deref().map(|n| div().min_w(px(0.)).text_xs().text_color(t::muted()).child(tw::line(&format!("as {n}"), px(14.)))))
            .on_click(move |_, w, cx| o(sid.clone(), first.clone(), w, cx));
        let mut chips = div().flex().flex_wrap().gap_1().pl(px(32.));
        for (j, c) in s.channels.iter().enumerate() {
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
                    .on_click(move |_, w, cx| o(Some(sid.clone()), Some(group.clone()), w, cx)),
            );
        }
        col = col.child(head).when(!s.channels.is_empty(), |d| d.child(chips));
    }
    for (i, g) in ic.groups.iter().enumerate() {
        let (group, o) = (g.group.clone(), open.clone());
        col = col.child(
            div()
                .id(("in-common-group", i))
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
                .on_click(move |_, w, cx| o(None, Some(group.clone()), w, cx)),
        );
    }
    col
}

/// Signal's line at the top of a 1:1 chat ("Member of Night Owls and Book
/// Club", or none in common), with each place as a chip to open it.
fn intro(ic: &InCommon, request: bool, open: Open) -> Div {
    let line = match &ic.member_of {
        Some(m) => m.clone(),
        // Signal warns about a stranger's request the same way.
        None if request => format!("{}. Review requests carefully.", ic.summary),
        None => ic.summary.clone(),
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
            .on_click(move |_, w, cx| open(server.clone(), group.clone(), w, cx))
    };
    for (i, s) in ic.servers.iter().enumerate() {
        let (sid, first) = server_target(s);
        chips = chips.child(chip(("in-common-intro-server", i).into(), badge(s.icon_emoji.as_deref(), &s.name, 16.).into_any_element(), &s.name, sid, first, open.clone()));
    }
    for (i, g) in ic.groups.iter().enumerate() {
        let lead = tw::icon("users", px(12.)).text_color(t::muted()).into_any_element();
        chips = chips.child(chip(("in-common-intro-group", i).into(), lead, &g.name, None, Some(g.group.clone()), open.clone()));
    }
    let warn = request && ic.count() == 0;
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
                .child(SharedString::from(line)),
        )
        .when(ic.count() > 0, |d| d.child(chips))
}

impl GuildApp {
    /// Open what an entry names, closing the card it was on. Public for
    /// the friend map, a dialog over the app.
    pub fn open_in_common(&mut self, server: Option<String>, group: Option<String>, cx: &mut Context<Self>) {
        self.user_card = None;
        match (server, group) {
            (server, Some(group)) => self.navigate(server, group, cx),
            (Some(server), None) => {
                if server != self.selected_server {
                    self.select_server(server, cx);
                }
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
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child("IN COMMON"))
                .child(head)
                .when(open, |d| d.child(list(&ic, opener)))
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
        Some(intro(&ic, ch.request, self.in_common_opener(cx)).into_any_element())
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
