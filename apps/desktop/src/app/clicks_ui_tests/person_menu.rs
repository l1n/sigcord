//! A right-click on someone in a message (app/moderation.rs): their name
//! or picture opens their menu, the message's text its own, and Invite to
//! Server invites where core says. It opened from the member list only.

use super::*;

impl Sweep {
    fn right_click(&self, selector: String) {
        self.draw();
        let mut cx = self.vcx();
        let b = cx.debug_bounds(Box::leak(selector.clone().into_boxed_str())).unwrap_or_else(|| panic!("no {selector} on screen"));
        // The left end: a name's box can be wider than its text.
        let at = point(b.left() + px(4.), b.center().y);
        cx.simulate_event(hover(at));
        self.draw();
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        self.draw();
    }

    pub(super) fn shows(&self, selector: &'static str) -> bool {
        self.vcx().debug_bounds(selector).is_some()
    }

    /// Not by `until`, whose question is asked with the app borrowed.
    fn until_shows(&self, selector: &'static str) {
        let start = Instant::now();
        while !self.shows(selector) {
            assert!(start.elapsed() < Duration::from_secs(20), "no {selector} on screen");
            std::thread::sleep(Duration::from_millis(10));
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.draw();
        }
    }

    fn close_menus(&self) {
        self.update(|a, _, cx| a.debug_close_menus(cx));
        self.draw();
    }

    /// The newest message on screen that shows its author, not ours, or
    /// (`hook`) a webhook's.
    fn someones(&self, hook: bool) -> Option<MessageView> {
        self.draw();
        let (app, me) = (self.app(), self.demo.you.me().0);
        let all = self.cx.read(|cx| app.read(cx).messages.to_vec());
        all.into_iter().rev().find(|m| m.webhook.is_some() == hook && m.author != me && self.shows(Box::leak(format!("author-{}", m.sent_at).into_boxed_str())))
    }
}

const INVITE: &str = "menu-item-Invite to Server";

#[gpui_kit::test]
fn the_name_opens_the_person_and_the_text_the_message(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.runtime.block_on(s.demo.you.create_server("Moths", None)).unwrap();
    s.open(Scene::General);
    let m = s.someones(false).expect("someone else's message, with its name");
    for part in ["author", "author-face"] {
        s.right_click(format!("{part}-{}", m.sent_at));
        let who = s.update(|a, _, _| (a.member_menu.as_ref().map(|x| x.aci.clone()), a.copy_menu.is_none()));
        assert_eq!(who, (Some(m.author.clone()), true), "{part}");
        assert!(s.shows(INVITE) && s.shows("menu-item-Introduce to…") && s.shows("menu-item-Report"), "{part}");
        s.close_menus();
    }
    // The rest of the message keeps its menu: right of the name.
    let b = s.vcx().debug_bounds(Box::leak(format!("message-{}", m.sent_at).into_boxed_str())).unwrap();
    let at = point(b.right() - px(60.), b.bottom() - px(6.));
    s.vcx().simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    s.draw();
    assert_eq!(s.update(|a, _, _| (a.member_menu.is_none(), a.copy_menu.is_some())), (true, true));
}

/// In a plain group and a 1:1 chat: their menu too, with nothing of a
/// server's. A webhook's name opens the message's menu.
#[gpui_kit::test]
fn outside_a_server_and_a_webhooks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.runtime.block_on(s.demo.you.create_server("Moths", None)).unwrap();
    s.open(Scene::PlainGroup);
    s.until("Family's messages", |a| !a.messages.is_empty());
    let m = s.someones(false).expect("Linus's message");
    s.right_click(format!("author-{}", m.sent_at));
    assert!(s.shows(INVITE) && s.shows("menu-item-Block"));
    let who = Aci(m.author.clone());
    let name = s.demo.you.display_name(&who);
    let kick: &'static str = Box::leak(format!("menu-item-Kick {name}").into_boxed_str());
    assert!(!s.shows(kick) && !s.shows("menu-item-Report") && !s.shows("menu-item-1 Hour"));

    // As a post of a webhook's: its host isn't who the name is.
    s.close_menus();
    s.update(|a, _, cx| {
        let i = a.messages.iter().position(|x| x.sent_at == m.sent_at).unwrap();
        a.messages[i].webhook = Some("Weather".into());
        cx.notify();
    });
    s.right_click(format!("author-{}", m.sent_at));
    assert!(s.update(|a, _, _| a.member_menu.is_none()), "no person's menu");
}

/// Invite to Server opens core's servers; one click invites them there,
/// as the server's Invite dialog does, and they're then not offered it.
#[gpui_kit::test]
fn invite_to_server_invites(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    let moths = s.runtime.block_on(s.demo.you.create_server("Moths", None)).unwrap();
    s.open(Scene::General);
    let m = s.someones(false).expect("someone else's message");
    let who = Aci(m.author.clone());
    s.right_click(format!("author-{}", m.sent_at));
    s.click_on(INVITE);
    assert!(s.shows("invite-to-Moths") && !s.shows("invite-to-Night Owls"), "not the server they're in");
    let there = |s: &Sweep| s.demo.you.manifest(&moths).unwrap().members.contains_key(&who);
    assert!(!there(&s), "nothing before the click");
    s.click_on("invite-to-Moths");
    s.until("they're invited", |a| a.client.manifest(&moths).unwrap().members.contains_key(&who));
    // It says so, as good news.
    let said = format!("Invited {} to Moths.", s.demo.you.display_name(&who));
    s.until("it says so", |a| a.notice.as_ref().is_some_and(|(t, at)| *t == said && a.notice_good == Some(*at)));
    assert!(s.demo.you.member_actions(&s.demo.server, &who).invite_to.is_empty());
}

/// The server's Invite dialog says the same of an invite, in the dialog.
#[gpui_kit::test]
fn the_invite_dialog_answers_too(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    let moths = s.runtime.block_on(s.demo.you.create_server("Moths", None)).unwrap();
    s.open(Scene::General);
    s.update(|a, w, cx| {
        a.select_server(moths.0.clone(), cx);
        crate::forms::open_invite(cx.entity(), a, w, cx);
    });
    let contacts = s.runtime.block_on(s.demo.you.contacts());
    let m = s.demo.you.manifest(&moths).unwrap();
    let ada = guild_core::admin_view::invite_candidates(&m, &s.demo.you.me(), &contacts, "").remove(0);
    let button: &'static str = Box::leak(format!("invite-{}", ada.label).into_boxed_str());
    s.until_shows(button);
    assert!(!s.shows("invite-said"));
    s.click_on(button);
    s.until_shows("invite-said");
    assert!(s.demo.you.manifest(&moths).unwrap().members.contains_key(&Aci(ada.aci)));
}
