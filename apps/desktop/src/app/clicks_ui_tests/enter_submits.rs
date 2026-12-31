//! Enter in a dialog with one one-line box presses its main button, as in
//! Discord (`forms::Submit`): not a red one, not one that's disabled, not
//! in a form of several boxes, and not the Enter that ends an input
//! method's composition.

use super::*;
use gpui_kit::component::input::AnyInputState;
use gpui_kit::component::WindowExt as _;
use guild_core::modal::ModalField;
use guild_core::views::{ModalView, WebhookHostView};

fn create_thread(a: &mut GuildApp, w: &mut Window, cx: &mut Context<GuildApp>) {
    let root = a.debug_ref_containing("").expect("a message");
    a.prompt_create_thread(root, "", w, cx)
}

fn create_category(a: &mut GuildApp, w: &mut Window, cx: &mut Context<GuildApp>) {
    crate::forms::open_create_category(cx.entity(), a, w, cx)
}

impl Sweep {
    /// Open a dialog and let it come in, its box focused.
    fn ask(&self, open: impl FnOnce(&mut GuildApp, &mut Window, &mut Context<GuildApp>)) {
        self.update(open);
        self.settle();
        assert!(self.asking(), "it opened");
        self.focused_box();
    }

    /// The box with the focus: a dialog's own.
    fn focused_box(&self) -> Entity<InputState> {
        let found = self.vcx().update(|w, cx| w.focused_input(cx));
        let Some(AnyInputState::Input(e)) = found else { panic!("the dialog's box has the focus") };
        assert_ne!(e.entity_id(), self.cx.read(|cx| self.app().read(cx).composer.entity_id()), "not the composer");
        e
    }

    fn type_text(&self, text: &str) {
        self.vcx().simulate_input(text);
        self.draw();
    }

    fn enter(&self) {
        self.key("enter");
        self.settle();
    }

    fn has_category(&self, name: &str) -> bool {
        self.cx.read(|cx| self.app().read(cx).tree.categories.iter().any(|c| c.name == name))
    }
}

#[gpui_kit::test]
fn enter_submits_a_name(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.ask(create_category);
    s.type_text("Stargazing");
    s.enter();
    assert!(!s.asking(), "Create Category closed");
    s.until("the category", |a| a.tree.categories.iter().any(|c| c.name == "Stargazing"));

    let menu = s.cx.read(|cx| {
        let c = s.app().read(cx).tree.categories.iter().find(|c| c.name == "Stargazing").cloned().unwrap();
        categories::CatMenu { id: c.id.unwrap(), name: c.name, channels: 0, at: Default::default(), page: None }
    });
    s.ask(|a, w, cx| a.open_rename_category(&menu, w, cx));
    s.key("end");
    s.type_text(" club");
    s.enter();
    assert!(!s.asking(), "Edit Category closed");
    s.until("its new name", |a| a.tree.categories.iter().any(|c| c.name == "Stargazing club"));

    let me = s.demo.you.me();
    s.ask(|a, w, cx| crate::forms::open_nickname(cx.entity(), a, me.clone(), w, cx));
    s.key("secondary-a");
    s.type_text("Night Heron");
    s.enter();
    assert!(!s.asking(), "the nickname's dialog closed");
    let me = me.0;
    s.until("the nickname", |a| a.members.sections.iter().flat_map(|s| s.members.iter()).any(|m| m.aci == me && m.name == "Night Heron"));

    s.ask(create_thread);
    s.key("secondary-a");
    s.type_text("Roof tonight");
    s.enter();
    assert!(!s.asking(), "Create Thread closed");
    s.until("the thread, open", |a| a.thread.as_ref().and_then(|t| t.view.as_ref()).is_some_and(|v| v.name == "Roof tonight"));
}

/// Where the button does nothing, or is disabled, Enter does nothing too,
/// and what was typed stays.
#[gpui_kit::test]
fn enter_waits_for_the_button(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.ask(create_thread);
    s.key("secondary-a");
    s.type_text("  ");
    s.enter();
    assert!(s.asking(), "a thread needs a name");
    s.vcx().update(|w, cx| w.close_dialog(cx));
    s.settle();

    // New Webhook: its button is disabled until there's a name.
    let (app, sid) = (s.app(), s.demo.server.clone());
    let channels = s.cx.read(|cx| {
        let c = app.read(cx).current_channel().unwrap();
        vec![(guild_core::ChannelId(c.id.clone()), c.name.clone())]
    });
    let hosts = vec![WebhookHostView { aci: s.demo.you.me().0, name: "You".into(), base_url: "https://hooks.example".into() }];
    let form = s.vcx().update(|w, cx| crate::webhooks::open_new(app, sid, channels, hosts, w, cx));
    s.settle();
    s.enter();
    let untouched = |s: &Sweep| s.cx.read(|cx| form.read(cx).untouched());
    assert!(untouched(&s), "no name yet");
    s.type_text("Build Bot");
    s.enter();
    assert!(!untouched(&s), "Enter pressed Create Webhook");
}

/// A bot's form with one short box submits by Enter; with two it doesn't.
#[gpui_kit::test]
fn enter_submits_a_bots_form_of_one_box(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let field = |id: &str, long: bool| ModalField { id: id.into(), label: id.into(), long, ..Default::default() };
    // Core knows no such form, so a Submit pressed says so under the boxes.
    for (fields, submits) in [(vec![field("a", false)], true), (vec![field("a", false), field("b", false)], false), (vec![field("a", false), field("b", true)], false)] {
        let form = s.update(|a, w, cx| a.open_form(ModalView { id: "gone".into(), title: "Feedback".into(), fields, ..Default::default() }, w, cx));
        s.settle();
        // Its first box.
        s.vcx().update(|w, cx| form.read(cx).first_line().expect("a short box").update(cx, |i, cx| i.focus(w, cx)));
        s.draw();
        s.type_text("fine");
        s.enter();
        if submits {
            let start = Instant::now();
            while s.cx.read(|cx| form.read(cx).error_text()).is_none() && s.asking() {
                assert!(start.elapsed() < crate::test_wait::WAIT, "Enter pressed nothing");
                s.settle();
                std::thread::sleep(Duration::from_millis(10));
            }
        } else {
            assert!(s.asking() && s.cx.read(|cx| form.read(cx).error_text()).is_none(), "several boxes: Enter leaves it alone");
        }
        s.vcx().update(|w, cx| w.close_dialog(cx));
        s.settle();
    }
}

/// Verify's box for the check's answer.
#[gpui_kit::test]
fn enter_submits_the_checks_answer(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let me = s.demo.you.me();
    s.demo.network.demand_challenge(&me);
    s.update(|a, w, cx| a.debug_send_text("is the roof open tonight?", w, cx));
    s.until("held up by the check", |a| a.client.challenge().is_some());
    let answer = guild_core::challenge::DEMO_ANSWER;
    s.update(|a, w, cx| a.debug_open_verify_as_signal(w, cx));
    s.settle();
    // Tab from its first button to its box.
    for _ in 0..6 {
        if s.vcx().update(|w, cx| w.has_focused_input(cx)) {
            break;
        }
        s.key("tab");
    }
    s.focused_box();
    s.type_text(answer);
    s.enter();
    let network = s.demo.network.clone();
    s.until("the answer taken", |_| !network.challenged(&me));
}

/// Deleting and removing want their button pressed.
#[gpui_kit::test]
fn enter_never_presses_a_red_button(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let typed = s.update(|a, w, cx| a.confirm_delete_server(w, cx)).expect("our server");
    s.settle();
    let name = s.cx.read(|cx| s.app().read(cx).server_name());
    s.vcx().update(|w, cx| typed.input.update(cx, |i, cx| i.focus(w, cx)));
    s.draw();
    s.type_text(&name);
    s.enter();
    assert!(s.asking(), "Delete Server waits for its button");
    s.vcx().update(|w, cx| w.close_dialog(cx));
    s.settle();

    let ada = s.demo.bots[0].me();
    let kick = s.demo.you.member_actions(&s.demo.server, &ada).kick_confirm.expect("we may kick her");
    let pressed = Rc::new(Cell::new(false));
    let (p, w) = (pressed.clone(), s.window.unwrap());
    let reason = s.cx.update_window(w, |_, w, cx| crate::forms::confirm_with_reason(w, cx, kick, move |_, _, _| p.set(true))).unwrap().expect("its Reason");
    s.settle();
    s.vcx().update(|w, cx| reason.update(cx, |i, cx| i.focus(w, cx)));
    s.draw();
    s.type_text("spam");
    s.enter();
    assert!(s.asking() && !pressed.get(), "Kick waits for its button");
}

/// Japanese: the Enter that takes the composed text is the input
/// method's; the next one submits.
#[gpui_kit::test]
fn enter_that_ends_a_composition_submits_nothing(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.ask(create_category);
    let field = s.focused_box();
    s.vcx().update(|w, cx| field.update(cx, |f, cx| f.replace_and_mark_text_in_range(None, "ほしぞら", None, w, cx)));
    s.draw();
    // The key press alone, as a platform may pass it on mid-composition
    // (`key` would type it into the box after).
    s.vcx().simulate_event(KeyDownEvent { keystroke: Keystroke::parse("enter").unwrap(), is_held: false, prefer_character_input: false });
    s.settle();
    assert!(s.asking(), "still composing");
    s.vcx().update(|w, cx| field.update(cx, |f, cx| f.replace_text_in_range(None, "星空", w, cx)));
    s.draw();
    assert!(!s.has_category("星空"));
    s.enter();
    assert!(!s.asking());
    s.until("the category", |a| a.tree.categories.iter().any(|c| c.name == "星空"));
}

/// A settings row of a box and its button: Enter presses the button, as on
/// the phone, and nothing while it's disabled.
#[gpui_kit::test]
fn enter_presses_a_rows_button(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    // The box's text as typed, then Enter in it.
    let enter_in = |s: &Sweep, field: &Entity<InputState>, text: &str| {
        s.vcx().update(|w, cx| {
            field.update(cx, |f, cx| {
                f.set_value(text.to_string(), w, cx);
                f.focus(w, cx);
            })
        });
        s.draw();
        s.enter();
    };

    // Privacy & Safety's GIPHY key.
    let client = s.demo.you.clone();
    client.set_gif_search_key(None).unwrap();
    let form = s.update(|_, w, cx| safety::open_user_settings(cx.entity(), w, cx));
    s.settle();
    let key = s.cx.read(|cx| form.read(cx).gif.read(cx).key.clone());
    enter_in(&s, &key, "  ");
    assert!(!client.gif_search_on(), "no key typed: Save is disabled");
    enter_in(&s, &key, "0123456789abcdefABCDEF0123456789");
    assert!(client.gif_search_on(), "Enter saved it");
    s.vcx().update(|w, cx| w.close_dialog(cx));
    s.settle();

    // Server Settings' sticker pack link, and its vanity name.
    let grace = s.demo.bots[1].clone();
    let pack = s.runtime.block_on(async {
        let stickers = vec![(guild_core::png::draw_emoji(64, 0x263238, guild_core::png::Face::Rocket), "🚀".into())];
        grace.backend().upload_sticker_pack(guild_core::StickerUpload { title: "Rockets".into(), author: String::new(), stickers, cover: None }).await.unwrap()
    });
    let open = |s: &Sweep, tab| {
        let form = s.update(|a, w, cx| crate::settings::open_settings(cx.entity(), a, Some(tab), w, cx)).expect("we may");
        s.settle();
        form
    };
    let form = open(&s, crate::settings::Tab::Emoji);
    let (link, title) = s.cx.read(|cx| form.read(cx).pack_boxes());
    s.vcx().update(|w, cx| title.update(cx, |f, cx| f.set_value("Rockets", w, cx)));
    enter_in(&s, &link, &pack.signal_art_url());
    let added = |s: &Sweep| s.demo.you.manifest(&s.demo.server).is_some_and(|m| m.sticker_packs.iter().any(|p| p.pack == pack && p.title == "Rockets"));
    s.until("the pack, for everyone here", |_| added(&s));
    s.vcx().update(|w, cx| w.close_dialog(cx));
    s.settle();

    let form = open(&s, crate::settings::Tab::Invites);
    let page = s.cx.read(|cx| form.read(cx).invites_page()).expect("drawn");
    let vanity = s.cx.read(|cx| page.read(cx).vanity_box());
    enter_in(&s, &vanity, "@");
    assert!(!s.cx.read(|cx| page.read(cx).answered()), "no name: Save is disabled");
    enter_in(&s, &vanity, "@roofowls.07");
    // Saved, or why not: either way Enter asked.
    s.until("core's answer", |_| s.cx.read(|cx| page.read(cx).answered()));
}

/// The server's and an event's descriptions take several lines, as on the
/// phone: Enter starts one, and they're saved as typed.
#[gpui_kit::test]
fn descriptions_take_several_lines(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::ServerSettings);
    let box_at = |s: &Sweep, selector: &'static str| s.vcx().debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    let click = |s: &Sweep, at: Point<Pixels>| {
        s.vcx().simulate_event(press(at));
        s.vcx().simulate_event(release(at));
        s.draw();
    };
    let two_rows = box_at(&s, "server-description");
    assert!(two_rows.size.height > px(44.), "{two_rows:?}");
    click(&s, two_rows.center());
    s.key("secondary-a");
    for line in ["For night owls.", "We meet on the roof.", "Bring a telescope."] {
        s.type_text(line);
        s.key("enter");
    }
    s.type_text("Quiet after two.");
    assert!(s.asking(), "Enter starts a line, no more");
    assert!(box_at(&s, "server-description").size.height > two_rows.size.height, "it grows");
    let save = box_at(&s, "save-server");
    click(&s, save.center());
    let want = "For night owls.\nWe meet on the roof.\nBring a telescope.\nQuiet after two.";
    s.until("saved", |a| a.client.manifest(&s.demo.server).is_some_and(|m| m.description == want));

    s.open(Scene::General);
    s.update(|a, w, cx| a.open_event_form(None, w, cx));
    s.settle();
    let about = box_at(&s, "event-description");
    assert!(about.size.height > px(44.), "{about:?}");
    click(&s, about.center());
    s.type_text("Doors at eight.");
    s.key("enter");
    s.type_text("Film at nine.");
    assert!(s.asking() && box_at(&s, "event-description").size.height >= about.size.height);
}
