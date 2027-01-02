//! Message requests and blocking, Signal's rules in Discord's clothes: the
//! request bar in place of the composer, the "You blocked" bar, Block and
//! Unblock (blocking asks first), Delete Chat, and the Blocked list.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _};
use guild_core::{lang, settings_words as words, tr, RequestAnswer};

impl GuildApp {
    pub(super) fn is_blocked(&self, who: &Aci) -> bool {
        self.client.blocked().contains(who)
    }

    /// Answer a message request; Block, Delete and Block & Delete ask
    /// first, with core's question (`asks::request_confirm`, as the
    /// phone's request bar).
    pub(super) fn answer_request(&mut self, group: String, name: String, answer: RequestAnswer, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(g) = group_id(&group) else { return };
        let Some(ask) = guild_core::asks::request_confirm(answer, &name) else {
            self.run(cx, move |c| async move { c.answer_request(&g, answer).await });
            return;
        };
        let app = cx.entity();
        forms::confirm_asked(window, cx, ask, None, move |_, cx| {
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.answer_request(&g, answer).await }));
        });
    }

    /// Block someone (after core's question, `asks::block_confirm`, which
    /// the phone asks too), or unblock them, which asks on neither.
    pub fn set_blocked_ui(&mut self, who: Aci, block: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !block {
            self.run(cx, move |c| async move { c.set_blocked(&who, false).await });
            return;
        }
        let name = self.client.display_name(&who);
        let app = cx.entity();
        forms::confirm_asked(window, cx, guild_core::asks::block_confirm(&name), None, move |_, cx| {
            let who = who.clone();
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_blocked(&who, true).await }));
        });
    }

    /// Delete a 1:1 chat from this computer (after core's question,
    /// `Client::delete_chat_ask`, as the phone's menu).
    pub(super) fn confirm_delete_chat(&mut self, group: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(g) = group_id(&group) else { return };
        let app = cx.entity();
        forms::confirm_asked(window, cx, self.client.delete_chat_ask(&g, &name), None, move |_, cx| {
            app.update(cx, |a, cx| {
                a.client.delete_chat(&g);
                cx.notify();
            })
        });
    }

    /// The open chat's Delete Chat question (the shots).
    #[allow(dead_code)]
    pub fn debug_delete_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ch) = self.current_channel().cloned() {
            self.confirm_delete_chat(ch.group, ch.name, window, cx);
        }
    }

    /// What goes where the composer would be in a request or a chat with
    /// someone blocked.
    pub(super) fn render_chat_gate(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if ch.kind != "dm" || !(ch.blocked || ch.request) {
            return None;
        }
        let peer = dm::dm_peer(&ch.group)?;
        let name = ch.name.clone();
        // Core's words, the phone's too.
        let gate = if ch.blocked { guild_core::dm_words::blocked_gate(&name) } else { guild_core::dm_words::request_gate(&name) };
        let label = |id: &str| gate.buttons.iter().find(|b| b.id == id).map_or("", |b| b.label);
        let shell = || div().rounded(px(8.)).bg(t::sidebar()).border_1().border_color(t::border()).px_4().py_3().flex().items_center().gap_3();
        if ch.blocked {
            return Some(
                shell()
                    .child(div().size(px(36.)).flex_none().rounded_full().bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("ban", px(18.)).text_color(t::danger())))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words_line(&gate.title, px(16.)))
                            .child(div().text_sm().text_color(t::muted()).words(gate.body.clone())),
                    )
                    .child(Button::new("unblock").primary().label(label("unblock")).on_click(cx.listener(move |this, _, w, cx| this.set_blocked_ui(peer.clone(), false, w, cx))))
                    .into_any_element(),
            );
        }
        // `key`: the gate's button for answer `a`.
        let answer = |id: &'static str, key: &str, a: RequestAnswer| {
            let (g, n) = (ch.group.clone(), name.clone());
            let b = Button::new(id).label(label(key));
            let b = match a {
                RequestAnswer::Accept => b.primary(),
                RequestAnswer::BlockAndDelete => b.danger(),
                _ => b.ghost(),
            };
            b.on_click(cx.listener(move |this, _, w, cx| this.answer_request(g.clone(), n.clone(), a, w, cx)))
        };
        Some(
            div()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .px_4()
                .py_3()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(dm::chat_avatar(&ch.group, &name, ch.note_to_self, 36.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words_line(&gate.title, px(16.)))
                                .child(div().text_sm().text_color(t::muted()).words(gate.body.clone())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .when(ch.can_report_spam, |d| {
                            let g = ch.group.clone();
                            d.child(Button::new("req-spam").ghost().label(label("report_spam")).on_click(cx.listener(move |this, _, w, cx| this.report_spam_ui(g.clone(), w, cx))))
                        })
                        .child(answer("req-block-delete", "block_and_delete", RequestAnswer::BlockAndDelete))
                        .child(answer("req-block", "block", RequestAnswer::Block))
                        .child(answer("req-delete", "delete", RequestAnswer::Delete))
                        .child(answer("req-accept", "accept", RequestAnswer::Accept)),
                )
                .into_any_element(),
        )
    }

    /// A small square header or card button.
    pub(super) fn icon_btn(id: impl Into<ElementId>, icon: &'static str, tip: impl Into<SharedString>, danger: bool) -> Stateful<Div> {
        let tip = tip.into();
        div()
            .id(id)
            .size(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(move |s| if danger { s.bg(t::danger()) } else { s.bg(t::hover_strong()) })
            .says_tip(tip)
            .child(tw::icon(icon, px(20.)).text_color(t::muted()))
    }

    /// The 1:1 chat header's safety number and Block / Unblock buttons,
    /// where core's `has_safety_number` and `can_block` say (never Note to
    /// Self).
    pub(super) fn render_block_button(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        let peer = dm::dm_peer(&ch.group).filter(|_| ch.has_safety_number || ch.can_block)?;
        let blocked = ch.blocked;
        let tip = block_tip(&ch.name, blocked);
        let p2 = peer.clone();
        Some(
            div()
                .flex()
                .gap_2()
                .when(ch.has_safety_number, |d| {
                    d.child(Self::icon_btn("safety-btn", "shield-check", guild_core::dm_words::VIEW_SAFETY_NUMBER.text(), false).on_click(cx.listener(move |this, _, w, cx| this.open_safety_number(p2.clone(), w, cx))))
                })
                .when(ch.can_block, |d| {
                    d.child(
                        Self::icon_btn("block-btn", if blocked { "user-check" } else { "ban" }, tip, false)
                            .on_click(cx.listener(move |this, _, w, cx| this.set_blocked_ui(peer.clone(), !blocked, w, cx))),
                    )
                })
                .into_any_element(),
        )
    }

    /// A chat's own items in its context menu: Block and Delete Chat,
    /// where core's `can_block` and `can_delete_chat` say.
    pub(super) fn dm_menu_items(&mut self, ch: &ChannelView, name: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !(ch.can_block || ch.can_delete_chat) {
            return vec![];
        }
        let (group, blocked) = (ch.group.as_str(), ch.blocked);
        let peer = dm::dm_peer(group).filter(|_| ch.can_block);
        let item = |id: &'static str, label: String, danger: bool| {
            div()
                .id(id)
                .h(px(32.))
                .px_2()
                .flex()
                .items_center()
                .rounded(px(4.))
                .text_color(if danger { t::danger() } else { t::text() })
                .cursor_pointer()
                .hover(move |s| if danger { s.bg(t::danger()).text_color(t::on_fill()) } else { s.bg(t::accent()).text_color(t::on_accent()) })
                .child(SharedString::from(label.clone()))
                .says(label)
        };
        let (g, n) = (group.to_string(), name.to_string());
        let mut v = vec![div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()).into_any_element()];
        // Theirs from core's person menu, once their request is answered.
        if let Some(peer) = peer.clone().filter(|_| !ch.request) {
            for r in self.client.member_actions(&ServerId(HOME.into()), &peer).rows {
                let peer = peer.clone();
                match r.key.as_str() {
                    "introduce" => v.push(
                        item("chan-menu-introduce", r.label, r.danger)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.chan_menu = None;
                                this.open_introduce(peer.clone(), w, cx);
                            }))
                            .into_any_element(),
                    ),
                    // Its page is the person menu's.
                    "invite" => v.push(
                        item("chan-menu-invite", r.label, r.danger)
                            .justify_between()
                            .child(tw::icon("chevron-right", px(16.)).text_color(t::muted()))
                            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                this.open_member_menu(peer.0.clone(), false, ev.position(), cx);
                                if let Some(m) = this.member_menu.as_mut() {
                                    m.inviting = true;
                                }
                            }))
                            .into_any_element(),
                    ),
                    _ => {}
                }
            }
        }
        if let Some(peer) = peer {
            // Red where its question is (Block's, not Unblock's), as on the
            // phone and the member menu.
            let red = !blocked && guild_core::asks::block_confirm(name).danger;
            v.push(
                item("chan-menu-block", guild_core::dm_words::block_label(blocked).into(), red)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.chan_menu = None;
                        this.set_blocked_ui(peer.clone(), !blocked, w, cx);
                    }))
                    .into_any_element(),
            );
        }
        if ch.can_delete_chat {
            v.push(
                item("chan-menu-delete", guild_core::dm_words::DELETE_CHAT.text().into(), true)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.chan_menu = None;
                        this.confirm_delete_chat(g.clone(), n.clone(), w, cx);
                    }))
                    .into_any_element(),
            );
        }
        v
    }
}

/// User Settings: my profile, appearance, online status, GIF search,
/// plain Signal chats, backups, who you've blocked, the debug log, and
/// Developer Mode.
pub struct UserSettings {
    app: Entity<GuildApp>,
    profile: Entity<super::my_profile::MyProfileSettings>,
    pub(super) gif: Entity<super::gifs::GifKeySettings>,
    pub(super) debug_log: Entity<super::debug_log::DebugLogSettings>,
    pub(super) scroll: ScrollHandle,
    _observe: Subscription,
    _lock: Option<Subscription>,
    /// Closing settings turns the camera check off.
    _release: Subscription,
}

pub fn open_user_settings(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) -> Entity<UserSettings> {
    crate::app_lock::opened(cx);
    let app2 = app.clone();
    let gif = cx.new(|cx| super::gifs::GifKeySettings::new(app.clone(), window, cx));
    let profile = cx.new(|cx| super::my_profile::MyProfileSettings::new(app.clone(), window, cx));
    let debug_log = cx.new(|_| super::debug_log::DebugLogSettings::new(app.clone()));
    let form = cx.new(|cx| UserSettings {
        _observe: cx.observe(&app2, |_, _, cx| cx.notify()),
        _lock: crate::app_lock::redraws(cx),
        _release: cx.on_release(|this: &mut UserSettings, cx| this.app.update(cx, |a, cx| a.camera_test(false, cx))),
        app: app2,
        profile,
        gif,
        debug_log,
        scroll: ScrollHandle::new(),
    });
    let f2 = form.clone();
    window.open_dialog(cx, move |d, _, _| {
        d.title(words::PRIVACY_AND_SAFETY.text()).w(px(520.)).child(f2.clone()).footer(
            div().flex().justify_end().pt_3().child(Button::new("done").primary().label(words::DONE.text()).on_click(|_, w, cx| w.close_dialog(cx))),
        )
    });
    form
}

/// Which of the page's items the camera check is, GIF search and App lock,
/// for what scrolls to them.
pub(super) const VIDEO_CHECK: usize = 6;
pub(super) const GIFS: usize = 7;
#[cfg(feature = "screenshot")]
pub(super) const DATA: usize = 12;
#[cfg(feature = "screenshot")]
pub(super) const APP_LOCK: usize = 14;

impl UserSettings {
    /// Voice & Video: a camera check, before calling anyone. The demo's
    /// picture is made up: it never opens the camera.
    fn render_video_check(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let app = self.app.read(cx);
        let capture = app.call.capture;
        if capture == super::Capture::None {
            return None;
        }
        let on = app.call.test.is_some();
        let pic = app.picture(&super::video::Feed::Test);
        let a = self.app.clone();
        // Why it shows nothing, and which camera, where there are several.
        let (trouble, cameras) = (app.call.own.check_trouble.clone(), super::own_video::cameras(&self.app, &app.call.own));
        let screen = div()
            .w(px(320.))
            .h(px(180.))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(rgb(0x000000))
            .flex()
            .items_center()
            .justify_center()
            .child(match (on, pic) {
                (true, Some(p)) => img(p).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                (true, None) => div().text_sm().text_color(t::muted()).words(words::CAMERA_STARTING.text()).into_any_element(),
                (false, _) if trouble.is_some() => div().debug_selector(|| "camera-trouble".into()).w_full().px_4().text_sm().text_center().text_color(t::on_fill()).children(trouble).into_any_element(),
                (false, _) => div().flex().flex_col().items_center().gap_2().child(tw::icon("video", px(32.)).text_color(t::faint())).child(div().text_sm().text_color(t::muted()).words(words::CAMERA_PREVIEW.text())).into_any_element(),
            });
        let note: SharedString = if capture == super::Capture::MadeUp {
            words::CAMERA_MADE_UP.text().into()
        } else {
            guild_core::capture::check_note(guild_core::desktop_os::DesktopOs::current()).into()
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .pb_4()
                .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(lang::capitals(words::VOICE_AND_VIDEO.text())))
                .child(div().text_sm().text_color(t::muted()).words(note))
                .child(
                    div()
                        .pt_1()
                        .flex()
                        .items_end()
                        .gap_3()
                        .child(screen)
                        .child(div().debug_selector(|| "camera-check".into()).child(Button::new("camera-check").label(if on { words::STOP_VIDEO.text() } else { words::TEST_VIDEO.text() }).when(!on, |b| b.primary()).on_click(move |_, _, cx| {
                            a.update(cx, |a, cx| a.camera_test(!on, cx));
                        }))),
                )
                .children(cameras)
                .into_any_element(),
        )
    }
}

#[cfg(any(test, feature = "screenshot"))]
impl GuildApp {
    /// Settings, scrolled to Appearance's zoom, for the screenshots and
    /// tests.
    pub fn debug_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        open_user_settings(cx.entity(), window, cx).read(cx).scroll.scroll_to_item(2);
    }
}

impl Render for UserSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Taller than the window would allow: it scrolls.
        let max_h = (window.viewport_size().height - px(230.)).max(px(240.));
        let client = self.app.read(cx).client.clone();
        let mut blocked: Vec<(Aci, String)> = client.blocked().into_iter().map(|a| (a.clone(), client.display_name(&a))).collect();
        blocked.sort_by_key(|b| b.1.to_lowercase());
        let mut list = div().flex().flex_col().gap_0p5().pt_2();
        for (i, (who, name)) in blocked.iter().cloned().enumerate() {
            let app = self.app.clone();
            let face = app.update(cx, |a, cx| a.face(&who.0, &name, 32., cx));
            list = list.child(
                div()
                    .h(px(48.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(4.))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(face)
                    .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).words_line(&name, px(16.)))
                    .child(Button::new(("unblock", i)).small().label(guild_core::dm_words::UNBLOCK.text()).on_click(move |_, w, cx| {
                        let who = who.clone();
                        app.update(cx, |a, cx| a.set_blocked_ui(who, false, w, cx));
                    })),
            );
        }
        if blocked.is_empty() {
            list = list.child(
                div().py_8().flex().flex_col().items_center().gap_2().text_color(t::muted()).child(tw::icon("shield-check", px(40.)).text_color(t::faint())).words(words::NONE_BLOCKED.text()),
            );
        }
        let share = client.my_presence().share;
        let app = self.app.clone();
        div()
            .id("user-settings-body")
            .debug_selector(|| "user-settings-body".into())
            .max_h(max_h)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .pr_1()
            .flex()
            .flex_col()
            .child(self.profile.clone())
            .child(crate::appearance::settings_section(cx))
            .child(crate::zoom::settings_row(cx))
            // One item, whether there are languages to choose from or not:
            // the places that scroll here go by number.
            .child(div().child(super::chat_style::page::settings_row(self.app.clone())).children(crate::language::settings_row(cx)))
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(lang::capitals(words::ONLINE_STATUS.text())))
            .child(
                div()
                    .pt_1()
                    .pb_4()
                    .flex()
                    .items_start()
                    .gap_4()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(div().text_color(t::text_strong()).words(words::SHARE_STATUS.text()))
                            .child(div().text_sm().text_color(t::muted()).child(
                                words::ABOUT_STATUS.text(),
                            )),
                    )
                    .child(div().flex_none().child(gpui_kit::component::switch::Switch::new("share-presence").accessibility_label(words::SHARE_STATUS.text()).checked(share).on_click(move |on: &bool, _, cx| {
                        let on = *on;
                        app.update(cx, |a, cx| a.share_presence(on, cx));
                    }))),
            )
            .children(self.render_video_check(cx))
            .child(self.gif.clone())
            .child(super::home_chats::settings_section(self.app.clone(), cx))
            .child(super::reaction_notes::settings_section(self.app.clone(), self.app.read(cx).client.reaction_notify_choices()))
            .child(super::notify_profiles::settings_section(self.app.clone(), self.app.read(cx).client.notify_profiles(crate::local_time::clock24())))
            .child(super::reading::settings_section(self.app.clone(), self.app.read(cx).client.read_at_newest()))
            .child(super::data_storage::settings_section(self.app.clone(), self.app.read(cx).client.clone()))
            .child(super::stories::settings_section(self.app.clone(), cx))
            .children(crate::app_lock::settings_section(cx))
            .children(crate::at_rest::status_line())
            .child(crate::backup::settings_section(self.app.clone()))
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(words::blocked_heading(blocked.len())))
            .child(div().pt_1().text_sm().text_color(t::muted()).words(words::ABOUT_BLOCKED.text()))
            .child(list)
            .child(div().pt_4().child(self.debug_log.clone()))
            .child(div().pt_4().child(super::copy_ids::settings_section(self.app.clone(), self.app.read(cx).client.developer_mode())))
            .children(crate::updates::settings::section(&self.app, cx).map(|s| div().pt_4().child(s)))
            .child(div().pt_4().child(crate::about::settings_section()))
    }
}

// ---------------------------------------------------------- safety numbers

/// 60 digits as Signal shows them: 12 groups of 5.
pub(super) fn digit_groups(number: &str) -> Vec<String> {
    let digits: Vec<char> = number.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.chunks(5).map(|c| c.iter().collect()).collect()
}

enum Safety {
    Loading,
    Ready(String),
    Failed(String),
}

pub struct SafetyNumber {
    name: String,
    peer: Aci,
    state: Safety,
}

impl GuildApp {
    /// The "View safety number" dialog.
    pub fn open_safety_number(&mut self, peer: Aci, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.client.display_name(&peer);
        let view = cx.new(|_| SafetyNumber { name: name.clone(), peer: peer.clone(), state: Safety::Loading });
        let c = self.client.clone();
        let p = peer.clone();
        let h = self.rt.spawn(async move { c.safety_number(&p).await });
        let v2 = view.clone();
        cx.spawn(async move |_, cx| {
            let state = match crate::outcome::of(h.await) {
                Ok(n) => Safety::Ready(n),
                Err(why) => Safety::Failed(why),
            };
            let _ = v2.update(cx, |v, cx| {
                v.state = state;
                cx.notify();
            });
        })
        .detach();
        window.open_dialog(cx, move |d, _, _| {
            d.title(guild_core::dm_words::SAFETY_NUMBER.text()).w(px(460.)).child(view.clone()).footer(
                div().flex().justify_end().pt_3().child(Button::new("safety-done").primary().label(guild_core::button_words::DONE.text()).on_click(|_, w, cx| w.close_dialog(cx))),
            )
        });
    }

    /// Over a 1:1 chat whose safety number changed.
    pub(super) fn render_safety_banner(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if ch.kind != "dm" || !ch.safety_changed {
            return None;
        }
        let peer = dm::dm_peer(&ch.group)?;
        let p2 = peer.clone();
        Some(
            div()
                .mx_4()
                .mt_2()
                .px_3()
                .py_2()
                .rounded(px(6.))
                .bg(t::warning_tint())
                .border_1()
                .border_color(t::warning())
                .flex()
                .items_center()
                .gap_3()
                .child(tw::icon("shield-alert", px(20.)).text_color(t::warning()))
                .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::text_strong()).words(guild_core::dm_words::safety_changed(&ch.name)))
                .child(Button::new("safety-view").small().label(tr!("View", in "a button: somebody's safety number, which changed")).on_click(cx.listener(move |this, _, w, cx| this.open_safety_number(peer.clone(), w, cx))))
                .child(Button::new("safety-dismiss").small().ghost().label(tr!("Dismiss", in "a button: takes a notice away")).on_click(cx.listener(move |this, _, _, cx| {
                    this.client.ack_safety(&p2);
                    cx.notify();
                })))
                .into_any_element(),
        )
    }
}

/// What a button that blocks `name`, or lets them in again, says.
pub(super) fn block_tip(name: &str, blocked: bool) -> String {
    if blocked {
        tr!("Unblock {name}", in "a button")
    } else {
        tr!("Block {name}", in "a button")
    }
}

impl Render for SafetyNumber {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mono = cx.theme().mono_font_family.clone();
        let body: AnyElement = match &self.state {
            Safety::Loading => div().py_6().flex().justify_center().text_color(t::muted()).words(tr!("Loading…", in "in place of a page that isn't there yet")).into_any_element(),
            Safety::Failed(e) => div()
                .py_4()
                .px_3()
                .rounded(px(6.))
                .bg(t::chat())
                .flex()
                .items_center()
                .gap_2()
                .text_color(t::muted())
                .child(tw::icon("shield-alert", px(18.)).text_color(t::faint()))
                .words(e.clone())
                .into_any_element(),
            Safety::Ready(n) => {
                let mut grid = div().py_4().px_6().rounded(px(8.)).bg(t::chat()).flex().flex_wrap().justify_center().gap_x_6().gap_y_2();
                for g in digit_groups(n) {
                    grid = grid.child(div().w(px(72.)).font_family(mono.clone()).text_lg().text_color(t::text_strong()).words(g));
                }
                grid.into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().flex().items_center().gap_3().child(dm::avatar(&self.peer.0, &self.name, 40.)).child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words_line(&self.name, px(16.))))
            .child(body)
            .child(div().text_sm().text_color(t::muted()).words(guild_core::dm_words::safety_compare(&self.name)))
    }
}

#[cfg(test)]
mod tests {
    use super::digit_groups;

    #[test]
    fn twelve_groups_of_five() {
        let n: String = (0..60).map(|i| char::from(b'0' + (i % 10) as u8)).collect();
        let g = digit_groups(&n);
        assert_eq!(g.len(), 12);
        assert_eq!(g[0], "01234");
        assert_eq!(g[11], "56789");
        assert_eq!(digit_groups("12345 67890"), vec!["12345", "67890"]);
    }
}
