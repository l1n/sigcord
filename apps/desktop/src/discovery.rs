//! Finding servers: vanity names (join by a Signal username instead of a
//! link), listings posted to directory channels, and the Discover view that
//! gathers the listings in all your servers' directories.

use crate::app::GuildApp;
use crate::says::{Says as _, Words as _};
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::backend::InvitePreview;
use guild_core::manifest::MAX_LISTING;
use guild_core::views::ListingView;
use guild_core::{ClientError, ServerId};
use guild_core::server_words::{discovery as words, invites as inv, Heading};
use guild_core::spoken::{does, Does};
use std::collections::HashMap;

#[track_caller]
fn heading(text: &'static str) -> Div {
    div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(text)
}
#[track_caller]
fn section(text: Heading) -> Div {
    div().pt_4().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(text.text())
}
#[track_caller]
fn note(text: impl Into<SharedString>) -> Div {
    div().text_xs().text_color(t::faint()).words(text)
}
fn chip(text: &str) -> Div {
    div().px_2().py_0p5().rounded(px(10.)).bg(t::hover_strong()).text_xs().text_color(t::text()).words(text.to_string())
}

/// What a change did: said in green, or an error in red.
type Said = Option<(String, bool)>;

fn said(s: &Said) -> Option<Div> {
    s.as_ref().map(|(text, err)| div().pt_1().text_sm().text_color(if *err { t::danger_text() } else { t::green() }).words(text.clone()))
}

fn input(window: &mut Window, cx: &mut App, placeholder: impl Into<SharedString>, value: &str) -> Entity<InputState> {
    let v = value.to_string();
    cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(placeholder);
        if !v.is_empty() {
            s.set_value(v, window, cx);
        }
        s
    })
}

// ------------------------------------------------------------- invites page

/// Server Settings → Invites: the link (who it lets in, its limits) and the
/// vanity name.
pub struct InvitesPage {
    app: Entity<GuildApp>,
    sid: ServerId,
    link: Entity<crate::invites::LinkSection>,
    codes: Entity<crate::invites::CodesSection>,
    vanity: Entity<InputState>,
    busy: bool,
    said: Said,
}

impl InvitesPage {
    pub fn new(app: Entity<GuildApp>, sid: ServerId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let now = app.read(cx).client.manifest(&sid).and_then(|m| m.vanity).map(|v| v.name).unwrap_or_default();
        let link = cx.new(|cx| crate::invites::LinkSection::new(app.clone(), sid.clone(), cx).plain());
        let codes = cx.new(|cx| crate::invites::CodesSection::new(app.clone(), sid.clone(), cx));
        let vanity = input(window, cx, "nightowls.01", &now);
        cx.observe(&app, |_, _, cx| cx.notify()).detach();
        cx.observe(&vanity, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&vanity, |p, field, ev: &InputEvent, cx| {
            if crate::forms::entered(&field, ev, cx) {
                p.save(cx)
            }
        })
        .detach();
        InvitesPage { app, sid, link, codes, vanity, busy: false, said: None }
    }

    /// The name typed, if Save (or Enter) would change it to that.
    fn to_save(&self, cx: &App) -> Option<String> {
        let a = self.app.read(cx);
        let typed = self.vanity.read(cx).value().trim().trim_start_matches('@').to_string();
        let now = a.client.manifest(&self.sid).and_then(|m| m.vanity).map(|v| v.name).unwrap_or_default();
        (!self.busy && a.tree().can.manage_server && !typed.is_empty() && typed != now).then_some(typed)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(name) = self.to_save(cx) {
            self.set(Some(name), cx)
        }
    }

    fn set(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let (sid, shown) = (self.sid.clone(), name.clone());
        let h = self.app.update(cx, |a, _| {
            let c = a.client.clone();
            a.rt.spawn(async move { c.set_vanity(&sid, name.as_deref()).await })
        });
        self.busy = true;
        self.said = None;
        cx.spawn(async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |p, cx| {
                p.busy = false;
                p.said = Some(match crate::outcome::of(r) {
                    Ok(()) => match shown {
                        Some(n) => (inv::vanity_saved(&n), false),
                        None => (inv::WORDS.vanity_turned_off.text().into(), false),
                    },
                    Err(why) => (why, true),
                });
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    /// Type a vanity name and save it (the shots do).
    #[allow(dead_code)]
    pub fn debug_vanity(&mut self, name: &str, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.vanity.update(cx, |s, cx| s.set_value(name.to_string(), window, cx));
        if save {
            self.set(Some(name.trim_start_matches('@').to_string()), cx);
        }
    }
}

#[cfg(test)]
impl InvitesPage {
    pub(crate) fn vanity_box(&self) -> Entity<InputState> {
        self.vanity.clone()
    }
    /// Whether core has been asked and has answered.
    pub(crate) fn answered(&self) -> bool {
        self.said.is_some()
    }
}

impl Render for InvitesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (m, can_name) = {
            let a = self.app.read(cx);
            (a.client.manifest(&self.sid), a.tree().can.manage_server)
        };
        let current = m.as_ref().and_then(|m| m.vanity.clone());
        let host = current.as_ref().map(|v| self.app.read(cx).client.display_name(&v.host));
        let field = div()
            .flex()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded(px(4.))
                    .bg(t::input_bg())
                    .px_2()
                    .child(tw::icon("at-sign", px(16.)).text_color(t::faint()))
                    .child(div().flex_1().child(Input::new(&self.vanity).aria_label(inv::WORDS.vanity.text()).appearance(false))),
            )
            .when(can_name, |d| {
                d.child(Button::new("vanity-save").primary().label(if self.busy { inv::WORDS.saving } else { guild_core::button_words::SAVE }.text()).disabled(self.to_save(cx).is_none()).on_click(cx.listener(|p, _, _, cx| p.save(cx))))
                .when(current.is_some(), |d| d.child(Button::new("vanity-clear").ghost().label(inv::WORDS.remove_vanity.text()).disabled(self.busy).on_click(cx.listener(|p, _, w, cx| {
                    p.vanity.update(cx, |s, cx| s.set_value("", w, cx));
                    p.set(None, cx)
                }))))
            });
        let status = match (&current, host) {
            (Some(v), Some(host)) => div()
                .pt_1()
                .flex()
                .items_center()
                .gap_1p5()
                .text_xs()
                .text_color(t::muted())
                .child(tw::icon("circle-check", px(12.)).text_color(t::green()))
                .child(div().min_w(px(0.)).words(inv::vanity_on(&v.name, &host))),
            _ => note(inv::WORDS.vanity_off.text()),
        };
        div()
            .flex()
            .flex_col()
            .child(heading(guild_core::server_pages::label("invites")))
            .child(div().pt_1().child(note(inv::WORDS.intro.text())))
            .child(self.link.clone())
            .child(section(inv::WORDS.codes_heading))
            .child(self.codes.clone())
            .child(section(inv::WORDS.vanity_heading))
            .child(field)
            .child(status)
            .children(said(&self.said))
            .child(div().pt_2().child(note(inv::WORDS.vanity_note.text())))
    }
}

// ----------------------------------------------------------- discovery page

/// Server Settings → Discovery: the listing, and where to post it.
pub struct DiscoveryPage {
    app: Entity<GuildApp>,
    sid: ServerId,
    desc: Entity<TextareaState>,
    tags: Entity<InputState>,
    menu: bool,
    busy: bool,
    said: Said,
}

impl DiscoveryPage {
    pub fn new(app: Entity<GuildApp>, sid: ServerId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let listing = app.read(cx).client.manifest(&sid).and_then(|m| m.listing);
        // Core's limits, which it checks when the listing is saved.
        let desc = crate::forms::lines(window, cx, words::WORDS.description_hint.text(), listing.as_ref().map(|l| l.description.as_str()).unwrap_or(""), (2, 5));
        let tags = input(window, cx, words::tags_hint(), &listing.as_ref().map(|l| l.tags.join(", ")).unwrap_or_default());
        cx.observe(&app, |_, _, cx| cx.notify()).detach();
        cx.observe(&desc, |_, _, cx| cx.notify()).detach();
        cx.observe(&tags, |_, _, cx| cx.notify()).detach();
        DiscoveryPage { app, sid, desc, tags, menu: false, busy: false, said: None }
    }

    fn finish<T: Send + 'static>(&mut self, h: tokio::task::JoinHandle<Result<T, ClientError>>, ok: String, cx: &mut Context<Self>) {
        self.busy = true;
        self.said = None;
        cx.spawn(async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |p, cx| {
                p.busy = false;
                p.said = Some(match crate::outcome::of(r) {
                    Ok(_) => (ok, false),
                    Err(why) => (why, true),
                });
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    fn save(&mut self, listed: bool, cx: &mut Context<Self>) {
        let desc = self.desc.read(cx).value().trim().to_string();
        let tags = guild_core::admin_view::listing_tags(&[], &self.tags.read(cx).value());
        let sid = self.sid.clone();
        let h = self.app.update(cx, |a, _| {
            let c = a.client.clone();
            a.rt.spawn(async move { c.set_listing(&sid, listed.then_some((desc.as_str(), tags.as_slice()))).await })
        });
        self.finish(h, if listed { words::WORDS.saved } else { words::WORDS.unlisted }.text().into(), cx);
    }

    fn post(&mut self, group: String, posted: String, cx: &mut Context<Self>) {
        self.menu = false;
        let Ok(g) = guild_core::client::group_id(&group) else { return };
        let sid = self.sid.clone();
        let h = self.app.update(cx, |a, _| {
            let c = a.client.clone();
            a.rt.spawn(async move { c.post_listing(&sid, &g).await })
        });
        self.finish(h, posted, cx);
    }

    /// Fill in the listing (the shots do).
    #[allow(dead_code)]
    pub fn debug_fill(&mut self, desc: &str, tags: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.desc.update(cx, |s, cx| s.set_value(desc.to_string(), window, cx));
        self.tags.update(cx, |s, cx| s.set_value(tags.to_string(), window, cx));
    }
    #[allow(dead_code)]
    pub fn debug_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = true;
        cx.notify();
    }
}

impl Render for DiscoveryPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (m, dirs, link_on) = {
            let a = self.app.read(cx);
            (a.client.manifest(&self.sid), a.client.directories(), a.invite_state().1.is_some())
        };
        let listing = m.as_ref().and_then(|m| m.listing.clone());
        let desc_len = self.desc.read(cx).value().chars().count();
        let tags = guild_core::admin_view::listing_tags(&[], &self.tags.read(cx).value());
        let mut tag_row = div().pt_1().flex().flex_wrap().gap_1();
        for t in &tags {
            tag_row = tag_row.child(chip(t));
        }
        let typed_desc = self.desc.read(cx).value().trim().to_string();
        let changed = listing.as_ref().map_or(true, |l| l.description != typed_desc || l.tags != tags);
        let buttons = div()
            .pt_3()
            .flex()
            .gap_2()
            .child(Button::new("listing-save").primary().label(if listing.is_some() { words::WORDS.save } else { words::WORDS.list }.text()).disabled(self.busy || typed_desc.is_empty() || desc_len > MAX_LISTING || !changed).on_click(cx.listener(|p, _, _, cx| p.save(true, cx))))
            .when(listing.is_some(), |d| d.child(Button::new("listing-off").ghost().label(words::WORDS.unlist.text()).disabled(self.busy).on_click(cx.listener(|p, _, _, cx| p.save(false, cx)))));
        // Where it can go: directory channels in any of our servers.
        let mut menu = div().mt_1().w(px(320.)).rounded(px(6.)).bg(t::menu()).border_1().border_color(t::border()).shadow_lg().p_1().flex().flex_col();
        for (i, dir) in dirs.iter().enumerate() {
            let place = format!("{} #{}", dir.server, dir.channel);
            let (group, posted) = (dir.group.clone(), words::posted(&dir.server, &dir.channel));
            menu = menu.child(
                div()
                    .id(("dir-post", i))
                    .px_2()
                    .py_1p5()
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .text_color(t::text_strong())
                    .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                    .child(tw::icon("compass", px(14.)).text_color(t::muted()))
                    .child(div().text_sm().child(SharedString::from(dir.server.clone())))
                    .child(div().text_sm().text_color(t::muted()).child(SharedString::from(format!("#{}", dir.channel))))
                    .says(place)
                    .on_click(cx.listener(move |p, _, _, cx| p.post(group.clone(), posted.clone(), cx))),
            );
        }
        if dirs.is_empty() {
            menu = menu.child(div().p_2().text_xs().text_color(t::muted()).words(words::WORDS.no_directories.text()));
        }
        let can_post = listing.is_some() && link_on && !self.busy;
        let post = div()
            .flex()
            .flex_col()
            .child(
                div().flex().child(
                    Button::new("post-listing")
                        .label(words::WORDS.post_to.text())
                        .disabled(!can_post)
                        .on_click(cx.listener(|p, _, _, cx| {
                            p.menu = !p.menu;
                            cx.notify()
                        })),
                ),
            )
            .when(self.menu && can_post, |d| d.child(menu))
            .child(div().pt_1().child(note(match (listing.is_some(), link_on) {
                (false, _) => words::WORDS.list_first.text(),
                (true, false) => words::WORDS.link_first.text(),
                (true, true) => words::WORDS.again_note.text(),
            })));
        let here: Vec<String> = m.as_ref().map(|m| m.channels.iter().filter(|c| m.directories.contains(&c.id)).map(|c| format!("#{}", c.name)).collect()).unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .child(heading(guild_core::server_pages::label("discovery")))
            .child(div().pt_1().child(note(words::WORDS.intro.text())))
            .child(section(words::WORDS.description_heading))
            .child(Textarea::new(&self.desc).aria_label(words::WORDS.description.text()))
            .child(div().pt_1().flex().justify_end().text_xs().text_color(if desc_len > MAX_LISTING { t::danger_text() } else { t::faint() }).words(words::description_count(desc_len)))
            .child(section(words::WORDS.tags_heading))
            .child(Input::new(&self.tags).aria_label(words::WORDS.tags.text()))
            .child(tag_row)
            .child(div().pt_1().child(note(words::WORDS.tags_note.text())))
            .child(buttons)
            .children(said(&self.said))
            .child(section(words::WORDS.post_heading))
            .child(post)
            .child(section(words::WORDS.directories_heading))
            .child(if here.is_empty() {
                note(words::WORDS.no_directories_here.text())
            } else {
                div().flex().flex_wrap().gap_1().children(here.iter().map(|h| chip(h)))
            })
    }
}

// ----------------------------------------------------------------- discover

/// The compass in the server list: listings from every directory channel
/// we're in, searchable; each previews its link and joins with it.
pub struct DiscoverView {
    app: Entity<GuildApp>,
    query: Entity<InputState>,
    /// Link previews, fetched as cards show (None: still asking).
    previews: HashMap<String, Option<Result<InvitePreview, String>>>,
    /// Showing apps (Discord's App Directory) rather than servers.
    apps: bool,
    /// Servers we've asked an app to join, by (app, server).
    asked: std::collections::HashSet<(String, String)>,
}

impl DiscoverView {
    fn preview(&mut self, url: &str, cx: &mut Context<Self>) {
        if self.previews.contains_key(url) {
            return;
        }
        self.previews.insert(url.to_string(), None);
        let u = url.to_string();
        let h = self.app.update(cx, |a, _| {
            let c = a.client.clone();
            a.rt.spawn(async move { c.preview_invite(&u).await })
        });
        let url = url.to_string();
        cx.spawn(async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |v, cx| {
                v.previews.insert(
                    url,
                    Some(crate::outcome::of(r)),
                );
                cx.notify()
            });
        })
        .detach();
    }

    /// Type a search (the shots do).
    #[allow(dead_code)]
    pub fn debug_search(&mut self, q: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |s, cx| s.set_value(q.to_string(), window, cx));
    }

    /// Show the apps (screenshots).
    #[allow(dead_code)]
    pub fn debug_apps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        self.show_apps(true, window, cx);
    }

    /// The apps rather than the servers, or the other way round.
    fn show_apps(&mut self, apps: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.apps = apps;
        self.query.update(cx, |s, cx| s.set_placeholder(search_hint(apps), window, cx));
        cx.notify();
    }

    /// Ask `bot` to join `server`; our app lets it in and gives it the
    /// Apps role when it comes.
    fn add_app(&mut self, bot: &str, server: &str, cx: &mut Context<Self>) {
        self.asked.insert((bot.to_string(), server.to_string()));
        let (sid, bot) = (guild_core::ServerId(server.to_string()), guild_core::Aci(bot.to_string()));
        self.app.update(cx, |a, cx| a.run(cx, move |c| async move { c.add_app(&sid, &bot).await }));
        cx.notify();
    }

    /// Press the first "Add to …" (screenshots).
    #[allow(dead_code)]
    pub fn debug_add_first(&mut self, cx: &mut Context<Self>) {
        let first = self.app.read(cx).client.app_directory("").into_iter().find_map(|l| l.addable.first().map(|t| (l.bot.clone(), t.server.clone())));
        if let Some((bot, server)) = first {
            self.add_app(&bot, &server, cx);
        }
    }

    /// An app listed in a directory: what it does, its commands, and
    /// "Add to …" for each server we run that it isn't in.
    fn app_card(&mut self, i: usize, l: &guild_core::views::AppListingView, cx: &mut Context<Self>) -> AnyElement {
        let mut commands = div().flex().flex_wrap().gap_1();
        for c in &l.commands {
            commands = commands.child(div().px_1p5().rounded(px(3.)).bg(t::hover_strong()).text_xs().font_family(crate::theme::MONO).text_color(t::text()).words(format!("/{c}")));
        }
        let mut adds = div().flex().flex_col().items_end().gap_1();
        for (k, target) in l.addable.iter().enumerate() {
            let key = (l.bot.clone(), target.server.clone());
            let asked = self.asked.contains(&key);
            let (sid, bot) = (target.server.clone(), l.bot.clone());
            adds = adds.child(
                Button::new(("app-add", i * 100 + k))
                    .small()
                    .when(!asked, |b| b.primary())
                    .when(asked, |b| b.ghost())
                    .label(if asked { words::asked_to_join(&target.name) } else { words::add_to(&target.name) })
                    .disabled(asked)
                    .on_click(cx.listener(move |v, _, _, cx| v.add_app(&bot, &sid, cx))),
            );
        }
        if l.installable {
            let (bot, installed) = (l.bot.clone(), l.installed);
            adds = adds.child(
                Button::new(("app-install", i))
                    .small()
                    .when(!installed, |b| b.outline())
                    .when(installed, |b| b.ghost())
                    .label(if installed { words::WORDS.remove_app } else { words::WORDS.add_app }.text())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let c = v.app.read(cx).client.clone();
                        let bot = guild_core::Aci(bot.clone());
                        let r = if installed { c.uninstall_app(&bot) } else { c.install_app(&bot) };
                        if let Err(e) = r {
                            tracing::warn!("my apps: {e}");
                        }
                        cx.notify();
                    })),
            );
        }
        let initials: String = l.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
        let facts = words::app_listed(&l.added, &l.directory, &l.channel);
        div()
            .id(("app-card", i))
            .p_4()
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .flex()
            .gap_4()
            .child(
                div()
                    .size(px(56.))
                    .flex_none()
                    .relative()
                    .rounded_full()
                    .bg(t::accent())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t::on_accent())
                    .child(SharedString::from(initials)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().flex().items_center().gap_1p5().child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words_line(&l.name, px(22.))).child(div().px_1().rounded(px(3.)).bg(t::accent()).text_xs().font_weight(FontWeight::BOLD).text_color(t::on_accent()).words(words::WORDS.app_tag.text())))
                    .when(!l.description.is_empty(), |d| d.child(div().text_sm().text_color(t::text()).words(l.description.clone())))
                    .child(commands)
                    .child(div().pt_1().text_xs().text_color(t::muted()).words(facts)),
            )
            .child(div().flex_none().child(adds))
            .into_any_element()
    }

    fn card(&mut self, i: usize, l: &ListingView, cx: &mut Context<Self>) -> AnyElement {
        self.preview(&l.url, cx);
        let preview = self.previews.get(&l.url).cloned().flatten();
        let p = preview.as_ref().and_then(|r| r.as_ref().ok());
        // A link someone posted by hand has no name: its preview's title.
        let name = if !l.name.is_empty() {
            l.name.clone()
        } else {
            p.map(|p| p.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| guild_core::invite_words::WORDS.unnamed.text().into())
        };
        let initials: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
        let joined = p.is_some_and(|p| p.joined);
        let requested = p.is_some_and(|p| p.requested);
        // Core's words, the phone's too.
        let facts: SharedString = match &preview {
            None => guild_core::invite_words::WORDS.looking_up.text().into(),
            Some(Ok(p)) => guild_core::invite_words::preview_facts(p.member_count, p.server, p.approval).into(),
            Some(Err(_)) => guild_core::invite_words::WORDS.lookup_failed.text().into(),
        };
        let mut tags = div().flex().flex_wrap().gap_1();
        for t in &l.tags {
            tags = tags.child(chip(t));
        }
        let (app, url) = (self.app.clone(), l.url.clone());
        let join: AnyElement = if joined {
            Button::new(("discover-join", i)).ghost().small().label(words::WORDS.joined.text()).accessibility_label(does(Does::Joined, &l.name)).disabled(true).into_any_element()
        } else if requested {
            Button::new(("discover-join", i)).ghost().small().label(words::WORDS.asked.text()).accessibility_label(does(Does::Asked, &l.name)).disabled(true).into_any_element()
        } else {
            let (label, said) = if p.is_some_and(|p| p.approval) { (words::WORDS.ask_to_join, Does::AskToJoin) } else { (words::WORDS.join, Does::Join) };
            Button::new(("discover-join", i))
                .primary()
                .small()
                .label(label.text())
                .accessibility_label(does(said, &l.name))
                .disabled(matches!(preview, Some(Err(_))))
                .on_click(move |_, w, cx| {
                    crate::invites::open_join(app.clone(), Some(url.clone()), w, cx);
                })
                .into_any_element()
        };
        div()
            .id(("discover-card", i))
            .p_4()
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .flex()
            .gap_4()
            .child(div().size(px(56.)).flex_none().rounded(px(16.)).bg(t::accent()).flex().items_center().justify_center().text_lg().font_weight(FontWeight::BOLD).text_color(t::on_accent()).child(SharedString::from(initials)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().min_w(px(0.)).text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words_line(&name, px(22.)))
                            .children(l.vanity.as_ref().map(|v| div().flex_none().flex().items_center().gap_0p5().text_xs().text_color(t::muted()).child(tw::icon("at-sign", px(11.)).text_color(t::muted())).words(v.clone()))),
                    )
                    .when(!l.description.trim().is_empty(), |d| d.child(div().text_sm().text_color(t::text()).words(l.description.clone())))
                    .when(!l.tags.is_empty(), |d| d.child(tags))
                    .child(
                        div()
                            .pt_1()
                            // Where it's listed goes on a line of its own
                            // if there's no room for it beside the rest.
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x_3()
                            .gap_y_0p5()
                            .text_xs()
                            .text_color(t::muted())
                            .child(div().min_w(px(0.)).flex().items_center().gap_1().child(div().size(px(8.)).rounded_full().bg(if joined { t::green() } else { t::faint() })).child(facts))
                            .child(div().min_w(px(0.)).words(words::listed(&l.directory, &l.channel, None))),
                    ),
            )
            .child(div().flex_none().child(join))
            .into_any_element()
    }
}

impl DiscoverView {
    fn tab(&self, id: &'static str, label: &'static str, on: bool, apps: bool, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(px(4.))
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .when(on, |d| d.bg(t::selected()).text_color(t::text_strong()))
            .when(!on, |d| d.text_color(t::muted()).cursor_pointer().hover(|s| s.bg(t::hover_strong())))
            .child(label)
            .says_tab(label, on)
            .on_click(cx.listener(move |v, _, w, cx| v.show_apps(apps, w, cx)))
            .into_any_element()
    }
}

impl Render for DiscoverView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let q = self.query.read(cx).value().to_string();
        let listings = if self.apps { vec![] } else { self.app.read(cx).client.discover(&q) };
        let apps = if self.apps { self.app.read(cx).client.app_directory(&q) } else { vec![] };
        let mut list = div().id("discover-list").h(px(440.)).overflow_y_scroll().flex().flex_col().gap_2().pr_1();
        for (i, l) in apps.iter().enumerate() {
            let card = self.app_card(i, l, cx);
            list = list.child(card);
        }
        for (i, l) in listings.iter().enumerate() {
            let card = self.card(i, l, cx);
            list = list.child(card);
        }
        if apps.is_empty() && listings.is_empty() {
            // Core's words, the phone's too.
            let empty = words::empty(self.apps, !q.trim().is_empty());
            list = list.child(
                div()
                    .py_10()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .text_color(t::muted())
                    .child(tw::icon(if self.apps { "bot" } else { "compass" }, px(40.)).text_color(t::faint()))
                    .words(empty.title)
                    .child(div().text_xs().text_center().text_color(t::faint()).words(empty.body)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.tab("discover-servers", words::WORDS.servers.text(), !self.apps, false, cx))
                    .child(self.tab("discover-apps", words::WORDS.apps.text(), self.apps, true, cx))
                    .child(div().flex_1().min_w(px(0.)).flex().justify_end().child(div().min_w(px(0.)).text_sm().text_right().text_color(t::muted()).child(if self.apps { words::WORDS.apps_note } else { words::WORDS.servers_note }.text()))),
            )
            .child(div().flex().items_center().gap_2().rounded(px(4.)).bg(t::input_bg()).px_2().child(tw::icon("search", px(16.)).text_color(t::faint())).child(div().flex_1().child(Input::new(&self.query).appearance(false))))
            .child(list)
    }
}

fn search_hint(apps: bool) -> &'static str {
    if apps { words::WORDS.search_apps } else { words::WORDS.search_servers }.text()
}

/// Open Discover.
pub fn open_discover(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) -> Entity<DiscoverView> {
    let query = cx.new(|cx| InputState::new(window, cx).placeholder(search_hint(false)));
    let view = cx.new(|cx| {
        cx.observe(&query, |_, _, cx| cx.notify()).detach();
        cx.observe(&app, |_, _, cx| cx.notify()).detach();
        DiscoverView { app, query: query.clone(), previews: HashMap::new(), apps: false, asked: Default::default() }
    });
    let v = view.clone();
    window.open_dialog(cx, move |dialog, _, _| {
        dialog.title(words::WORDS.title.text()).w(px(720.)).child(v.clone()).footer(div().flex().justify_end().pt_3().child(Button::new("discover-done").ghost().label(guild_core::button_words::CLOSE.text()).on_click(|_, w, cx| w.close_dialog(cx))))
    });
    // After it opened: it remembers what had the focus before.
    query.update(cx, |s, cx| s.focus(window, cx));
    view
}
