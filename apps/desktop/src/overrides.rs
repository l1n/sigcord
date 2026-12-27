//! A channel's Permissions page (Discord's): @everyone, roles and members
//! with overrides, each with an allow / inherit / deny switch per
//! permission. Only posting and reacting can be changed per channel; who
//! sees it is its visibility (group membership). Changes apply at once.

use crate::app::GuildApp;
use crate::popup::Closes as _;
use crate::says::{Says as _, Words as _};
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::views::OverrideView;
use guild_core::{Aci, ChannelId, OverrideTarget, Permissions, RoleId, ServerId};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tri {
    Deny,
    Inherit,
    Allow,
}

fn state(o: &OverrideView, perm: &str) -> Tri {
    if o.deny.iter().any(|p| p == perm) {
        Tri::Deny
    } else if o.allow.iter().any(|p| p == perm) {
        Tri::Allow
    } else {
        Tri::Inherit
    }
}

/// The override's lists with `perm` set to `to`.
fn with(o: &OverrideView, perm: &str, to: Tri) -> (Permissions, Permissions) {
    let mut allow: Vec<String> = o.allow.iter().filter(|p| *p != perm).cloned().collect();
    let mut deny: Vec<String> = o.deny.iter().filter(|p| *p != perm).cloned().collect();
    match to {
        Tri::Allow => allow.push(perm.into()),
        Tri::Deny => deny.push(perm.into()),
        Tri::Inherit => {}
    }
    (Permissions::from_names(&allow), Permissions::from_names(&deny))
}

fn target(o: &OverrideView) -> OverrideTarget {
    match o.kind.as_str() {
        "role" => OverrideTarget::Role(RoleId(o.id.clone())),
        "member" => OverrideTarget::Member(Aci(o.id.clone())),
        _ => OverrideTarget::Everyone,
    }
}

pub struct ChannelPerms {
    app: Entity<GuildApp>,
    sid: ServerId,
    cid: ChannelId,
    /// Entries added here that have nothing set yet (core drops empty ones).
    added: Vec<OverrideView>,
    picking: bool,
    _observe: Subscription,
}

impl ChannelPerms {
    pub fn new(app: Entity<GuildApp>, sid: ServerId, cid: ChannelId, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&app, |_, _, cx| cx.notify());
        ChannelPerms { app, sid, cid, added: vec![], picking: false, _observe: observe }
    }

    fn set(&mut self, o: &OverrideView, perm: &str, to: Tri, cx: &mut Context<Self>) {
        let (allow, deny) = with(o, perm, to);
        let (sid, cid, tgt) = (self.sid.clone(), self.cid.clone(), target(o));
        self.app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_channel_override(&sid, &cid, tgt, allow, deny).await }));
    }

    fn remove(&mut self, o: &OverrideView, cx: &mut Context<Self>) {
        self.added.retain(|a| !(a.kind == o.kind && a.id == o.id));
        let (sid, cid, tgt) = (self.sid.clone(), self.cid.clone(), target(o));
        self.app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_channel_override(&sid, &cid, tgt, Permissions::NONE, Permissions::NONE).await }));
        cx.notify();
    }
}

fn switch(id: (&'static str, usize), now: Tri, cx: &mut Context<ChannelPerms>, on: impl Fn(&mut ChannelPerms, Tri, &mut Context<ChannelPerms>) + Clone + 'static) -> Div {
    let seg = |k: usize, tri: Tri, icon: &'static str, color: Rgba| {
        let on_this = now == tri;
        let on = on.clone();
        div()
            .id((id.0, id.1 * 3 + k))
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(on_this, |d| d.bg(color))
            .when(!on_this, |d| d.hover(|s| s.bg(t::hover_strong())))
            .child(tw::icon(icon, px(14.)).text_color(if on_this { t::on_fill() } else { t::muted() }))
            .says_tab(match tri { Tri::Allow => "Allow", Tri::Deny => "Deny", Tri::Inherit => "As the role" }, on_this)
            .on_click(cx.listener(move |f, _, _, cx| {
                if !on_this {
                    on(f, tri, cx)
                }
            }))
    };
    div()
        .flex()
        .flex_none()
        .rounded(px(4.))
        .border_1()
        .border_color(t::border())
        .overflow_hidden()
        .child(seg(0, Tri::Deny, "x", t::danger()))
        .child(seg(1, Tri::Inherit, "slash", rgb(0x4e5058)))
        .child(seg(2, Tri::Allow, "check", t::green()))
}

impl Render for ChannelPerms {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (mut list, roles, members) = {
            let a = self.app.read(cx);
            let ml = a.members_list();
            let members: Vec<(String, String)> = ml.sections.iter().flat_map(|s| s.members.iter()).map(|m| (m.aci.clone(), m.name.clone())).collect();
            (a.client.channel_overrides(&self.sid, &self.cid), ml.roles.clone(), members)
        };
        // @everyone always shows, first; then what's set; then what was just added.
        if !list.iter().any(|o| o.kind == "everyone") {
            list.insert(0, OverrideView { kind: "everyone".into(), id: String::new(), name: "@everyone".into(), allow: vec![], deny: vec![] });
        }
        self.added.retain(|a| !list.iter().any(|o| o.kind == a.kind && o.id == a.id));
        list.extend(self.added.iter().cloned());

        let mut cards = div().debug_selector(|| "ovr-cards".into()).flex().flex_col().gap_2().pt_2();
        for (i, o) in list.iter().enumerate() {
            let color = (o.kind == "role").then(|| roles.iter().find(|r| r.id == o.id).map(|r| r.color)).flatten().filter(|c| *c != 0);
            let icon = match o.kind.as_str() {
                "member" => "user",
                "role" => "shield",
                _ => "users",
            };
            let name = if o.kind == "everyone" { "@everyone".to_string() } else { o.name.clone() };
            let o2 = o.clone();
            let mut card = div()
                .p_3()
                .rounded(px(6.))
                .bg(t::sidebar())
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(tw::icon(icon, px(16.)).text_color(color.map(rgb).unwrap_or(t::muted())))
                        .child(div().flex_1().min_w(px(0.)).font_weight(FontWeight::SEMIBOLD).text_color(color.map(rgb).unwrap_or(t::text_strong())).words_line(&name, px(16.)))
                        .when(o.kind != "everyone", |d| {
                            d.child(
                                div()
                                    .id(("ovr-remove", i))
                                    .px_1()
                                    .cursor_pointer()
                                    .tooltip(|_, cx| cx.new(|_| Tip("Remove override")).into())
                                    .child(tw::icon("trash", px(14.)).text_color(t::danger_text()))
                                    .says("Remove override")
                                    .on_click(cx.listener(move |f, _, _, cx| f.remove(&o2, cx))),
                            )
                        }),
                );
            // What an override can change, in core's words (the phone's too).
            for (pi, c) in guild_core::channel_editor::override_choices().into_iter().enumerate() {
                let (o3, perm) = (o.clone(), c.key.clone());
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().flex_1().min_w(px(0.)).flex().flex_col().child(div().text_sm().text_color(t::text_strong()).words(c.label)).child(div().text_xs().text_color(t::faint()).words(c.help)))
                        .child(switch(("ovr", i * 2 + pi), state(o, &c.key), cx, move |f, to, cx| f.set(&o3, &perm, to, cx))),
                );
            }
            cards = cards.child(card);
        }

        // Add role/member: a list of who isn't listed yet. It pushes the
        // cards down: over them it was drawn under the first, and the
        // dialog's end cut it off.
        let listed = |kind: &str, id: &str| list.iter().any(|o| o.kind == kind && o.id == id);
        let menu = self.picking.then(|| {
            let mut m = div()
                .id("ovr-menu")
                .closes_on_esc(cx.listener(|f, _, _, cx| {
                    f.picking = false;
                    cx.notify()
                }))
                .debug_selector(|| "ovr-menu".into())
                .mt_1()
                .w(px(260.))
                .max_h(px(260.))
                .overflow_y_scroll()
                .p_1()
                .rounded(px(6.))
                .bg(t::menu())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .flex()
                .flex_col();
            m = m.child(div().px_2().pt_1().pb_0p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("ROLES"));
            for (i, r) in roles.iter().filter(|r| !listed("role", &r.id)).enumerate() {
                let o = OverrideView { kind: "role".into(), id: r.id.clone(), name: r.name.clone(), allow: vec![], deny: vec![] };
                m = m.child(pick_row(("ovr-pick-role", i), &r.name, Some(r.color).filter(|c| *c != 0)).on_click(cx.listener(move |f, _, _, cx| {
                    f.added.push(o.clone());
                    f.picking = false;
                    cx.notify()
                })));
            }
            m = m.child(div().px_2().pt_2().pb_0p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("MEMBERS"));
            for (i, (aci, name)) in members.iter().filter(|(a, _)| !listed("member", a)).enumerate() {
                let o = OverrideView { kind: "member".into(), id: aci.clone(), name: name.clone(), allow: vec![], deny: vec![] };
                m = m.child(pick_row(("ovr-pick-member", i), name, None).on_click(cx.listener(move |f, _, _, cx| {
                    f.added.push(o.clone());
                    f.picking = false;
                    cx.notify()
                })));
            }
            m
        });
        div()
            .flex()
            .flex_col()
            .child(div().text_xs().text_color(t::faint()).child(
                "Change what @everyone, a role or one member may do here. ✗ denies, / follows their server roles, ✓ allows. A member's own entry wins over their roles', and roles' over @everyone. Who can see the channel is set in Overview.",
            ))
            // A press outside closes the list. Its button counts as inside:
            // closed by the press, the click would open it again.
            .child(
                div().pt_2().child(
                    div()
                        .w(px(260.))
                        .when(self.picking, |d| {
                            d.on_mouse_down_out(cx.listener(|f, _, _, cx| {
                                f.picking = false;
                                cx.notify()
                            }))
                        })
                        .child(
                            div()
                                .id("ovr-add")
                                .debug_selector(|| "ovr-add".into())
                                .flex()
                                .items_center()
                                .gap_1()
                                .w(px(200.))
                                .px_2()
                                .py_1()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(t::border())
                                .cursor_pointer()
                                .text_sm()
                                .text_color(t::text())
                                .hover(|s| s.bg(t::hover_strong()))
                                .child(tw::icon("plus", px(14.)).text_color(t::muted()))
                                .child("Add role or member")
                                .says("Add role or member")
                                .on_click(cx.listener(|f, _, _, cx| {
                                    f.picking = !f.picking;
                                    cx.notify()
                                })),
                        )
                        .children(menu),
                ),
            )
            .child(cards)
    }
}

fn pick_row(id: (&'static str, usize), name: &str, color: Option<u32>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.))
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(4.))
        .cursor_pointer()
        .text_sm()
        .text_color(color.map(rgb).unwrap_or(t::text()))
        .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
        .child(tw::line(name, px(16.)))
        .says(name.to_string())
}

struct Tip(&'static str);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px_2().py_1().rounded(px(4.)).bg(t::menu()).text_color(t::text_strong()).text_xs().child(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{state, with, Tri};
    use guild_core::views::OverrideView;
    use guild_core::Permissions;

    #[test]
    fn three_way() {
        let o = OverrideView { kind: "role".into(), id: "r".into(), name: "R".into(), allow: vec!["add_reactions".into()], deny: vec!["send_messages".into()] };
        assert_eq!(state(&o, "send_messages"), Tri::Deny);
        assert_eq!(state(&o, "add_reactions"), Tri::Allow);
        let (allow, deny) = with(&o, "send_messages", Tri::Inherit);
        assert_eq!((allow, deny), (Permissions::ADD_REACTIONS, Permissions::NONE));
        let (allow, deny) = with(&o, "add_reactions", Tri::Deny);
        assert_eq!((allow, deny), (Permissions::NONE, Permissions::SEND_MESSAGES.union(Permissions::ADD_REACTIONS)));
    }
}
