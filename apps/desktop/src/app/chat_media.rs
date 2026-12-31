//! A chat's photos, files and links on the computer (see
//! docs/design/chat-media.md): a list under the header's button, the
//! chat's own or the open thread's. What's in it, its order and its words
//! are core's (`guild_core::chat_media`, `Client::chat_media`), the
//! phone's too; here is only drawing it, a row at a time, so nothing is
//! fetched for a picture that isn't on screen.

use super::*;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{list, ListAlignment, ListState};
use guild_core::chat_media::{self as words, Cursor, Item as MediaItem, Tab, PAGE};

mod thumbs;
use thumbs::{Thumb, Thumbs};

#[cfg(test)]
mod ui_tests;

const WIDTH: f32 = 560.;
const PAD: f32 = 12.;
const GAP: f32 = 4.;
const COLUMNS: usize = 4;
/// A picture's square, in a panel that wide.
fn tile(width: f32) -> f32 {
    (width - 2. * PAD - (COLUMNS as f32 - 1.) * GAP - 2.) / COLUMNS as f32
}
/// An open list is read again at most this often, however fast messages
/// come in.
const REST: Duration = Duration::from_secs(1);

/// The open list.
pub(super) struct ChatMedia {
    group: GroupId,
    thread: Option<String>,
    tab: Tab,
    items: Vec<Arc<MediaItem>>,
    rows: Vec<Row>,
    list: ListState,
    /// Where to go on from: None at the end (or before the first page).
    next: Option<Cursor>,
    /// A page has come.
    begun: bool,
    loading: bool,
    /// The chat has changed since it was read; and when that last was.
    stale: bool,
    read_at: Option<Instant>,
    thumbs: Thumbs,
    /// Told apart from one opened since, or another tab's.
    seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Month(String),
    Pictures(Vec<Arc<MediaItem>>),
    One(Arc<MediaItem>),
    /// Under them all: that there's no more, nothing, or more coming.
    Foot,
}

/// How `items` are laid out: pictures in rows by month, the rest a line
/// each.
fn rows(items: &[Arc<MediaItem>], tab: Tab, month: impl Fn(u64) -> String) -> Vec<Row> {
    let mut out = vec![];
    if tab == Tab::Media {
        let mut last = None;
        for i in items {
            let m = month(i.sent_at);
            if last.as_ref() != Some(&m) {
                out.push(Row::Month(m.clone()));
                last = Some(m);
            }
            match out.last_mut() {
                Some(Row::Pictures(p)) if p.len() < COLUMNS => p.push(i.clone()),
                _ => out.push(Row::Pictures(vec![i.clone()])),
            }
        }
    } else {
        out.extend(items.iter().cloned().map(Row::One));
    }
    out.push(Row::Foot);
    out
}

/// What of `old` became what of `new`, the same rows either side left
/// alone: the list stays where it's scrolled to.
fn changed(old: &[Row], new: &[Row]) -> (std::ops::Range<usize>, usize) {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    (head..old.len() - tail, new.len() - tail - head)
}

fn target(i: &MediaItem) -> Option<MessageRef> {
    Some(MessageRef { group: group_id(&i.group).ok()?, author: Aci(i.author.clone()), sent_at: i.sent_at })
}

impl GuildApp {
    // ------------------------------------------------------------ opening

    /// The header's button, and the thread panel's.
    pub(super) fn chat_media_button(&self, id: &'static str, thread: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let open = self.chat_media.as_ref().is_some_and(|m| m.thread == thread);
        Self::icon_btn(id, "images", words::TITLE, false)
            .debug_selector(move || id.into())
            .when(open, |d| d.bg(t::hover_strong()))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                // Its own press has closed it, being outside it.
                let closed = this.closed_by_press(ev);
                if !closed {
                    this.open_chat_media(thread.clone(), cx);
                }
            }))
            .into_any_element()
    }

    pub(super) fn open_chat_media(&mut self, thread: Option<String>, cx: &mut Context<Self>) {
        let Some(group) = self.selected_gid() else { return };
        self.close_chat_media(cx);
        self.pins_open = false;
        self.threads_open = false;
        self.nav.inbox = None;
        self.chat_media = Some(self.media_list(group, thread, Tab::Media));
        self.read_chat_media(cx);
        cx.notify();
    }

    fn media_list(&self, group: GroupId, thread: Option<String>, tab: Tab) -> ChatMedia {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        ChatMedia {
            group,
            thread,
            tab,
            items: vec![],
            rows: vec![Row::Foot],
            list: ListState::new(1, ListAlignment::Top, px(200.)),
            next: None,
            begun: false,
            loading: false,
            stale: false,
            read_at: None,
            thumbs: Default::default(),
            seq: SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub(super) fn close_chat_media(&mut self, cx: &mut Context<Self>) {
        if let Some(mut m) = self.chat_media.take() {
            m.thumbs.clear(cx);
            cx.notify();
        }
    }

    fn media_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let Some((group, thread)) = self.chat_media.as_ref().filter(|m| m.tab != tab).map(|m| (m.group, m.thread.clone())) else { return };
        self.close_chat_media(cx);
        self.chat_media = Some(self.media_list(group, thread, tab));
        self.read_chat_media(cx);
        cx.notify();
    }

    // ------------------------------------------------------------ reading

    /// Its first page, its next, or (when the chat has changed) all of it
    /// again as far as it had got. Off the UI's thread.
    fn read_chat_media(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let now = cx.background_executor().now();
        let Some(m) = self.chat_media.as_mut().filter(|m| !m.loading) else { return };
        let again = std::mem::take(&mut m.stale) && m.begun;
        if m.begun && !again && m.next.is_none() {
            return;
        }
        m.loading = true;
        m.read_at = Some(now);
        let (seq, group, thread, tab, at) = (m.seq, m.group, m.thread.clone(), m.tab, m.next.clone());
        let read = cx.background_executor().spawn(async move {
            if again {
                client.chat_media_again(&group, thread.as_deref(), tab, at.as_ref())
            } else {
                client.chat_media(&group, thread.as_deref(), tab, at.as_ref(), PAGE)
            }
        });
        cx.spawn(async move |this, cx| {
            let page = read.await;
            let _ = this.update(cx, |this, cx| {
                let Some(m) = this.chat_media.as_mut().filter(|m| m.seq == seq) else { return };
                if again {
                    m.items.clear();
                }
                m.items.extend(page.items.into_iter().map(Arc::new));
                (m.next, m.begun, m.loading) = (page.next, true, false);
                let new = rows(&m.items, tab, crate::local_time::month_label);
                let (old, n) = changed(&m.rows, &new);
                m.list.splice(old, n);
                m.rows = new;
                let stale = m.stale;
                this.viewer_follows_media(cx);
                if stale {
                    this.chat_media_changed(&group, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The chat's messages changed: the open list is read again, now or
    /// once it has rested.
    pub(super) fn chat_media_changed(&mut self, group: &GroupId, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(m) = self.chat_media.as_mut().filter(|m| m.group == *group) else { return };
        let waiting = std::mem::replace(&mut m.stale, true) && !m.loading;
        if m.loading || waiting {
            return;
        }
        let wait = m.read_at.map_or(Duration::ZERO, |t| REST.saturating_sub(now.saturating_duration_since(t)));
        let seq = m.seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                if this.chat_media.as_ref().is_some_and(|m| m.seq == seq && m.stale) {
                    this.read_chat_media(cx);
                }
            });
        })
        .detach();
    }

    // ------------------------------------------------------------ acting

    /// The viewer on the list's own pictures, from this one.
    fn view_chat_media(&mut self, item: &MediaItem, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.chat_media.as_ref() else { return };
        let Some(at) = m.items.iter().position(|i| **i == *item) else { return };
        let items = m.items.iter().filter_map(|i| viewer::Item::listed(i, target(i))).collect();
        self.open_viewer(items, at, window, cx);
        self.viewing.listed = true;
    }

    /// The viewer's Go to message.
    pub(super) fn viewer_goto(&mut self, r: MessageRef, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.chat_media.as_ref().filter(|_| self.viewing.listed).and_then(|m| m.items.iter().find(|i| target(i).as_ref() == Some(&r)).cloned());
        self.close_viewer(cx);
        match from {
            Some(i) => self.go_to_media(&i, window, cx),
            None => self.jump_to(&r, cx),
        }
    }

    /// The viewer came near the end of what the list has: more of it.
    pub(super) fn viewer_wants_more(&mut self, cx: &mut Context<Self>) {
        if self.viewing.listed {
            self.read_chat_media(cx);
        }
    }

    /// The list under the viewer has grown, or lost one that was deleted:
    /// what's shown stays, or, gone, the one that took its place does.
    fn viewer_follows_media(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.chat_media.as_ref().filter(|m| m.tab == Tab::Media && self.viewing.listed) else { return };
        let items = m.items.iter().filter_map(|i| viewer::Item::listed(i, target(i))).collect();
        self.viewer_items(items, cx);
    }

    /// Go to Message: in the chat, or in its thread or post.
    fn go_to_media(&mut self, item: &MediaItem, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = target(item) else { return };
        self.close_chat_media(cx);
        match item.thread.clone() {
            Some(id) => {
                self.open_thread(id, window, cx);
                self.jump_to_quote(r.author.0, r.sent_at, true, cx);
            }
            None => self.jump_to(&r, cx),
        }
    }

    // ------------------------------------------------------------ drawing

    /// The panel's width: less in a window without the room.
    fn media_width(&self) -> f32 {
        WIDTH.min(self.window_width() - 32.)
    }

    pub(super) fn render_chat_media(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Another chat's by now, or another thread's.
        let here = self.selected_gid();
        let thread = self.thread.as_ref().map(|t| t.id.clone());
        let m = self.chat_media.as_ref()?;
        if Some(m.group) != here || (m.thread.is_some() && m.thread != thread) {
            self.close_chat_media(cx);
            return None;
        }
        let (tab, state) = (m.tab, m.list.clone());
        let mut tabs = div().px(px(PAD)).pt_1().flex().gap_4().border_b_1().border_color(t::border());
        for each in Tab::ALL {
            let on = each == tab;
            tabs = tabs.child(
                div()
                    .id(SharedString::from(each.name()))
                    .debug_selector(move || format!("chat-media-{each:?}"))
                    .py_2()
                    .border_b_2()
                    .border_color(if on { t::accent() } else { transparent_black().into() })
                    .text_color(if on { t::text_strong() } else { t::muted() })
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|s| s.text_color(t::text_strong()))
                    .child(each.name())
                    .says_tab(each.name(), on)
                    .on_click(cx.listener(move |this, _, _, cx| this.media_tab(each, cx))),
            );
        }
        let height = (f32::from(title_bar::room(window).size.height) - 190.).clamp(160., 620.);
        Some(
            div()
                .id("chat-media")
                .absolute()
                .top(px(52.))
                .right(px(16.))
                .w(px(self.media_width()))
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .flex()
                .flex_col()
                .occlude()
                .closes(cx.listener(|this, ev: &MouseDownEvent, w, cx| {
                    // Not a press in the viewer or the picker it opened.
                    if this.viewing.open.is_none() && !w.has_active_dialog(cx) {
                        this.closing_press = Some(ev.position);
                        this.close_chat_media(cx);
                    }
                }))
                .aria_label(words::TITLE)
                .child(
                    div()
                        .h(px(48.))
                        .px_4()
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(t::rail())
                        .rounded_t(px(8.))
                        .child(tw::icon("images", px(20.)).text_color(t::muted()))
                        .child(div().flex_1().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(words::TITLE)),
                )
                .child(tabs)
                .child(list(state, cx.processor(|this, ix: usize, w, cx| this.media_row(ix, w, cx))).w_full().h(px(height)))
                .into_any_element(),
        )
    }

    fn media_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((row, tab)) = self.chat_media.as_ref().and_then(|m| Some((m.rows.get(ix)?.clone(), m.tab))) else { return div().into_any_element() };
        match row {
            Row::Month(name) => div()
                .px(px(PAD))
                .pt_3()
                .pb_1p5()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(t::muted())
                .child(SharedString::from(name))
                .into_any_element(),
            Row::Pictures(items) => {
                let tiles: Vec<AnyElement> = items.iter().enumerate().map(|(c, i)| self.media_square(ix * COLUMNS + c, i, window, cx)).collect();
                div().px(px(PAD)).pb(px(GAP)).flex().gap(px(GAP)).children(tiles).into_any_element()
            }
            Row::One(item) => self.media_line(ix, &item, tab, window, cx),
            Row::Foot => self.media_foot(tab, cx),
        }
    }

    /// Below the rest: drawn, there's room for more, so it asks for it.
    fn media_foot(&mut self, tab: Tab, cx: &mut Context<Self>) -> AnyElement {
        let Some(m) = self.chat_media.as_ref() else { return div().into_any_element() };
        let (done, none) = (m.begun && m.next.is_none(), m.items.is_empty());
        if !done && !m.loading {
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| this.read_chat_media(cx));
            });
        }
        let says = |s: &'static str| div().text_center().text_sm().text_color(t::muted()).words(s);
        let icon = match tab {
            Tab::Media => "images",
            Tab::Files => "file-text",
            Tab::Links => "link",
            Tab::Audio => "mic",
        };
        div()
            .debug_selector(move || if done { "chat-media-end".into() } else { "chat-media-loading".into() })
            .w_full()
            .px_6()
            .py_4()
            .when(done && none, |d| d.py_12())
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .when(done && none, |d| {
                d.child(div().size(px(64.)).rounded_full().bg(t::chat()).flex().items_center().justify_center().child(tw::icon(icon, px(32.)).text_color(t::faint())))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(tab.empty()))
            })
            .child(says(if done { words::END } else { words::LOADING }))
            .into_any_element()
    }

    /// Go to Message, Forward and Save, shown over an item under the
    /// pointer.
    fn media_actions(&mut self, ix: usize, item: &MediaItem, group: SharedString, cx: &mut Context<Self>) -> says::Shy {
        let btn = |id: &'static str, icon: &'static str, tip: SharedString| {
            div()
                .id((id, ix))
                .debug_selector(move || format!("{id}-{ix}"))
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(tw::icon(icon, px(16.)).text_color(t::text()))
                .says_tip(tip)
        };
        let (go, fwd) = (item.clone(), target(item).filter(|_| item.can_forward));
        let buttons = div()
            .absolute()
            .top(px(6.))
            .right(px(6.))
            .p_0p5()
            .rounded(px(6.))
            .bg(t::chat())
            .border_1()
            .border_color(t::border())
            .flex()
            .child(btn("media-goto", "message-square-text", words::GO_TO.into()).on_click(cx.listener(move |this, _, w, cx| {
                cx.stop_propagation();
                this.go_to_media(&go, w, cx);
            })))
            .children(fwd.map(|r| {
                btn("media-forward", "forward", guild_core::forward::WORDS.action.into()).on_click(cx.listener(move |this, _, w, cx| {
                    cx.stop_propagation();
                    this.open_forward(r.clone(), w, cx);
                }))
            }))
            .children(item.attachment.clone().map(|a| {
                let src = AttSrc::Remote(a);
                btn("media-save", "download", format!("Save {}", src.name()).into()).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.save_attachment(src.clone(), cx);
                }))
            }));
        says::shy(("media-does", ix), group, buttons)
    }

    /// A photo, a video's first frame or a GIF's: fetched as the chat
    /// itself would, a big video only once it's opened.
    fn media_square(&mut self, ix: usize, item: &Arc<MediaItem>, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(a) = item.attachment.clone() else { return div().into_any_element() };
        let moving = guild_core::media::play_kind(&a);
        let still = guild_core::media::kind(&a) == guild_core::media::Kind::Picture;
        let (picture, length): (Option<ImageSource>, Option<String>) = if still {
            match self.comes(&a).then(|| self.media_thumb(&a, cx)).flatten() {
                Some(Thumb::Ready(p)) => (Some(p.into()), None),
                _ => (None, None),
            }
        } else {
            self.video_still(&a, cx)
        };
        let gif = moving == Some(guild_core::media::Play::Gif) || a.content_type.eq_ignore_ascii_case("image/gif");
        let label = if gif { Some("GIF".to_string()) } else { length };
        let none = picture.is_none();
        let waits = !self.comes(&a);
        let group: SharedString = format!("media-{ix}").into();
        let open = item.clone();
        let (at, place) = (item.sent_at, item.place);
        div()
            .id(("media", ix))
            .debug_selector(move || format!("media-{at}-{place}"))
            .group(group.clone())
            .relative()
            .size(px(tile(self.media_width())))
            .flex_none()
            .rounded(px(4.))
            .overflow_hidden()
            .bg(t::chat())
            .cursor_pointer()
            .children(picture.map(|p| img(p).size_full().object_fit(gpui_kit::ObjectFit::Cover)))
            .when(none, |d| {
                d.child(div().size_full().flex().items_center().justify_center().child(tw::icon(if waits { "arrow-down" } else if still { "image" } else { "film" }, px(32.)).text_color(t::faint())))
            })
            .children(label.map(|l| {
                div()
                    .absolute()
                    .bottom(px(6.))
                    .left(px(6.))
                    .px_1()
                    .rounded(px(4.))
                    .bg(rgba(0x000000aa))
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .child(SharedString::from(l))
            }))
            .child(self.media_actions(ix, item, group, cx))
            .says_tip(words::line(Some(a.size), &item.author_name, crate::local_time::local(at), crate::local_time::local(crate::local_time::now_ms()), crate::local_time::clock24()))
            .on_click(cx.listener(move |this, _, w, cx| this.view_chat_media(&open, w, cx)))
            .into_any_element()
    }

    /// A file, a link or a recording, a line each.
    fn media_line(&mut self, ix: usize, item: &Arc<MediaItem>, tab: Tab, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let under = {
            let size = item.attachment.as_ref().map(|a| a.size);
            words::line(size, &item.author_name, crate::local_time::local(item.sent_at), crate::local_time::local(crate::local_time::now_ms()), crate::local_time::clock24())
        };
        let group: SharedString = format!("media-{ix}").into();
        let (at, place) = (item.sent_at, item.place);
        let row = div()
            .id(("media", ix))
            .debug_selector(move || format!("media-{at}-{place}"))
            .group(group.clone())
            .relative()
            .w_full()
            .px(px(PAD))
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .hover(|s| s.bg(t::hover()));
        let lead = |el: AnyElement| div().size(px(44.)).flex_none().rounded(px(6.)).overflow_hidden().bg(t::chat()).flex().items_center().justify_center().child(el);
        let text = |title: &str, under: String| {
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(div().text_color(t::link()).child(tw::line(title, px(16.))))
                .child(div().text_xs().text_color(t::muted()).child(tw::line(&under, px(14.))))
        };
        let actions = self.media_actions(ix, item, group, cx);
        if let Some(l) = item.link.clone() {
            let picture = l.image.as_ref().and_then(|a| match self.media_thumb(a, cx) {
                Some(Thumb::Ready(p)) => Some(p),
                _ => None,
            });
            let lead = lead(match picture {
                Some(p) => img(p).size_full().object_fit(gpui_kit::ObjectFit::Cover).into_any_element(),
                None => tw::icon("link", px(20.)).text_color(t::muted()).into_any_element(),
            });
            let url = l.url.clone();
            return row
                .cursor_pointer()
                .child(lead)
                .child(text(&l.title, if l.host.is_empty() { under } else { format!("{} · {under}", l.host) }))
                .child(actions)
                .tooltip_text(l.url.clone())
                .says_row(Role::Link, guild_core::spoken::line([l.title.clone(), l.host.clone()]))
                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
                .into_any_element();
        }
        let Some(a) = item.attachment.clone() else { return div().into_any_element() };
        let src = AttSrc::Remote(a.clone());
        if let (guild_core::media::Kind::Voice, Some(r)) = (guild_core::media::kind(&a), target(item)) {
            return row
                .child(div().flex_1().min_w(px(0.)).flex().flex_col().gap_1().child(self.render_voice(ix, src, r, cx)).child(div().text_xs().text_color(t::muted()).child(tw::line(&under, px(14.)))))
                .child(actions)
                .into_any_element();
        }
        let icon = if tab == Tab::Audio { "music" } else { "file-text" };
        row.cursor_pointer()
            .child(lead(tw::icon(icon, px(22.)).text_color(t::muted()).into_any_element()))
            .child(text(&src.name(), under))
            .child(actions)
            .says(src.name())
            // As a file's in the chat: saved.
            .on_click(cx.listener(move |this, _, _, cx| this.save_attachment(src.clone(), cx)))
            .into_any_element()
    }

    // ------------------------------------------------------------ the shots

    #[allow(dead_code)]
    pub fn debug_server_ids(&self) -> Vec<String> {
        self.servers.iter().map(|s| s.id.clone()).filter(|id| id != HOME).collect()
    }

    /// The open chat's list, on `tab`.
    #[allow(dead_code)]
    pub fn debug_chat_media(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.open_chat_media(None, cx);
        self.media_tab(tab, cx);
    }

    /// Whether the open list has read its first page.
    #[allow(dead_code)]
    pub fn debug_chat_media_read(&self) -> bool {
        self.chat_media.as_ref().is_some_and(|m| m.begun && !m.loading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn item(at: u64) -> Arc<MediaItem> {
        Arc::new(MediaItem { group: "g".into(), author: "a".into(), author_name: "Ada".into(), is_me: false, sent_at: at, place: 0, thread: None, attachment: None, link: None, can_forward: true })
    }

    /// Tens by the "month" they're in.
    fn laid(ats: &[u64], tab: Tab) -> Vec<Row> {
        rows(&ats.iter().map(|a| item(*a)).collect::<Vec<_>>(), tab, |at| format!("m{}", at / 10))
    }

    #[test]
    fn pictures_in_rows_by_month_and_the_rest_in_lines() {
        let got = laid(&[25, 24, 23, 22, 21, 9, 8], Tab::Media);
        let pics = |a: &[u64]| Row::Pictures(a.iter().map(|a| item(*a)).collect());
        assert_eq!(got, [Row::Month("m2".into()), pics(&[25, 24, 23, 22]), pics(&[21]), Row::Month("m0".into()), pics(&[9, 8]), Row::Foot]);
        assert_eq!(laid(&[25, 9], Tab::Files), [Row::One(item(25)), Row::One(item(9)), Row::Foot]);
        assert_eq!(laid(&[], Tab::Media), [Row::Foot]);
    }

    /// Only the rows that differ change, so the list doesn't move.
    #[test]
    fn a_change_touches_only_its_rows() {
        let old = laid(&[25, 24, 9, 8], Tab::Media);
        // More of it: the last row fills up, and one comes.
        assert_eq!(changed(&old, &laid(&[25, 24, 9, 8, 7, 6, 5], Tab::Media)), (3..4, 2));
        // One deleted from the newest month.
        assert_eq!(changed(&old, &laid(&[24, 9, 8], Tab::Media)), (1..2, 1));
        assert_eq!(changed(&old, &old.clone()), (5..5, 0));
        assert_eq!(changed(&old, &laid(&[], Tab::Media)), (0..4, 0));
    }
}
