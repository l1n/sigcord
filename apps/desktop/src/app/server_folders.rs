//! The rail's servers and folders (docs/design/server-folders.md), as on
//! Discord: drag one beside another to move it there, or on it to make a
//! folder; a folder's tile opens and closes it, and its right-click has
//! what dragging does, for whoever doesn't drag (the rows are core's, and
//! are in a server's own menu too: rail_menu.rs). Core says what each drop
//! would do and does it; our other devices then show the same.

use super::*;
use gpui_kit::component::WindowExt as _;
use guild_core::server_folders::{FolderView, Item, MenuRow, Op, RailItem, RowKind, Side};
use guild_core::views::ServerView;
use moderation::menu_item;

#[cfg(test)]
mod ui_tests;

/// A place's height on the rail: its icon, and the gap around it.
const SPOT: f32 = 56.;
/// The room under an open folder, to drop what goes after it.
const END: f32 = 12.;
/// How near the rail's end something held scrolls it.
const EDGE: f32 = 40.;

/// What's held.
#[derive(Clone)]
pub(super) struct DraggedRail {
    item: Item,
    name: String,
}

/// The rail while something's held over it, and the menu's page.
#[derive(Default)]
pub(super) struct Rail {
    /// As core gives it: all below Home, top to bottom.
    pub items: Vec<RailItem>,
    pub scroll: ScrollHandle,
    /// The last press on the title bar was on Home (title_bar.rs).
    pub home_pressed: bool,
    /// Where letting go would put it.
    over: Option<(Item, Side)>,
    /// Or after this open folder, below all it holds.
    under: Option<String>,
    /// How far a tick scrolls while it's held at an end.
    pull: f32,
    pulling: Option<Task<()>>,
}

/// A server's initials or emoji, `size` big.
pub(super) fn face(s: &ServerView, emoji: f32) -> AnyElement {
    match s.icon_emoji.clone() {
        Some(e) if guild_core::emoji::is_emoji_grapheme(&e) => tw::emoji(&e, px(emoji)),
        other => div().child(SharedString::from(other.unwrap_or_else(|| initials(&s.name)))).into_any_element(),
    }
}

/// One place on the rail, the gap around its icon in it.
pub(super) fn spot() -> Div {
    div().relative().w_full().h(px(SPOT)).flex_none().flex().items_center().justify_center()
}

/// The count at an icon's corner.
pub(super) fn badge(text: String) -> Div {
    div()
        .absolute()
        .bottom(px(2.))
        .right(px(8.))
        .min_w(px(18.))
        .h(px(18.))
        .px_1()
        .rounded_full()
        .bg(t::danger())
        .border_2()
        .border_color(t::rail())
        .text_color(t::on_fill())
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(SharedString::from(text))
}

/// The mark at the rail's edge: long beside what's open, a dot for unread.
pub(super) fn pill(selected: bool, unread: bool) -> Div {
    let tall = if selected { 40. } else if unread { 8. } else { 0. };
    div().absolute().left_0().top(px((SPOT - tall) / 2.)).w(px(4.)).h(px(tall)).rounded_r(px(4.)).bg(t::unread())
}

impl GuildApp {
    /// All below Home.
    pub(super) fn render_rail_items(&mut self, cx: &mut Context<Self>) -> Div {
        let servers: std::collections::HashMap<String, ServerView> = self.servers.iter().map(|s| (s.id.clone(), s.clone())).collect();
        // The rail's gap is around each place here, so that a drop never
        // falls between two.
        let mut col = div().w_full().flex_none().flex().flex_col().my(px(-4.));
        for item in self.rail.items.clone() {
            match item {
                RailItem::Server { id } => col = col.children(servers.get(&id).map(|s| self.rail_server(s, cx))),
                RailItem::Folder(f) => {
                    let inside: Vec<&ServerView> = f.servers.iter().filter_map(|s| servers.get(s)).collect();
                    let head = self.rail_folder(&f, &inside, cx);
                    if !f.open {
                        col = col.child(head);
                        continue;
                    }
                    // Open: its servers under it, on a strip of its colour.
                    let strip = div().absolute().left(px(12.)).w(px(48.)).top(px(4.)).bottom(px(4.)).rounded(px(16.)).bg(Hsla::from(rgb(f.color)).opacity(0.18));
                    let inside: Vec<AnyElement> = inside.into_iter().map(|s| self.rail_server(s, cx)).collect();
                    col = col.child(div().relative().w_full().flex().flex_col().child(strip).child(head).children(inside)).child(self.rail_folder_end(&f, cx));
                }
            }
        }
        col
    }

    fn rail_server(&mut self, s: &ServerView, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.map.is_none() && s.id == self.selected_server;
        let (id, server, name) = (s.id.clone(), s.id.clone(), s.name.clone());
        let selector = format!("rail-server-{name}");
        let icon = div()
            .id(SharedString::from(format!("server-{}", s.id)))
            .size(px(48.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(if selected { px(16.) } else { px(24.) })
            .bg(if selected { t::accent() } else { t::chat() })
            .text_color(if selected { t::on_accent() } else { t::text_strong() })
            .text_size(px(22.))
            .font_weight(FontWeight::BOLD)
            .cursor_pointer()
            .hover(|st| st.rounded(px(16.)).bg(t::accent()).text_color(t::on_accent()))
            // Not over its menu: a press leaves one about to show.
            .when(self.rail_menu.is_none(), |d| d.tooltip_text(if s.muted { guild_core::server_words::people::muted(&s.name) } else { s.name.clone() }))
            .when(s.muted && !selected, |d| d.opacity(0.55))
            .child(face(s, 30.))
            .says_tab(s.spoken.clone(), selected)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_server(id.clone(), cx);
                this.show_channels(true, cx);
            }))
            // The phone's long-press sheet, for any server, open or not
            // (rail_menu.rs).
            .debug_selector(move || selector.clone())
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.open_rail_menu(server.clone(), name.clone(), ev.position, cx)));
        // Core's count: a server's mentions.
        let count = s.badge.clone().filter(|_| !selected).map(|b| badge(b.text));
        self.rail_spot(Item::Server(s.id.clone()), s.name.clone(), icon, cx).child(pill(selected, s.unread > 0)).children(count).into_any_element()
    }

    /// A folder's tile: small icons of what's inside while it's closed, a
    /// folder in its colour while it's open.
    fn rail_folder(&mut self, f: &FolderView, inside: &[&ServerView], cx: &mut Context<Self>) -> AnyElement {
        let color = Hsla::from(rgb(f.color));
        let holds_open = !f.open && self.map.is_none() && f.servers.contains(&self.selected_server);
        let (id, open) = (f.id.clone(), f.open);
        let view = f.clone();
        let selector = format!("rail-folder-{}", f.title);
        let small = |s: &&ServerView| {
            div()
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(t::sidebar())
                .text_size(px(8.))
                .text_color(t::text_strong())
                .child(face(s, 12.))
        };
        let tile = div()
            .id(SharedString::from(format!("folder-{}", f.id)))
            .size(px(48.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(16.))
            .cursor_pointer()
            .when(!open, |d| d.bg(color.opacity(0.35)))
            .hover(move |s| s.bg(color.opacity(0.5)))
            .when(self.rail_menu.is_none(), |d| d.tooltip_text(f.title.clone()))
            .child(match open {
                true => tw::icon("folder", px(24.)).text_color(color).into_any_element(),
                false => div().w(px(38.)).flex().flex_wrap().gap(px(2.)).children(inside.iter().take(4).map(small)).into_any_element(),
            })
            .says(f.spoken.clone())
            .aria_expanded(open)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.client.open_folder(&id, !open);
                this.rail.items = this.client.rail();
                cx.notify();
            }))
            .debug_selector(move || selector.clone())
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.open_folder_menu(&view, ev.position, cx)));
        // Core's too: what its servers add up to.
        let count = f.badge.clone().filter(|_| !open).map(|b| badge(b.text));
        self.rail_spot(Item::Folder(f.id.clone()), f.title.clone(), tile, cx).child(pill(holds_open, !open && f.unread)).children(count).into_any_element()
    }

    /// `icon` in its place on the rail: it lifts, and what's let go on it
    /// goes where core says, shown first.
    fn rail_spot(&mut self, item: Item, name: String, icon: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let side = self.rail.over.as_ref().filter(|(at, _)| *at == item && cx.has_active_drag()).map(|(_, s)| *s);
        let (over, on) = (item.clone(), item.clone());
        let id = match &item {
            Item::Server(s) => format!("spot-{s}"),
            Item::Folder(f) => format!("spot-folder-{f}"),
        };
        let bar = || div().absolute().left(px(12.)).w(px(48.)).h(px(4.)).rounded(px(2.)).bg(t::green());
        spot()
            .id(SharedString::from(id))
            .on_drag_move(cx.listener(move |this, ev: &DragMoveEvent<DraggedRail>, _, cx| {
                let at = ev.event.position;
                if !ev.bounds.contains(&at) {
                    // Ours is over: whichever it's on now says its own.
                    if this.rail.over.as_ref().is_some_and(|(i, _)| *i == over) {
                        this.rail.over = None;
                        cx.notify();
                    }
                    return;
                }
                let y = (at.y - ev.bounds.top()) / ev.bounds.size.height;
                let held = ev.drag(cx).item.clone();
                let side = this.client.drop_side(&held, &over, y).map(|s| (over.clone(), s));
                if this.rail.over != side {
                    this.rail.over = side;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(move |this, d: &DraggedRail, _, cx| {
                if let Some((target, side)) = this.rail.over.take().filter(|(at, _)| *at == on) {
                    this.arrange(&Op::Drop { item: d.item.clone(), side, target }, cx);
                }
                cx.notify();
            }))
            .child(icon.on_drag(DraggedRail { item, name }, |d, _, _, cx| reorder::ghost(d.name.clone(), cx)))
            .children(match side {
                Some(Side::Before) => Some(bar().top(px(-2.)).debug_selector(|| "drop-before".into())),
                Some(Side::After) => Some(bar().bottom(px(-2.)).debug_selector(|| "drop-after".into())),
                Some(Side::On) => {
                    Some(div().absolute().left(px(10.)).w(px(52.)).top(px(2.)).bottom(px(2.)).rounded(px(18.)).border_3().border_color(t::green()).debug_selector(|| "drop-on".into()))
                }
                None => None,
            })
    }

    /// Under an open folder: what's let go here goes after it, where beside
    /// its last server it would go in.
    fn rail_folder_end(&mut self, f: &FolderView, cx: &mut Context<Self>) -> Stateful<Div> {
        let over = self.rail.under.as_ref() == Some(&f.id) && cx.has_active_drag();
        let (here, on) = (f.id.clone(), f.id.clone());
        let selector = format!("rail-end-{}", f.title);
        div()
            .id(SharedString::from(format!("rail-end-{}", f.id)))
            .relative()
            .w_full()
            .h(px(END))
            .flex_none()
            .debug_selector(move || selector.clone())
            .on_drag_move(cx.listener(move |this, ev: &DragMoveEvent<DraggedRail>, _, cx| {
                let was = this.rail.under.as_ref() == Some(&here);
                // Over 1: past the folder's tile and all under it.
                let is = ev.bounds.contains(&ev.event.position)
                    && this.client.drop_side(&ev.drag(cx).item.clone(), &Item::Folder(here.clone()), 2.) == Some(Side::After);
                if was != is {
                    this.rail.under = is.then(|| here.clone());
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(move |this, d: &DraggedRail, _, cx| {
                if this.rail.under.take().as_ref() == Some(&on) {
                    this.arrange(&Op::Drop { item: d.item.clone(), side: Side::After, target: Item::Folder(on.clone()) }, cx);
                }
                cx.notify();
            }))
            .when(over, |d| {
                d.child(div().absolute().left(px(12.)).w(px(48.)).top(px((END - 4.) / 2.)).h(px(4.)).rounded(px(2.)).bg(t::green()).debug_selector(|| "drop-after".into()))
            })
    }

    /// Something held over the rail: near an end, it scrolls there, for as
    /// long as it's held there.
    pub(super) fn rail_pull(&mut self, ev: &DragMoveEvent<DraggedRail>, cx: &mut Context<Self>) {
        let (y, b) = (ev.event.position.y, ev.bounds);
        self.rail.pull = if !b.contains(&ev.event.position) {
            0.
        } else if y < b.top() + px(EDGE) {
            6.
        } else if y > b.bottom() - px(EDGE) {
            -6.
        } else {
            0.
        };
        if self.rail.pull == 0. || self.rail.pulling.is_some() {
            return;
        }
        self.rail.pulling = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(16)).await;
            let more = this.update(cx, |this, cx| {
                let at = this.rail.scroll.offset();
                let to = (at.y + px(this.rail.pull)).clamp(-this.rail.scroll.max_offset().y, px(0.));
                if this.rail.pull == 0. || to == at.y || !cx.has_active_drag() {
                    this.rail.pulling = None;
                    return false;
                }
                this.rail.scroll.set_offset(point(at.x, to));
                cx.notify();
                true
            });
            if !matches!(more, Ok(true)) {
                break;
            }
        }));
    }

    fn arrange(&mut self, op: &Op, cx: &mut Context<Self>) {
        if let Err(e) = self.client.arrange(op) {
            self.notify_error(e.to_string(), cx);
        }
        self.reload_servers();
        cx.notify();
    }

    /// A right-click on a folder.
    fn open_folder_menu(&mut self, f: &FolderView, at: Point<Pixels>, cx: &mut Context<Self>) {
        let item = Item::Folder(f.id.clone());
        let rows = self.client.rail_menu(&item);
        self.show_rail_menu(rail_menu::RailMenu::folder(item, f.title.clone(), rows, at), cx);
    }

    /// The rows that arrange `menu`'s server or folder, core's.
    pub(super) fn arrange_rows(&mut self, item: &Item, rows: &[MenuRow], cx: &mut Context<Self>) -> Vec<AnyElement> {
        rows.iter()
            .enumerate()
            .map(|(i, r)| {
                let (item, row) = (item.clone(), r.clone());
                menu_item(("rail-menu-arrange", i), r.label.clone(), r.danger)
                    .when(r.kind == RowKind::Into, |d| d.justify_between().child(tw::icon("chevron-right", px(16.)).text_color(t::muted())))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if row.kind == RowKind::Into {
                            if let Some(m) = this.rail_menu.as_mut() {
                                m.into = Some(row.rows.clone());
                            }
                            return cx.notify();
                        }
                        this.rail_menu = None;
                        match (&row.kind, &item, &row.op) {
                            (RowKind::MarkRead, Item::Folder(f), _) => {
                                this.client.mark_folder_read(f);
                            }
                            (RowKind::Settings, Item::Folder(f), _) => this.open_folder_settings(f, w, cx),
                            (_, _, Some(op)) => this.arrange(op, cx),
                            _ => {}
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// Folder Settings: its name and colour, core's words (the phone's too).
    fn open_folder_settings(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.client.folder_settings(id) else { return };
        let name = {
            let (hint, now, most) = (s.hint.clone(), s.name.clone(), s.max_name);
            cx.new(|cx| {
                let mut f = InputState::new(window, cx).placeholder(hint).validate(move |s, _| s.chars().count() <= most);
                if !now.is_empty() {
                    f.set_value(now, window, cx);
                }
                f
            })
        };
        let first = s.colors.first().copied().unwrap_or(guild_core::server_folders::DEFAULT_COLOR);
        let picked = cx.new(|_| Swatches { colors: s.colors.clone(), on: s.color.unwrap_or(first) });
        let (app, folder, name2, picked2, focus) = (cx.entity(), id.to_string(), name.clone(), picked.clone(), name.clone());
        let submit = forms::Submit::closing(move |_, cx| {
            let op = Op::Style { folder: folder.clone(), name: forms::value(&name2, cx), color: Some(picked2.read(cx).on) };
            app.update(cx, |a, cx| a.arrange(&op, cx));
        });
        let enter = submit.on_enter(&name, window, cx);
        window.open_dialog(cx, move |d, _, cx| {
            let _ = &enter;
            d.title(s.title.clone())
                .w(px(420.))
                .child(forms::label(s.name_label.to_uppercase()))
                .child(Input::new(&name).aria_label(s.name_label.clone()))
                .child(forms::label(s.color_label.to_uppercase()))
                .child(picked.clone())
                .footer(submit.footer(s.save.clone(), cx))
        });
        // After it opened: it remembers what had the focus before.
        focus.update(cx, |f, cx| f.focus(window, cx));
    }

    /// The shots: two of the demo's servers in a folder, open or closed;
    /// None: no folder any more.
    #[allow(dead_code)]
    pub fn debug_folder(&mut self, open: Option<bool>, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.servers.iter().filter(|s| s.id != HOME).map(|s| s.id.clone()).collect();
        if !self.rail.items.iter().any(|r| matches!(r, RailItem::Folder(_))) {
            if let [a, .., b] = ids.as_slice() {
                self.arrange(&Op::Drop { item: Item::Server(b.clone()), side: Side::On, target: Item::Server(a.clone()) }, cx);
            }
        }
        let folder = self.rail.items.iter().find_map(|r| match r { RailItem::Folder(f) => Some(f.id.clone()), _ => None });
        match (folder, open) {
            (Some(f), Some(open)) => self.client.open_folder(&f, open),
            (Some(folder), None) => self.arrange(&Op::Remove { folder }, cx),
            _ => {}
        }
        self.reload_servers();
        cx.notify();
    }

    /// The shots: the first folder's menu, or its settings.
    #[allow(dead_code)]
    pub fn debug_folder_menu(&mut self, settings: bool, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.rail.items.iter().find_map(|r| match r { RailItem::Folder(f) => Some(f.clone()), _ => None }) else { return };
        if settings {
            self.rail_menu = None;
            self.open_folder_settings(&f.id, window, cx);
        } else {
            self.open_folder_menu(&f, at, cx);
        }
    }
}

/// The colours to pick from, one of them on.
pub(super) struct Swatches {
    pub(super) colors: Vec<u32>,
    pub(super) on: u32,
}

impl Render for Swatches {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_wrap().gap_1p5().children(self.colors.clone().into_iter().map(|c| {
            div()
                .id(("folder-color", c as usize))
                .debug_selector(move || format!("folder-color-{c}"))
                .size(px(28.))
                .rounded_full()
                .cursor_pointer()
                .bg(rgb(c))
                .when(c == self.on, |d| d.border_2().border_color(t::text_strong()))
                .says_tab(guild_core::spoken::color(c), c == self.on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.on = c;
                    cx.notify();
                }))
        }))
    }
}
