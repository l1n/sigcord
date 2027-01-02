//! Discord's keyboard navigation: the quick switcher (⌘K, Ctrl+K
//! elsewhere), the inbox (Ctrl/⌘+I), back and forward through the chats
//! visited (Ctrl/⌘+[ and ]), Alt+↑/↓ through channels (with Shift, unread
//! ones; with Ctrl/⌘+Shift, ones that mention us), Ctrl/⌘+Alt+↑/↓ through
//! servers, Esc and Shift+Esc to mark read, ↑ in an empty composer to edit
//! your last message, Ctrl/⌘+Shift+U to upload, Ctrl/⌘+E, G and S for the
//! composer's emoji, GIF and sticker pickers, Ctrl/⌘+P, F and U for pins,
//! search and the member list, Page Up/Down through the messages (with
//! Shift, to the oldest unread), Ctrl/⌘+Shift+M (mute), Ctrl/⌘+Shift+D
//! (deafen) and Ctrl/⌘+Enter in calls, Ctrl/⌘+Shift+L for the debug log
//! (debug_log.rs: the phone's shake, on a computer),
//! and Ctrl/⌘+/ for the list of them. Typing with nothing focused types in
//! the composer, and Tab goes there. What the keys do on a control is in
//! by_keyboard.rs.
//!
//! Keys are caught before GPUI's key bindings (an interceptor), so they
//! work wherever focus is, even on nothing, and win over the text box's own
//! bindings for the same keys (⌘⌥↑ adds a cursor there). [`route`] decides
//! from what has focus whether a key is ours or the text field's: plain
//! keys a field uses (↑, Esc) stay the field's.

use super::*;
use gpui_kit::component::WindowExt as _;
use guild_core::tr;

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    /// Open the quick switcher, or close it.
    ToggleSwitcher,
    /// In the switcher: move the selection, go there, or close it.
    Select(isize),
    Pick,
    CloseSwitcher,
    /// Open the inbox of recent mentions, or close it.
    ToggleInbox,
    CloseInbox,
    /// Close the chat's photos, files and links.
    CloseMedia,
    /// Back or forward through the chats visited.
    History { back: bool },
    /// The previous or next channel in the list; `unread`: only unread ones.
    Channel { forward: bool, unread: bool },
    /// The previous or next channel that mentions us.
    MentionChannel { forward: bool },
    Server { forward: bool },
    CancelReply,
    MarkChannelRead,
    MarkServerRead,
    EditLast,
    Upload,
    Shortcuts,
    /// One of the composer's pickers, opened or closed.
    Picker(Pick),
    TogglePins,
    /// Into the header's search box.
    Search,
    ToggleMembers,
    /// The messages up or down a page.
    Page { up: bool },
    /// To the first message that was unread (the NEW line).
    OldestUnread,
    /// Our microphone, in the call we're in.
    ToggleMute,
    /// Deafen or undeafen, in the call we're in.
    ToggleDeafen,
    /// Answer the call ringing us.
    AnswerCall,
    /// The debug log, in a dialog of its own (debug_log.rs).
    DebugLog,
    /// Typed with nothing focused: into the composer, with this.
    Type(char),
    FocusComposer,
    /// Ctrl/⌘+V with nothing focused: a paste into the composer, files and
    /// pictures too (app/paste.rs).
    Paste,
    /// To the next part of the window, or the one before (by_keyboard.rs).
    Part { forward: bool },
    /// To the next control: past a message's own buttons; to any; and round
    /// an open menu.
    Step { forward: bool },
    Leave { forward: bool },
    Around { forward: bool },
    /// The handle with the keyboard (pane_handle.rs), left or right.
    Widen { right: bool },
    /// What a right click opens on the control with the keyboard.
    Menu,
}

/// The composer's pickers the keys open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Emoji,
    Gif,
    Sticker,
}

/// What has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// No text field (nothing, a list, a field no longer on screen).
    Nothing,
    /// The channel's composer: whether it's empty, and whether its
    /// @-mention or command list is open (it takes ↑, ↓ and Esc).
    Composer { empty: bool, popup: bool },
    /// The quick switcher's box.
    Switcher,
    /// Any other text field: search, an edit, a thread's composer.
    Field,
    /// A button, a channel, a message: whatever has a line round it.
    Control,
}

#[derive(Clone, Copy, Debug)]
pub struct KeyState {
    /// ⌘ is the command key (else Ctrl).
    pub mac: bool,
    pub focus: Focus,
    /// A reply is waiting above the composer (Esc drops it first).
    pub reply: bool,
    /// A dialog is open: it has the keyboard.
    pub dialog: bool,
    /// The inbox is open (Esc closes it first).
    pub inbox: bool,
    /// The chat's photos, files and links are (chat_media.rs), likewise.
    pub media: bool,
    /// The composer is on screen and we may post (typing goes there).
    pub composer: bool,
    /// We're in a call (placed, answered, or a group's), and a call is
    /// ringing us.
    pub call: bool,
    pub ringing: bool,
    /// The composer's open picker has the keyboard (its search box, or a tab
    /// or button in it): its own key shuts it, another's switches, as in
    /// Discord.
    pub picker: bool,
    /// The open thread's composer has the keyboard: the pickers' keys open
    /// its.
    pub thread: bool,
    /// The keyboard is in an open menu or panel (popup.rs).
    pub popup: bool,
    /// It's on the handle of the sidebar or another pane.
    pub handle: bool,
}

/// Which of our keys `k` is, if any.
pub fn route(k: &Keystroke, st: &KeyState) -> Option<Nav> {
    if st.dialog {
        return None;
    }
    let m = &k.modifiers;
    // ⌘ on a Mac, Ctrl elsewhere; never both, never with Fn.
    let cmd = (if st.mac { m.platform && !m.control } else { m.control && !m.platform }) && !m.function;
    let plain = !m.control && !m.alt && !m.platform && !m.function;
    let key = k.key.as_str();
    // These work wherever focus is, as in Discord.
    if cmd && !m.alt && !m.shift && key == "k" {
        return Some(Nav::ToggleSwitcher);
    }
    if cmd && !m.alt && !m.shift && key == "i" {
        return Some(Nav::ToggleInbox);
    }
    // "/" may need Shift on some layouts.
    if cmd && !m.alt && (key == "/" || k.key_char.as_deref() == Some("/")) {
        return Some(Nav::Shortcuts);
    }
    // L for log. No text field has a use for it.
    if cmd && m.shift && !m.alt && key == "l" {
        return Some(Nav::DebugLog);
    }
    if st.focus == Focus::Switcher {
        return match key {
            "up" if plain && !m.shift => Some(Nav::Select(-1)),
            "down" if plain && !m.shift => Some(Nav::Select(1)),
            "tab" if plain => Some(Nav::Select(if m.shift { -1 } else { 1 })),
            "enter" if plain && !m.shift => Some(Nav::Pick),
            "escape" if plain && !m.shift => Some(Nav::CloseSwitcher),
            // Everything else types in its box.
            _ => None,
        };
    }
    // As a browser's back and forward, even while typing.
    if cmd && !m.alt && !m.shift && (key == "[" || key == "]") {
        return Some(Nav::History { back: key == "[" });
    }
    // Calls, wherever focus is; with no call they stay the field's keys.
    if cmd && m.shift && !m.alt && key == "m" && st.call {
        return Some(Nav::ToggleMute);
    }
    if cmd && m.shift && !m.alt && key == "d" && st.call {
        return Some(Nav::ToggleDeafen);
    }
    if cmd && !m.shift && !m.alt && key == "enter" && st.ringing {
        return Some(Nav::AnswerCall);
    }
    if cmd && !m.alt && !m.shift {
        match key {
            "p" => return Some(Nav::TogglePins),
            "f" => return Some(Nav::Search),
            "u" => return Some(Nav::ToggleMembers),
            _ => {}
        }
    }
    // The composer's pickers fill the composer: not from another field
    // (but from an open one of theirs). A thread's fill its own.
    let composing = matches!(st.focus, Focus::Nothing | Focus::Composer { .. }) || (st.focus == Focus::Control && !st.popup);
    if cmd && !m.alt && !m.shift && (st.thread || st.picker || (composing && st.composer)) {
        match key {
            "e" => return Some(Nav::Picker(Pick::Emoji)),
            "g" => return Some(Nav::Picker(Pick::Gif)),
            "s" => return Some(Nav::Picker(Pick::Sticker)),
            _ => {}
        }
    }
    // Page Up/Down scroll the messages even while typing; another field
    // (a thread's composer, an edit) keeps them.
    if (key == "pageup" || key == "pagedown") && plain && composing {
        return match (key == "pageup", m.shift) {
            (up, false) => Some(Nav::Page { up }),
            (true, true) => Some(Nav::OldestUnread),
            (false, true) => None,
        };
    }
    if let Some(nav) = super::by_keyboard::route(k, st) {
        return Some(nav);
    }
    if key == "up" || key == "down" {
        let forward = key == "down";
        if m.alt && !m.control && !m.platform && !m.function {
            return Some(Nav::Channel { forward, unread: m.shift });
        }
        if m.alt && cmd && !m.shift {
            return Some(Nav::Server { forward });
        }
        if m.alt && cmd && m.shift {
            return Some(Nav::MentionChannel { forward });
        }
        // ↑ edits our last message only from an empty composer: otherwise
        // it moves the cursor, or the @-mention list.
        if key == "up" && plain && !m.shift && st.focus == (Focus::Composer { empty: true, popup: false }) {
            return Some(Nav::EditLast);
        }
        return None;
    }
    if cmd && m.shift && !m.alt && key == "u" && st.focus != Focus::Field {
        return Some(Nav::Upload);
    }
    if key == "escape" && plain {
        return match st.focus {
            // Search clears itself, an edit is cancelled, a list closes.
            Focus::Field | Focus::Composer { popup: true, .. } => None,
            // Closes itself.
            Focus::Control if st.popup => None,
            _ if m.shift => Some(Nav::MarkServerRead),
            _ if st.inbox => Some(Nav::CloseInbox),
            _ if st.media => Some(Nav::CloseMedia),
            _ if st.reply => Some(Nav::CancelReply),
            _ => Some(Nav::MarkChannelRead),
        };
    }
    // Nothing focused (just opened, a thread closed): a paste goes to the
    // composer too, as in Discord.
    let nothing = st.focus == Focus::Nothing || (st.focus == Focus::Control && !st.popup);
    if nothing && st.composer && cmd && !m.alt && !m.shift && key == "v" {
        return Some(Nav::Paste);
    }
    // Nothing focused: typing goes to the composer, as in Discord, and Tab
    // goes there.
    if nothing && st.composer && !m.control && !m.alt && !m.platform && !m.function {
        if key == "tab" && !m.shift && st.focus == Focus::Nothing {
            return Some(Nav::FocusComposer);
        }
        return printable(k).map(Nav::Type);
    }
    None
}

/// The one printable character a key types, if it types one. Not a space:
/// that's no reason to jump into the composer.
fn printable(k: &Keystroke) -> Option<char> {
    let mut chars = k.key_char.as_deref()?.chars();
    let c = chars.next()?;
    (chars.next().is_none() && !c.is_control() && !c.is_whitespace()).then_some(c)
}

/// The chat Alt+↑/↓ goes to from `current`, wrapping round: the next one in
/// `list` (group, unread), or the next unread one. None if there's nowhere
/// else to go.
pub fn step(list: &[(String, bool)], current: Option<&str>, forward: bool, unread: bool) -> Option<String> {
    let n = list.len();
    if n == 0 {
        return None;
    }
    let at = current.and_then(|c| list.iter().position(|(g, _)| g == c));
    (1..=n)
        .map(|i| match at {
            Some(a) if forward => (a + i) % n,
            Some(a) => (a + n - i % n) % n,
            // Nothing open: the first (or last) is one step away.
            None if forward => (i - 1) % n,
            None => (n - i % n) % n,
        })
        .map(|ix| &list[ix])
        .find(|(g, u)| (!unread || *u) && Some(g.as_str()) != current)
        .map(|(g, _)| g.clone())
}

/// Which channels Alt+↑/↓ (and its Shift and Ctrl/⌘ forms) stop at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Only {
    All,
    Unread,
    Mentions,
}

/// Overlap kept between pages, so the line read last stays in view.
const PAGE_OVERLAP: f32 = 48.;

/// Where Page Up/Down leaves the messages: `y` is the list's offset (0 at
/// the top, `-max` at the bottom), a screen (`view`) less a little each way.
pub fn page_to(y: f32, max: f32, view: f32, up: bool) -> f32 {
    let page = (view - PAGE_OVERLAP).max(view / 2.).max(0.);
    let y = if up { y + page } else { y - page };
    y.clamp(-max.max(0.), 0.)
}

/// Keys as Discord's shortcut list shows them, for this platform.
pub(super) fn chord(mac: bool, keys: &[&str]) -> String {
    keys.iter()
        .map(|k| match (*k, mac) {
            ("cmd", true) => "⌘",
            ("cmd", false) => tr!("Ctrl", in "a key, as it's called on the keyboard"),
            ("alt", true) => "⌥",
            ("alt", false) => tr!("Alt", in "a key, as it's called on the keyboard"),
            ("shift", true) => "⇧",
            ("shift", false) => tr!("Shift", in "a key, as it's called on the keyboard"),
            ("up", _) => "↑",
            ("down", _) => "↓",
            ("esc", _) => tr!("Esc", in "a key, as it's called on the keyboard"),
            ("enter", true) => "↩",
            ("enter", false) => tr!("Enter", in "a key, as it's called on the keyboard"),
            ("pageup", _) => tr!("Page Up", in "a key, as it's called on the keyboard"),
            ("pagedown", _) => tr!("Page Down", in "a key, as it's called on the keyboard"),
            ("tab", _) => tr!("Tab", in "a key, as it's called on the keyboard"),
            ("[", _) => "[",
            ("]", _) => "]",
            (k, _) => k,
        })
        .collect::<Vec<_>>()
        .join(if mac { "" } else { "+" })
}

/// The shortcuts list (Ctrl/⌘+/): what each does, and its keys.
pub fn shortcuts(mac: bool) -> Vec<(&'static str, String)> {
    vec![
        (tr!("Find or start a conversation"), chord(mac, &["cmd", "K"])),
        (tr!("Previous or next channel"), format!("{} / {}", chord(mac, &["alt", "up"]), chord(mac, &["alt", "down"]))),
        (tr!("Previous or next unread channel"), format!("{} / {}", chord(mac, &["alt", "shift", "up"]), chord(mac, &["alt", "shift", "down"]))),
        (tr!("Previous or next server"), format!("{} / {}", chord(mac, &["cmd", "alt", "up"]), chord(mac, &["cmd", "alt", "down"]))),
        (tr!("Previous or next channel with a mention"), format!("{} / {}", chord(mac, &["cmd", "alt", "shift", "up"]), chord(mac, &["cmd", "alt", "shift", "down"]))),
        (tr!("Back or forward through chats"), format!("{} / {}", chord(mac, &["cmd", "["]), chord(mac, &["cmd", "]"]))),
        (tr!("Open the inbox (recent mentions)"), chord(mac, &["cmd", "I"])),
        (guild_core::app_words::PINNED_MESSAGES.text(), chord(mac, &["cmd", "P"])),
        (tr!("Search", in "the list of keyboard shortcuts: into the search box"), chord(mac, &["cmd", "F"])),
        (tr!("Show or hide the member list"), chord(mac, &["cmd", "U"])),
        (tr!("Scroll the chat up or down"), format!("{} / {}", chord(mac, &["pageup"]), chord(mac, &["pagedown"]))),
        (tr!("Jump to the oldest unread message"), chord(mac, &["shift", "pageup"])),
        (tr!("Mark channel read"), chord(mac, &["esc"])),
        (tr!("Mark server read"), chord(mac, &["shift", "esc"])),
        (tr!("Type a message (from anywhere)"), tr!("Start typing, or Tab", in "the keys that do it: type a message").to_string()),
        (tr!("Edit your last message"), tr!("{keys} (in an empty message box)", in "the keys that do it: edit your last message", keys = chord(mac, &["up"]))),
        (tr!("Emoji picker", in "the list of keyboard shortcuts"), chord(mac, &["cmd", "E"])),
        (tr!("GIF picker", in "the list of keyboard shortcuts"), chord(mac, &["cmd", "G"])),
        (tr!("Sticker picker (in a server)"), chord(mac, &["cmd", "S"])),
        (tr!("Upload a file", in "the list of keyboard shortcuts"), chord(mac, &["cmd", "shift", "U"])),
        (tr!("Paste a picture or copied files"), chord(mac, &["cmd", "V"])),
        (tr!("Mute or unmute yourself (in a call)"), chord(mac, &["cmd", "shift", "M"])),
        (tr!("Deafen or undeafen yourself (in a call)"), chord(mac, &["cmd", "shift", "D"])),
        (tr!("Answer an incoming call"), chord(mac, &["cmd", "enter"])),
        (tr!("Next or previous part of the window"), format!("F6 / {}", chord(mac, &["shift", "F6"]))),
        (tr!("Next or previous button"), format!("{} / {}", chord(mac, &["tab"]), chord(mac, &["shift", "tab"]))),
        (tr!("Next or previous message or channel (on one)"), format!("{} / {}", chord(mac, &["down"]), chord(mac, &["up"]))),
        (tr!("What a right click opens"), if mac { "⌃↩".to_string() } else { chord(mac, &["shift", "F10"]) }),
        (guild_core::zoom::SHORTCUT.text(), format!("{} / {}", chord(mac, &["cmd", "+"]), chord(mac, &["cmd", "−"]))),
        (guild_core::zoom::SHORTCUT_ACTUAL.text(), chord(mac, &["cmd", "0"])),
        (guild_core::debug_log_words::PAGE.title.text(), chord(mac, &["cmd", "shift", "L"])),
        (tr!("Show these shortcuts"), chord(mac, &["cmd", "/"])),
    ]
}

/// Discord's navigation state: the switcher, where we've been (core keeps
/// the switcher's recents: `Client::note_visit`), the inbox, the keys.
#[derive(Default)]
pub struct NavState {
    pub(super) switcher: Option<super::switcher::Switcher>,
    /// Back and forward (history.rs), and how deep in a `go_to` we are.
    pub(super) history: super::history::History,
    pub(super) going: u32,
    pub(super) inbox: Option<super::inbox::Inbox>,
    keys: Option<Subscription>,
    pub(super) by_keyboard: super::by_keyboard::ByKeyboard,
    /// The member list put away (Ctrl/⌘+U, or the header's button).
    pub(super) members_hidden: bool,
    /// What gives way in a narrow window (narrow.rs).
    pub(super) narrow: super::narrow::Narrow,
    /// The composer was drawn at the last frame, and we may post there.
    pub(super) composer_live: bool,
    /// Where each channel was scrolled to (spots.rs).
    pub(super) spots: super::spots::Spots,
    /// The open pins' and forum's rows (long.rs).
    pub(super) pins: Option<super::long::Long>,
    pub(super) posts: Option<super::long::Long>,
}

impl GuildApp {
    /// Catch our keys in this window before anything else sees them.
    pub(super) fn watch_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.bind_keys(crate::popup::keys());
        let me = cx.entity().downgrade();
        let win = window.window_handle();
        self.nav.keys = Some(cx.intercept_keystrokes(move |ev, window, cx| {
            if window.window_handle() != win || ev.input_preference == InputPreference::CharacterInput {
                return;
            }
            // Behind App lock there's nothing for a key to do.
            if crate::app_lock::locked() {
                return;
            }
            let Some(app) = me.upgrade() else { return };
            // A picture, a story or a pack over everything: Tab stays in it.
            let code = app.read(cx).code_here.clone();
            let over = code.is_some() || app.read(cx).viewing.open.is_some() || app.read(cx).stories.open.is_some() || app.read(cx).stickers.pack_open();
            if over && ev.keystroke.key == "tab" && !ev.keystroke.modifiers.control && !ev.keystroke.modifiers.alt && !ev.keystroke.modifiers.platform {
                cx.stop_propagation();
                return crate::popup::step(!ev.keystroke.modifiers.shift, window, cx);
            }
            // A link code from the phone (code_here.rs) has the rest while
            // it's here: Esc closes it, and nothing types under it.
            if let Some(code) = code {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    code.update(cx, |c, cx| c.close(window, cx));
                }
                return;
            }
            // The image viewer has the keyboard while it's open (viewer.rs):
            // its keys, and none of ours.
            if app.read(cx).viewing.open.is_some() {
                if let Some(k) = super::viewer::key(&ev.keystroke, cfg!(target_os = "macos")) {
                    cx.stop_propagation();
                    app.update(cx, |this, cx| this.viewer_key(k, window, cx));
                }
                return;
            }
            // So do the stories (stories/): Esc, ← →, Space.
            if app.read(cx).stories.open.is_some() {
                let in_field = ev.context_stack.iter().any(|c| c.contains("Input"));
                if let Some(k) = super::stories::key(&ev.keystroke, in_field) {
                    cx.stop_propagation();
                    app.update(cx, |this, cx| this.stories_key(k, window, cx));
                }
                return;
            }
            // An open sticker pack (stickers.rs) closes on Esc.
            if app.read(cx).stickers.pack_open() && ev.keystroke.key == "escape" {
                cx.stop_propagation();
                app.update(cx, |this, cx| this.close_sticker_pack(cx));
                return;
            }
            // So does a voice message being recorded (voice_rec.rs), unsent,
            // as in Signal Desktop.
            if app.read(cx).voice_rec.is_recording() && ev.keystroke.key == "escape" {
                cx.stop_propagation();
                app.update(cx, |this, cx| this.voice_escape(cx));
                return;
            }
            let dialog = window.has_active_dialog(cx) || window.has_active_sheet(cx);
            // A field still focused but no longer on screen isn't in the
            // context stack: nothing has the keyboard then.
            let in_field = ev.context_stack.iter().any(|c| c.contains("Input"));
            // The friend map's: Esc closes what's open on it, then it; ← →
            // go from friend to friend.
            let map = app.read(cx).map.clone().filter(|_| !dialog && app.read(cx).nothing_over_map());
            if let Some((map, k)) = map.zip(crate::friend_map::key(&ev.keystroke, in_field)) {
                cx.stop_propagation();
                if !map.update(cx, |m, cx| m.press_key(k, in_field, window, cx)) {
                    app.update(cx, |this, cx| this.leave_map(cx));
                }
                return;
            }
            let popup = ev.context_stack.iter().any(|c| c.contains(crate::popup::CONTEXT));
            let control = !in_field && (popup || ev.context_stack.iter().any(|c| c.contains(super::PART)));
            let st = app.read(cx).key_state(dialog, in_field, control, popup, window, cx);
            let Some(nav) = route(&ev.keystroke, &st) else { return };
            cx.stop_propagation();
            app.update(cx, |this, cx| this.do_nav(nav, window, cx));
        }));
    }

    fn key_state(&self, dialog: bool, in_field: bool, control: bool, popup: bool, window: &Window, cx: &App) -> KeyState {
        let switcher = self.nav.switcher.as_ref().is_some_and(|s| s.input.read(cx).focus_handle(cx).is_focused(window));
        let focus = if control {
            Focus::Control
        } else if !in_field {
            Focus::Nothing
        } else if switcher {
            Focus::Switcher
        } else if self.composer.read(cx).focus_handle(cx).is_focused(window) {
            Focus::Composer { empty: self.composer.read(cx).value().is_empty(), popup: self.list_open(&ListsIn::Chat) }
        } else {
            Focus::Field
        };
        // A 1:1 call counts once we've placed or answered it; until then
        // it's ringing (core's card).
        let call = self.call.state.direct.holds_mic() || self.call.state.live.is_some();
        let ringing = self.call.state.card().is_some();
        // `popup`: not every one opens in a search box. The GIFs' has none
        // on Favourites, nor without a GIPHY key.
        let picker = match self.composer_picker {
            Some(ComposerPicker::Emoji(_)) => popup || self.emoji_search.has_keyboard(window, cx),
            Some(ComposerPicker::Gifs(_)) => popup || self.gif.has_keyboard(window, cx),
            Some(ComposerPicker::Stickers(_)) => popup || self.stickers.has_keyboard(window, cx),
            Some(ComposerPicker::Plus(_)) | None => false,
        };
        KeyState { mac: cfg!(target_os = "macos"), focus, reply: self.reply.is_some(), dialog, inbox: self.nav.inbox.is_some(), media: self.chat_media.is_some(), composer: self.nav.composer_live, call, ringing, picker, thread: self.thread_box_focused(window, cx), popup, handle: pane_handle::focused(window).is_some() }
    }

    /// The open thread's composer has the keyboard.
    fn thread_box_focused(&self, window: &Window, cx: &App) -> bool {
        self.thread.as_ref().is_some_and(|t| t.composer.read(cx).focus_handle(cx).is_focused(window))
    }

    pub(super) fn do_nav(&mut self, nav: Nav, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(map) = self.map.clone() {
            match nav {
                Nav::Search => {
                    self.close_switcher(window, cx);
                    return map.update(cx, |m, cx| m.focus_search(window, cx));
                }
                // The chat's, which isn't in sight.
                Nav::TogglePins | Nav::ToggleMembers | Nav::Upload | Nav::Picker(_) | Nav::Page { .. } | Nav::OldestUnread | Nav::MarkChannelRead | Nav::MarkServerRead | Nav::CancelReply | Nav::EditLast | Nav::Paste | Nav::Type(_) | Nav::FocusComposer => return,
                _ => {}
            }
        }
        match nav {
            Nav::ToggleSwitcher => {
                if self.nav.switcher.is_some() {
                    self.close_switcher(window, cx)
                } else {
                    self.open_switcher(window, cx)
                }
            }
            Nav::Select(by) => self.move_switcher(by, cx),
            Nav::Pick => self.pick_switcher(None, window, cx),
            Nav::CloseSwitcher => self.close_switcher(window, cx),
            Nav::ToggleInbox => {
                self.close_switcher(window, cx);
                self.toggle_inbox(cx);
            }
            Nav::CloseInbox => self.close_inbox(cx),
            Nav::CloseMedia => self.close_chat_media(cx),
            Nav::History { back } => self.go_history(back, window, cx),
            Nav::Channel { forward, unread } => self.step_channel(forward, if unread { Only::Unread } else { Only::All }, cx),
            Nav::MentionChannel { forward } => self.step_channel(forward, Only::Mentions, cx),
            Nav::Server { forward } => {
                let ids: Vec<(String, bool)> = self.servers.iter().map(|s| (s.id.clone(), false)).collect();
                if let Some(id) = step(&ids, Some(&self.selected_server), forward, false) {
                    self.select_server(id, cx);
                }
            }
            Nav::CancelReply => {
                self.reply = None;
                cx.notify();
            }
            // Discord's Esc: read, and the unread bar goes.
            Nav::MarkChannelRead => self.dismiss_unread(cx),
            Nav::MarkServerRead => self.mark_server_read(cx),
            Nav::EditLast => self.edit_last(window, cx),
            Nav::Upload => {
                if self.can_upload() {
                    self.pick_files(paste::Stage::Channel, cx);
                }
            }
            Nav::Shortcuts => self.show_shortcuts(window, cx),
            Nav::DebugLog => self.open_debug_log(window, cx),
            Nav::Picker(p) => self.toggle_picker_key(p, window, cx),
            Nav::TogglePins => {
                if self.current_channel().is_some() && !self.call_view_open() {
                    // As the header's pin button.
                    self.close_chat_media(cx);
                    self.pins_open = !self.pins_open;
                    self.threads_open = false;
                    self.nav.inbox = None;
                    cx.notify();
                }
            }
            Nav::Search => {
                // The box is in the chat's header: not there in a call view.
                if self.current_channel().is_some() && !self.call_view_open() {
                    self.close_switcher(window, cx);
                    self.uncover_chat(cx);
                    self.search_input.update(cx, |s, cx| s.focus(window, cx));
                    cx.notify();
                }
            }
            Nav::ToggleMembers => {
                if self.selected_server != HOME {
                    self.toggle_members(cx);
                }
            }
            Nav::Page { up } => self.scroll_page(up, cx),
            Nav::OldestUnread => self.jump_to_oldest_unread(cx),
            Nav::ToggleMute => {
                if self.call.state.direct.holds_mic() || self.call.state.live.is_some() {
                    self.toggle_call_mute(cx);
                }
            }
            Nav::ToggleDeafen => self.toggle_deafen(cx),
            Nav::AnswerCall => match self.call.state.card() {
                // The card on top: a 1:1 call goes before a group's ring.
                Some(guild_core::calls::Card::Incoming) => self.accept_call(cx),
                Some(guild_core::calls::Card::Ring) => {
                    if let Some(g) = self.call.state.ring_card().map(|r| r.group) {
                        self.answer_ring(g, cx);
                    }
                }
                None => {}
            },
            Nav::Type(c) => {
                self.composer.update(cx, |s, cx| {
                    s.focus(window, cx);
                    s.insert(c.to_string(), window, cx);
                });
                // As the composer's own Change: typing, and the / and @ lists.
                self.typed(cx);
                self.update_lists(ListsIn::Chat, cx);
                cx.notify();
            }
            Nav::Part { forward } => self.go_part(forward, window, cx),
            Nav::Step { forward } => self.step_control(forward, window, cx),
            Nav::Leave { forward } => {
                if forward { window.focus_next(cx) } else { window.focus_prev(cx) }
            }
            Nav::Around { forward } => crate::popup::step(forward, window, cx),
            Nav::Widen { right } => self.handle_by_key(right, window, cx),
            Nav::Menu => self.menu_by_key(window, cx),
            Nav::FocusComposer => {
                self.composer.update(cx, |s, cx| s.focus(window, cx));
                cx.notify();
            }
            Nav::Paste => {
                // The input's own Paste, so its hook sees it as a ⌘V there.
                self.composer.update(cx, |s, cx| s.focus(window, cx));
                window.dispatch_action(Box::new(gpui_kit::component::input::Paste), cx);
                cx.notify();
            }
        }
    }

    /// Ctrl/⌘+E, G or S: that picker opens over the box with the keyboard,
    /// a thread's or the chat's, or closes if open.
    fn toggle_picker_key(&mut self, p: Pick, window: &Window, cx: &mut Context<Self>) {
        let at = match self.composer_picker {
            Some(open) => open.at(),
            None if self.thread_box_focused(window, cx) => paste::Stage::Thread,
            None => paste::Stage::Channel,
        };
        // What goes at once waits for slowmode: the message says how long.
        let group = if at == paste::Stage::Thread { self.thread.as_ref().map(|t| t.group.clone()) } else { self.selected_group.clone() };
        if p != Pick::Emoji && !self.may_send_now(at) && group.is_some_and(|g| self.slowmode_holds(&g, cx)) {
            return;
        }
        self.composer_picker_closed = None;
        self.toggle_composer_picker(match p {
            Pick::Emoji => ComposerPicker::Emoji(at),
            Pick::Gif => ComposerPicker::Gifs(at),
            Pick::Sticker => ComposerPicker::Stickers(at),
        });
        cx.notify();
    }

    /// Page Up/Down: the messages a screen up or down. At the top, more
    /// history, as scrolling there does.
    fn scroll_page(&mut self, up: bool, cx: &mut Context<Self>) {
        // No message list on screen (a forum, a gate): nothing to scroll.
        if self.nav.spots.drawn.is_none() || self.nav.spots.drawn != self.selected_group {
            return;
        }
        let (off, max, view) = (self.scroll.offset(), self.scroll.max_offset(), self.scroll.bounds());
        let y = page_to(f32::from(off.y), f32::from(max.y), f32::from(view.size.height), up);
        self.scroll.set_offset(point(off.x, px(y)));
        if up && y >= -8. {
            self.at_top(cx);
        }
        cx.notify();
    }

    /// Shift+Page Up: to the first unread message, the NEW line's (or,
    /// with none, the first one unread now), as a jump.
    fn jump_to_oldest_unread(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.selected_gid() else { return };
        let here = self.selected_group.as_deref();
        let marker = match self.jumps.visit.as_ref().filter(|v| Some(v.group.as_str()) == here) {
            Some(v) => Some((v.marker.author.clone(), v.marker.sent_at)),
            None => self.client.unread_marker(&g).map(|m| (m.author, m.sent_at)),
        };
        if let Some((author, sent_at)) = marker {
            self.jump_to(&MessageRef { group: g, author: Aci(author), sent_at }, cx);
        }
    }

    /// The chats Alt+↑/↓ steps through, as the sidebar lists them: ones
    /// we're in, without voice channels (a click there joins the call).
    fn step_channel(&mut self, forward: bool, only: Only, cx: &mut Context<Self>) {
        let cats = if self.selected_server == HOME { self.home.listed() } else { self.tree.categories.clone() };
        let list: Vec<(String, bool)> = cats
            .iter()
            .flat_map(|c| &c.channels)
            .filter(|c| c.joined && !matches!(c.kind.as_str(), "voice" | "stage"))
            .map(|c| {
                let hit = match only {
                    Only::Mentions => c.mentions > 0,
                    _ => (c.unread > 0 && !c.muted) || c.mentions > 0 || c.marked_unread,
                };
                (c.group.clone(), hit)
            })
            .collect();
        if let Some(g) = step(&list, self.selected_group.as_deref(), forward, only != Only::All) {
            self.select_channel(g, cx);
        }
    }

    /// Shift+Esc and the server menu's Mark As Read: every channel of this
    /// server read, by core's rule (the phone's rail long-press asks the
    /// same). Never Home's chats.
    pub(super) fn mark_server_read(&mut self, cx: &mut Context<Self>) {
        self.client.mark_server_read(&self.selected_server);
        cx.notify();
    }

    /// ↑ in an empty composer: edit our newest message that can be edited
    /// (core's `can_edit`, as the hover's Edit).
    fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // (The newest may not be held: held.rs.)
        let newest = self.selected_gid().filter(|_| self.more_below()).map(|g| self.client.messages(&g, older::PAGE, None));
        let last = newest.as_ref().unwrap_or(&self.messages).iter().rev().find(|m| m.is_me && m.actions.can_edit).cloned();
        if let Some(m) = last {
            if let Some(r) = self.message_ref(&m) {
                self.start_edit(r, m.source.clone(), m.in_a_line().into(), window, cx);
            }
        }
    }

    /// The composer is there and we may post: files can be staged.
    pub(super) fn can_upload(&self) -> bool {
        self.upload_refusal(super::paste::Stage::Channel).is_none()
    }

    fn show_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = shortcuts(cfg!(target_os = "macos"));
        window.open_dialog(cx, move |d, _, _| {
            // Taller than a small window: it scrolls.
            let list = div().id("shortcuts").max_h(px(560.)).overflow_y_scroll().flex().flex_col().gap_1().children(rows.iter().enumerate().map(|(i, (what, keys))| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .py_1p5()
                    .border_b_1()
                    .border_color(t::border())
                    .id(("shortcut", i))
                    .role(Role::Label)
                    .aria_value(guild_core::spoken::line([what.to_string(), keys.to_string()]))
                    .child(div().flex_1().min_w(px(0.)).text_color(t::text()).child(*what))
                    .child(div().flex_none().px_2().py_0p5().rounded(px(4.)).bg(t::rail()).text_sm().text_color(t::text_strong()).child(SharedString::from(keys.clone())))
            }));
            d.title(tr!("Keyboard Shortcuts", in "a window's title")).w(px(520.)).child(list)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    fn st(focus: Focus) -> KeyState {
        KeyState { mac: true, focus, reply: false, dialog: false, inbox: false, media: false, composer: true, call: false, ringing: false, picker: false, thread: false, popup: false, handle: false }
    }
    fn on(k: &'static str, s: KeyState) -> Option<Nav> {
        route(&Keystroke::parse(k).unwrap(), &s)
    }
    const EMPTY: Focus = Focus::Composer { empty: true, popup: false };
    const TYPED: Focus = Focus::Composer { empty: false, popup: false };

    #[test]
    fn the_switcher_opens_with_cmd_k_on_a_mac_and_ctrl_k_elsewhere() {
        for f in [Focus::Nothing, EMPTY, TYPED, Focus::Field] {
            assert_eq!(on("cmd-k", st(f)), Some(Nav::ToggleSwitcher), "{f:?}");
            // Ctrl+K on a Mac deletes to the end of the line.
            assert_eq!(on("ctrl-k", st(f)), None);
        }
        let pc = KeyState { mac: false, ..st(EMPTY) };
        assert_eq!(route(&Keystroke::parse("ctrl-k").unwrap(), &pc), Some(Nav::ToggleSwitcher));
        assert_eq!(route(&Keystroke::parse("cmd-k").unwrap(), &pc), None);
        assert_eq!(on("cmd-k", st(Focus::Switcher)), Some(Nav::ToggleSwitcher), "closes it again");
    }

    #[test]
    fn in_the_switcher_arrows_enter_and_esc_drive_it_and_letters_type() {
        let s = st(Focus::Switcher);
        assert_eq!(on("up", s), Some(Nav::Select(-1)));
        assert_eq!(on("down", s), Some(Nav::Select(1)));
        assert_eq!(on("tab", s), Some(Nav::Select(1)));
        assert_eq!(on("shift-tab", s), Some(Nav::Select(-1)));
        assert_eq!(on("enter", s), Some(Nav::Pick));
        assert_eq!(on("escape", s), Some(Nav::CloseSwitcher));
        for k in ["a", "shift-3", "backspace", "left", "alt-up", "shift-escape"] {
            assert_eq!(on(k, s), None, "{k}");
        }
    }

    #[test]
    fn alt_arrows_step_channels_and_cmd_alt_arrows_servers_even_while_typing() {
        for f in [Focus::Nothing, EMPTY, TYPED, Focus::Field] {
            assert_eq!(on("alt-up", st(f)), Some(Nav::Channel { forward: false, unread: false }));
            assert_eq!(on("alt-down", st(f)), Some(Nav::Channel { forward: true, unread: false }));
            assert_eq!(on("alt-shift-down", st(f)), Some(Nav::Channel { forward: true, unread: true }));
            assert_eq!(on("cmd-alt-up", st(f)), Some(Nav::Server { forward: false }));
            assert_eq!(on("cmd-alt-down", st(f)), Some(Nav::Server { forward: true }));
        }
        let pc = KeyState { mac: false, ..st(TYPED) };
        assert_eq!(route(&Keystroke::parse("ctrl-alt-down").unwrap(), &pc), Some(Nav::Server { forward: true }));
        assert_eq!(route(&Keystroke::parse("shift-alt-up").unwrap(), &pc), Some(Nav::Channel { forward: false, unread: true }));
    }

    #[test]
    fn up_edits_the_last_message_only_from_an_empty_composer() {
        assert_eq!(on("up", st(EMPTY)), Some(Nav::EditLast));
        assert_eq!(on("up", st(TYPED)), None, "moves the cursor");
        assert_eq!(on("up", st(Focus::Composer { empty: true, popup: true })), None, "moves in the @-mention list");
        assert_eq!(on("up", st(Focus::Nothing)), None);
        assert_eq!(on("up", st(Focus::Field)), None);
        assert_eq!(on("down", st(EMPTY)), None);
        assert_eq!(on("shift-up", st(EMPTY)), None, "selects");
    }

    #[test]
    fn esc_cancels_a_reply_then_marks_read_but_leaves_fields_and_lists_alone() {
        assert_eq!(on("escape", st(EMPTY)), Some(Nav::MarkChannelRead));
        assert_eq!(on("escape", st(Focus::Nothing)), Some(Nav::MarkChannelRead));
        assert_eq!(on("escape", KeyState { reply: true, ..st(TYPED) }), Some(Nav::CancelReply));
        assert_eq!(on("shift-escape", st(TYPED)), Some(Nav::MarkServerRead));
        assert_eq!(on("escape", st(Focus::Field)), None, "search and edits handle Esc");
        assert_eq!(on("shift-escape", st(Focus::Field)), None);
        assert_eq!(on("escape", st(Focus::Composer { empty: false, popup: true })), None, "closes the @-mention list");
    }

    #[test]
    fn upload_and_the_shortcut_list() {
        assert_eq!(on("cmd-shift-u", st(TYPED)), Some(Nav::Upload));
        assert_eq!(on("cmd-shift-u", st(Focus::Nothing)), Some(Nav::Upload));
        assert_eq!(on("cmd-shift-u", st(Focus::Field)), None);
        assert_eq!(on("cmd-u", st(TYPED)), Some(Nav::ToggleMembers), "without Shift: the member list");
        assert_eq!(on("cmd-/", st(Focus::Field)), Some(Nav::Shortcuts));
        let pc = KeyState { mac: false, ..st(TYPED) };
        assert_eq!(route(&Keystroke::parse("ctrl-shift-u").unwrap(), &pc), Some(Nav::Upload));
        assert_eq!(route(&Keystroke::parse("ctrl-/").unwrap(), &pc), Some(Nav::Shortcuts));
        let rows = shortcuts(true);
        assert_eq!(rows[0].1, "⌘K");
        assert_eq!(shortcuts(false)[3].1, "Ctrl+Alt+↑ / Ctrl+Alt+↓");
    }

    #[test]
    fn cmd_shift_l_opens_the_debug_log_wherever_focus_is() {
        for f in [Focus::Nothing, EMPTY, TYPED, Focus::Field, Focus::Switcher] {
            assert_eq!(on("cmd-shift-l", st(f)), Some(Nav::DebugLog), "{f:?}");
            assert_eq!(on("cmd-l", st(f)), None, "{f:?}: without Shift, the field's");
        }
        // Not in a call's keys either: it's there in calls too.
        assert_eq!(on("cmd-shift-l", KeyState { call: true, ringing: true, ..st(TYPED) }), Some(Nav::DebugLog));
        let pc = KeyState { mac: false, ..st(TYPED) };
        assert_eq!(route(&Keystroke::parse("ctrl-shift-l").unwrap(), &pc), Some(Nav::DebugLog));
        assert_eq!(route(&Keystroke::parse("cmd-shift-l").unwrap(), &pc), None);
        assert_eq!(on("ctrl-shift-l", st(TYPED)), None, "a Mac's is ⌘");
    }

    #[test]
    fn a_dialog_keeps_every_key() {
        let s = KeyState { dialog: true, ..st(EMPTY) };
        for k in ["cmd-k", "alt-up", "escape", "up", "cmd-/", "cmd-shift-u", "cmd-i", "cmd-[", "cmd-]", "cmd-shift-l"] {
            assert_eq!(on(k, s), None, "{k}");
        }
    }

    #[test]
    fn cmd_i_opens_the_inbox_anywhere_and_esc_closes_it_first() {
        for f in [Focus::Nothing, EMPTY, TYPED, Focus::Field, Focus::Switcher] {
            assert_eq!(on("cmd-i", st(f)), Some(Nav::ToggleInbox), "{f:?}");
        }
        assert_eq!(on("ctrl-i", st(TYPED)), None, "not on a Mac");
        assert_eq!(on("cmd-shift-i", st(TYPED)), None);
        let pc = KeyState { mac: false, ..st(TYPED) };
        assert_eq!(route(&Keystroke::parse("ctrl-i").unwrap(), &pc), Some(Nav::ToggleInbox));
        let open = KeyState { inbox: true, ..st(EMPTY) };
        assert_eq!(on("escape", open), Some(Nav::CloseInbox));
        assert_eq!(on("escape", KeyState { reply: true, ..open }), Some(Nav::CloseInbox), "before the reply");
        assert_eq!(on("shift-escape", open), Some(Nav::MarkServerRead));
        assert_eq!(on("escape", KeyState { focus: Focus::Field, ..open }), None, "a field's Esc stays the field's");
        // The chat's photos and files, likewise.
        assert_eq!(on("escape", KeyState { media: true, reply: true, ..st(EMPTY) }), Some(Nav::CloseMedia));
    }

    #[test]
    fn cmd_brackets_go_back_and_forward_but_not_from_the_switcher() {
        for f in [Focus::Nothing, EMPTY, TYPED, Focus::Field] {
            assert_eq!(on("cmd-[", st(f)), Some(Nav::History { back: true }), "{f:?}");
            assert_eq!(on("cmd-]", st(f)), Some(Nav::History { back: false }), "{f:?}");
        }
        assert_eq!(on("cmd-[", st(Focus::Switcher)), None);
        assert_eq!(on("ctrl-[", st(TYPED)), None, "not on a Mac");
        assert_eq!(on("cmd-alt-[", st(TYPED)), None);
        let pc = KeyState { mac: false, ..st(TYPED) };
        assert_eq!(route(&Keystroke::parse("ctrl-[").unwrap(), &pc), Some(Nav::History { back: true }));
        assert_eq!(route(&Keystroke::parse("ctrl-]").unwrap(), &pc), Some(Nav::History { back: false }));
        let rows = shortcuts(true);
        assert!(rows.contains(&("Back or forward through chats", "⌘[ / ⌘]".to_string())));
        assert!(rows.contains(&("Open the inbox (recent mentions)", "⌘I".to_string())));
        assert!(shortcuts(false).contains(&("Back or forward through chats", "Ctrl+[ / Ctrl+]".to_string())));
    }

    #[test]
    fn cmd_e_g_s_open_the_composers_pickers_from_it_or_from_nothing() {
        for f in [Focus::Nothing, EMPTY, TYPED, Focus::Composer { empty: false, popup: true }] {
            assert_eq!(on("cmd-e", st(f)), Some(Nav::Picker(Pick::Emoji)), "{f:?}");
            assert_eq!(on("cmd-g", st(f)), Some(Nav::Picker(Pick::Gif)), "{f:?}");
            assert_eq!(on("cmd-s", st(f)), Some(Nav::Picker(Pick::Sticker)), "{f:?}");
        }
        for k in ["cmd-e", "cmd-g", "cmd-s"] {
            assert_eq!(on(k, st(Focus::Field)), None, "{k}: another field (an edit, search) keeps it");
            assert_eq!(on(k, st(Focus::Switcher)), None, "{k}");
            assert_eq!(on(k, KeyState { composer: false, ..st(Focus::Nothing) }), None, "{k}: no composer to fill");
        }
        let in_thread = KeyState { thread: true, ..st(Focus::Field) };
        assert_eq!(on("cmd-e", in_thread), Some(Nav::Picker(Pick::Emoji)), "a thread's box opens its own");
        assert_eq!(on("cmd-e", KeyState { composer: false, ..in_thread }), Some(Nav::Picker(Pick::Emoji)), "a forum's post too");
        assert_eq!(on("ctrl-e", st(TYPED)), None, "Ctrl+E on a Mac is the line's end");
        assert_eq!(on("cmd-shift-s", st(TYPED)), None);
        let pc = KeyState { mac: false, ..st(TYPED) };
        assert_eq!(route(&Keystroke::parse("ctrl-e").unwrap(), &pc), Some(Nav::Picker(Pick::Emoji)));
        assert_eq!(route(&Keystroke::parse("ctrl-g").unwrap(), &pc), Some(Nav::Picker(Pick::Gif)));
        assert_eq!(route(&Keystroke::parse("ctrl-s").unwrap(), &pc), Some(Nav::Picker(Pick::Sticker)));
    }

    #[test]
    fn from_an_open_pickers_own_search_box_its_key_shuts_it_and_anothers_switches() {
        // The emoji picker's box takes the keyboard as it opens: ⌘E again
        // used to fall to that "other field" and do nothing (found pressing
        // the keys in the running app, shots 91).
        let in_picker = KeyState { picker: true, ..st(Focus::Field) };
        assert_eq!(on("cmd-e", in_picker), Some(Nav::Picker(Pick::Emoji)));
        assert_eq!(on("cmd-g", in_picker), Some(Nav::Picker(Pick::Gif)));
        assert_eq!(on("cmd-s", in_picker), Some(Nav::Picker(Pick::Sticker)));
        assert_eq!(on("e", in_picker), None, "letters still search");
        assert_eq!(on("escape", in_picker), None, "the box's own Esc");
        let pc = KeyState { mac: false, ..in_picker };
        assert_eq!(route(&Keystroke::parse("ctrl-g").unwrap(), &pc), Some(Nav::Picker(Pick::Gif)));
        // On a tab or button in it, and in a forum's post, whose chat has
        // no composer.
        for st in [KeyState { picker: true, popup: true, ..st(Focus::Control) }, KeyState { composer: false, ..in_picker }] {
            assert_eq!(on("cmd-s", st), Some(Nav::Picker(Pick::Sticker)));
        }
        assert_eq!(on("cmd-s", KeyState { popup: true, ..st(Focus::Control) }), None, "another menu keeps it");
    }

    #[test]
    fn cmd_p_f_u_open_pins_search_and_the_member_list_anywhere() {
        for f in [Focus::Nothing, EMPTY, TYPED, Focus::Field] {
            assert_eq!(on("cmd-p", st(f)), Some(Nav::TogglePins), "{f:?}");
            assert_eq!(on("cmd-f", st(f)), Some(Nav::Search), "{f:?}");
            assert_eq!(on("cmd-u", st(f)), Some(Nav::ToggleMembers), "{f:?}");
        }
        assert_eq!(on("cmd-f", st(Focus::Switcher)), None, "types in the switcher");
        assert_eq!(on("cmd-shift-u", st(TYPED)), Some(Nav::Upload), "with Shift: upload, as before");
        assert_eq!(on("cmd-alt-p", st(TYPED)), None);
        let pc = KeyState { mac: false, ..st(Focus::Nothing) };
        assert_eq!(route(&Keystroke::parse("ctrl-p").unwrap(), &pc), Some(Nav::TogglePins));
        assert_eq!(route(&Keystroke::parse("ctrl-f").unwrap(), &pc), Some(Nav::Search));
        assert_eq!(route(&Keystroke::parse("ctrl-u").unwrap(), &pc), Some(Nav::ToggleMembers));
        assert_eq!(route(&Keystroke::parse("cmd-f").unwrap(), &pc), None, "the Windows key isn't Ctrl");
    }

    #[test]
    fn page_keys_scroll_while_typing_and_shift_page_up_finds_the_oldest_unread() {
        for f in [Focus::Nothing, EMPTY, TYPED] {
            assert_eq!(on("pageup", st(f)), Some(Nav::Page { up: true }), "{f:?}");
            assert_eq!(on("pagedown", st(f)), Some(Nav::Page { up: false }), "{f:?}");
            assert_eq!(on("shift-pageup", st(f)), Some(Nav::OldestUnread), "{f:?}");
        }
        assert_eq!(on("shift-pagedown", st(TYPED)), None);
        assert_eq!(on("pageup", st(Focus::Field)), None, "a thread's composer or an edit keeps it");
        assert_eq!(on("pageup", st(Focus::Switcher)), None);
        assert_eq!(on("cmd-pageup", st(TYPED)), None);
        assert_eq!(on("pageup", KeyState { dialog: true, ..st(TYPED) }), None);
    }

    #[test]
    fn a_page_is_a_screen_less_a_little_and_stops_at_the_ends() {
        // Offsets run from 0 (top) down to -max (bottom).
        assert_eq!(page_to(-1000., 2000., 600., true), -448.);
        assert_eq!(page_to(-1000., 2000., 600., false), -1552.);
        assert_eq!(page_to(-100., 2000., 600., true), 0., "not past the top");
        assert_eq!(page_to(-1900., 2000., 600., false), -2000., "not past the bottom");
        assert_eq!(page_to(0., 0., 600., false), 0., "nothing to scroll");
        // A short view still moves half of itself.
        assert_eq!(page_to(-500., 2000., 80., false), -540.);
    }

    #[test]
    fn cmd_alt_shift_arrows_step_through_channels_that_mention_us() {
        for f in [Focus::Nothing, EMPTY, TYPED, Focus::Field] {
            assert_eq!(on("cmd-alt-shift-up", st(f)), Some(Nav::MentionChannel { forward: false }), "{f:?}");
            assert_eq!(on("cmd-alt-shift-down", st(f)), Some(Nav::MentionChannel { forward: true }), "{f:?}");
        }
        assert_eq!(on("cmd-alt-down", st(TYPED)), Some(Nav::Server { forward: true }), "without Shift: servers");
        assert_eq!(on("alt-shift-down", st(TYPED)), Some(Nav::Channel { forward: true, unread: true }), "without ⌘: unread");
        let pc = KeyState { mac: false, ..st(TYPED) };
        assert_eq!(route(&Keystroke::parse("ctrl-alt-shift-down").unwrap(), &pc), Some(Nav::MentionChannel { forward: true }));
        // The same wrap-round steps, stopping where we're mentioned.
        let list: Vec<(String, bool)> = [("a", false), ("b", true), ("c", false), ("d", true)].iter().map(|(g, u)| (g.to_string(), *u)).collect();
        assert_eq!(step(&list, Some("d"), true, true).as_deref(), Some("b"));
        assert_eq!(step(&list, Some("b"), false, true).as_deref(), Some("d"));
        let rows = shortcuts(true);
        assert!(rows.contains(&("Previous or next channel with a mention", "⌘⌥⇧↑ / ⌘⌥⇧↓".to_string())));
    }

    #[test]
    fn call_keys_only_in_a_call_or_while_one_rings() {
        let call = KeyState { call: true, ..st(TYPED) };
        let ring = KeyState { ringing: true, ..st(Focus::Nothing) };
        assert_eq!(on("cmd-shift-m", call), Some(Nav::ToggleMute));
        assert_eq!(on("cmd-shift-m", KeyState { focus: Focus::Field, ..call }), Some(Nav::ToggleMute));
        assert_eq!(on("cmd-shift-m", st(TYPED)), None, "no call: nothing");
        assert_eq!(on("cmd-shift-m", ring), None, "ringing isn't in a call");
        assert_eq!(on("cmd-enter", ring), Some(Nav::AnswerCall));
        assert_eq!(on("cmd-enter", KeyState { focus: EMPTY, ..ring }), Some(Nav::AnswerCall));
        assert_eq!(on("cmd-enter", st(TYPED)), None, "no call ringing: the composer's");
        assert_eq!(on("cmd-enter", call), None);
        assert_eq!(on("enter", ring), None, "plain Enter sends");
        let pc = KeyState { mac: false, ..call };
        assert_eq!(route(&Keystroke::parse("ctrl-shift-m").unwrap(), &pc), Some(Nav::ToggleMute));
        assert_eq!(route(&Keystroke::parse("ctrl-enter").unwrap(), &KeyState { mac: false, ..ring }), Some(Nav::AnswerCall));
        assert_eq!(on("cmd-shift-m", KeyState { dialog: true, ..call }), None);
    }

    #[test]
    fn cmd_shift_d_deafens_only_in_a_call() {
        let call = KeyState { call: true, ..st(TYPED) };
        assert_eq!(on("cmd-shift-d", call), Some(Nav::ToggleDeafen));
        for f in [Focus::Nothing, EMPTY, Focus::Field, Focus::Composer { empty: false, popup: true }] {
            assert_eq!(on("cmd-shift-d", KeyState { focus: f, ..call }), Some(Nav::ToggleDeafen), "{f:?}: wherever focus is");
        }
        assert_eq!(on("cmd-shift-d", st(TYPED)), None, "no call: nothing");
        assert_eq!(on("cmd-shift-d", KeyState { ringing: true, ..st(TYPED) }), None, "ringing isn't in a call");
        assert_eq!(on("cmd-shift-d", KeyState { dialog: true, ..call }), None, "the dialog's");
        assert_eq!(on("cmd-d", call), None, "Shift too");
        assert_eq!(on("cmd-alt-shift-d", call), None);
        assert_eq!(on("ctrl-shift-d", call), None, "Ctrl isn't ⌘ on a Mac");
        let pc = KeyState { mac: false, ..call };
        assert_eq!(on("ctrl-shift-d", pc), Some(Nav::ToggleDeafen));
        assert_eq!(on("cmd-shift-d", pc), None, "the Windows key isn't Ctrl");
    }

    #[test]
    fn typing_with_nothing_focused_goes_to_the_composer() {
        let none = st(Focus::Nothing);
        assert_eq!(on("a->a", none), Some(Nav::Type('a')));
        assert_eq!(on("shift-a->A", none), Some(Nav::Type('A')));
        assert_eq!(on("/->/", none), Some(Nav::Type('/')), "a command starts there");
        assert_eq!(on("é->é", none), Some(Nav::Type('é')));
        assert_eq!(on("tab", none), Some(Nav::FocusComposer));
        assert_eq!(on("shift-tab", none), None);
        assert_eq!(on("space-> ", none), None, "a space alone isn't worth the jump");
        assert_eq!(on("enter->\r", none), None);
        assert_eq!(on("backspace->\u{8}", none), None);
        assert_eq!(on("escape", none), Some(Nav::MarkChannelRead), "Esc as before");
        assert_eq!(on("up", none), None, "↑ as before");
        assert_eq!(on("alt-a->å", none), None, "⌥ letters aren't typing here");
        assert_eq!(on("cmd-a->a", none), None);
        // Something else has the keyboard, or there's no composer.
        for (f, tab) in [(EMPTY, Some(Nav::Leave { forward: true })), (TYPED, Some(Nav::Leave { forward: true })), (Focus::Field, None), (Focus::Switcher, Some(Nav::Select(1)))] {
            assert_eq!(on("a->a", st(f)), None, "{f:?}: the field types it");
            assert_eq!(on("tab", st(f)), tab, "{f:?}");
        }
        assert_eq!(on("a->a", KeyState { composer: false, ..none }), None, "nowhere to type");
        assert_eq!(on("a->a", KeyState { dialog: true, ..none }), None, "the dialog's");
        assert_eq!(on("tab", KeyState { composer: false, ..none }), None);
    }

    #[test]
    fn a_paste_with_nothing_focused_goes_to_the_composer() {
        let none = st(Focus::Nothing);
        assert_eq!(on("cmd-v", none), Some(Nav::Paste));
        assert_eq!(on("ctrl-v", KeyState { mac: false, ..none }), Some(Nav::Paste));
        assert_eq!(on("ctrl-v", none), None, "not Ctrl on a Mac");
        assert_eq!(on("cmd-shift-v", none), None);
        assert_eq!(on("cmd-alt-v", none), None);
        // A field has it, or there's no composer, or a dialog is up.
        for f in [EMPTY, TYPED, Focus::Field, Focus::Switcher] {
            assert_eq!(on("cmd-v", st(f)), None, "{f:?}: the field pastes it");
        }
        assert_eq!(on("cmd-v", KeyState { composer: false, ..none }), None);
        assert_eq!(on("cmd-v", KeyState { dialog: true, ..none }), None);
    }

    #[test]
    fn every_new_key_is_in_the_shortcut_list() {
        let mac = shortcuts(true);
        for keys in ["⌘E", "⌘G", "⌘S", "⌘P", "⌘F", "⌘U", "Page Up / Page Down", "⇧Page Up", "⌘⇧M", "⌘⇧D", "⌘↩", "⌘⇧L"] {
            assert!(mac.iter().any(|(_, k)| k == keys), "{keys}");
        }
        let pc = shortcuts(false);
        for keys in ["Ctrl+E", "Ctrl+G", "Ctrl+S", "Ctrl+P", "Ctrl+F", "Ctrl+U", "Shift+Page Up", "Ctrl+Shift+M", "Ctrl+Shift+D", "Ctrl+Enter", "Ctrl+Alt+Shift+↑ / Ctrl+Alt+Shift+↓", "Ctrl+Shift+L"] {
            assert!(pc.iter().any(|(_, k)| k == keys), "{keys}");
        }
        assert!(pc.iter().any(|(what, _)| what.starts_with("Type a message")));
    }

    #[test]
    fn steps_wrap_round_and_unread_skips_read_ones() {
        let list: Vec<(String, bool)> = [("a", false), ("b", true), ("c", false), ("d", true)].iter().map(|(g, u)| (g.to_string(), *u)).collect();
        let go = |cur: Option<&str>, fwd: bool, unread: bool| step(&list, cur, fwd, unread);
        assert_eq!(go(Some("a"), true, false).as_deref(), Some("b"));
        assert_eq!(go(Some("d"), true, false).as_deref(), Some("a"));
        assert_eq!(go(Some("a"), false, false).as_deref(), Some("d"));
        assert_eq!(go(Some("b"), true, true).as_deref(), Some("d"));
        assert_eq!(go(Some("d"), true, true).as_deref(), Some("b"));
        assert_eq!(go(Some("c"), false, true).as_deref(), Some("b"));
        assert_eq!(go(None, true, false).as_deref(), Some("a"));
        assert_eq!(go(None, false, false).as_deref(), Some("d"));
        // Only the open one is unread: nowhere to go.
        let one: Vec<(String, bool)> = vec![("a".into(), true), ("b".into(), false)];
        assert_eq!(step(&one, Some("a"), true, true), None);
        assert_eq!(step(&[], None, true, false), None);
    }
}
