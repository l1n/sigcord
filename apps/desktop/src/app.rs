//! The main window: server rail, channel sidebar, chat, member list.

use crate::bridge::Rt;
use crate::forms;
use crate::media;
use crate::pictures::{self, img, Held};
use crate::popup::Closes as _;
use crate::says::{self, Says, Words as _};
use crate::theme as t;
use crate::twemoji as tw;
pub use by_keyboard::CONTEXT as PART;
use by_keyboard::Part;
use composer_lists::ListsIn;
use message_box::MessageBox;
use gpui_kit::component::input::{Enter, Escape, IndentInline, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::client::group_id;
use guild_core::emoji::Segment;
use guild_core::views::*;
use guild_core::{Aci, Attachment, Change, Client, GroupId, Manifest, MessageRef, PackRef, ReactionEmoji, ServerId, Sticker, HOME};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

mod apps;
mod attach_menu;
mod builtin_cmds;
pub(crate) mod burst;
mod buttons;
mod by_keyboard;
mod categories;
mod chan_manage;
mod channel_icons;
mod chat_media;
pub(crate) mod chat_style;
mod copy_ids;
#[cfg(test)]
mod clicks_ui_tests;
mod call_ui;
mod call_links;
mod call_requests;
mod call_state;
mod call_view;
mod calls;
pub mod captcha;
mod card_video;
mod deafen;
mod data_storage;
mod downloads;
mod drafts;
pub mod debug_log;
mod delete_server;
mod dm;
mod embed;
mod code_here;
mod composer_lists;
mod composer_tools;
mod emoji_search;
mod emoji_suggest;
mod emoji_use;
mod events;
mod files_again;
mod follows;
mod forum;
mod forward;
mod gifs;
mod held;
mod hold;
pub mod locking;
mod group_call;
mod group_ring;
mod history;
mod history_card;
mod home_chats;
pub mod in_common;
mod inbox;
mod keys;
mod marks;
mod mark_unread;
mod map_person;
mod map_toast;
mod mention;
pub(crate) mod message_box;
#[cfg(feature = "screenshot")]
pub(crate) mod nav_probe;
mod modal;
mod moderation;
mod my_profile;
mod name_tag;
pub mod notify;
mod notify_menu;
pub mod notify_profiles;
mod older;
mod own_username;
mod long;
pub mod own_video;
pub mod pane_handle;
mod paste;
mod new_group;
mod narrow;
mod news;
mod plain_group;
pub mod people_picker;
mod people;
mod pins;
mod place;
mod placeholders;
mod playback;
mod poll;
mod presence;
mod rail_menu;
mod reaction_chips;
mod reaction_notes;
mod reading;
mod reorder;
mod removing;
mod reply_sends;
mod reports;
mod rich;
mod ring_note;
mod rows;
mod safety;
mod scheduled;
mod screening;
mod search;
mod sending;
mod server_folders;
mod share_contact;
mod slash;
mod special;
mod spots;
mod stage;
mod stickers;
mod sticker_maker;
mod switcher;
mod threads;
pub mod title_bar;
mod unread;
#[cfg(not(feature = "app-store"))]
mod update_hooks;
mod video;
mod stories;
mod text_blocks;
mod viewer;
mod view_once;
mod viewed;
mod voice;
mod voice_rec;
mod webhook_face;
pub(crate) use burst::less_motion;
pub use stickers::ANIMATE_UNFOCUSED;
pub use video::{Capture, CallSetup};
pub use voice_rec::MicKind;

/// The screenshots: the window counts as behind others on every platform,
/// whatever the OS does with focus (shots.rs is written for that). A Mac
/// run from a script stays behind; Wine put it in front, so a chat opened
/// there was read and the open chat's messages didn't notify: from 36 on
/// its Home badge read 6 where the Mac's and Linux's read 9, and 41 had no
/// toast.
pub static ALWAYS_BEHIND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The window's in front: the OS's word, except in the screenshots. Never
/// while App lock covers it: nobody's reading.
pub(crate) fn in_front(window: &Window) -> bool {
    !crate::app_lock::locked() && window.is_window_active() && !ALWAYS_BEHIND.load(std::sync::atomic::Ordering::Relaxed)
}

/// Largest inline image thumbnail.
const THUMB_MAX: (f32, f32) = (400., 300.);
/// In the 440 px thread panel, less its avatar column and padding: a
/// picture or file card any wider would run past the panel's edge.
const THREAD_THUMB_MAX: (f32, f32) = (340., 300.);

pub struct Reply {
    pub target: MessageRef,
    pub author_name: String,
    pub text: String,
}

/// A message of ours being edited in place.
struct Editing {
    target: MessageRef,
    /// The text as typed (`<@aci>` mentions, formatting markers).
    original: String,
    /// The text as shown, for the delete question.
    shown: String,
    input: Entity<MessageBox>,
    _sub: Subscription,
}

/// Where a pick in the emoji picker goes.
#[derive(Clone, PartialEq)]
enum PickTarget {
    React(MessageRef),
    /// That composer's.
    Composer(paste::Stage),
    /// A sticker being made: its emoji (app/sticker_maker.rs).
    Sticker(String),
}

/// What's open over a composer, and whose (app/composer_tools.rs).
#[derive(Clone, Copy, Debug, PartialEq)]
enum ComposerPicker {
    Emoji(paste::Stage),
    Stickers(paste::Stage),
    /// Favourite GIFs.
    Gifs(paste::Stage),
    /// Its ⊕ menu (app/attach_menu.rs).
    Plus(paste::Stage),
}

/// An attachment image, once fetched: where to read it, not its bytes.
#[derive(Clone)]
enum Loaded {
    Image(Held, (u32, u32)),
    /// The bytes aren't an image GPUI can draw: shown as a file instead.
    NotImage,
    /// Asked for again after `until`, or once we're back online.
    Failed { times: u32, until: Instant },
}

/// A list of messages is at its newest.
fn at_newest(scroll: &rows::Scroll) -> bool {
    (scroll.max_offset().y + scroll.offset().y) < px(guild_core::present::AT_NEWEST)
}

/// How long a picture that failed `times` in a row waits before it's asked
/// for again: 10 s, doubling to 10 minutes, as core waits for a snapshot
/// (docs/design/slow-networks.md). It stayed failed until a reconnect, so a
/// link's card could be without its picture for good.
fn picture_wait(times: u32) -> Duration {
    Duration::from_secs((10 << times.saturating_sub(1).min(6)).min(600))
}

/// A file picked for the next message, waiting above the composer.
#[derive(Clone)]
pub struct PendingFile {
    pub path: PathBuf,
    pub size: u64,
    /// How big its photo goes, if that was chosen above the composer
    /// (downloads.rs); None: the setting's.
    pub photos: Option<guild_core::photo_quality::Quality>,
}

/// Files waiting (or offered to), as core's staging rules take them.
fn staged_files(files: &[PendingFile]) -> Vec<guild_core::staging::File> {
    files.iter().map(|f| guild_core::staging::File { path: f.path.to_string_lossy().into_owned(), size: f.size, ..Default::default() }).collect()
}

/// An attachment to draw: one on a message, or a file waiting to be sent.
#[derive(Clone)]
enum AttSrc {
    Remote(Attachment),
    Local(PendingFile),
}

/// An attachment's bytes ([`GuildApp::att_bytes`]).
fn read_att(rt: &Rt, c: &Client, src: &AttSrc) -> JoinHandle<Result<Vec<u8>, String>> {
    let (c, src) = (c.clone(), src.clone());
    rt.spawn(async move {
        match src {
            AttSrc::Remote(a) => c.attachment(&a.id).await.map_err(|e| moderation::error_text(&e)),
            AttSrc::Local(f) => tokio::task::spawn_blocking(move || std::fs::read(&f.path).map_err(|e| e.to_string())).await.map_err(|e| e.to_string())?,
        }
    })
}

impl AttSrc {
    /// Cache key for its image.
    fn key(&self) -> String {
        match self {
            AttSrc::Remote(a) => a.id.clone(),
            AttSrc::Local(f) => format!("file:{}", f.path.display()),
        }
    }
    fn name(&self) -> String {
        match self {
            AttSrc::Remote(a) => media::safe_name(a.file_name.as_deref(), &a.content_type),
            AttSrc::Local(f) => media::safe_name(f.path.file_name().and_then(|n| n.to_str()), ""),
        }
    }
    fn size(&self) -> u64 {
        match self {
            AttSrc::Remote(a) => a.size,
            AttSrc::Local(f) => f.size,
        }
    }
    fn looks_like_image(&self) -> bool {
        match self {
            // Core's kind, so both apps draw the same files as pictures.
            AttSrc::Remote(a) => guild_core::media::kind(a) == guild_core::media::Kind::Picture,
            AttSrc::Local(f) => is_image_path(&f.path),
        }
    }
    fn dims_hint(&self) -> Option<(u32, u32)> {
        match self {
            AttSrc::Remote(a) if a.width > 0 && a.height > 0 => Some((a.width, a.height)),
            _ => None,
        }
    }
}

fn is_image_path(p: &std::path::Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp")
}

/// A channel's right-click menu.
#[derive(Clone)]
struct ChanMenu {
    group: String,
    name: String,
    kind: String,
    in_server: bool,
    /// Core's `can_report_spam`: Report Spam is in it.
    report_spam: bool,
    at: Point<Pixels>,
    /// A mute or notification row's page, shown instead (notify_menu.rs).
    page: Option<guild_core::notify_menu::EntryKind>,
}

pub struct GuildApp {
    pub client: Client,
    pub rt: Rt,
    servers: Vec<ServerView>,
    /// All below Home: servers and folders (server_folders.rs).
    rail: server_folders::Rail,
    /// Our status's menu's page of notification profiles (notify_profiles.rs).
    profiles: notify_profiles::Menu,
    /// Messages to go later (scheduled.rs).
    schedules: scheduled::Schedules,
    selected_server: String,
    tree: ChannelTree,
    selected_group: Option<String>,
    messages: rows::Shared,
    members: MemberList,
    typing: Vec<String>,
    server_emoji: Vec<Segment>,
    composer: Entity<MessageBox>,
    reply: Option<Reply>,
    picker_for: Option<MessageRef>,
    /// The reaction picker a click outside just closed: that click on its
    /// own button shouldn't open it again.
    picker_closed: Option<(MessageRef, Instant)>,
    /// The composer pop-up a click outside it just closed (as for
    /// `picker_closed`: so clicking its own button closes it, not reopens it).
    composer_picker_closed: Option<(ComposerPicker, Instant)>,
    /// Where the press landed that closed a menu by being outside it: its
    /// own button's click comes from the same press, and leaves it closed
    /// (`closed_by_press`).
    closing_press: Option<Point<Pixels>>,
    selected_member: Option<String>,
    notice: Option<(String, Instant)>,
    /// The notice of this moment says something went well.
    notice_good: Option<Instant>,
    /// Older messages coming in, until dismissed (app/history_card.rs).
    history_card: Option<guild_core::history_progress::Card>,
    /// Custom emoji and stickers: images, or decoded APNG frames.
    images: HashMap<(String, u32), Held>,
    pending_images: HashSet<(String, u32)>,
    scroll: rows::Scroll,
    last_typing_sent: Option<Instant>,
    /// Element ids for inline emoji, so tooltips don't collide.
    emoji_seq: usize,
    /// Selected tab in the full emoji picker.
    picker_category: usize,
    /// The emoji pickers' search box and results (app/emoji_search.rs).
    emoji_search: emoji_search::EmojiSearch,
    /// The selected server's manifest, for permission checks.
    manifest: Option<Manifest>,
    editing: Option<Editing>,
    /// Files picked for the next message.
    pending_files: Vec<PendingFile>,
    /// What waits in each chat's box (app/drafts.rs).
    drafts: drafts::Drafts,
    composer_picker: Option<ComposerPicker>,
    /// Attachment images by [`AttSrc::key`].
    attachments: HashMap<String, Loaded>,
    pending_attachments: HashSet<String>,
    /// The server name's dropdown.
    server_menu: bool,
    /// The sticker picker, stickers in the chat and their images (app/stickers.rs).
    stickers: stickers::StickerUi,
    /// Create sticker pack, while open (app/sticker_maker.rs).
    maker: Option<Box<sticker_maker::MakerUi>>,
    /// What the Dock icon shows (only for a real account: the demo and
    /// screenshots leave the Dock alone).
    dock_badge: u32,
    real_account: bool,
    /// Spoilers clicked open: (group, sent_at, spoiler run).
    revealed: HashSet<(String, u64, usize)>,
    /// Whose the lists below are (app/composer_lists.rs).
    lists_in: composer_lists::ListsIn,
    /// The composer's @-mention autocomplete.
    mention: Option<mention::MentionPopup>,
    /// The slash command list, while a command is being typed.
    slash: Option<slash::SlashPopup>,
    /// The emoji a `:name` being typed could be.
    emoji_popup: Option<emoji_suggest::EmojiPopup>,
    /// What the command being typed takes (its options), shown above the box.
    command_hint: Option<guild_core::views::CommandHint>,
    /// The header's pinned-messages popover.
    pins_open: bool,
    /// The header's photos, files and links (app/chat_media.rs).
    chat_media: Option<chat_media::ChatMedia>,
    /// A message just jumped to, highlighted for a moment.
    flash: Option<(MessageRef, Instant)>,
    /// Someone's card under Signal (no member list there): who, where.
    user_card: Option<(String, Point<Pixels>)>,
    /// A webhook or bridged author's card (webhook_face.rs).
    webhook_card: Option<webhook_face::WebhookCard>,
    /// The image viewer and the emoji card (viewer.rs).
    viewing: viewer::Viewing,
    /// Stories: the list, the viewer and the composer (stories/).
    stories: stories::StoriesUi,
    /// A 1:1 chat's disappearing-timer menu.
    timer_menu: bool,
    search_input: Entity<InputState>,
    search: Option<search::Search>,
    search_seq: u64,
    /// Which server the search box's placeholder names.
    search_placeholder: String,
    chan_menu: Option<ChanMenu>,
    cat_menu: Option<categories::CatMenu>,
    /// A message's Apps menu, and a bot's select menu, when open.
    apps_menu: Option<apps::AppsMenu>,
    select_popup: Option<apps::SelectPopup>,
    /// The server's commands used from menus (message and user commands).
    app_commands: Vec<CommandView>,
    /// The server menu shows a mute or notification row's page
    /// (notify_menu.rs).
    server_menu_page: Option<guild_core::notify_menu::EntryKind>,
    toasts: Vec<(notify::Toast, Instant)>,
    /// What a screen reader is told as it happens (news.rs).
    news: news::News,
    /// "Update available: x — Restart to update" (crate::updates), for
    /// a linked account running from sigcord.app.
    pub(crate) updates: Option<Entity<crate::updates::Banner>>,
    /// What notifications show, between folds (guild_core::notify_fold).
    notify_fold: guild_core::notify_fold::FoldState,
    /// A burst of them is being gathered.
    notes_gathering: bool,
    window_active: bool,
    /// App lock covers it (locking.rs).
    behind_lock: bool,
    system_notify: bool,
    member_menu: Option<moderation::MemberMenu>,
    /// What a right-click offers to copy where nothing else has a menu (copy_ids.rs).
    copy_menu: Option<copy_ids::CopyMenu>,
    /// A server's right-click on the rail (rail_menu.rs).
    rail_menu: Option<rail_menu::RailMenu>,
    /// When the tree (and its slowmode waits) was read.
    tree_at: Instant,
    /// Our last send per group, for the slowmode countdown.
    slow_sent: HashMap<String, Instant>,
    voice_files: HashMap<String, voice::VoiceFile>,
    playing: Option<voice::Playing>,
    /// Voice messages being recorded or reviewed here (voice_rec.rs).
    voice_rec: voice_rec::VoiceRec,
    /// Videos and GIFs: their players and posters (playback.rs).
    playback: playback::Playback,
    /// Which files come by themselves, and which wait (downloads.rs).
    downloads: downloads::Downloads,
    /// Chats' colours and wallpapers (chat_style.rs).
    styles: chat_style::ChatStyles,
    play_seq: u64,
    /// The open server's scheduled events.
    events: Vec<EventView>,
    /// A system notification for an event was clicked: show the list.
    events_pending: bool,
    /// The thread open on the right, and the header's Threads list.
    thread: Option<threads::OpenThread>,
    threads_open: bool,
    /// While drawing the thread panel: its root (its quote is hidden).
    in_thread: Option<MessageRef>,
    /// A forum's tag filter: posts with any of these (core's `forum_words::shown`).
    forum_filter: Vec<String>,
    /// The last send AutoMod refused, shown inline above its composer.
    automod_block: Option<screening::AutoModBlock>,
    /// Photos, profiles, the status picker and idling.
    faces: presence::Faces,
    /// Servers whose onboarding we've offered this session.
    onboard_offered: HashSet<String>,
    /// The reaction picker sends super reactions (✨).
    super_mode: bool,
    /// The staged photo or video goes as view-once.
    view_once: bool,
    /// Which of the channel's messages we hold (held.rs).
    held: held::Held,
    /// What's above the open chat's first message, as last read (older.rs).
    above: guild_core::above::Above,
    /// GIFs saved to favourites from here (their stars stay lit).
    gifs_saved: HashSet<String>,
    /// The Forward picker opened last (app/forward.rs), told how its files
    /// are coming.
    forwarding: Option<WeakEntity<forward::ForwardForm>>,
    /// The GIF picker's Search tab.
    gif: gifs::GifSearch,
    /// 1:1 voice calls: the engine, the call on now, how the last ended.
    call: call_ui::CallUi,
    /// The bot form shown last (the shots fill it in).
    last_form: Option<WeakEntity<modal::BotForm>>,
    /// Bot buttons pressed lately (author, sent_at, id): they rest a moment.
    buttons_pressed: std::collections::HashMap<(String, u64, String), Instant>,
    /// A link code from our phone, large over everything (code_here.rs).
    code_here: Option<Entity<crate::entry::arrived::Arrived>>,
    /// Super reaction counts per message as last drawn, and bursts playing.
    bursts_seen: HashMap<String, HashMap<String, u32>>,
    bursts_playing: HashMap<String, Instant>,
    /// Look for onboarding to offer at the next frame.
    onboard_check: bool,
    /// Home's plain chats: Signal's folders, pins and archive.
    home: home_chats::HomeChats,
    /// Discord's navigation: the quick switcher, where we've been, the keys.
    nav: keys::NavState,
    /// The NEW line, Jump to Present and jumps to a reply's original.
    jumps: unread::Jumps,
    /// The friend map, over everything but the rail (friend_map).
    pub map: Option<Entity<crate::friend_map::MapScreen>>,
}

pub fn now_ms_pub() -> u64 {
    notify::now_ms()
}

pub fn fmt_when_pub(ms: u64) -> String {
    crate::local_time::when_label(ms)
}

impl GuildApp {
    /// `calls`: the call engine, if this build and account can call.
    pub fn new(client: Client, rt: Rt, calls: CallSetup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        client.set_zone(crate::local_time::zone());
        let composer = message_box::new(guild_core::chat_pages::composer::WORDS.empty.text(), window, cx);
        cx.subscribe_in(&composer, window, |this: &mut Self, input, ev: &InputEvent, window, cx| match ev {
            ev if message_box::sends(input, ev, cx) => {
                if !this.pick_in_list(&ListsIn::Chat, window, cx) {
                    this.send(window, cx)
                }
            }
            InputEvent::Change => {
                this.typed(cx);
                this.update_lists(ListsIn::Chat, cx);
                this.sendable_changed(paste::Stage::Channel, cx);
            }
            _ => {}
        })
        .detach();

        // Bridge the client's change stream into GPUI.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Change>();
        let mut sub = client.subscribe();
        rt.spawn(async move {
            loop {
                match sub.recv().await {
                    Ok(c) => {
                        if tx.send(c).is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let _ = tx.send(Change::Servers);
                    }
                    Err(_) => break,
                }
            }
        });
        cx.spawn(async move |this, cx| {
            while let Some(first) = rx.recv().await {
                let mut batch = vec![first];
                while let Ok(more) = rx.try_recv() {
                    batch.push(more);
                }
                if this.update(cx, |app, cx| app.on_changes(batch, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // Notifications: gather each burst, then coalesce it. First what
        // the last run left: chats read since, whose notifications may be
        // up still, and messages it couldn't show. The chats read again
        // when some were dropped.
        let (ntx, mut nrx) = tokio::sync::mpsc::unbounded_channel::<guild_core::views::Notification>();
        let mut nsub = client.notifications();
        let c = client.clone();
        rt.spawn(async move {
            let mut got = c.notes_at_start();
            loop {
                for n in got {
                    if ntx.send(n).is_err() {
                        return;
                    }
                }
                got = match nsub.recv().await {
                    Ok(n) => vec![n],
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(k)) => {
                        tracing::warn!("dropped {k} notifications");
                        c.read_chats()
                    }
                    Err(_) => return,
                };
            }
        });
        cx.spawn(async move |this, cx| {
            while let Some(first) = nrx.recv().await {
                let _ = this.update(cx, |app, _| app.notes_gathering = true);
                cx.background_executor().timer(notify::GATHER).await;
                let mut batch = vec![first];
                while let Ok(more) = nrx.try_recv() {
                    batch.push(more);
                }
                let folded = this.update(cx, |app, cx| {
                    app.notes_gathering = false;
                    app.on_notifications(batch, cx)
                });
                if folded.is_err() {
                    break;
                }
            }
        })
        .detach();
        let system_notify = Self::system_notifications(cx);
        if system_notify {
            let weak = cx.entity().downgrade();
            let win = window.window_handle();
            cx.on_system_notification_response(move |resp, cx| {
                let _ = win.update(cx, |_, window, cx| weak.update(cx, |a, cx| a.notification_response(resp, window, cx)));
            });
            // After GPUI's delegate is in place: see notify/mac.rs.
            notify::start(&rt, window, cx);
        }
        cx.observe_window_activation(window, |this, window, cx| {
            let was = this.window_active;
            this.window_active = in_front(window);
            // Back in front: the open chat is seen again, so what came
            // while we were away is read now (as the phone's backInFront).
            if this.chat_in_sight() && !was {
                this.back_in_sight(false, cx);
            }
            cx.notify();
        })
        .detach();

        let gif = gifs::GifSearch::new(window, cx);
        let stickers = stickers::StickerUi::new(window, cx);
        let emoji_search = emoji_search::EmojiSearch::new(window, cx);
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder(guild_core::chat_pages::find::WORDS.search.text()));
        cx.subscribe_in(&search_input, window, |this: &mut Self, _input, ev: &InputEvent, _window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.run_search(cx)
            }
        })
        .detach();

        // Tell servers we're offline on the way out (if we share presence),
        // and close the camera and the share.
        // The app's own, holding this view: on Linux and Windows closing
        // the window quits, and it would have gone by then.
        let me = cx.entity();
        App::on_app_quit(cx, move |cx| {
            me.update(cx, |app, _| {
                app.quit_presence();
                app.quit_video();
            });
            async {}
        })
        .detach();

        // Typing indicators and notices expire; refresh every second.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1000)).await;
            let ok = this.update(cx, |app, cx| app.tick(cx)).is_ok();
            if !ok {
                break;
            }
        })
        .detach();

        let mut app = GuildApp {
            // It may have ended before this window was here to be told.
            history_card: client.history_card(),
            client,
            rt,
            servers: vec![],
            selected_server: HOME.into(),
            tree: ChannelTree::default(),
            selected_group: None,
            messages: Default::default(),
            members: MemberList::default(),
            typing: vec![],
            server_emoji: vec![],
            composer,
            reply: None,
            picker_for: None,
            picker_closed: None,
            composer_picker_closed: None,
            closing_press: None,
            selected_member: None,
            notice: None,
            notice_good: None,
            images: HashMap::new(),
            pending_images: HashSet::new(),
            scroll: Default::default(),
            last_typing_sent: None,
            emoji_seq: 0,
            picker_category: 0,
            emoji_search,
            manifest: None,
            editing: None,
            pending_files: vec![],
            drafts: Default::default(),
            composer_picker: None,
            attachments: HashMap::new(),
            pending_attachments: HashSet::new(),
            server_menu: false,
            stickers,
            maker: None,
            dock_badge: 0,
            rail: Default::default(),
            profiles: Default::default(),
            schedules: Default::default(),
            real_account: false,
            revealed: HashSet::new(),
            mention: None,
            slash: None,
            emoji_popup: None,
            lists_in: Default::default(),
            command_hint: None,
            pins_open: false,
            chat_media: None,
            flash: None,
            user_card: None,
            webhook_card: None,
            viewing: Default::default(),
            stories: Default::default(),
            timer_menu: false,
            search_input,
            search: None,
            search_seq: 0,
            search_placeholder: String::new(),
            chan_menu: None,
            cat_menu: None,
            apps_menu: None,
            select_popup: None,
            app_commands: vec![],
            server_menu_page: None,
            toasts: vec![],
            news: Default::default(),
            updates: None,
            notify_fold: Default::default(),
            notes_gathering: false,
            window_active: in_front(window),
            behind_lock: false,
            system_notify,
            member_menu: None,
            copy_menu: None,
            rail_menu: None,
            tree_at: Instant::now(),
            slow_sent: HashMap::new(),
            voice_files: HashMap::new(),
            playing: None,
            playback: Default::default(),
            downloads: Default::default(),
            styles: Default::default(),
            play_seq: 0,
            events: vec![],
            events_pending: false,
            thread: None,
            threads_open: false,
            in_thread: None,
            forum_filter: Vec::new(),
            automod_block: None,
            faces: Default::default(),
            onboard_offered: HashSet::new(),
            super_mode: false,
            view_once: false,
            held: Default::default(),
            above: guild_core::above::Above::Start,
            buttons_pressed: Default::default(),
            last_form: None,
            gifs_saved: HashSet::new(),
            forwarding: None,
            gif,
            call: call_ui::CallUi { engine: calls.engine, capture: calls.capture, sounds: calls.sounds, ..Default::default() },
            voice_rec: voice_rec::VoiceRec::new(calls.mic),
            code_here: None,
            bursts_seen: HashMap::new(),
            bursts_playing: HashMap::new(),
            onboard_check: false,
            home: Default::default(),
            nav: Default::default(),
            jumps: Default::default(),
            map: None,
        };
        app.reload_servers();
        // Open the first real server if there is one.
        if let Some(s) = app.servers.iter().find(|s| s.id != HOME).map(|s| s.id.clone()) {
            app.select_server(s, cx);
        } else {
            app.select_server(HOME.into(), cx);
        }
        app.watch_forms(window, cx);
        app.watch_calls(window, cx);
        app.watch_video(window, cx);
        app.watch_keys(window, cx);
        app.watch_lock(window, cx);
        app
    }

    // ------------------------------------------------------------ state sync

    /// Keep the Dock icon's badge up to date (a real account's window, not
    /// the demo's or the screenshots').
    pub(crate) fn badge_the_dock(&mut self) {
        self.real_account = true;
        self.reload_servers();
    }

    fn reload_servers(&mut self) {
        self.servers = self.client.servers();
        self.rail.items = self.client.rail();
        // The Dock badge: core's app badge, what the rail badges (every
        // unread message at home, mentions in servers), the phone's icon's
        // too. Kept up while the window is closed too.
        let badge = guild_core::engine::app_badge::count(&self.servers);
        if self.real_account && badge != self.dock_badge {
            self.dock_badge = badge;
            crate::dock::set_badge(badge);
        }
    }

    fn reload_tree(&mut self) {
        self.tree = self.client.channels(&self.selected_server);
        if self.selected_server == HOME {
            self.home.reload(&self.client, self.selected_gid().as_ref());
        }
        self.onboard_check = true;
        self.tree_at = Instant::now();
        self.reload_events();
        self.members = if self.selected_server == HOME { MemberList::default() } else { self.client.members(&self.selected_server) };
        self.server_emoji = if self.selected_server == HOME { vec![] } else { self.client.emoji(&self.selected_server) };
        self.manifest = self.server_id().and_then(|s| self.client.manifest(&s));
        self.app_commands = self.selected_gid().map(|g| self.client.commands_in(&g, "")).unwrap_or_default().into_iter().filter(|c| c.kind == "message" || c.kind == "user").collect();
    }

    fn first_joined(&self) -> Option<String> {
        if self.selected_server == HOME {
            return self.home.first();
        }
        self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.joined).map(|c| c.group.clone())
    }

    fn selected_gid(&self) -> Option<GroupId> {
        self.selected_group.as_deref().and_then(|g| group_id(g).ok())
    }

    fn reload_messages(&mut self) {
        self.reload_scheduled();
        let Some(g) = self.selected_gid() else {
            self.messages.clear();
            self.typing.clear();
            return;
        };
        let at_bottom = self.is_at_bottom();
        let id = |m: Option<&MessageView>| m.map(|m| (m.author.clone(), m.sent_at));
        let (first, last) = (id(self.messages.first()), id(self.messages.last()));
        let was = self.messages.last().map(|m| m.group.clone());
        let fresh = was.as_deref() != self.selected_group.as_deref();
        let moved = std::mem::take(&mut self.held.moved);
        // The newest aren't held, or weren't: that one is asked for.
        let short = self.more_below() || self.held.short;
        let far = short.then(|| self.client.messages(&g, 1, None).pop()).flatten();
        if !fresh && far.as_ref().is_some_and(|m| m.is_me && m.sent_at > self.held.newest_at) {
            // We wrote: down to it.
            self.hold_newest();
            self.held.moved = false;
        }
        let sending = self.sending_rows();
        self.messages = self.client.messages(&g, self.held.limit, self.held.before).into();
        self.carry_previews(sending);
        let newest = far.or_else(|| self.messages.last().cloned());
        let newest_changed = if short { newest.as_ref().is_some_and(|m| m.sent_at != self.held.newest_at) } else { id(self.messages.last()) != last };
        let mine = newest.as_ref().is_some_and(|m| m.is_me);
        let follow = unread::follow(at_bottom, fresh, newest_changed, mine);
        // Scrolled up: new ones below would push the oldest shown off the
        // top and slide everything up a row. Show more instead, so nothing
        // above moves.
        let staying = !fresh && !follow && !moved && !self.more_below() && self.jumps.want.is_none();
        if let Some((author, sent_at)) = unread::fell_off(first.as_ref(), &self.messages, staying) {
            let oldest = MessageRef { group: g.clone(), author: Aci(author), sent_at };
            if let Some(depth) = self.client.message_depth(&oldest).filter(|d| *d > self.held.limit) {
                self.held.limit = depth;
                self.messages = self.client.messages(&g, depth, None).into();
            }
        }
        if !fresh && !moved && self.jumps.want.is_none() {
            self.let_go(follow);
        }
        self.above = self.client.above(&g);
        self.typing = self.client.typing(&g);
        if self.jumps.want.is_some() {
            // A jump is waiting for the next draw: leave it be.
        } else if follow {
            self.jumps.want = Some(unread::Want::Bottom);
        } else if newest_changed {
            // Scrolled up: stay, and Jump to Present counts what came in.
            self.jumps.unseen += if short || self.more_below() {
                self.client.newer_than(&g, self.held.newest_at).others
            } else {
                unread::new_below(&self.messages, last.as_ref().map(|(a, t)| (a.as_str(), *t)))
            };
        }
        self.held.newest_at = newest.map_or(0, |m| m.sent_at);
        self.forget_marker_on_act();
        self.read_shown();
    }

    /// Something in the chat is about to grow: at the newest messages, stay
    /// there.
    fn stay_at_bottom(&self) {
        if self.is_at_bottom() {
            self.scroll.scroll_to_bottom();
        }
    }

    /// At the chat's newest message. (The end of the list isn't, while it's
    /// let go of those: held.rs.)
    fn is_at_bottom(&self) -> bool {
        !self.more_below() && !self.held.short && at_newest(&self.scroll)
    }

    fn on_changes(&mut self, batch: Vec<Change>, cx: &mut Context<Self>) {
        let mut servers = false;
        let mut tree = false;
        let mut msgs = false;
        let mut thread_dirty = false;
        let sel = self.selected_gid();
        for c in batch {
            let message = matches!(c, Change::Messages { .. });
            match c {
                Change::Servers => servers = true,
                Change::Channels { server } | Change::Members { server } => {
                    if server == self.selected_server {
                        tree = true;
                        // Names and role colours in the open channel come from the manifest.
                        msgs = true;
                    }
                    servers = true;
                }
                Change::Messages { group } | Change::Typing { group } => {
                    if Some(group) == sel {
                        msgs = true;
                    }
                    if self.thread.as_ref().is_some_and(|t| t.group == group.to_base64()) {
                        thread_dirty = true;
                    }
                    if message {
                        self.chat_media_changed(&group, cx);
                    }
                    servers = true;
                }
                // Core keeps whether we're connected (my_presence_view's line).
                Change::Connection { connected } => {
                    // Back online: pictures that failed (a blocked file
                    // server, say) load again when next shown, as guild-core
                    // tries the file servers again now (DESIGN.md, Slow networks).
                    if connected {
                        self.attachments.retain(|_, l| !matches!(l, Loaded::Failed { .. }));
                    }
                }
                Change::Notice { text } => self.notice = Some((text, Instant::now())),
                // Their photo and card are fetched again when next shown.
                Change::Profile { who } => {
                    self.faces.forget(&who.0);
                    if self.user_card.as_ref().is_some_and(|(a, _)| *a == who.0) {
                        self.load_profile(&who.0, cx);
                    }
                    cx.notify();
                }
                Change::Stories => self.stories_changed(cx),
                Change::CallLinks => self.call_links_changed(cx),
                Change::Reports { .. } => cx.notify(),
                Change::Scheduled => {
                    self.reload_scheduled();
                    // Its line about what couldn't go.
                    tree |= self.selected_server == HOME;
                }
                Change::Downloads => self.downloads_changed(cx),
                Change::File { id } => self.file_changed(&id, cx),
                Change::HistoryCard => self.history_card = self.client.history_card(),
                // Drawn from core each time.
                Change::NotifyProfiles => cx.notify(),
                Change::ChatStyle => self.chat_styles_changed(cx),
                Change::Forwarding { text, .. } => self.forward_progress(text, cx),
                Change::LinkCode { url, until } => self.code_came(&url, until, cx),
                Change::Upload { group, sent_at, sending } => {
                    if Some(group) == sel {
                        self.apply_upload(sent_at, sending);
                        cx.notify();
                    }
                }
            }
        }
        if servers {
            let mentions = inbox::badge(&self.servers);
            self.reload_servers();
            // A mention came in or was read: the open inbox reads again.
            if inbox::badge(&self.servers) != mentions {
                self.reload_inbox(cx);
            }
            // The selected server may have just been deleted or left.
            if !self.servers.iter().any(|s| s.id == self.selected_server) {
                self.select_server(HOME.into(), cx);
            }
            tree = true;
        }
        if tree {
            self.reload_tree();
            // The open channel may have been deleted or hidden from us.
            if self.selected_group.is_some() && self.current_channel().is_none() {
                self.selected_group = self.first_joined();
                self.editing = None;
                msgs = true;
            }
        }
        if msgs {
            self.reload_messages();
        }
        if thread_dirty || tree {
            self.reload_thread();
        }
        // Brought up onto a stage, or taken down: at once (call_state.rs).
        self.stage_follow(cx);
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.idle_tick(cx);
        self.call_tick(cx);
        if self.ringing_shown() {
            self.reload_messages();
            cx.notify();
        }
        if let Some(g) = self.selected_gid() {
            let typing = self.client.typing(&g);
            if typing != self.typing {
                self.typing = typing;
                cx.notify();
            }
        }
        if let Some((_, at)) = &self.notice {
            if at.elapsed() > Duration::from_secs(7) {
                self.notice = None;
                cx.notify();
            }
        }
        if let Some((_, at)) = &self.flash {
            if at.elapsed() > pins::FLASH {
                self.flash = None;
                cx.notify();
            }
        }
        self.expire_toasts(cx);
        // Events go live and end on their own.
        if self.selected_server != HOME && self.reload_events() {
            cx.notify();
        }
        // Slowmode countdowns and timeouts run down by the second.
        let counting = self.current_channel().map(|c| c.slowmode > 0).unwrap_or(false) || self.tree.timed_out_until.is_some();
        if counting {
            if self.tree.timed_out_until.is_some_and(|u| u <= notify::now_ms()) {
                self.reload_tree();
            }
            cx.notify();
        }
    }

    pub fn notify_error(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.notice = Some((text.into(), Instant::now()));
        cx.notify();
    }

    /// The same place, for something that went well.
    pub fn notify_done(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.notice = Some((text.into(), now));
        self.notice_good = Some(now);
        cx.notify();
    }

    pub fn select_server(&mut self, id: String, cx: &mut Context<Self>) {
        self.go_to_server(id, None, cx);
    }

    /// Another server, at its chat `to`, else its first. Straight there:
    /// the first, opened on the way to another, was read.
    pub(super) fn go_to_server(&mut self, id: String, to: Option<String>, cx: &mut Context<Self>) {
        self.keep_spot();
        self.selected_server = id;
        self.selected_member = None;
        self.server_menu = false;
        self.server_menu_page = None;
        self.member_menu = None;
        self.copy_menu = None;
        self.apps_menu = None;
        self.select_popup = None;
        self.clear_channel_state();
        self.reload_tree();
        self.selected_group = to.or_else(|| self.first_joined());
        if let Some(g) = &self.selected_group {
            self.client.note_visit(g);
        }
        self.take_marker();
        self.reload_messages();
        self.open_scroll();
        self.note_visit();
        cx.notify();
    }

    /// Drop what belongs to the open channel: reply, pickers, edit, files.
    fn clear_channel_state(&mut self) {
        // Going to a chat leaves the map.
        self.map = None;
        self.nav.narrow.put_away();
        self.call.view = None;
        self.call.tray = None;
        self.held = Default::default();
        self.reply = None;
        self.picker_for = None;
        self.composer_picker = None;
        self.editing = None;
        self.leave_files();
        self.close_lists();
        self.pins_open = false;
        self.flash = None;
        self.timer_menu = false;
        self.chan_menu = None;
        self.cat_menu = None;
        self.copy_menu = None;
        self.user_card = None;
        self.leave_thread();
        self.threads_open = false;
        self.forum_filter.clear();
        self.automod_block = None;
        self.jumps = Default::default();
    }

    fn select_channel(&mut self, group: String, cx: &mut Context<Self>) {
        self.keep_spot();
        self.client.note_visit(&group);
        self.selected_group = Some(group);
        self.clear_channel_state();
        self.take_marker();
        self.reload_messages();
        self.open_scroll();
        self.note_visit();
        self.notification_seen(cx);
        cx.notify();
    }

    // Programmatic UI steps, used by the `--screenshot` driver.
    #[allow(dead_code)]
    pub fn debug_select_channel(&mut self, name: &str, cx: &mut Context<Self>) {
        let g = self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == name).map(|c| c.group.clone());
        match g {
            Some(g) => self.select_channel(g, cx),
            None => tracing::error!("shot step: no channel or chat named {name} here"),
        }
    }
    #[allow(dead_code)]
    pub fn debug_select_member(&mut self, name: &str, cx: &mut Context<Self>) {
        self.selected_member = self.members.sections.iter().flat_map(|s| s.members.iter()).find(|m| m.name == name).map(|m| m.aci.clone());
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_open_picker_on(&mut self, text: &str, cx: &mut Context<Self>) {
        self.picker_for = self.messages.iter().rev().find(|m| m.body.contains(text)).and_then(|m| self.message_ref(m));
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_open_picker_on_last(&mut self, cx: &mut Context<Self>) {
        self.picker_for = self.messages.last().and_then(|m| self.message_ref(m));
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_picker_category(&mut self, k: usize, cx: &mut Context<Self>) {
        self.picker_category = k;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_close_picker(&mut self, cx: &mut Context<Self>) {
        self.viewing.emoji = None;
        self.picker_for = None;
        self.composer_picker = None;
        self.server_menu = false;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_composer_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        message_box::put(&self.composer, text.to_string(), window, cx);
        self.composer.update(cx, |s, cx| {
            s.focus(window, cx);
        });
        self.update_mention(cx);
    }
    #[allow(dead_code)]
    pub fn debug_composer_insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.composer.update(cx, |s, cx| s.insert(text, window, cx));
        self.close_lists();
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_accept_mention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.accept_mention(None, window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_reveal_spoilers(&mut self, cx: &mut Context<Self>) {
        for m in &self.messages {
            for run in 1..=8 {
                self.revealed.insert((m.group.clone(), m.sent_at, run));
            }
        }
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_plus_menu(&mut self, cx: &mut Context<Self>) {
        self.composer_picker = Some(ComposerPicker::Plus(paste::Stage::Channel));
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_open_poll_dialog(&mut self, question: &str, options: &[&str], multiple: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_poll_dialog(Some((question.into(), options.iter().map(|o| o.to_string()).collect(), multiple)), window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_open_pins(&mut self, open: bool, cx: &mut Context<Self>) {
        self.pins_open = open;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_jump_to_oldest_pin(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.selected_gid() else { return };
        if let Some(r) = self.client.pinned(&g).last().and_then(|m| self.message_ref(m)) {
            self.jump_to(&r, cx);
        }
    }
    /// The newest loaded message by `author` whose text contains `text`.
    #[allow(dead_code)]
    pub fn debug_ref_of(&self, author: &str, text: &str) -> Option<MessageRef> {
        self.messages.iter().rev().find(|m| m.author_name == author && m.body.contains(text) && !m.deleted).and_then(|m| self.message_ref(m))
    }
    /// A point over that message, to hover it.
    #[allow(dead_code)]
    pub fn debug_point_over(&self, author: &str, text: &str) -> Option<Point<Pixels>> {
        let ix = self.messages.iter().rposition(|m| m.author_name == author && m.body.contains(text))?;
        // Child bounds are laid out unscrolled.
        let b = self.scroll.bounds_for_item(self.item_of(ix))?;
        Some(point(b.left() + px(420.), b.top() + self.scroll.offset().y + px(14.)))
    }
    /// Scroll so the message before that one is at the top, leaving room
    /// above it for the hover bar.
    #[allow(dead_code)]
    pub fn debug_scroll_near(&mut self, author: &str, text: &str, cx: &mut Context<Self>) {
        if let Some(ix) = self.messages.iter().rposition(|m| m.author_name == author && m.body.contains(text)) {
            self.jumps.hold.release();
            self.scroll.scroll_to_top_of_item(ix);
            cx.notify();
        }
    }
    #[allow(dead_code)]
    pub fn debug_confirm_delete_of(&mut self, author: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.messages.iter().rev().find(|m| m.author_name == author && m.body.contains(text) && !m.deleted).cloned() {
            if let Some(r) = self.message_ref(&m) {
                self.confirm_delete(r, m.author_name.clone(), m.body.clone(), window, cx);
            }
        }
    }
    #[allow(dead_code)]
    pub fn debug_clear_toasts(&mut self, cx: &mut Context<Self>) {
        self.toasts.clear();
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_search(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let q = query.to_string();
        self.search_input.update(cx, |s, cx| s.set_value(q, window, cx));
        self.run_search(cx);
    }
    #[allow(dead_code)]
    pub fn debug_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search(window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_search_count(&self) -> Option<usize> {
        self.search.as_ref().filter(|s| !s.loading).map(|s| s.hits.len())
    }
    #[allow(dead_code)]
    pub fn debug_open_hit(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(h) = self.search.as_ref().and_then(|s| s.hits.get(i).cloned()) {
            self.navigate(h.server.clone(), h.message.group.clone(), cx);
            if let Some(r) = self.message_ref(&h.message) {
                self.jump_to(&r, cx);
            }
        }
    }
    #[allow(dead_code)]
    pub fn debug_chan_menu(&mut self, name: &str, at: Point<Pixels>, cx: &mut Context<Self>) {
        let in_server = self.selected_server != HOME;
        if let Some(ch) = self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == name).cloned() {
            let shown = if in_server && ch.kind != "group" { format!("#{}", ch.name) } else { ch.name.clone() };
            self.chan_menu = Some(ChanMenu { group: ch.group.clone(), name: shown, kind: ch.kind.clone(), in_server, report_spam: ch.can_report_spam, at, page: None });
            cx.notify();
        }
    }
    #[allow(dead_code)]
    pub fn debug_close_menus(&mut self, cx: &mut Context<Self>) {
        self.chan_menu = None;
        self.cat_menu = None;
        self.server_menu = false;
        self.server_menu_page = None;
        self.timer_menu = false;
        self.user_card = None;
        self.member_menu = None;
        self.copy_menu = None;
        self.rail_menu = None;
        self.close_schedule_menu();
        self.apps_menu = None;
        self.select_popup = None;
        self.threads_open = false;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_new_post(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ch) = self.current_channel().cloned() {
            let media = ch.kind == "media";
            self.open_new_post(ch.group, ch.tags, media, window, cx);
        }
    }
    #[allow(dead_code)]
    pub fn debug_new_media_post(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ch) = self.current_channel().cloned() {
            self.open_new_post_with(ch.group, ch.tags, true, Some(file), window, cx);
        }
    }
    #[allow(dead_code)]
    pub fn debug_forum_filter(&mut self, tag: Option<&str>, cx: &mut Context<Self>) {
        self.forum_filter = tag.map(|t| vec![t.to_string()]).unwrap_or_default();
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_send_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.source_to_content(text);
        message_box::put(&self.composer, content, window, cx);
        self.send(window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_clear_automod(&mut self, cx: &mut Context<Self>) {
        self.automod_block = None;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn composer_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |s, cx| s.set_value("", window, cx));
        self.pending_files.clear();
        self.view_once = false;
        self.close_lists();
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_select_channel_group(&mut self, group: &str, cx: &mut Context<Self>) {
        self.select_channel(group.to_string(), cx);
    }
    #[allow(dead_code)]
    pub fn debug_super_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.super_mode = on;
        cx.notify();
    }
    /// A super reaction burst is playing.
    #[allow(dead_code)]
    pub fn debug_bursting(&self) -> bool {
        !self.bursts_playing.is_empty()
    }
    #[allow(dead_code)]
    pub fn debug_accept_slash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.accept_slash(None, window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_confirm_age(&mut self, cx: &mut Context<Self>) {
        self.confirm_age(cx);
    }
    #[allow(dead_code)]
    pub fn debug_open_onboarding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_onboarding(window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_open_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ch) = self.current_channel().cloned() else { return };
        let Ok(g) = group_id(&ch.group) else { return };
        let targets = self.client.follow_targets(&g);
        self.open_follow(g, ch.name, targets, window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_status_menu(&mut self, open: bool, cx: &mut Context<Self>) {
        self.faces.menu = open;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_custom_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_custom_status(window, cx);
    }
    #[allow(dead_code)]
    /// A member's card by name, or anyone's by ACI.
    pub fn debug_card_at(&mut self, who: &str, at: Point<Pixels>, cx: &mut Context<Self>) {
        let aci = self.members.sections.iter().flat_map(|s| s.members.iter()).find(|m| m.name == who).map(|m| m.aci.clone());
        if let Some(aci) = aci.or_else(|| Some(who.to_string())) {
            self.user_card = None;
            self.show_user(aci, at, cx);
        }
    }
    #[allow(dead_code)]
    pub fn debug_close_card(&mut self, cx: &mut Context<Self>) {
        self.user_card = None;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_open_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_rules(window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_close_thread(&mut self, cx: &mut Context<Self>) {
        self.close_thread(cx);
    }
    #[allow(dead_code)]
    pub fn debug_server_notify_menu(&mut self, cx: &mut Context<Self>) {
        self.server_menu = true;
        self.server_menu_page = Some(guild_core::notify_menu::EntryKind::Levels);
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_timer_menu(&mut self, cx: &mut Context<Self>) {
        self.timer_menu = true;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_new_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_message(window, cx);
    }
    /// Open the card of the latest message's author called `name`.
    #[allow(dead_code)]
    pub fn debug_show_user(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(ix) = self.messages.iter().rposition(|m| m.author_name == name) else { return };
        let aci = self.messages[ix].author.clone();
        let at = self.scroll.bounds_for_item(self.item_of(ix)).map(|b| point(b.left() + px(70.), b.top() + self.scroll.offset().y + px(30.))).unwrap_or(point(px(400.), px(300.)));
        self.user_card = None;
        self.show_user(aci, at, cx);
    }
    #[allow(dead_code)]
    pub fn debug_group_b64(&self, channel: &str) -> Option<String> {
        self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == channel).map(|c| c.group.clone())
    }
    /// Start editing our latest message.
    #[allow(dead_code)]
    pub fn debug_edit_last_own(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.messages.iter().rev().find(|m| m.is_me && !m.deleted).cloned() {
            if let Some(r) = self.message_ref(&m) {
                self.start_edit(r, m.source.clone(), m.body.clone(), window, cx);
            }
        }
    }
    #[allow(dead_code)]
    pub fn debug_cancel_edit(&mut self, cx: &mut Context<Self>) {
        self.editing = None;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_last_own(&self) -> Option<MessageRef> {
        self.messages.iter().rev().find(|m| m.is_me && !m.deleted).and_then(|m| self.message_ref(m))
    }
    #[allow(dead_code)]
    pub fn debug_confirm_delete_last_own(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.messages.iter().rev().find(|m| m.is_me && !m.deleted).cloned() {
            if let Some(r) = self.message_ref(&m) {
                self.confirm_delete(r, m.author_name.clone(), m.body.clone(), window, cx);
            }
        }
    }
    #[allow(dead_code)]
    pub fn debug_view_once(&mut self, on: bool, cx: &mut Context<Self>) {
        self.view_once = on;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_stage_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.stage_files(paste::Stage::Channel, vec![path], cx);
    }
    #[allow(dead_code)]
    pub fn debug_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send(window, cx);
    }
    #[allow(dead_code)]
    /// A composer toolbar button: open its pop-up, or close it if open (or
    /// if the press that reached the button had just closed it).
    fn toggle_composer_picker(&mut self, p: ComposerPicker) {
        let just_closed = self.composer_picker_closed.take().is_some_and(|(q, at)| q == p && at.elapsed() < Duration::from_millis(400));
        self.composer_picker = if self.composer_picker == Some(p) || just_closed { None } else { Some(p) };
        match self.composer_picker {
            Some(ComposerPicker::Stickers(_)) => self.sticker_picker_opens(),
            // Opens on Favourites, or on Search with none saved.
            Some(ComposerPicker::Gifs(_)) => self.gif.on_search = self.client.gifs().is_empty() && self.client.gif_search_on(),
            _ => {}
        }
    }

    /// A press outside it, or its Esc.
    fn close_composer_picker(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.composer_picker.take() {
            self.composer_picker_closed = Some((p, Instant::now()));
            cx.notify();
        }
    }

    /// Whether the press of this click, on a menu's button, had just closed
    /// that menu: it doesn't open again.
    fn closed_by_press(&mut self, click: &ClickEvent) -> bool {
        let press = self.closing_press.take();
        matches!(click, ClickEvent::Mouse(m) if press == Some(m.down.position))
    }

    pub fn debug_composer_picker(&mut self, stickers: bool, cx: &mut Context<Self>) {
        if stickers {
            self.sticker_picker_opens();
        }
        self.composer_picker = Some(if stickers { ComposerPicker::Stickers(paste::Stage::Channel) } else { ComposerPicker::Emoji(paste::Stage::Channel) });
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_server_menu(&mut self, cx: &mut Context<Self>) {
        self.server_menu = true;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_group_of(&self, channel: &str) -> Option<GroupId> {
        self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == channel).and_then(|c| group_id(&c.group).ok())
    }
    #[allow(dead_code)]
    pub fn debug_member_aci(&self, name: &str) -> Option<Aci> {
        self.members.sections.iter().flat_map(|s| s.members.iter()).find(|m| m.name == name).map(|m| Aci(m.aci.clone()))
    }
    #[allow(dead_code)]
    pub fn debug_answer_request(&mut self, answer: guild_core::RequestAnswer, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ch) = self.current_channel().cloned() {
            self.answer_request(ch.group, ch.name, answer, window, cx);
        }
    }
    #[allow(dead_code)]
    pub fn debug_user_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        safety::open_user_settings(cx.entity(), window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_safety_number(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.current_channel().and_then(|c| dm::dm_peer(&c.group)) {
            self.open_safety_number(p, window, cx);
        }
    }
    #[allow(dead_code)]
    pub fn debug_attachment_of(&self, text: &str) -> Option<Attachment> {
        self.messages.iter().find(|m| m.body.contains(text)).and_then(|m| m.attachments.first().cloned())
    }
    #[allow(dead_code)]
    pub fn debug_member_menu(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(aci) = self.debug_member_aci(name) {
            let row = self.members.sections.iter().flat_map(|s| s.members.iter()).position(|m| m.aci == aci.0).unwrap_or(0);
            self.open_member_menu(aci.0, true, point(px(1090.), px(120. + 50. * row as f32)), cx);
        }
    }
    #[allow(dead_code)]
    pub fn debug_open_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_events(window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_event_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_event_form(None, window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_open_thread(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_thread(id.to_string(), window, cx);
    }
    #[allow(dead_code)]
    pub fn debug_threads_list(&mut self, cx: &mut Context<Self>) {
        self.threads_open = true;
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_prompt_thread(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.messages.iter().find(|m| m.body.contains(text)).cloned() {
            if let Some(r) = self.message_ref(&m) {
                self.prompt_create_thread(r, &m.body, window, cx);
            }
        }
    }
    #[allow(dead_code)]
    pub fn debug_ref_containing(&self, text: &str) -> Option<MessageRef> {
        self.messages.iter().find(|m| m.body.contains(text)).and_then(|m| self.message_ref(m))
    }
    #[allow(dead_code)]
    pub fn debug_channel_id(&self, name: &str) -> Option<String> {
        self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == name).map(|c| c.id.clone())
    }

    /// Start (or go to) a 1:1 chat; for the member panel.
    pub fn open_dm_with(&mut self, peer: Aci, cx: &mut Context<Self>) {
        self.open_dm(peer, cx);
    }

    pub fn clear_member_selection(&mut self) {
        self.selected_member = None;
    }
    #[allow(dead_code)]
    pub fn clear_member_selection_notify(&mut self, cx: &mut Context<Self>) {
        self.selected_member = None;
        cx.notify();
    }

    pub fn server_id(&self) -> Option<ServerId> {
        (self.selected_server != HOME).then(|| ServerId(self.selected_server.clone()))
    }

    /// The server's invite mode ("off", "approval", "open") and its link,
    /// if it's on and we may invite.
    pub fn invite_state(&self) -> (String, Option<String>) {
        (self.tree.invites.clone(), self.tree.invite_link.clone())
    }

    /// The link's limits: expiry (ms) and max uses, and core's words for
    /// them (None while the link is off).
    pub fn invite_limits(&self) -> (Option<u64>, Option<u32>, Option<guild_core::admin_view::InviteStatus>) {
        let t = &self.tree;
        (t.invite_expires_at, t.invite_max_uses, t.invite_status.clone())
    }

    /// The server's invite codes (Discord's invites), for people who may invite.
    pub fn invite_codes(&self) -> Vec<guild_core::views::InviteCodeView> {
        self.tree.invite_codes.clone()
    }

    pub fn manifest(&self) -> Option<&Manifest> {
        self.manifest.as_ref()
    }

    pub fn server_name(&self) -> String {
        self.manifest.as_ref().map(|m| m.name.clone()).unwrap_or_default()
    }

    pub fn tree(&self) -> &ChannelTree {
        &self.tree
    }

    pub fn members_list(&self) -> &MemberList {
        &self.members
    }

    /// Follow or unfollow an opt-in channel. The server's admins then add
    /// you to (or take you out of) its Signal group.
    fn follow(&mut self, channel: String, follow: bool, cx: &mut Context<Self>) {
        let Some(server) = self.server_id() else { return };
        self.run(cx, move |c| async move { c.follow_channel(&server, &guild_core::ChannelId(channel), follow).await });
    }

    fn current_channel(&self) -> Option<&ChannelView> {
        let g = self.selected_group.as_ref()?;
        self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| &c.group == g)
    }

    // --------------------------------------------------------------- actions

    /// Run a client future on tokio and report errors as a notice.
    pub fn run<F, T>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(Client) -> F)
    where
        F: std::future::Future<Output = Result<T, guild_core::ClientError>> + Send + 'static,
        T: Send + 'static,
    {
        let h = self.rt.spawn(f(self.client.clone()));
        // AutoMod refusing an edit or a poll shows inline, like a send.
        let group = self.selected_group.clone();
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let err = match res {
                Ok(Ok(_)) => None,
                Ok(Err(e @ guild_core::ClientError::AutoMod { .. })) if group.is_some() => {
                    let text = moderation::error_text(&e);
                    let _ = this.update(cx, |app, cx| {
                        app.automod_block = group.map(|group| screening::AutoModBlock { group, thread: None, text });
                        cx.notify()
                    });
                    None
                }
                Ok(Err(e)) => Some(moderation::error_text(&e)),
                Err(e) => Some(crate::outcome::broke_off(&e)),
            };
            if let Some(e) = err {
                let _ = this.update(cx, |app, cx| app.notify_error(e, cx));
            }
        })
        .detach();
    }

    /// Like [`Self::run`], then hand the result back to the view.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Mention tokens go out as <@aci>, which core makes Signal mentions.
        let text = rich::content_to_source(&self.composer.read(cx).content());
        if self.command_unfinished(&text, false, cx) {
            return;
        }
        self.close_lists();
        if text.trim().is_empty() && self.pending_files.is_empty() {
            return;
        }
        let Some(g) = self.selected_gid() else { return };
        // Slowmode: the text and the files stay until they may go.
        if self.selected_group.clone().is_some_and(|group| self.slowmode_holds(&group, cx)) {
            return;
        }
        let files = std::mem::take(&mut self.pending_files);
        // View-once: the one photo or video alone, no caption; what's typed
        // stays in the box.
        if std::mem::take(&mut self.view_once) && guild_core::staging::view_once_ok(&staged_files(&files), guild_core::paste::Composer::Chat) {
            let group = self.selected_group.clone().unwrap_or_default();
            let path = files[0].path.to_string_lossy().into_owned();
            let photos = downloads::picked_quality(&files);
            let restore = screening::Restore { input: self.composer.clone(), text: text.clone(), files: files.clone(), reply: None, thread_reply: None };
            self.run_send(window, cx, group, None, restore, move |c| async move { c.start_view_once_at(&g, &path, photos).await });
            self.to_newest();
            cx.notify();
            return;
        }
        let back = self.reply.take();
        let reply = back.as_ref().map(|r| r.target.clone());
        self.composer.update(cx, |s, cx| s.set_value("", window, cx));
        self.last_typing_sent = None;
        self.composer_picker = None;
        // Core may refuse it (AutoMod, a timeout): then the text, files and
        // reply come back.
        let group = self.selected_group.clone().unwrap_or_default();
        let restore = screening::Restore { input: self.composer.clone(), text: text.clone(), files: files.clone(), reply: back, thread_reply: None };
        if files.is_empty() && guild_core::typed_shortcut::runs(&text, reply.is_some()) {
            // A built-in command or a typed shortcut runs in core; the rest goes as typed (app/builtin_cmds.rs).
            self.send_command(window, cx, g, text, reply, restore);
        } else if files.is_empty() {
            // Shows at once; a failure stays in the chat to retry (app/sending.rs).
            self.run_send(window, cx, group, None, restore, move |c| async move {
                c.typing_started(&g, false).await;
                c.start_text(&g, &text, reply.as_ref()).await
            });
        } else {
            // A message each, the text as the first one's caption and the
            // reply on it, as the phone sends them (core's
            // start_attachments). Each shows at once and uploads on its
            // own (app/sending.rs); a refusal queues none.
            let paths: Vec<String> = files.iter().map(|f| f.path.to_string_lossy().into_owned()).collect();
            let photos = downloads::picked_quality(&files);
            self.run_send(window, cx, group, None, restore, move |c| async move {
                c.typing_started(&g, false).await;
                c.start_attachments_at(&g, &paths, &text, reply.as_ref(), photos).await
            });
        }
        self.to_newest();
        cx.notify();
    }

    /// Files to wait above that composer (the channel's, or the open
    /// thread's).
    fn stage_files(&mut self, at: paste::Stage, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        // The composer grows; keep the newest messages in view.
        if at == paste::Stage::Channel {
            self.stay_at_bottom();
        }
        // Which wait, and why the rest don't, are core's (the phone's too):
        // not one already there, none over Signal's limit, ten at most.
        let adding: Vec<PendingFile> = paths.into_iter().map(|path| PendingFile { size: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0), path, photos: None }).collect();
        let staged = guild_core::staging::stage(&staged_files(self.staged(at)), &staged_files(&adding));
        if let Some(waiting) = self.staged_mut(at) {
            waiting.extend(staged.take.iter().map(|&i| adding[i].clone()));
        }
        if let Some(why) = staged.notice {
            self.notify_error(why, cx);
        }
        cx.notify();
    }

    /// Edit in place, starting from the text as typed so formatting and
    /// mentions (shown as "@Name" tokens) survive.
    fn start_edit(&mut self, target: MessageRef, source: String, shown: String, window: &mut Window, cx: &mut Context<Self>) {
        self.picker_for = None;
        let original = if source.is_empty() { shown.clone() } else { source };
        let content = self.source_to_content(&original);
        let input = message_box::new("", window, cx);
        message_box::put(&input, content, window, cx);
        let sub = cx.subscribe_in(&input, window, |this: &mut Self, input, ev: &InputEvent, window, cx| {
            if message_box::sends(input, ev, cx) {
                this.save_edit(window, cx);
            } else if matches!(ev, InputEvent::Change) {
                this.stay_at_bottom();
            }
        });
        // Taller than the message was: the newest one's box went half under
        // the composer.
        self.stay_at_bottom();
        input.update(cx, |s, cx| s.focus(window, cx));
        self.editing = Some(Editing { target, original, shown, input, _sub: sub });
        cx.notify();
    }

    fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editing.take() else { return };
        // As typed: core makes it what goes out (client/prepare_text.rs).
        let text = rich::content_to_source(&ed.input.read(cx).content());
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
        // Core drops what trails a message, never the first line's indent.
        if text.trim_end() == ed.original.trim_end() {
            return;
        }
        if text.trim().is_empty() {
            // Like Discord: emptying a message offers to delete it.
            let name = self.client.display_name(&self.client.me());
            self.confirm_delete(ed.target, name, ed.shown, window, cx);
            return;
        }
        let target = ed.target;
        self.run(cx, move |c| async move { c.edit_message(&target.group, target.sent_at, &text).await });
    }

    fn delete_message(&mut self, target: MessageRef, cx: &mut Context<Self>) {
        if self.editing.as_ref().map(|e| e.target == target).unwrap_or(false) {
            self.editing = None;
        }
        self.run(cx, move |c| async move { c.delete_for_everyone(&target).await });
        cx.notify();
    }

    fn confirm_delete(&mut self, target: MessageRef, author: String, body: String, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        let preview = if body.trim().is_empty() { guild_core::chat_pages::message::WORDS.attachment.to_string() } else { body };
        // Core's question (the phone's too), with the message quoted.
        let ask = guild_core::asks::delete_message_confirm(&author, target.author == self.client.me());
        forms::confirm_asked(window, cx, ask, Some((author, preview)), move |_, cx| {
            let target = target.clone();
            app.update(cx, |a, cx| a.delete_message(target, cx));
        });
    }

    /// Where a click in the emoji picker goes: a reaction, or the composer.
    fn picked(&mut self, target: &PickTarget, emoji: ReactionEmoji, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            PickTarget::React(r) if self.super_mode && self.selected_server != HOME => self.super_react(r.clone(), emoji, true, cx),
            PickTarget::React(r) => self.toggle_reaction(r.clone(), emoji, true, cx),
            PickTarget::Composer(at) => {
                let text = match emoji {
                    ReactionEmoji::Unicode(e) => e,
                    ReactionEmoji::Custom(n) => format!(":{n}: "),
                };
                self.composer_picker = None;
                self.box_at(*at).update(cx, |s, cx| {
                    s.focus(window, cx);
                    s.insert(text, window, cx);
                });
                cx.notify();
            }
            PickTarget::Sticker(s) => self.maker_emoji_picked(s.clone(), emoji, cx),
        }
    }

    /// The bytes of an attachment: from the client (which caches them on
    /// disk) or, for our own, from the file we sent.
    fn att_bytes(&self, src: &AttSrc) -> JoinHandle<Result<Vec<u8>, String>> {
        read_att(&self.rt, &self.client, src)
    }

    /// The system is short of memory (memory.rs): what isn't on the screen
    /// and can be made again goes.
    pub(crate) fn let_go_of_memory(&mut self, cx: &mut Context<Self>) {
        pictures::let_go(cx);
        self.styles.let_go_of_the_rest(cx);
        self.sticker_art_to(0, cx);
        self.gif_art_to(0, cx);
        self.client.let_go_of_memory();
    }

    /// An attachment as a picture, read again whenever it's decoded.
    fn att_picture(&self, src: &AttSrc) -> Held {
        let (rt, c, src) = (self.rt.clone(), self.client.clone(), src.clone());
        Held::named(src.key(), move || {
            let h = read_att(&rt, &c, &src);
            Box::pin(async move { h.await.map_err(|e| e.to_string())? })
        })
    }

    /// The image of an attachment, fetched on first use.
    fn attachment_image(&mut self, src: &AttSrc, cx: &mut Context<Self>) -> Option<Loaded> {
        let key = src.key();
        let had = self.attachments.get(&key).cloned();
        // While it's asked for again it still shows as failed.
        let times = match &had {
            Some(Loaded::Failed { times, until }) if *until <= cx.background_executor().now() => *times,
            Some(_) => return had,
            None => 0,
        };
        if self.pending_attachments.insert(key.clone()) {
            let (bytes, picture) = (self.att_bytes(src), self.att_picture(src));
            // Only its size is brought back: a chat asks for all it holds at
            // once, and those near the screen are read again to be drawn.
            let h = self.rt.spawn(async move { bytes.await.map_err(|e| e.to_string())?.map(|b| media::image_dims(&b)) });
            cx.spawn(async move |this, cx| {
                let mut failed = None;
                let loaded = match h.await.map_err(|e| e.to_string()).and_then(|r| r) {
                    Ok(Some(dims)) => Loaded::Image(picture, dims),
                    Ok(None) => Loaded::NotImage,
                    Err(e) => {
                        tracing::warn!("attachment fetch failed: {e}");
                        let wait = picture_wait(times + 1);
                        failed = Some(wait);
                        Loaded::Failed { times: times + 1, until: cx.background_executor().now() + wait }
                    }
                };
                let _ = this.update(cx, |app, cx| {
                    // A loaded image can be taller than its placeholder; stay pinned to the newest message.
                    let stick: Vec<rows::Scroll> = app.is_at_bottom().then_some(&app.scroll).into_iter().chain(app.thread.as_ref().map(|t| &t.scroll).filter(|s| at_newest(s))).cloned().collect();
                    app.pending_attachments.remove(&key);
                    app.attachments.insert(key, loaded);
                    for list in stick {
                        list.scroll_to_bottom();
                    }
                    cx.notify();
                });
                // Drawn then, if it's still on screen, it's asked for again.
                if let Some(wait) = failed {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }
            })
            .detach();
        }
        had
    }

    /// Ask where to save an attachment, then write it there.
    fn save_attachment(&mut self, src: AttSrc, cx: &mut Context<Self>) {
        self.ask_for(&src);
        let rx = crate::dialogs::save(&media::downloads_dir(), Some(&src.name()), cx);
        // An update doesn't restart the app under a save.
        let saving = crate::updates::Saving::start();
        cx.spawn(async move |this, cx| {
            let _saving = saving;
            let Ok(Ok(Some(path))) = rx.await else { return };
            let Ok(h) = this.update(cx, |app, _| app.att_bytes(&src)) else { return };
            let res = match h.await {
                Ok(Ok(bytes)) => std::fs::write(&path, bytes).map_err(|e| e.to_string()),
                Ok(Err(e)) => Err(e),
                Err(e) => crate::outcome::of(Err(e)),
            };
            match res {
                Ok(()) => crate::dialogs::saved(&path),
                Err(e) => {
                    let _ = this.update(cx, |app, cx| app.notify_error(guild_core::chat_pages::media::not_saved(&path.display().to_string(), &e), cx));
                }
            }
        })
        .detach();
    }

    /// Open an image in the system viewer, from a copy whose extension is
    /// taken from its bytes.
    fn open_image(&mut self, src: AttSrc, cx: &mut Context<Self>) {
        if !matches!(self.attachments.get(&src.key()), Some(Loaded::Image(..))) {
            return;
        }
        let (key, bytes) = (src.key(), self.att_bytes(&src));
        let h = self.rt.spawn(async move {
            let bytes = bytes.await.map_err(|e| e.to_string())??;
            tokio::task::spawn_blocking(move || media::viewer_copy(&key, &bytes).map_err(|e| e.to_string())).await.map_err(|e| e.to_string())?
        });
        cx.spawn(async move |this, cx| {
            let res = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            match res {
                Ok(path) => {
                    let _ = cx.update(|cx| crate::dialogs::open(&path, cx));
                }
                Err(e) => {
                    let _ = this.update(cx, |app, cx| app.notify_error(guild_core::lang::because(guild_core::chat_pages::media::WORDS.image_not_opened.text(), &e), cx));
                }
            }
        })
        .detach();
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.selected_gid() else { return };
        let due = self.last_typing_sent.map(|t| t.elapsed() > Duration::from_secs(4)).unwrap_or(true);
        if due && !self.composer.read(cx).value().is_empty() {
            self.last_typing_sent = Some(Instant::now());
            let c = self.client.clone();
            self.rt.spawn(async move { c.typing_started(&g, true).await });
        }
    }

    fn toggle_reaction(&mut self, target: MessageRef, emoji: ReactionEmoji, add: bool, cx: &mut Context<Self>) {
        self.picker_for = None;
        self.run(cx, move |c| async move { c.react(&target, emoji, add).await });
        cx.notify();
    }

    fn message_ref(&self, m: &MessageView) -> Option<MessageRef> {
        Some(MessageRef { group: group_id(&m.group).ok()?, author: Aci(m.author.clone()), sent_at: m.sent_at })
    }

    /// Image for a custom emoji, fetched (and cached) on first use.
    fn emoji_image(&mut self, pack_id: &str, pack_key: &str, sticker_id: u32, cx: &mut Context<Self>) -> Option<Held> {
        let key = (pack_id.to_string(), sticker_id);
        if let Some(img) = self.images.get(&key) {
            return Some(img.clone());
        }
        if self.pending_images.insert(key.clone()) {
            let pack = PackRef { pack_id: pack_id.into(), pack_key: pack_key.into() };
            let c = self.client.clone();
            let h = self.rt.spawn(async move { c.sticker_image(&pack, sticker_id).await });
            cx.spawn(async move |this, cx| {
                match h.await {
                    Ok(Ok(bytes)) => {
                        let r = this.update(cx, |app, cx| {
                            app.images.insert(key, Held::of(Arc::new(bytes)));
                            cx.notify();
                        });
                        if r.is_err() {
                            tracing::warn!("emoji image arrived after the view was gone");
                        }
                    }
                    Ok(Err(e)) => tracing::warn!("emoji image fetch failed: {e}"),
                    Err(e) => tracing::warn!("emoji image task failed: {e}"),
                }
            })
            .detach();
        }
        None
    }

    pub(crate) fn emoji_el(&mut self, seg: &Segment, size: Pixels, cx: &mut Context<Self>) -> AnyElement {
        match seg {
            Segment::Text { text } => div().child(SharedString::from(text.clone())).into_any_element(),
            Segment::Emoji { text, files } => {
                let tip = guild_core::emoji::shortcode_of(text).map(|c| format!(":{c}:")).unwrap_or_else(|| text.clone());
                self.emoji_seq += 1;
                div()
                    .id(("twemoji", self.emoji_seq))
                    .mx(px(1.))
                    .tooltip_text(tip)
                    .child(tw::emoji_files(text, files, size))
                    .into_any_element()
            }
            Segment::Custom { name, pack_id, pack_key, sticker_id, fallback } => {
                match self.emoji_image(pack_id, pack_key, *sticker_id, cx) {
                    Some(img_src) => div()
                        .id(SharedString::from(format!("emoji-{name}-{}", {
                            self.emoji_seq += 1;
                            self.emoji_seq
                        })))
                        .tooltip_text(format!(":{name}:"))
                        .child(img(img_src).size(size))
                        .into_any_element(),
                    None => div().child(SharedString::from(fallback.clone())).into_any_element(),
                }
            }
        }
    }

    // ---------------------------------------------------------------- dialogs

    fn open_create_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        forms::open_create_server(cx.entity(), window, cx);
    }
}


/// Tooltip helper: a plain text tooltip.
pub(crate) trait TooltipText {
    fn tooltip_text(self, text: impl Into<SharedString>) -> Self;
}
impl TooltipText for Stateful<Div> {
    fn tooltip_text(self, text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        self.tooltip(move |_, cx| cx.new(|_| TextTip(text.clone())).into())
    }
}
struct TextTip(SharedString);
impl Render for TextTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .bg(t::menu())
            .text_color(t::text_strong())
            .text_xs()
            .debug_selector(|| "tip".into())
            .child(self.0.clone())
    }
}

/// An age-restricted channel's mark in the sidebar and header.
fn age_mark() -> Div {
    div().flex_none().px_1().rounded(px(3.)).border_1().border_color(t::danger()).text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(t::danger_text()).child("18+")
}

/// Above the messages shared from before we joined.
fn imported_divider() -> AnyElement {
    chat_style::cards::line(div())
        .mx_4()
        .my_2()
        .flex()
        .items_center()
        .gap_2()
        .child(div().flex_1().h(px(1.)).bg(t::line()))
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t::muted())
                .child(tw::icon("clock", px(12.)).text_color(t::muted()))
                .child(guild_core::chat_pages::message::WORDS.shared_before.text()),
        )
        .child(div().flex_1().h(px(1.)).bg(t::line()))
        .into_any_element()
}

/// Today's local date, "YYYY-MM-DD".
pub fn local_date() -> String {
    let (y, m, d) = crate::local_time::local(crate::local_time::now_ms()).date();
    format!("{y:04}-{m:02}-{d:02}")
}

/// The letters on an avatar with no picture (core's, the same on the phone).
fn initials(name: &str) -> String {
    guild_core::fmt::initials(name)
}

/// Someone's avatar colour when they have no picture or role colour:
/// core picks which of the theme's, from a seed that stays theirs.
fn avatar_color(seed: &str) -> Rgba {
    rgb(t::AVATAR_COLORS[guild_core::fmt::avatar_index(seed)])
}

// ------------------------------------------------------------------- render

impl Render for GuildApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Linux and Windows: the unread count in the title (dock.rs).
        crate::dock::retitle(window);
        pictures::drawing(window, cx);
        self.note_keyboard(window, cx);
        self.emoji_seq = 0;
        says::afresh();
        self.sync_draft(window, cx);
        self.sync_emoji_search(window, cx);
        // Here and not in render_chat: a thread can be in the chat's place.
        let open = self.current_channel().cloned();
        self.sync_placeholders(open.as_ref(), window, cx);
        // The friend map takes the place of all but the rail.
        let map = self.map.clone();
        self.measure(window, cx);
        // The open chat's wallpaper tints what's beside it too.
        let look = if map.is_some() || self.call_view_open() { Default::default() } else { self.open_look() };
        crate::appearance::quiet_words(&look, cx);
        let beside = t::beside_paper(&look);
        // Search results take the member list's place.
        let thread = if map.is_none() && self.search.is_none() { self.render_thread_panel(window, cx) } else { None };
        let search = if map.is_none() { self.render_search_panel(cx) } else { None };
        let side = if search.is_some() {
            narrow::Side::Search
        } else if thread.is_some() {
            narrow::Side::Thread
        } else {
            narrow::Side::Members
        };
        let right = match search.or(thread) {
            _ if map.is_some() => None,
            Some(p) => Some(p),
            None if self.selected_server != HOME && self.members_shown() => Some(self.render_members(cx).into_any_element()),
            None => None,
        };
        drop(beside);
        if map.is_none() && std::mem::take(&mut self.onboard_check) && self.selected_server != HOME {
            self.maybe_offer_onboarding(window, cx);
        }
        if std::mem::take(&mut self.events_pending) {
            cx.defer_in(window, |this, w, cx| this.open_events(w, cx));
        }
        let chan_menu = self.render_chan_menu(cx);
        let cat_menu = self.render_cat_menu(cx);
        let card = self.render_user_card(cx);
        let webhook_card = self.render_webhook_card(cx);
        let emoji_card = self.render_emoji_card(cx);
        let sticker_pack = self.render_sticker_pack(cx);
        let viewer = self.render_viewer(window, cx);
        let stories = self.render_stories(window, cx);
        let maker = self.render_sticker_maker(cx);
        let member_menu = self.render_member_menu(window, cx);
        let copy_menu = self.render_copy_menu(cx);
        let rail_menu = self.render_rail_menu(cx);
        let schedule_menu = self.render_schedule_menu(cx);
        let apps_menu = self.render_apps_menu(cx);
        let select_popup = self.render_select_popup(cx);
        let status_menu = self.render_status_menu(window, cx);
        let incoming_call = self.render_incoming_call(cx).or_else(|| self.render_group_ring(cx));
        let screen_picker = self.render_screen_picker(cx);
        let call_note = self.render_call_note();
        let switcher = self.render_switcher(cx);
        // In a voice or stage channel's call (or a call link's): the call
        // view takes the chat's place, and the member list's.
        let call_view = self.call_view_open();
        let right = if call_view { None } else { right };
        let fit = self.fit(right.as_ref().map(|_| side), call_view || map.is_some(), window, cx);
        // The chat shows the inbox under its header; with the call view in
        // its place (⌘I still works), the window's corner does.
        let no_chat = call_view || map.is_some() || !fit.main;
        let inbox = if no_chat { self.render_inbox(cx) } else { None };
        if no_chat {
            // No composer or message list on screen (keys.rs, spots.rs).
            self.nav.composer_live = false;
            self.nav.spots.drawn = None;
            self.jumps.present_up = false;
        }
        let beside = t::beside_paper(&look);
        let sidebar = (map.is_none() && fit.channels).then(|| self.render_sidebar(window, cx).into_any_element());
        drop(beside);
        let main = match map {
            Some(map) => Some(self.render_map_place(map, cx)),
            None if !fit.main => None,
            None if call_view => Some(self.render_call_view(window, cx)),
            None => Some(self.render_chat(window, cx).into_any_element()),
        };
        let right = right.filter(|_| fit.main || side == narrow::Side::Thread && !self.channels_up());
        let handle = right.as_ref().and_then(|_| self.side_handle(side, window, cx));
        let right = right.map(|r| div().relative().h_full().flex_none().flex().key_context(Part::Side.context()).child(self.part(Part::Side, cx)).child(r).children(handle));
        // Over the chat, under its header, whose button puts it away.
        let (main, right) = match (main, right) {
            (Some(main), Some(right)) if fit.over => {
                let over = div().absolute().top(px(48.)).right_0().bottom_0().occlude().shadow_lg().child(right);
                (Some(div().relative().flex_1().min_w(px(0.)).h_full().flex().child(main).child(over).into_any_element()), None)
            }
            as_they_are => as_they_are,
        };
        // Over the whole window: the card finds its place by it. (A wrapper
        // with no width of its own left it hanging off the right edge.)
        let incoming_call = incoming_call.map(|c| div().absolute().top_0().left_0().size_full().key_context(Part::Ring.context()).child(self.part(Part::Ring, cx)).child(c));
        // After the chat: toasts keep above its Jump to Present.
        let toasts = self.render_toasts(window, cx);
        let news = self.render_news(window, cx);
        let bar = self.title_bar(window, cx);
        let app = div()
            .relative()
            .size_full()
            .on_mouse_move(cx.listener(|this, _, _, cx| this.note_input(cx)))
            .capture_key_down(cx.listener(|this, _, _, cx| this.note_input(cx)))
            // The mouse's back and forward buttons, as ⌘[ and ⌘] (history.rs).
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|this, _, w, cx| this.go_history(true, w, cx)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|this, _, w, cx| this.go_history(false, w, cx)))
            .flex()
            .flex_row()
            .bg(t::chat())
            .map(t::nest_window)
            .text_color(t::text())
            .text_sm()
            .child(self.render_rail(cx))
            .children(sidebar)
            .children(main)
            .children(right)
            .children(toasts)
            .children(news)
            .children(self.updates.clone())
            .children(chan_menu)
            .children(cat_menu)
            .children(card)
            
            .children(webhook_card)
            .children(member_menu)
            .children(copy_menu)
            .children(rail_menu)
            .children(schedule_menu)
            .children(apps_menu)
            .children(select_popup)
            .children(status_menu)
            .children(incoming_call)
            .children(screen_picker)
            .children(call_note)
            .children(inbox)
            .children(switcher)
            .children(emoji_card)
            // A pack the maker published opens over it.
            .children(maker)
            .children(sticker_pack)
            .children(stories)
            .children(viewer)
            // Over all of it: they're standing there with their phone.
            .children(self.code_here.clone())
            .children(crate::zoom::note(window, cx));
        title_bar::under(bar, app)
    }
}

impl GuildApp {
    fn render_rail(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let can_create = self.client.capabilities().group_admin;
        let mut col = div()
            .id("rail")
            .key_context(Part::Rail.context())
            .w(px(72.))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            // Right under the title bar, which is its colour.
            .pt_1()
            .pb_3()
            .bg(t::rail())
            .overflow_y_scroll()
            .track_scroll(&self.rail.scroll)
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<server_folders::DraggedRail>, _, cx| this.rail_pull(ev, cx)))
            // The servers and their folders (server_folders.rs); Signal's
            // own chats are in the title bar (title_bar.rs).
            .child(self.render_rail_items(cx));
        if can_create {
            col = col.child(
                div()
                    .id("add-server")
                    .size(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(24.))
                    .bg(t::chat())
                    .text_color(t::green())
                    .text_size(px(26.))
                    .cursor_pointer()
                    .hover(|st| st.rounded(px(16.)).bg(t::green()).text_color(t::on_fill()))
                    .child("+")
                    .says_tip(guild_core::server_words::overview::WORDS.create_title.text())
                    .on_click(cx.listener(|this, _, window, cx| this.open_create_server(window, cx))),
            );
            col = col.child(
                div()
                    .id("join-server")
                    .size(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(24.))
                    .bg(t::chat())
                    .cursor_pointer()
                    .hover(|st| st.rounded(px(16.)).bg(t::green()))
                    .child(tw::icon("link", px(22.)).text_color(t::green()))
                    .says_tip(guild_core::server_words::invites::WORDS.join_title.text())
                    .on_click(cx.listener(|_, _, window, cx| {
                        crate::invites::open_join(cx.entity(), None, window, cx);
                    })),
            );
        }
        // Discover: servers listed in our directory channels.
        {
            col = col.child(
                div()
                    .id("discover")
                    .size(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(24.))
                    .bg(t::chat())
                    .cursor_pointer()
                    .hover(|st| st.rounded(px(16.)).bg(t::green()))
                    .child(tw::icon("compass", px(22.)).text_color(t::green()))
                    .says_tip(guild_core::server_words::discovery::WORDS.title.text())
                    .on_click(cx.listener(|_, _, window, cx| {
                        crate::discovery::open_discover(cx.entity(), window, cx);
                    })),
            );
        }
        col = col.children(self.render_stories_button(cx));
        // The friend map (off until turned on, inside). Again leaves it.
        let on_map = self.map.is_some();
        col = col.child(
            div()
                .id("friend-map")
                .debug_selector(|| "friend-map".into())
                .size(px(48.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(if on_map { 16. } else { 24. }))
                .bg(if on_map { t::green() } else { t::chat() })
                .cursor_pointer()
                .hover(|st| st.rounded(px(16.)).bg(t::green()))
                .tooltip_text("Friend Map")
                .child(tw::icon("map-pinned", px(22.)).text_color(if on_map { t::on_fill() } else { t::green() }))
                .says_tab("Friend Map", on_map)
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.map.is_some() {
                        return this.leave_map(cx);
                    }
                    // After this click lets go of the app: open reads it,
                    // and reading it mid-update aborts the whole app.
                    let app = cx.entity();
                    window.defer(cx, move |window, cx| {
                        crate::friend_map::open(app, window, cx);
                    });
                })),
        );
        col
    }

    fn render_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tree = self.tree.clone();
        let in_server = self.selected_server != HOME;
        let menu_open = self.server_menu;
        let header = div()
            .id("server-header")
            .h(px(48.))
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(t::border())
            .child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).text_base().truncate().child(SharedString::from(if tree.name.is_empty() { guild_core::chat_pages::home::WORDS.signal.to_string() } else { tree.name.clone() })))
            .when(in_server, |d| {
                d.cursor_pointer()
                    .when(menu_open, |d| d.bg(t::hover_strong()))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            // People asking to join, for those who may let them in.
                            .when(tree.join_requests > 0, |d| {
                                d.child(div().h(px(16.)).min_w(px(16.)).px_1().rounded_full().bg(t::danger()).flex().items_center().justify_center().text_xs().font_weight(FontWeight::BOLD).text_color(t::on_fill()).child(SharedString::from(tree.join_requests.to_string())))
                            })
                            .child(tw::icon(if menu_open { "x" } else { "chevron-down" }, px(18.)).text_color(t::text())),
                    )
                    .says(tree.name.clone()).aria_expanded(menu_open)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.server_menu = !this.server_menu;
                        this.server_menu_page = None;
                        cx.notify();
                    }))
                    // A right-click opens it too, as Discord's server menu.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.server_menu = true;
                            this.server_menu_page = None;
                            cx.notify();
                        }),
                    )
            });
        let menu = (in_server && menu_open).then(|| self.render_server_menu(cx));
        let can_channels = self.tree.can.manage_channels;
        let mut body = div().id("channels").flex_1().overflow_y_scroll().px_2().py_3().flex().flex_col().gap_0p5();
        if tree.can_manage {
            body = body.child(self.render_admin_bar(window, cx));
        }
        if in_server {
            body = body.child(self.render_events_row(cx));
        }
        if !in_server {
            // Discord's "Find or start a conversation".
            body = body.child(
                div()
                    .id("new-message")
                    .mx_1()
                    .mb_2()
                    .h(px(30.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .bg(t::rail())
                    .text_sm()
                    .text_color(t::muted())
                    .cursor_pointer()
                    .hover(|s| s.text_color(t::text()))
                    .child(tw::icon("square-pen", px(14.)).text_color(t::muted()))
                    .child(div().min_w(px(0.)).truncate().child(guild_core::chat_pages::home::WORDS.find.text()))
                    .says(guild_core::chat_pages::home::WORDS.find.text())
                    .on_click(cx.listener(|this, _, w, cx| this.open_new_message(w, cx))),
            );
            if self.call.engine.is_some() {
                // Signal's call links: a call anyone with the link can join.
                body = body.child(
                    div()
                        .id("call-links")
                        .mx_1()
                        .mb_1()
                        .h(px(36.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_3()
                        .rounded(px(4.))
                        .text_color(t::muted())
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()).text_color(t::text()))
                        .child(tw::icon("link", px(18.)).text_color(t::muted()))
                        .child(div().font_weight(FontWeight::MEDIUM).child("Call links"))
                        .says("Call links")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.open_call_links(w, cx);
                        })),
                );
            }
            body = body.children(self.home.view.unfinished.clone().map(|v| div().mx_1().mt_2().child(self.removing_card(&v, cx))));
            body = body.children(self.render_scheduled_home(cx).map(|l| div().mx_1().mt_2().child(l)));
            body = body.children(self.render_home_bar(cx));
        }
        // Under Signal: the picked folder's chats, or the archive.
        let home_cats;
        let cats: &[CategoryView] = if in_server {
            &tree.categories
        } else {
            home_cats = self.home.listed();
            &home_cats
        };
        for (ci, cat) in cats.iter().enumerate() {
            if !in_server && !self.home.archive {
                // 1:1 chats and plain groups together, pinned then newest first, as Discord lists DMs.
                body = body.child(
                    div()
                        .pt_2()
                        .pb_1()
                        .px_1()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(t::muted())
                        .child(div().flex_1().min_w(px(0.)).truncate().child(SharedString::from(guild_core::chat_pages::home::WORDS.direct_heading.text())))
                        .child(
                            div()
                                .id(("new-group", ci))
                                .debug_selector(|| "new-group".into())
                                .pr_2()
                                .cursor_pointer()
                                .child(tw::icon("users", px(16.)).text_color(t::muted()))
                                .says_tip(guild_core::new_group::words().new_group)
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.open_new_group(w, cx);
                                })),
                        )
                        .child(
                            div()
                                .id(("dm-plus", ci))
                                .cursor_pointer()
                                .child(tw::icon("plus", px(16.)).text_color(t::muted()))
                                .says_tip(guild_core::new_message::words().open)
                                .on_click(cx.listener(|this, _, w, cx| this.open_new_message(w, cx))),
                        ),
                );
            } else if !cat.name.is_empty() {
                let header = div()
                    .id(("cat-head", ci))
                    .pt_4()
                    .pb_1()
                    .px_1()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t::muted())
                    .child(SharedString::from(cat.name.to_uppercase()));
                // Managers drag categories, and drop channels on one's name
                // to put them at its top.
                let header = match cat.id.clone().filter(|_| can_channels) {
                    Some(kid) => {
                        let (k1, k2, name) = (kid.clone(), kid.clone(), cat.name.clone());
                        let menu_cat = cat.clone();
                        header
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    this.open_cat_menu(&menu_cat, ev.position, cx);
                                    cx.stop_propagation();
                                }),
                            )
                            .on_drag(reorder::DraggedCategory { id: kid, name }, |d, _, _, cx| reorder::ghost(d.name.to_uppercase(), cx))
                            .drag_over::<reorder::DraggedCategory>(|s, _, _, _| s.border_t_2().border_color(t::link()))
                            .drag_over::<reorder::DraggedChannel>(|s, _, _, _| s.text_color(t::link()))
                            .on_drop(cx.listener(move |this, d: &reorder::DraggedCategory, _, cx| this.drop_category(&d.id, Ok(k1.clone()), cx)))
                            .on_drop(cx.listener(move |this, d: &reorder::DraggedChannel, _, cx| this.drop_channel(&d.id, Some(k2.clone()), reorder::Place::Top, cx)))
                    }
                    // Everyone else: its menu too, for its mute and
                    // notification rows and Developer Mode's ids.
                    None if cat.id.is_some() => {
                        let menu_cat = cat.clone();
                        header.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                this.open_cat_menu(&menu_cat, ev.position, cx);
                                cx.stop_propagation();
                            }),
                        )
                    }
                    None => header,
                };
                body = body.child(header);
            }
            for (chi, ch) in cat.channels.iter().enumerate() {
                let selected = self.selected_group.as_ref() == Some(&ch.group);
                let icon = channel_icons::of(&ch.kind, ch.locked);
                // A voice channel: a click joins its call; its chat opens
                // from the bubble.
                let voice = matches!(ch.kind.as_str(), "voice" | "stage");
                let in_voice = voice && self.call.state.live.as_ref().is_some_and(|l| l.group.to_base64() == ch.group);
                // Out of sight on the others; their menus have the same.
                let beside = says::for_now(if selected { says::How::Whole } else { says::How::Not });
                let chat_btn = (voice && ch.joined).then(|| {
                    let g = ch.group.clone();
                    div()
                        .id(("voice-chat", ci * 1000 + chi))
                        .group("voice-chat")
                        .flex_none()
                        .px_0p5()
                        .when(!selected, |d| d.invisible().group_hover(SharedString::from(format!("chan-{ci}-{chi}")), |s| s.visible()))
                        .child(tw::icon("message-circle", px(16.)).text_color(t::muted()).group_hover("voice-chat", |s| s.text_color(t::text_strong())))
                        .says_tip("Open Chat")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.select_channel(g.clone(), cx)
                        }))
                });
                let g = ch.group.clone();
                let joined = ch.joined;
                // Core's: opt-in, and we can see it (role-gated ones too).
                let can_follow = ch.can_follow;
                let chan_id = ch.id.clone();
                let settings_id = ch.id.clone();
                // Muted: dimmed, no unread mark; mentions still badge.
                let muted = ch.muted && !selected;
                let bold = (ch.unread > 0 || ch.marked_unread) && !selected && !muted;
                // Discord: unread is a bold name and a dot at the edge; core's
                // red badge counts mentions (every unread message in a plain
                // Signal group or DM).
                let badge = ch.badge.clone().filter(|_| !selected);
                let row_group: SharedString = format!("chan-{ci}-{chi}").into();
                let gear = (in_server && can_channels).then(|| {
                    div()
                        .id(("chan-gear", ci * 1000 + chi))
                        .group("chan-gear")
                        .flex_none()
                        .px_0p5()
                        .when(!selected, |d| d.invisible().group_hover(row_group.clone(), |s| s.visible()))
                        .child(tw::icon("settings", px(16.)).text_color(t::muted()).group_hover("chan-gear", |s| s.text_color(t::text_strong())))
                        .says_tip(guild_core::menu_words::EDIT_CHANNEL.text())
                        .on_click(cx.listener(move |this, _, w, cx| {
                            cx.stop_propagation();
                            forms::open_channel_settings(cx.entity(), this, settings_id.clone(), w, cx);
                        }))
                });
                drop(beside);
                let lead: AnyElement = if !in_server {
                    match ch.kind.as_str() {
                        "dm" => self.chat_face(&ch.group, &ch.name, ch.note_to_self, 32., cx).into_any_element(),
                        _ => div()
                            .size(px(32.))
                            .flex_none()
                            .rounded_full()
                            .bg(avatar_color(&ch.group))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(tw::icon("users", px(16.)).text_color(t::on_fill()))
                            .into_any_element(),
                    }
                } else {
                    div().w(px(20.)).flex().justify_center().child(tw::icon(icon, px(18.)).text_color(if in_voice { t::green() } else { t::faint() })).into_any_element()
                };
                let menu_info = (ch.group.clone(), ch.name.clone(), ch.kind.clone(), ch.can_report_spam);
                let row_selector = format!("chan-row-{}", ch.name);
                let drag = (in_server && can_channels).then(|| (reorder::DraggedChannel { id: ch.id.clone(), name: ch.name.clone() }, cat.id.clone(), ch.id.clone()));
                let row = div()
                    .id(("chan", ci * 1000 + chi))
                    .debug_selector(move || row_selector.clone())
                    .group(row_group.clone())
                    .relative()
                    .h(px(if in_server { 34. } else { 42. }))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .rounded(px(4.))
                    .when(selected, |d| d.bg(t::selected()).text_color(t::text_strong()))
                    .map(|d| t::nest_row(d, selected))
                    .when(!selected, |d| d.text_color(if bold { t::text_strong() } else if muted { t::faint() } else { t::muted() }))
                    .when(!joined, |d| d.opacity(0.45))
                    .when(muted && joined, |d| d.opacity(0.6))
                    .cursor_pointer()
                    .hover(|st| st.bg(t::hover_strong()).text_color(t::text()))
                    .child(lead)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .when(bold, |d| d.font_weight(FontWeight::BOLD))
                                    .child(div().min_w(px(0.)).child(tw::line(&ch.name, px(16.))))
                                    .children(name_tag::of_channel(ch.bridged.as_ref(), false)),
                            )
                            .when(ch.blocked || ch.request, |d| {
                                d.child(div().text_xs().text_color(t::faint()).child(if ch.blocked { guild_core::chat_pages::home::WORDS.blocked } else { guild_core::chat_pages::home::WORDS.request }.text()))
                            }),
                    )
                    .when(ch.locked && ch.kind == "announcement", |d| d.child(tw::icon("lock", px(12.)).text_color(t::faint())))
                    .when(ch.age_restricted, |d| d.child(age_mark()))
                    .when(ch.pinned && !in_server, |d| d.child(tw::icon("pin", px(12.)).text_color(t::faint())))
                    .when(bold, |d| d.child(div().absolute().left(px(-8.)).top(px(13.)).w(px(4.)).h(px(8.)).rounded_r(px(4.)).bg(t::unread())))
                    .when_some(badge, |d, badge| {
                        d.child(
                            div()
                                .min_w(px(16.))
                                .h(px(16.))
                                .px_1()
                                .rounded_full()
                                .bg(t::danger())
                                .text_color(t::on_fill())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(SharedString::from(badge.text)),
                        )
                    })
                    .when(can_follow, |d| {
                        d.child(
                            div()
                                .px_1p5()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(t::hover_strong())
                                .text_xs()
                                .text_color(t::text())
                                .child(guild_core::server_words::channel::WORDS.follow.text()),
                        )
                    })
                    // Core's words (the phone's tip and notice too).
                    .when_some(ch.join_note.clone(), |d, note| d.tooltip_text(note))
                    .children(chat_btn)
                    .children(gear)
                    .says_tab(ch.spoken.clone(), selected)
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            let (group, name, kind, report_spam) = menu_info.clone();
                            let name = if in_server && kind != "group" { format!("#{name}") } else { name };
                            this.chan_menu = Some(ChanMenu { group, name, kind, in_server, report_spam, at: ev.position, page: None });
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(no) = this.calls_gap().filter(|_| joined && voice) {
                            // No calls in this build (Windows): its chat
                            // opens, and a note says why.
                            this.select_channel(g.clone(), cx);
                            this.show_call_note(no, cx)
                        } else if joined && voice && !in_voice {
                            if let Ok(gid) = group_id(&g) {
                                this.join_group_call(gid, cx)
                            }
                        } else if joined && voice {
                            // In it: Discord's voice view.
                            this.select_channel(g.clone(), cx);
                            if let Ok(gid) = group_id(&g) {
                                this.open_call_view(gid, cx)
                            }
                        } else if joined {
                            this.select_channel(g.clone(), cx)
                        } else if can_follow {
                            this.follow(chan_id.clone(), true, cx)
                        }
                    }));
                // Drag to reorder; a channel dropped here goes before this one.
                let row = match drag {
                    Some((value, cat_id, before)) => row
                        .on_drag(value, |d, _, _, cx| reorder::ghost(format!("#{}", d.name), cx))
                        .drag_over::<reorder::DraggedChannel>(|s, _, _, _| s.border_t_2().border_color(t::link()))
                        .on_drop(cx.listener(move |this, d: &reorder::DraggedChannel, _, cx| this.drop_channel(&d.id, cat_id.clone(), reorder::Place::Before(before.clone()), cx))),
                    None => row,
                };
                body = body.child(row);
                if voice {
                    body = body.children(self.render_voice_people(&ch.group, cx));
                }
            }
            if in_server && can_channels {
                body = body.child(self.render_drop_end(ci, cat.id.clone(), cx));
            }
        }
        if !in_server {
            body = body.children(self.render_archive_entry(cx));
        }
        let me = self.client.display_name(&self.client.me());
        let me_aci = self.client.me().0.clone();
        let footer_bg = t::panel();
        let face = self.face(&me_aci, &me, 32., cx);
        // Core's line: not connected, your custom status, your state, or
        // connected (presence::my_view).
        let view = self.client.my_presence_view();
        let state = view.dot.clone();
        let line: AnyElement = presence::self_line(&view);
        let said = guild_core::spoken::line([me.clone(), view.state_label.clone(), view.line.clone()]);
        let footer = div()
            .h(px(52.))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .bg(footer_bg)
            .map(t::nest_box)
            .child(
                div()
                    .id("user-panel")
                    .debug_selector(|| "user-panel".into())
                    .flex_1()
                    .min_w(px(0.))
                    .h(px(42.))
                    .px_1()
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .tooltip_text(presence::SET_STATUS.text())
                    .child(div().relative().flex_none().child(face).children(presence::status_dot(&state, footer_bg, 10.)))
                    .child(div().flex().flex_col().min_w(px(0.)).child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).child(tw::line(&me, px(16.)))).child(line))
                    .says(said).aria_description(presence::SET_STATUS.text())
                    .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                        let closed = this.closed_by_press(ev);
                        this.faces.menu = !this.faces.menu && !closed;
                        cx.notify();
                    })),
            )
            .children(self.profile_sign(cx))
            .child(div().flex_none().child(Self::icon_btn("user-settings", "settings", guild_core::settings_words::PRIVACY_AND_SAFETY.text(), false).on_click(cx.listener(|_, _, w, cx| {
                safety::open_user_settings(cx.entity(), w, cx);
            }))));
        let call_panel = self.render_call_panel(cx);
        // (The menu is wider than the narrowest sidebar: over the chat.)
        let pane = div().relative().h_full().flex().flex_col().bg(t::sidebar()).map(t::nest_pane).key_context(Part::Channels.context()).child(self.part(Part::Channels, cx)).child(header).child(body).children(call_panel).child(footer).children(menu.map(deferred));
        match self.channels_up() {
            true => pane.flex_1().min_w(px(0.)),
            false => pane.flex_none().w(px(self.pane_width(guild_core::pane_width::Pane::Channels))).child(self.pane_handle(guild_core::pane_width::Pane::Channels, window, cx)),
        }
    }

    /// Discord's server-name dropdown: Mark As Read, settings, your server
    /// profile, leave.
    fn render_server_menu(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        // Over the chat, not in it (theme.rs).
        let _off = t::off_paper();
        div()
            .id("server-menu")
            .absolute()
            .top(px(52.))
            .left(px(10.))
            .w(px(220.))
            // Too tall for a low window, it scrolls.
            .max_h(self.list_height(f32::MAX, 96.))
            .overflow_y_scroll()
            .rounded(px(6.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .closes_on_esc(cx.listener(|this, _, _, cx| {
                this.server_menu = false;
                this.server_menu_page = None;
                cx.notify();
            }))
            .child(self.server_menu_rows(cx))
    }

    fn server_menu_rows(&mut self, cx: &mut Context<Self>) -> Div {
        let item = |id: &'static str, icon: &'static str, label: &'static str, danger: bool| {
            div()
                .id(id)
                .debug_selector(move || format!("server-menu-{id}"))
                .group(id)
                .min_h(px(32.))
                .py_1()
                .px_2()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .rounded(px(4.))
                .text_color(if danger { t::danger_text() } else { t::text() })
                .cursor_pointer()
                .hover(move |s| s.bg(if danger { t::danger() } else { t::accent() }).text_color(if danger { t::on_fill() } else { t::on_accent() }))
                .child(div().min_w_0().child(label))
                .child(tw::icon(icon, px(16.)).text_color(if danger { t::danger_text() } else { t::muted() }).group_hover(id, move |s| s.text_color(if danger { t::on_fill() } else { t::on_accent() })))
                .says(label)
        };
        let can_settings = crate::settings::available(self);
        // Core's: a server, not ours (the owner hands it on first).
        let can_leave = self.tree.can_leave;
        // Core's mute and notification rows (notify_menu.rs), or the page
        // one of them opened.
        let notify_page = self.server_menu_page.is_some();
        let server_target = self.selected_server.clone();
        let place = notify_menu::server_place();
        let notify_items = match self.server_menu_page {
            Some(page) => self.notify_page("server-menu", &server_target, &place, page, |this| this.server_menu_page = None, cx),
            None => self.notify_rows("server-menu", &server_target, &place, |this, page| this.server_menu_page = Some(page), cx),
        };
        let copy_ids = if notify_page { vec![] } else { self.copy_rows("menu-copy", &guild_core::engine::copy_ids::CopyTarget::Server { server: self.selected_server.clone() }, cx) };
        let base = div().p_1p5().flex().flex_col().gap_0p5();
        if notify_page {
            return base.children(notify_items);
        }
        let can_invite = self.tree.can.invite;
        let requests = self.tree.join_requests;
        let has_onboarding = self.manifest.as_ref().is_some_and(|m| !m.onboarding.is_empty());
        let reports = self.reports_menu_item(cx);
        // Discord's Mark As Read, first: from the tree's can_mark_read
        // (core's rule, the phone's server sheet's too), resting when
        // there's nothing to read.
        let read = if self.tree.can_mark_read {
            item("menu-read", "check-check", guild_core::app_words::MARK_READ.text(), false)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.server_menu = false;
                    this.mark_server_read(cx);
                }))
                .into_any_element()
        } else {
            // Resting, it still takes the click: not the channel under it.
            div()
                .id("menu-read")
                .occlude()
                .h(px(32.))
                .px_2()
                .flex()
                .items_center()
                .justify_between()
                .text_color(t::faint())
                .child(guild_core::app_words::MARK_READ.text())
                .child(tw::icon("check-check", px(16.)).text_color(t::faint()))
                .into_any_element()
        };
        base.child(read)
        .child(div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()))
        .when(can_invite, |d| {
            d.child(item("menu-invite", "user-plus", guild_core::app_words::INVITE_PEOPLE.text(), false).text_color(t::link()).on_click(cx.listener(|this, _, w, cx| {
                this.server_menu = false;
                forms::open_invite(cx.entity(), this, w, cx);
            })))
        })
        // Core's caps (the phone's menu's too): with an Ask to join link
        // it's there while nobody waits, as the place they will.
        .when(self.tree.caps.join_requests, |d| {
            d.child(
                div()
                    .id("menu-requests-row")
                    .relative()
                    .child(item("menu-requests", "door-open", guild_core::server_pages::label("join_requests"), false).on_click(cx.listener(|this, _, w, cx| {
                        this.server_menu = false;
                        crate::settings::open(cx.entity(), this, Some(crate::settings::Tab::Requests), w, cx);
                    })))
                    .when(requests > 0, |d| d.child(div().absolute().top(px(8.)).right(px(34.)).h(px(16.)).min_w(px(16.)).px_1().rounded_full().bg(t::danger()).flex().items_center().justify_center().text_xs().font_weight(FontWeight::BOLD).text_color(t::on_fill()).child(SharedString::from(requests.to_string())))),
            )
        })
        .when(can_invite, |d| d.child(div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong())))
        .when(has_onboarding, |d| {
            d.child(item("menu-onboarding", "signpost", guild_core::server_words::overview::WORDS.channels_and_roles.text(), false).on_click(cx.listener(|this, _, w, cx| this.open_onboarding(w, cx))))
        })
        .when(can_settings, |d| {
                d.child(item("menu-settings", "settings", guild_core::app_words::SERVER_SETTINGS.text(), false).on_click(cx.listener(|this, _, w, cx| {
                    this.server_menu = false;
                    crate::settings::open(cx.entity(), this, None, w, cx);
                })))
            })
            .children(reports)
            .child(item("menu-profile", "user-pen", guild_core::menu_words::EDIT_SERVER_PROFILE.text(), false).on_click(cx.listener(|this, _, w, cx| {
                this.server_menu = false;
                let me = this.client.me();
                forms::open_nickname(cx.entity(), this, me, w, cx);
            })))
            .child(item("menu-style", "palette", guild_core::chat_style::page::MENU.text(), false).on_click(cx.listener(|this, _, w, cx| {
                this.server_menu = false;
                let Some(server) = this.server_id() else { return };
                chat_style::page::open(cx.entity(), this, guild_core::chat_style::Place::Server(server), w, cx);
            })))
            .child(div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()))
            .children(notify_items)
            .when(can_leave, |d| {
                d.child(div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()))
                    .child(item("menu-leave", "log-out", guild_core::app_words::LEAVE_SERVER.text(), true).on_click(cx.listener(|this, _, w, cx| {
                        this.server_menu = false;
                        this.confirm_leave(w, cx);
                    })))
            })
            .children(copy_ids)
    }

    /// Leave Server, after core's question (`asks::leave_server_confirm`,
    /// the phone's too).
    pub(crate) fn confirm_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let name = self.server_name();
        self.confirm_leave_server(sid, &name, window, cx);
    }

    fn render_admin_bar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let btn = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded(px(4.))
                .bg(t::chat())
                .text_xs()
                .text_color(t::text())
                .cursor_pointer()
                .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                .child(label)
                .says(label)
        };
        // Each by core's permission for it, as the phone's server menu
        // has them: the bar shows for any admin power, and offered them
        // all, which core then refused (an emoji manager got + Role).
        let can = self.tree.can;
        let w = guild_core::server_words::overview::WORDS;
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .px_1()
            .pb_2()
            .when(can.manage_channels, |d| {
                d.child(btn("adm-channel", w.add_channel.text()).on_click(cx.listener(|this, _, w, cx| {
                    forms::open_create_channel(cx.entity(), this, w, cx);
                })))
                .child(btn("adm-category", w.add_category.text()).on_click(cx.listener(|this, _, w, cx| forms::open_create_category(cx.entity(), this, w, cx))))
            })
            .when(can.manage_roles, |d| d.child(btn("adm-role", w.add_role.text()).on_click(cx.listener(|this, _, w, cx| forms::open_create_role(cx.entity(), this, w, cx)))))
            .when(can.invite, |d| d.child(btn("adm-invite", w.invite.text()).on_click(cx.listener(|this, _, w, cx| forms::open_invite(cx.entity(), this, w, cx)))))
            .when(can.manage_emoji, |d| d.child(btn("adm-emoji", w.emoji.text()).on_click(cx.listener(|this, _, w, cx| forms::pick_emoji_files(cx.entity(), this, w, cx)))))
            .when(crate::settings::available(self), |d| {
                d.child(btn("adm-settings", w.settings.text()).on_click(cx.listener(|this, _, w, cx| crate::settings::open(cx.entity(), this, None, w, cx))))
            })
    }

    fn render_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let channel = self.current_channel().cloned();
        // A forum lists posts instead of messages, and has no composer:
        // everything goes in a post's thread.
        let is_forum = channel.as_ref().is_some_and(|c| matches!(c.kind.as_str(), "forum" | "media") && !c.age_gate);
        // Its wallpaper is behind all of it, and the colours are the ones
        // for words on it (chat_style.rs), but for what floats over it. A
        // forum's list and an age gate are a tint of it.
        let look = self.open_look();
        let tint = is_forum || channel.as_ref().is_some_and(|c| c.age_gate);
        let behind = if tint { None } else { self.chat_wallpaper(&look, cx) };
        let bar = look.skin.as_ref().filter(|_| !tint).map(|s| t::argb(s.bar));
        let on_bar = move |e: AnyElement| match bar {
            Some(b) => div().relative().flex_none().bg(b).map(t::nest_bar).child(e).into_any_element(),
            None => e,
        };
        let on_paper = if tint { t::beside_paper(&look) } else { t::on_paper(&look) };
        // Discord's inbox, at the header's right end, with or without a channel.
        let inbox_btn = self.render_inbox_button(cx);
        let tight = self.tight_header();
        // A name cut to a letter or two says less than none.
        let named = !(tight && self.search_box_open(window, cx));
        // The name comes first where the box leaves little room.
        let marked = named && (self.topic_fits() || !self.search_box_open(window, cx));
        let header = div()
            .h(px(48.))
            .px_4()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(t::border())
            .when_some(bar, |d, b| d.relative().bg(b).map(t::nest_bar))
            .children(self.channels_button(cx))
            .when_some(channel.clone(), |d, ch| {
                let lead: AnyElement = if ch.kind == "dm" {
                    self.chat_face(&ch.group, &ch.name, ch.note_to_self, 24., cx).into_any_element()
                } else {
                    tw::icon(channel_icons::of(&ch.kind, ch.locked), px(22.))
                    .text_color(t::faint())
                    .into_any_element()
                };
                d.child(lead)
                .when(named, |d| d.child(div().debug_selector(|| "chat-name".into()).min_w(px(0.)).overflow_hidden().font_weight(FontWeight::BOLD).text_color(t::text_strong()).text_base().child(tw::line(&ch.name, px(18.)))))
                .children(name_tag::of_channel(ch.bridged.as_ref().filter(|_| marked), true))
                .when(ch.age_restricted, |d| d.child(div().ml_1().child(age_mark())))
                .when(!ch.topic.is_empty() && self.topic_fits(), |d| {
                    d.child(div().w(px(1.)).h(px(24.)).bg(t::hover_strong()).mx_2())
                        .child(div().flex_1().min_w(px(0.)).text_color(t::muted()).child(tw::line(ch.topic.lines().next().unwrap_or(""), px(16.))))
                })
                .when(ch.opt_in && ch.following, |d| {
                    let (id, name) = (ch.id.clone(), ch.name.clone());
                    d.child(div().flex_1())
                        .child(
                            div()
                                .id("unfollow")
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(t::hover_strong())
                                .text_sm()
                                .text_color(t::muted())
                                .cursor_pointer()
                                .hover(|st| st.bg(t::hover_strong()).text_color(t::text()))
                                .child(guild_core::server_words::channel::WORDS.unfollow.text())
                                // Core's question, the phone's too.
                                .says_tip(guild_core::server_words::channel::WORDS.unfollow_tip.text())
                                .on_click(cx.listener(move |_, _, w, cx| {
                                    let (app, id) = (cx.entity(), id.clone());
                                    forms::confirm_asked(w, cx, guild_core::asks::unfollow_channel_confirm(&name), None, move |_, cx| app.update(cx, |a, cx| a.follow(id.clone(), false, cx)));
                                })),
                        )
                })
            })
            .when_some(channel.clone(), |d, ch| {
                let open = self.pins_open;
                // Discord's member list toggle (Ctrl/⌘+U too), in servers.
                let members_btn = (self.selected_server != HOME).then(|| {
                    let shown = self.members_shown();
                    div()
                        .id("members-btn")
                        .size(px(32.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .when(shown, |d| d.bg(t::hover_strong()))
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("users", px(20.)).text_color(if shown { t::text_strong() } else { t::muted() }))
                        .says_tip(if shown { guild_core::server_words::people::WORDS.hide_list } else { guild_core::server_words::people::WORDS.show_list }.text())
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_members(cx)))
                });
                // Core's can_set_timer: a 1:1 chat, not someone blocked or a
                // request. Elsewhere a badge, with core's words for why not.
                let timer: Option<AnyElement> = if ch.can_set_timer {
                    Some(self.render_dm_timer_button(&ch, cx))
                } else {
                    ch.disappearing.zip(ch.timer_note.clone()).map(|(s, note)| marks::disappearing_badge(s, note).into_any_element())
                };
                let search_box = self.render_search_box(window, cx);
                let block = if ch.kind == "dm" { self.render_block_button(&ch, cx) } else { None };
                let group_btns = self.render_plain_group_buttons(&ch, cx);
                let call_btn = self.render_call_button(&ch, cx).or_else(|| self.render_group_call_button(&ch, cx));
                let media_btn = (!ch.age_gate).then(|| self.chat_media_button("chat-media-btn", None, cx));
                let threads_btn = self.render_threads_button(&ch, cx);
                let follow_btn = self.render_follow_button(&ch, cx);
                d.child(
                    div()
                        .ml_auto()
                        .flex_none()
                        .flex()
                        .items_center()
                        .map(|d| if tight { d.gap_0p5() } else { d.pl_2().gap_2() })
                        .children(follow_btn)
                        .children(call_btn)
                        .children(timer)
                        .children(block)
                        .children(group_btns)
                        .children(media_btn)
                        .children(threads_btn)
                        .children(members_btn)
                        .child(
                            div()
                                .id("pins-btn")
                                .size(px(32.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .cursor_pointer()
                                .when(open, |d| d.bg(t::hover_strong()))
                                .hover(|s| s.bg(t::hover_strong()))
                                .child(tw::icon("pin", px(20.)).text_color(if open { t::text_strong() } else { t::muted() }))
                                .says_tip(guild_core::app_words::PINNED_MESSAGES.text())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.pins_open = !this.pins_open;
                                    this.threads_open = false;
                                    this.nav.inbox = None;
                                    cx.notify();
                                })),
                        )
                        .child(search_box),
                )
            })
            .when(channel.is_none(), |d| d.child(div().text_color(t::muted()).child(guild_core::chat_pages::message::WORDS.no_channel.text())).child(div().flex_1()))
            .child(inbox_btn);

        let live = channel.as_ref().and_then(|ch| self.render_live_banner(ch, cx));
        let call_top = channel.as_ref().and_then(|ch| self.render_call_top(ch, cx));
        let safety = channel.as_ref().and_then(|ch| self.render_safety_banner(ch, cx));
        self.page_down();
        let moved = self.apply_scroll();
        self.read_at_newest(moved, window, cx);
        let place = self.jumps.place.clone();
        place.note(&self.scroll, self.is_at_bottom(), moved || self.jumps.hold.held());
        let mut list = div()
            .id("messages")
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(self.scroll.handle())
            .flex()
            .flex_col()
            .pb_4()
            // Scrolled up to the top: more history.
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let up = ev.delta.pixel_delta(px(16.)).y > px(0.);
                if up && this.scroll.offset().y >= px(-8.) {
                    this.at_top(cx);
                }
            }));
        let top = self.top();
        let mut head = channel.as_ref().map(|ch| {
            if !top.as_ref().is_some_and(|t| t.begins) {
                return older::not_the_start(top.as_ref());
            }
            // Core's words, the phone's too.
            let welcome = guild_core::chat_words::welcome(&ch.kind, &ch.name, ch.note_to_self, ch.locked);
            chat_style::cards::welcome(
                div()
                    .px_4()
                    .pt_8()
                    .pb_4()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(ch.kind == "dm", |d| d.child(div().pb_2().child(self.chat_face(&ch.group, &ch.name, ch.note_to_self, 80., cx))))
                    // A channel's or a group's: the icon core names for its
                    // kind, the channel list's, as the phone's welcome has.
                    .when(ch.kind != "dm", |d| {
                        d.child(div().pb_2().child(
                            div()
                                .id("welcome-icon")
                                .debug_selector(|| "welcome-icon".into())
                                .size(px(68.))
                                .rounded_full()
                                .bg(t::hover_strong())
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(tw::icon(channel_icons::of(&ch.kind, ch.locked), px(40.)).text_color(t::text_strong())),
                        ))
                    })
                    .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(welcome.title)))
                    .child(div().text_color(t::muted()).child(SharedString::from(welcome.body)))
                    .children(self.render_dm_in_common(ch, cx)),
            )
            .into_any_element()
        });
        let msgs = self.messages.clone();
        // History an admin shared when we joined: dimmed, and marked off
        // from what came after by one divider.
        let divider_at = older::divider_at(&msgs);
        // Discord's red NEW line, above the first message that was unread.
        let new_at = self.new_line_at();
        // Core groups (DESIGN.md, The message view); a line above breaks it.
        let grouped = |ix: usize| msgs[ix].grouped && Some(ix) != divider_at && Some(ix) != new_at;
        // Only the rows in view and round it are made (rows.rs).
        let scroll = self.scroll.clone();
        let others = head.iter().map(|_| (0, rows::HEAD)).chain(divider_at.map(|d| (d + 1, rows::DIVIDER)));
        scroll.hold(&msgs, others.collect());
        let keep = self.kept_rows(&msgs, false, |ix| older::item_at(ix, divider_at));
        let mut cards = t::card().map(|c| chat_style::cards::Cards::new(c, scroll.cards()));
        let joined = |row: usize| older::message_of(row, divider_at).is_some_and(grouped);
        let runs = place.runs(&scroll, keep, cards.is_some().then_some(&joined), window);
        let read = window.is_a11y_active();
        for run in &runs {
            let made = match run {
                rows::Run::Made(made) => made,
                rows::Run::Not(not) if read => {
                    for row in not.clone() {
                        let Some(ix) = scroll.message(row) else { continue };
                        list = list.child(scroll.stands_in(row, |lead, high| self.message_stand_in(ix, &msgs[ix], lead, high, cx)));
                    }
                    continue;
                }
                rows::Run::Not(not) => {
                    list = list.child(scroll.empty(not.clone()));
                    continue;
                }
            };
            let mut begins = true;
            for row in made.clone() {
                let Some(ix) = scroll.message(row) else {
                    let el = head.take().filter(|_| row == 0).unwrap_or_else(imported_divider);
                    list = list.child(scroll.made(row, el));
                    continue;
                };
                let (m, on) = (&msgs[ix], grouped(ix));
                self.styles.row = cards.as_mut().map(|c| {
                    let unmade = (!on || begins).then(|| {
                        let from = (0..=ix).rev().find(|i| !grouped(*i)).unwrap_or(0);
                        let to = (ix + 1..msgs.len()).find(|i| !grouped(*i)).unwrap_or(msgs.len());
                        let made = |ix: usize| runs.iter().any(|r| matches!(r, rows::Run::Made(r) if r.contains(&older::item_at(ix, divider_at))));
                        msgs[from..to].iter().enumerate().filter(move |(i, _)| !made(from + i)).map(|(_, m)| m)
                    });
                    c.row(m, !on, ix + 1 == msgs.len() || !grouped(ix + 1), unmade)
                });
                begins = false;
                let el = self.render_row(ix, m, on, cx);
                let el = if m.imported && !t::is_on_paper() { div().opacity(0.6).child(el).into_any_element() } else { el };
                // In the message's own child, so jumps to it land on the line.
                let el = if Some(ix) == new_at { div().flex().flex_col().child(unread::new_line()).child(el).into_any_element() } else { el };
                list = list.child(scroll.made(row, el));
            }
        }
        self.see_held(&msgs, &scroll, cx);
        self.styles.row = None;

        // A message request or a blocked person: answer that first.
        let gate = channel
            .clone()
            .and_then(|ch| self.render_chat_gate(&ch, cx).or_else(|| self.render_timeout_gate(&ch)).or_else(|| self.render_rules_gate(&ch, cx)).or_else(|| self.render_onboard_gate(&ch, cx)));
        let automod_note = channel.as_ref().and_then(|ch| self.render_automod_note(&ch.group, None, cx));
        // Also where we may no longer write: what couldn't go is there.
        let scheduled_bar = self.render_scheduled_bar(paste::Stage::Channel, cx);
        // A gate (rules, timeout, request) says more than slowmode's timer.
        let slow_note = if gate.is_some() { None } else { channel.as_ref().and_then(|ch| self.render_slowmode_note(ch)) };
        let can_send = gate.is_none() && channel.as_ref().map(|c| c.can_send).unwrap_or(false);
        let typing_line = guild_core::views::message::typing_line(&self.typing);
        // One popup above the composer at a time; mention autocomplete wins.
        let mention_popup = if can_send { self.render_lists(&ListsIn::Chat, cx) } else { None };
        let popup: Option<AnyElement> = match mention_popup {
            Some(p) => Some(div().id("composer-picker").occlude().absolute().bottom(relative(1.)).left(px(16.)).right(px(16.)).child(p).into_any_element()),
            None if can_send => self.render_composer_picker(paste::Stage::Channel, cx),
            None => None,
        };
        let composer = div()
            .relative()
            .px_4()
            .pb_1()
            .when_some(bar, |d, b| d.pt_2().bg(b).map(t::nest_bar))
            .flex()
            .flex_col()
            .children(popup)
            .children(automod_note)
            .children(scheduled_bar)
            .when_some(self.reply.as_ref().map(|r| (self.reply_line(&r.author_name, &r.text), name_tag::of_target(&self.messages, &r.target))), |d, (line, tag)| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_1p5()
                        .rounded_t(px(8.))
                        .bg(t::sidebar())
                        .text_xs()
                        .text_color(t::muted())
                        .gap_1()
                        .children(name_tag::of_replied(tag))
                        .child(div().flex_1().min_w(px(0.)).debug_selector(|| "reply-line".into()).child(tw::line(&line, px(14.))))
                        .child(
                            div()
                                .id("cancel-reply")
                                .px_1()
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(|s| s.bg(t::hover_strong()))
                                .child(tw::icon("x", px(14.)).text_color(t::muted()))
                                .says(guild_core::spoken::words().cancel_reply.text())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.reply = None;
                                    cx.notify()
                                })),
                        ),
                )
            })
            .child(if let Some(gate) = gate {
                gate
            } else if can_send {
                let files = self.render_pending_files(paste::Stage::Channel, cx);
                // A voice message recorded or reviewed here takes the row's place (voice_rec.rs).
                let voice_bar = self.render_voice_bar(paste::Stage::Channel, cx);
                let recording = voice_bar.is_some();
                let mic = match self.render_send_tool(paste::Stage::Channel, cx) {
                    Some(send) => send,
                    None => self.render_mic_tool(paste::Stage::Channel, cx),
                };
                div()
                    .rounded(px(8.))
                    .bg(t::input_bg())
                    .map(t::nest_box)
                    .children(files)
                    .children(voice_bar)
                    .child(
                        div()
                            .debug_selector(|| "channel-composer".into())
                            .flex()
                            .when(recording, |d| d.hidden())
                            // Its buttons stay by the first line as it grows.
                            .items_start()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .child(self.render_attach_tool(paste::Stage::Channel, cx))
                            .child(
                                self.with_list_keys(div().flex_1().min_w(px(0.)), ListsIn::Chat, cx)
                                    // Pasted files and pictures wait above it (app/paste.rs).
                                    .child(message_box::frame(message_box::draw(&self.composer).on_paste({
                                        let me = cx.entity().downgrade();
                                        move |item, _, cx| me.update(cx, |a, cx| a.paste_from_clipboard(paste::Stage::Channel, item, cx)).unwrap_or(false)
                                    }))),
                            )
                            // Our installed packs go everywhere, 1:1 chats too.
                            .children(self.render_pick_tools(paste::Stage::Channel, cx))
                            .child(mic),
                    )
                    .into_any_element()
            } else {
                div()
                    .rounded(px(8.))
                    .bg(t::input_bg())
                    .px_4()
                    .py_3()
                    .text_color(t::faint())
                    // Core's words for why, the phone's too.
                    .child({
                        let why = channel.as_ref().and_then(|c| c.send_refusal.clone()).unwrap_or_else(|| guild_core::ClientError::NoSend.user_text(0));
                        let selector = format!("composer-closed-{why}");
                        div().debug_selector(move || selector.clone()).child(why)
                    })
                    .into_any_element()
            })
            .child(
                div()
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(t::muted())
                    .child(SharedString::from(typing_line))
                    .children(slow_note),
            );

        let notice = self.notice.as_ref().map(|(text, at)| {
            let bg = if self.notice_good == Some(*at) { t::chip_me() } else { t::danger_tint() };
            on_bar(div().mx_4().mb_1().when(bar.is_some(), |d| d.mt_1()).px_3().py_2().rounded(px(6.)).bg(bg).text_color(t::text_strong()).text_xs().child(SharedString::from(text.clone())).into_any_element())
        });
        let _ = window;
        let history_card = self.render_history_card(cx);
        // Age-restricted and not yet confirmed: the gate instead of messages.
        let age_gate = channel.clone().filter(|c| c.age_gate).map(|ch| self.render_age_gate(&ch, cx));
        let forum = channel.clone().filter(|_| is_forum).map(|ch| self.render_forum(&ch, window, cx));
        if forum.is_none() {
            self.nav.posts = None;
        }
        drop(on_paper);
        // What floats over the messages is its tint, and solid.
        let on_paper = t::beside_paper(&look);
        let (jump_note, present_bar) = (self.render_jump_note(), self.render_present_bar(cx));
        drop(on_paper);
        let pins = self.render_pins(window, cx);
        // Under the header's button, as pins are.
        let inbox = self.render_inbox(cx);
        let chat_media = self.render_chat_media(window, cx);
        let timer_menu = self.render_dm_timer_menu(cx);
        let search_opts = self.render_search_options(window, cx);
        let threads_list = self.render_threads_list(cx);
        let unread_bar = self.render_unread_bar(cx);
        self.held.short = self.more_below();
        let gated = age_gate.is_some();
        // Drawn or not, for the toasts (render_toasts).
        self.jumps.present_up = present_bar.is_some() && !is_forum && !gated;
        // What's on screen, for the keys (keys.rs) and the place kept (spots.rs).
        self.nav.composer_live = !is_forum && !gated && can_send;
        self.nav.spots.drawn = if is_forum || gated { None } else { self.selected_group.clone() };
        if self.search_placeholder != self.selected_server {
            self.search_placeholder = self.selected_server.clone();
            let ph = guild_core::search::placeholder((self.selected_server != HOME).then(|| self.server_name()).as_deref());
            self.search_input.update(cx, |s, cx| s.set_placeholder(ph, window, cx));
        }
        div().relative().flex_1().min_w(px(0.)).h_full().flex().flex_col().bg(if tint { t::beside(&look) } else { t::chat() }).map(t::nest_pane).key_context(Part::Messages.context()).children(behind).child(header).children(call_top.map(on_bar)).children(history_card.map(on_bar)).children(safety.map(on_bar)).children(live.map(on_bar)).child(match (age_gate, forum) {
            (Some(g), _) => g,
            (None, Some(f)) => f,
            // Jump to Present floats over the messages' bottom; the unread
            // bar sits above them.
            (None, None) => div()
                .relative()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .children(unread_bar)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h(px(0.))
                        .flex()
                        .flex_col()
                        .child(self.jumps.place.list(&self.scroll, list))
                        .child(self.jumps.hold.after(&self.scroll))
                        .child(self.part(Part::Messages, cx))
                        .children(jump_note)
                        .children(present_bar),
                )
                .into_any_element(),
        }).children(notice).when(!is_forum && !gated, |d| d.child(composer)).children(pins).children(inbox).children(chat_media).children(threads_list).children(timer_menu).children(search_opts)
        // Files dragged in from Finder (or anywhere) wait above the composer,
        // as the attach button's do.
        .when(!is_forum && !gated && can_send, |d| {
            d.drag_over::<ExternalPaths>(|s, _, _, _| s.bg(t::hover_strong()))
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    let files: Vec<PathBuf> = paths.paths().iter().filter(|p| guild_core::files::is_file(p)).cloned().collect();
                    if files.len() < paths.paths().len() {
                        this.notify_error(guild_core::chat_pages::composer::WORDS.no_folders.text(), cx);
                    }
                    this.stage_files(paste::Stage::Channel, files, cx);
                }))
        })
    }

    /// A message of a list. Its links and emoji are counted from its own
    /// start (their ids are under its): what's made above it comes and goes.
    fn render_row(&mut self, ix: usize, m: &MessageView, grouped: bool, cx: &mut Context<Self>) -> AnyElement {
        let count = std::mem::take(&mut self.emoji_seq);
        let el = self.render_message(ix, m, grouped, cx);
        self.emoji_seq = count;
        el
    }

    fn render_message(&mut self, ix: usize, m: &MessageView, grouped: bool, cx: &mut Context<Self>) -> AnyElement {
        // A call is a line of its own: nothing to reply to, react to or edit.
        if let Some(c) = m.call.clone() {
            return self.render_call_line(ix, m, &c, cx);
        }
        let group_name: SharedString = format!("msg-{ix}").into();
        let focused = self.keyboard_in(m);
        let _named = says::for_now(if focused { says::How::Whole } else { says::How::Named });
        let Some(mref) = self.message_ref(m) else { return div().into_any_element() };
        let in_server = self.selected_server != HOME;
        // What we may do to it is core's (DESIGN.md, The message view).
        let can_react = m.actions.can_react;

        // Body: formatted text with mentions and inline emoji, a poll, a
        // sticker, attachments.
        let editing = self.editing.as_ref().filter(|e| e.target == mref).map(|e| e.input.clone());
        // Ours, not sent yet: faded, as Discord greys it (app/sending.rs).
        let mut body = div().flex().flex_row().flex_wrap().items_center().text_color(t::text()).when(m.sending.is_some(), |d| if t::is_on_paper() { d.text_color(t::muted()) } else { d.opacity(0.5) });
        let mut files = div().flex().flex_col().items_start();
        if m.deleted {
            body = body.child(div().italic().text_color(t::faint()).child(guild_core::chat_pages::message::WORDS.deleted.text()));
        } else if let Some(input) = editing {
            body = body.child(self.render_edit_box(input, cx));
        } else if self.flagged_hidden(m) {
            body = body.child(self.render_flagged(ix, m, cx));
        } else {
            // A continued message's pin and timer go after its text, or beside
            // what it shows instead (view-once card, attachments, a poll).
            let mut marks = if grouped { self.message_marks(ix, m) } else { vec![] };
            // An activity's start line shows as its card instead.
            let has_line = m.poll.is_none() && m.activity.is_none() && (!m.body.trim().is_empty() || (m.sticker.is_some() && !m.view_once) || m.edited);
            body = body.children(Self::crosspost_line(m));
            // What goes on after its words, on their last line.
            let mut after: Vec<AnyElement> = self.flagged_mark(ix, m).into_iter().collect();
            files = files.children(self.render_special(ix, m, cx));
            if m.view_once {
                // Opened once, as Signal does (view_once.rs).
                let beside = if has_line { vec![] } else { std::mem::take(&mut marks) };
                files = files.child(self.view_once_bubble(m, beside, cx));
            } else if let Some(st) = m.sticker.clone() {
                after.push(self.sticker_in_chat(ix, &st, cx));
            }
            if m.edited {
                after.push(div().ml_1().text_xs().text_color(t::faint()).child(guild_core::chat_pages::message::WORDS.edited.text()).into_any_element());
            }
            if has_line {
                after.append(&mut marks);
            }
            let words = m.poll.is_none() && m.activity.is_none();
            body = body.children(if words { self.render_text_then(m, after, cx) } else { after });
            if let Some(poll) = m.poll.clone() {
                files = files.child(self.render_poll(ix, m, &poll, &mref, cx));
            }
            if !m.view_once {
                for (ai, a) in m.attachments.clone().into_iter().enumerate() {
                    // A star where core's save_gifs says (none until it's sent).
                    let (kind, star) = (guild_core::media::kind(&a), m.actions.save_gifs.contains(&ai));
                    let src = AttSrc::Remote(a);
                    // Its size and a button, if it waits to be asked for
                    // (app/downloads.rs), or Signal has deleted it
                    // (app/files_again.rs).
                    let waits = match &src {
                        AttSrc::Remote(a) => self.gone_file(ix * 100 + ai, a, cx).or_else(|| self.waiting_file(ix * 100 + ai, a, cx)),
                        AttSrc::Local(_) => None,
                    };
                    let el = match kind {
                        _ if waits.is_some() => waits.unwrap_or_else(|| div().into_any_element()),
                        guild_core::media::Kind::Voice => self.render_voice(ix * 100 + ai, src, mref.clone(), cx),
                        guild_core::media::Kind::Gif => self.render_gif(ix * 100 + ai, src, cx),
                        _ => self.render_attachment(ix * 100 + ai, src, cx),
                    };
                    // GIFs get a star to save them to favourites.
                    let el = if star { self.with_gif_star(ix, ai, m, el, cx) } else { el };
                    // Faded, with its progress over it, while it uploads (app/sending.rs).
                    files = files.child(match m.sending.clone() {
                        Some(s) => self.with_sending(ix * 100 + ai, m, &s, el, cx),
                        None => el,
                    });
                }
                for (pi, p) in m.previews.clone().iter().enumerate() {
                    let video = m.card_video.as_deref().filter(|_| pi == 0);
                    files = files.child(self.render_preview(ix * 100 + pi, p, video, cx));
                }
                if let Some(a) = m.activity.clone() {
                    files = files.child(self.render_activity_card(ix, &a, cx));
                }
                let note_to_self = self.selected_group.as_deref().and_then(dm::dm_peer) == Some(self.client.me());
                if let Some(d) = guild_core::link_code::drawable(&m.body, note_to_self, m.is_me, m.sent_at, notify::now_ms()) {
                    files = files.children(self.render_link_code(&d.url));
                }
            }
            files = files.children(self.viewed_mark(ix, m, cx));
            files = files.children(self.render_buttons(ix, m, cx));
            if let Some(s) = m.sending.clone().filter(|_| m.view_once || m.attachments.is_empty()) {
                files = files.child(self.render_sending_line(ix, m, &s, cx));
            }
            if m.ephemeral {
                files = files.child(self.render_ephemeral_note(ix, m, cx));
            }
            if let Some(tv) = m.thread.clone().filter(|_| self.in_thread.is_none()) {
                files = files.child(self.render_thread_chip(ix, &tv, cx));
            }
            if !marks.is_empty() {
                files = files.child(div().flex().mt_0p5().children(marks));
            }
        }

        // Reactions.
        let mut chips = div().flex().flex_row().flex_wrap().gap_1().mt_1();
        for (ri, r) in m.reactions.clone().into_iter().enumerate() {
            let face: AnyElement = match &r.custom {
                Some(seg) => self.emoji_el(seg, px(18.), cx),
                None if !r.twemoji.is_empty() => tw::emoji_files(&r.label, &r.twemoji, px(18.)),
                None => div().child(SharedString::from(r.label.clone())).into_any_element(),
            };
            let target = mref.clone();
            let emoji = r.emoji.clone();
            let click = reaction_chips::chip_click(&r, can_react);
            let mine = r.me || r.me_burst;
            let tip = burst::reaction_tip(&r);
            let pill = div()
                .id(("reaction", ix * 100 + ri))
                .h(px(26.))
                .px_1p5()
                .flex()
                .items_center()
                .gap_1()
                .rounded(px(8.))
                .border_1()
                .when(mine, |d| d.bg(t::chip_me()).border_color(t::chip_me_border()))
                .when(!mine, |d| d.bg(t::chip()).border_color(t::chip()))
                .when(r.burst_count > 0, |d| d.border_0().h(px(23.)))
                .tooltip_text(tip)
                // Who reacted, as Discord's reactions list.
                .on_mouse_down(MouseButton::Right, {
                    let (m, label) = (m.clone(), r.label.clone());
                    cx.listener(move |this, _, w, cx| {
                        cx.stop_propagation();
                        this.open_people(m.clone(), people::What::Reactions, Some(label.clone()), w, cx)
                    })
                })
                .child(face)
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(if mine { t::text_strong() } else { t::muted() }).child(SharedString::from(r.count.to_string())))
                // Core's can_react: a timeout holds taking ours back too.
                .when_some(click, |d, click| {
                    d.cursor_pointer().hover(|s| s.border_color(t::faint())).says_on(guild_core::spoken::reaction(&r.label, r.count, mine), mine).on_click(cx.listener(move |this, _, _, cx| match click {
                        reaction_chips::ChipClick::TakeBackSuper => this.super_react(target.clone(), emoji.clone(), false, cx),
                        reaction_chips::ChipClick::Toggle(add) => this.toggle_reaction(target.clone(), emoji.clone(), add, cx),
                    }))
                });
            let playing = self.burst_started(m, &r);
            chips = chips.child(if r.burst_count > 0 || playing.is_some() {
                burst::ringed(pill).children(playing.map(|at| burst::burst(format!("{ix}-{ri}"), at))).into_any_element()
            } else {
                pill.into_any_element()
            });
        }

        // Hover actions: react, reply, pin; edit our own; delete ours, or
        // anyone's as an admin of the Signal group.
        let can_edit = m.actions.can_edit && self.editing.as_ref().map(|e| e.target != mref).unwrap_or(true);
        let (can_delete, can_pin, can_thread) = (m.actions.can_delete, m.actions.can_pin, m.actions.can_thread);
        let in_thread = self.in_thread.is_some();
        // A bot's message commands, from the Apps button.
        let can_apps = in_server && !m.deleted && self.current_channel().is_some_and(|c| c.can_send) && self.app_commands.iter().any(|c| c.kind == "message");
        let t_react = mref.clone();
        let t_reply = mref.clone();
        // "Replying to Dee" for a webhook or bridged post, not its host.
        let reply_name = m.webhook.clone().unwrap_or_else(|| m.author_name.clone());
        let reply_text = special::summary(m).filter(|_| m.body.is_empty()).map(|s| s.1).unwrap_or_else(|| m.body.clone());
        // Out of sight until the mouse or the keyboard is on the message.
        let bar = says::for_now(if focused { says::How::Whole } else { says::How::Not });
        let quick = if can_react { self.quick_bar(ix, &mref, m, cx) } else { vec![] };
        let forward = m.actions.can_forward.then(|| self.forward_button(ix, mref.clone(), cx));
        let report = self.report_message_button(ix, &mref, m, cx);
        let actions = div()
            .absolute()
            .top(px(-14.))
            .right(px(16.))
            .flex()
            .gap_0p5()
            .p_0p5()
            .rounded(px(6.))
            .bg(t::chat())
            .border_1()
            .border_color(t::border())
            .debug_selector({
                let at = m.sent_at;
                move || format!("message-buttons-{at}")
            })
            .when(!focused, |d| d.invisible().group_hover(group_name.clone(), |s| s.visible()))
            // A channel override can take reacting away.
            .children(quick)
            .when(can_react, |d| {
                d.child(
                    div()
                        .id(("act-react", ix))
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("face-slightly-smiling-plus", px(18.)).text_color(t::muted()))
                        .says_tip(guild_core::chat_words::ADD_REACTION.text())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let just_closed = this.picker_closed.take().is_some_and(|(m, at)| m == t_react && at.elapsed() < Duration::from_millis(400));
                            this.picker_for = if just_closed || this.picker_for.as_ref() == Some(&t_react) { None } else { Some(t_react.clone()) };
                            cx.notify();
                        })),
                )
            })
            // Where the composer it goes in is open: core's (not in an
            // archived thread, say).
            .when(m.actions.can_reply, |d| {
                d.child(
                    div()
                        .id(("act-reply", ix))
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("reply", px(18.)).text_color(t::muted()))
                        .says_tip(guild_core::chat_words::REPLY.text())
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if in_thread {
                                if let Some(t) = this.thread.as_mut() {
                                    t.reply = Some((t_reply.clone(), reply_name.clone()));
                                    t.composer.update(cx, |s, cx| s.focus(w, cx));
                                }
                            } else {
                                this.reply = Some(Reply { target: t_reply.clone(), author_name: reply_name.clone(), text: reply_text.clone() });
                                this.composer.update(cx, |s, cx| s.focus(w, cx));
                            }
                            cx.notify();
                        })),
                )
            })
            .children(forward)
            .when(can_thread, |d| {
                let (target, body) = (mref.clone(), m.body.clone());
                d.child(
                    div()
                        .id(("act-thread", ix))
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("messages-square", px(18.)).text_color(t::muted()))
                        .says_tip(guild_core::chat_words::CREATE_THREAD.text())
                        .on_click(cx.listener(move |this, _, w, cx| this.prompt_create_thread(target.clone(), &body, w, cx))),
                )
            })
            .when(can_apps, |d| {
                let target = mref.clone();
                d.child(
                    div()
                        .id(("act-apps", ix))
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("bot", px(18.)).text_color(t::muted()))
                        .says_tip(guild_core::chat_words::APPS.text())
                        .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| this.open_apps_menu(target.clone(), ev.position(), cx))),
                )
            })
            .when(can_pin, |d| {
                let (target, pinned) = (mref.clone(), m.pinned);
                d.child(
                    div()
                        .id(("act-pin", ix))
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon(if pinned { "pin-off" } else { "pin" }, px(18.)).text_color(t::muted()))
                        .says_tip(if pinned { guild_core::chat_words::UNPIN_MESSAGE.text() } else { guild_core::chat_words::PIN_MESSAGE.text() })
                        .on_click(cx.listener(move |this, _, _, cx| this.set_pinned(target.clone(), !pinned, cx))),
                )
            })
            .when(can_edit, |d| {
                let (target, source, body) = (mref.clone(), m.source.clone(), m.body.clone());
                d.child(
                    div()
                        .id(("act-edit", ix))
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("pencil", px(18.)).text_color(t::muted()))
                        .says_tip(guild_core::chat_words::EDIT_MESSAGE.text())
                        .on_click(cx.listener(move |this, _, w, cx| this.start_edit(target.clone(), source.clone(), body.clone(), w, cx))),
                )
            })
            .when(can_delete, |d| {
                let (target, author, body) = (mref.clone(), m.author_name.clone(), m.body.clone());
                d.child(
                    div()
                        .id(("act-delete", ix))
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("trash", px(18.)).text_color(t::danger_text()))
                        .tooltip_text(guild_core::chat_pages::message::delete_tip())
                        .says(guild_core::chat_words::DELETE_MESSAGE.text())
                        .on_click(cx.listener(move |this, ev: &ClickEvent, w, cx| {
                            if ev.modifiers().shift {
                                this.delete_message(target.clone(), cx);
                            } else {
                                this.confirm_delete(target.clone(), author.clone(), body.clone(), w, cx);
                            }
                        })),
                )
            })
            .children(report);
        drop(bar);

        // Floats over the messages (and stays in the window), as Discord's
        // does, rather than pushing the list apart.
        let picker = (self.picker_for.as_ref() == Some(&mref)).then(|| {
            let panel = self.render_picker(ix, PickTarget::React(mref.clone()), in_server, cx).id("react-picker").closes(cx.listener(|this, _, _, cx| {
                this.picker_closed = this.picker_for.take().map(|m| (m, Instant::now()));
                cx.notify();
            }));
            deferred(anchored().snap_to_window_with_margin(px(8.)).child(div().ml(px(56.)).mt_1().child(panel))).with_priority(2)
        });

        let root_quote = |q: &QuoteView| self.in_thread.as_ref().is_some_and(|r| r.author.0 == q.author && r.sent_at == q.sent_at);
        let in_thread = self.in_thread.is_some();
        let quote = m.quote.clone().filter(|q| !root_quote(q)).map(|q| {
            let (author, sent_at) = (q.author.clone(), q.sent_at);
            // A click goes to the original, as in Discord.
            div()
                .id(("quote", ix))
                .debug_selector({
                    let at = m.sent_at;
                    move || format!("quote-of-{at}")
                })
                .flex()
                .items_center()
                .gap_1()
                .pl(px(56.))
                .pt_1()
                .text_xs()
                .text_color(t::muted())
                .cursor_pointer()
                .hover(|s| s.text_color(t::text()))
                .says(guild_core::spoken::words().go_to_quoted.text())
                .on_click(cx.listener(move |this, _, _, cx| this.jump_to_quote(author.clone(), sent_at, in_thread, cx)))
                .child(div().w(px(28.)).h(px(8.)).border_l_2().border_t_2().border_color(t::faint()).rounded_tl(px(6.)).mt_1())
                .child(
                    div()
                        .id(("quote-author", ix))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t::text())
                        .on_mouse_down(MouseButton::Right, Self::person_menu_on((!q.webhook).then(|| q.author.clone()), cx))
                        .child(SharedString::from(format!("@{}", q.author_name))),
                )
                .children(name_tag::of_replied(q.tag.as_ref()))
                .child(div().min_w(px(0.)).child(tw::line(&q.text, px(14.))))
        });

        let name_color = self.name_color(m);
        let header_marks = if grouped { vec![] } else { self.message_marks(ix, m) };
        // A webhook's post: its name and its tag, not its host's.
        let shown_name = m.webhook.clone().unwrap_or_else(|| m.author_name.clone());
        let person = m.webhook.is_none().then(|| m.author.clone());
        let content = if grouped {
            div()
                .flex()
                .flex_row()
                .child(
                    div()
                        .w(px(56.))
                        .flex_none()
                        .text_size(px(10.))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_color(t::faint())
                        .invisible()
                        .group_hover(group_name.clone(), |s| s.visible())
                        .pt_1()
                        .pl(px(6.))
                        .child(SharedString::from(crate::local_time::time_of_day(m.sent_at))),
                )
                .child(div().flex_1().min_w(px(0.)).pl_2().flex().flex_col().child(body).child(files).when(!m.reactions.is_empty(), |d| d.child(chips)))
        } else {
            div()
                .flex()
                .flex_row()
                .child(
                    div().w(px(56.)).flex_none().pl_4().pt_0p5().child(
                        div()
                            .id(("avatar", ix))
                            .debug_selector({
                                let at = m.sent_at;
                                move || format!("author-face-{at}")
                            })
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Right, Self::person_menu_on(person.clone(), cx))
                            .says(guild_core::spoken::does(guild_core::spoken::Does::ProfileOf, &shown_name))
                            .on_click(cx.listener({
                                let (a, hook) = (m.author.clone(), webhook_face::who(m));
                                move |this, ev: &ClickEvent, _, cx| match &hook {
                                    Some(w) => this.show_webhook(w.clone(), ev.position(), cx),
                                    None => this.show_user(a.clone(), ev.position(), cx),
                                }
                            }))
                            .child(match &m.webhook {
                                Some(w) => self.webhook_face(w, m.webhook_avatar.as_ref(), 40., cx).into_any_element(),
                                None => self.face(&m.author, &m.author_name, 40., cx).into_any_element(),
                            }),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .pl_2()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_2()
                                .child(
                                    div()
                                        .id(("author", ix))
                                        .debug_selector({
                                            let at = m.sent_at;
                                            move || format!("author-{at}")
                                        })
                                        .on_mouse_down(MouseButton::Right, Self::person_menu_on(person.clone(), cx))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(name_color)
                                        .cursor_pointer()
                                        .hover(|s| s.underline())
                                        // Spoken: the picture beside it, which does the same.
                                        .on_click(cx.listener({
                                            let (a, hook) = (m.author.clone(), webhook_face::who(m));
                                            move |this, ev: &ClickEvent, _, cx| match &hook {
                                                Some(w) => this.show_webhook(w.clone(), ev.position(), cx),
                                                None => this.show_user(a.clone(), ev.position(), cx),
                                            }
                                        }))
                                        .child(tw::line(&shown_name, px(16.))),
                                )
                                .children(name_tag::of(m.tag.as_ref()))
                                .child(div().text_xs().text_color(t::faint()).child(SharedString::from(crate::local_time::when_label(m.sent_at))))
                                .children(header_marks),
                        )
                        .child(body)
                        .child(files)
                        .when(!m.reactions.is_empty(), |d| d.child(chips)),
                )
        };

        // Discord's highlight for messages that mention us, and a flash on
        // one just jumped to.
        let flashing = self.is_flashing(m);
        let (bg, hover_bg): (Option<Rgba>, Rgba) = if flashing {
            (Some(t::accent_tint()), t::accent_tint())
        } else if m.mentions_me && !m.deleted {
            (Some(rich::mention_row_bg()), rich::mention_row_hover())
        } else {
            (None, t::hover())
        };
        let bar = (m.mentions_me && !m.deleted).then(rich::mention_bar);
        let story = special::story_line(m, cx);
        div()
            .id(("msg", ix))
            .group(group_name)
            .relative()
            .flex()
            .flex_col()
            .pr_4()
            .when(!grouped, |d| d.mt_3())
            .map(|d| match self.styles.row.take() {
                // On a card with the rest of its run (chat_style/cards.rs).
                Some(on) => on.holds(d, chat_style::cards::Tints { bg, hover: hover_bg, bar }, div().children(quote).children(story).child(content)),
                None => d
                    .py_0p5()
                    .when_some(bg, |d, bg| d.bg(bg))
                    .hover(move |s| s.bg(hover_bg))
                    .children(bar.map(|c| div().absolute().left_0().top_0().bottom_0().w(px(2.)).bg(c)))
                    .children(quote)
                    .children(story)
                    .child(content),
            })
            // Before its buttons, which are over the line round it.
            .map(|d| self.message_stop(m, d, cx))
            // Nothing to react to, reply to or delete until it's sent.
            .when(!m.ephemeral && m.sending.is_none(), |d| d.child(actions))
            // Mark Unread, its text and, with Developer Mode, its ids
            // (copy_ids.rs, mark_unread.rs).
            .when(!m.ephemeral && m.sending.is_none(), |d| {
                let (r, mark) = (mref.clone(), m.actions.can_mark_unread);
                d.on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.open_message_menu(&r, mark, ev.position, cx)))
            })
            // Discord's Alt+click: Mark Unread, before a link or picture
            // under it takes the click (mark_unread.rs, whose tests find
            // the message by its time).
            .debug_selector({
                let at = m.sent_at;
                move || format!("message-{at}")
            })
            .when(m.actions.can_mark_unread, |d| {
                let r = mref.clone();
                d.capture_any_mouse_down(cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    if this.alt_click_marks_unread(&r, ev, cx) {
                        cx.stop_propagation();
                    }
                }))
            })
            .children(picker)
            .into_any_element()
    }

    /// Discord-style reaction picker: server emoji and frequent ones first,
    /// then every standard emoji by category, all drawn with Twemoji.
    fn render_picker(&mut self, ix: usize, target: PickTarget, in_server: bool, cx: &mut Context<Self>) -> Div {
        // Over the chat, not in it (theme.rs).
        let _off = t::off_paper();
        use guild_core::emoji::{catalog, category_name, CatalogEntry, CATEGORIES};
        use std::sync::LazyLock;
        static CATALOG: LazyLock<Vec<CatalogEntry>> = LazyLock::new(catalog);
        const TAB_ICONS: [&str; 9] = ["clock", "face-slightly-smiling", "leaf", "pizza", "gamepad-2", "plane", "lightbulb", "heart", "flag"];

        let cell = |id: ElementId, tip: String, emoji: &ReactionEmoji| {
            div()
                .id(id)
                .size(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .tooltip_text(tip)
                .says(guild_core::spoken::emoji(emoji))
        };
        let heading = |text: String| div().w_full().px_1().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(text);

        // The search box on top (app/emoji_search.rs); with a query, its
        // results take the tabs' place.
        let search_box = self.render_emoji_search_box(ix, &target, in_server, cx);
        if self.emoji_searching(&target, cx) {
            return self.render_emoji_results(search_box, ix, target, cx);
        }

        // The first tab (server emoji, Frequently Used) only when it has
        // any; otherwise the picker opens on People.
        let recents = self.picker_recents();
        let first_empty = recents.is_empty() && !(in_server && !self.server_emoji.is_empty());
        let category = if first_empty && self.picker_category == 0 { 1 } else { self.picker_category };

        // Tab bar.
        let mut tabs = div().flex().flex_row().gap_0p5().px_2().py_1p5().border_b_1().border_color(t::border());
        for (k, icon) in TAB_ICONS.iter().enumerate() {
            if k == 0 && first_empty {
                continue;
            }
            let selected = category == k;
            tabs = tabs.child(
                div()
                    .id(("pick-tab", ix * 100 + k))
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(t::hover_strong()))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon(icon, px(20.)).text_color(if selected { t::text_strong() } else { t::muted() }))
                    .says_tip(if k == 0 { guild_core::picker::WORDS.frequent.to_string() } else { category_name(CATEGORIES[k - 1]).to_string() })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.picker_category = k;
                        cx.notify();
                    })),
            );
        }

        let mut grid = div().id(("pick-grid", ix)).h(self.list_height(320., 175.)).overflow_y_scroll().px_2().pb_2().flex().flex_row().flex_wrap().content_start();
        if category == 0 {
            if in_server && !self.server_emoji.is_empty() {
                let server = self.servers.iter().find(|s| s.id == self.selected_server).map(|s| s.name.to_uppercase()).unwrap_or_default();
                grid = grid.child(heading(server));
                for (ei, seg) in self.server_emoji.clone().into_iter().enumerate() {
                    let Segment::Custom { name, .. } = &seg else { continue };
                    let target = target.clone();
                    let name2 = name.clone();
                    let face = self.emoji_el(&seg, px(32.), cx);
                    grid = grid.child(
                        cell(("pick-c", ix * 1000 + ei).into(), format!(":{name}:"), &ReactionEmoji::Custom(name.clone()))
                            .child(face)
                            .on_click(cx.listener(move |this, _, w, cx| this.picked(&target, ReactionEmoji::Custom(name2.clone()), w, cx))),
                    );
                }
            }
            if !recents.is_empty() {
                grid = grid.child(heading(guild_core::lang::capitals(guild_core::picker::WORDS.frequent.text()).into()));
            }
            for (ui, r) in recents.into_iter().enumerate() {
                let target = target.clone();
                let face = self.recent_face(&r, px(32.), cx);
                grid = grid.child(
                    cell(("pick-u", ix * 1000 + ui).into(), r.label(), &r.reaction())
                        .child(face)
                        .on_click(cx.listener(move |this, _, w, cx| this.picked(&target, r.reaction(), w, cx))),
                );
            }
        } else {
            let cat = CATEGORIES[category - 1];
            grid = grid.child(heading(guild_core::lang::capitals(category_name(cat)).into()));
            for (n, e) in CATALOG.iter().filter(|e| e.category == cat).enumerate() {
                let target = target.clone();
                let emoji = e.emoji.clone();
                let tip = e.shortcode.as_ref().map(|c| format!(":{c}:")).unwrap_or_else(|| e.name.clone());
                grid = grid.child(
                    cell(("pick-e", ix * 10_000 + n).into(), tip, &ReactionEmoji::Unicode(e.emoji.clone()))
                        .child(tw::emoji_files(&e.emoji, &e.files, px(32.)))
                        .on_click(cx.listener(move |this, _, w, cx| this.picked(&target, ReactionEmoji::Unicode(emoji.clone()), w, cx))),
                );
            }
        }

        div()
            .w(px(9. * 40. + 20.))
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .occlude()
            .flex()
            .flex_col()
            .child(search_box)
            .child(tabs)
            .child(grid)
    }

    /// Discord's in-place editor: the text in an input, with escape to
    /// cancel and enter to save.
    fn render_edit_box(&mut self, input: Entity<MessageBox>, cx: &mut Context<Self>) -> impl IntoElement {
        // Core's two phrases, the button of each where its language has it.
        let keys = guild_core::chat_pages::composer::edit_keys().into_iter().enumerate().flat_map(|(i, line)| {
            let dot = (i == 1).then(|| div().child("•").into_any_element());
            let words = line.0.into_iter().map(|part| {
                let text = SharedString::from(part.text.trim().to_string());
                if !part.bold {
                    return div().child(text).into_any_element();
                }
                let link = div().id(["edit-cancel", "edit-save"][i]).text_color(t::link()).cursor_pointer().hover(|s| s.underline()).child(text.clone()).says(text);
                link.on_click(cx.listener(move |this, _, w, cx| if i == 0 { this.cancel_edit(w, cx) } else { this.save_edit(w, cx) })).into_any_element()
            });
            dot.into_iter().chain(words.collect::<Vec<_>>()).collect::<Vec<_>>()
        }).collect::<Vec<_>>();
        // Pasted files and pictures wait in the composer under the edit, the
        // thread's in its panel (app/paste.rs).
        let at = if self.in_thread.is_some() { paste::Stage::Thread } else { paste::Stage::Channel };
        let me = cx.entity().downgrade();
        let input = message_box::draw(&input).on_paste(move |item, _, cx| me.update(cx, |a, cx| a.paste_from_clipboard_into_edit(at, item, cx)).unwrap_or(false));
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .py_1()
            .on_action(cx.listener(|this, _: &Escape, w, cx| this.cancel_edit(w, cx)))
            .child(div().debug_selector(|| "edit-box".into()).rounded(px(8.)).bg(t::input_bg()).px_3().py_1().child(message_box::frame(input)))
            .child(
                div().flex().flex_wrap().items_center().gap_1().text_xs().text_color(t::muted()).children(keys),
            )
    }

    /// An image thumbnail (click to open, button to save) or a file card.
    fn render_attachment(&mut self, id: usize, src: AttSrc, cx: &mut Context<Self>) -> AnyElement {
        let max = if self.in_thread.is_some() { THREAD_THUMB_MAX } else { THUMB_MAX };
        // A video: its poster, played in the viewer; a GIF file loops in
        // place (playback.rs).
        if let AttSrc::Remote(a) = &src {
            let played = match guild_core::media::play_kind(a) {
                Some(guild_core::media::Play::Video) => self.render_video(id, a.clone(), max, cx),
                _ if a.content_type.eq_ignore_ascii_case("image/gif") => self.render_gif_image(id, a.clone(), cx),
                _ => None,
            };
            if let Some(el) = played {
                return el;
            }
        }
        let loaded = if src.looks_like_image() { self.attachment_image(&src, cx) } else { Some(Loaded::NotImage) };
        let save_src = src.clone();
        let save_btn = div()
            .id(("att-save", id))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .debug_selector(|| format!("att-save-{}{}", if max == THREAD_THUMB_MAX { "thread-" } else { "" }, src.name()))
            .hover(|s| s.bg(t::hover_strong()))
            .child(tw::icon("download", px(20.)).text_color(t::text()))
            .says_tip(guild_core::chat_pages::media::save(&src.name()))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.save_attachment(save_src.clone(), cx)
            }));
        match loaded {
            Some(Loaded::Image(image, dims)) => {
                let (w, h) = media::fit(dims, max);
                let group: SharedString = format!("att-{id}").into();
                let open_src = src.clone();
                div()
                    .id(("att-img", id))
                    .group(group.clone())
                    .relative()
                    .mt_1()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .cursor_pointer()
                    .child(img(image).w(px(w)).h(px(h)))
                    .child(
                        says::shy(("att-save", id), group, div()
                            .absolute()
                            .top(px(6.))
                            .right(px(6.))
                            .rounded(px(6.))
                            .bg(t::chat())
                            .border_1()
                            .border_color(t::border())
                            .child(save_btn)),
                    )
                    .says_tip(format!("{} ({}×{}, {})", src.name(), dims.0, dims.1, guild_core::fmt::size_text(src.size())))
                    .on_click(cx.listener(move |this, _, window, cx| this.view_attachment(open_src.clone(), window, cx)))
                    .into_any_element()
            }
            None => {
                // Still fetching: hold the space so the chat doesn't jump.
                let (w, h) = src.dims_hint().map(|d| media::fit(d, max)).unwrap_or((240., 160.));
                div()
                    .mt_1()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(8.))
                    .bg(t::sidebar())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(tw::icon("image", px(32.)).text_color(t::faint()))
                    .into_any_element()
            }
            Some(_) => {
                let name_src = src.clone();
                // A video we can't play (playback.rs) is a file: saved.
                let video = matches!(&src, AttSrc::Remote(a) if guild_core::media::play_kind(a).is_some());
                let (why, elsewhere) = match &src {
                    AttSrc::Remote(a) => self.unplayable(id, a, cx).map_or((None, None), |(why, open)| (Some(why), open)),
                    _ => (None, None),
                };
                div()
                    .mt_1()
                    .w(px(if max == THREAD_THUMB_MAX { max.0 } else { 420. }))
                    // Its button is whole in a narrow chat or thread too.
                    .max_w_full()
                    .px_3()
                    .py_2p5()
                    .rounded(px(8.))
                    .bg(t::sidebar())
                    .border_1()
                    .border_color(t::border())
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(tw::icon(if video { "film" } else { "file-text" }, px(32.)).text_color(t::muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id(("att-name", id))
                                    .truncate()
                                    .text_color(t::link())
                                    .cursor_pointer()
                                    .hover(|s| s.underline())
                                    .when(video, |d| d.tooltip_text(guild_core::chat_pages::media::WORDS.save_it.text()))
                                    .child(SharedString::from(src.name()))
                                    .says(src.name())
                                    .on_click(cx.listener(move |this, _, _, cx| this.save_attachment(name_src.clone(), cx))),
                            )
                            .children(why.map(|w| div().text_xs().text_color(t::muted()).child(w)))
                            .child(div().text_xs().text_color(t::faint()).child(SharedString::from(guild_core::fmt::size_text(src.size())))),
                    )
                    .children(elsewhere)
                    .child(save_btn)
                    .into_any_element()
            }
        }
    }

    /// Files waiting to go with that composer's next message.
    fn render_pending_files(&mut self, at: paste::Stage, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.staged(at).is_empty() {
            return None;
        }
        // One photo or video in the channel: it may go view-once (Signal's ①).
        let once_ok = at == paste::Stage::Channel && guild_core::staging::view_once_ok(&staged_files(&self.pending_files), guild_core::paste::Composer::Chat);
        let once = self.view_once && once_ok;
        let toggle = once_ok.then(|| {
            div()
                .px_3()
                .pb_2()
                .flex()
                .items_center()
                .gap_2()
                .child(gpui_kit::component::switch::Switch::new("view-once").accessibility_label(guild_core::chat_words::VIEW_ONCE.text()).checked(once).on_click(cx.listener(|this, on: &bool, _, cx| {
                    this.view_once = *on;
                    cx.notify();
                })))
                .child(tw::icon("eye", px(14.)).text_color(if once { t::text_strong() } else { t::muted() }))
                .child(div().text_sm().text_color(if once { t::text_strong() } else { t::text() }).child(guild_core::chat_words::VIEW_ONCE.text()))
                .child(div().flex_1().min_w(px(0.)).text_xs().text_color(t::faint()).child(guild_core::chat_words::VIEW_ONCE_OFFER.text()))
        });
        // Core's line under them, the phone's too: a view-once's terms, or
        // how a caption goes (not under an edit).
        let sizes: Vec<u64> = self.staged(at).iter().map(|f| f.size).collect();
        let line = guild_core::chat_words::waiting_line(&sizes, once, self.editing.is_none());
        let line = (!line.is_empty()).then(|| {
            div().debug_selector(|| "waiting-line".into()).px_3().pb_2().text_xs().text_color(if once { t::accent() } else { t::faint() }).child(SharedString::from(line))
        });
        let quality = self.quality_row(at, cx);
        let mut row = div().flex().flex_wrap().gap_2().px_3().pt_3().pb_1();
        let unstage = if at == paste::Stage::Channel { "unstage" } else { "thread-unstage" };
        for (i, f) in self.staged(at).to_vec().into_iter().enumerate() {
            let src = AttSrc::Local(f);
            let preview: AnyElement = match src.looks_like_image().then(|| self.attachment_image(&src, cx)).flatten() {
                Some(Loaded::Image(image, dims)) => {
                    let (w, h) = media::fit(dims, (144., 96.));
                    img(image).w(px(w)).h(px(h)).into_any_element()
                }
                _ => tw::icon(if src.looks_like_image() { "image" } else { "file-text" }, px(40.)).text_color(t::faint()).into_any_element(),
            };
            // A click opens it full size (viewer/waiting.rs).
            let preview = self.opens_unsent(at, i, &src, preview, cx);
            row = row.child(
                div()
                    .debug_selector(move || format!("{unstage}-card-{i}"))
                    .relative()
                    .w(px(160.))
                    .p_2()
                    .rounded(px(6.))
                    .bg(t::sidebar())
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().h(px(96.)).rounded(px(4.)).overflow_hidden().flex().items_center().justify_center().child(preview))
                    .child(div().text_xs().text_color(t::text()).truncate().child(SharedString::from(src.name())))
                    .child(div().text_xs().text_color(t::faint()).child(SharedString::from(guild_core::fmt::size_text(src.size()))))
                    .child(
                        div()
                            .id((unstage, i))
                            .absolute()
                            .top(px(-6.))
                            .right(px(-6.))
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .bg(t::chat())
                            .border_1()
                            .border_color(t::border())
                            .cursor_pointer()
                            .hover(|s| s.bg(t::hover_strong()))
                            .child(tw::icon("trash", px(14.)).text_color(t::danger_text()))
                            .says_tip(guild_core::chat_words::REMOVE_ATTACHMENT.text())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(staged) = this.staged_mut(at).filter(|s| i < s.len()) {
                                    staged.remove(i);
                                }
                                cx.notify();
                            })),
                    )
                    .when(once, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(14.))
                                .left(px(14.))
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(10.))
                                .bg(rgba(0x000000b0))
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_xs()
                                .text_color(t::on_fill())
                                .child(tw::icon("eye", px(12.)).text_color(t::on_fill()))
                                .child("1×"),
                        )
                    }),
            );
        }
        Some(div().flex().flex_col().border_b_1().border_color(t::hover_strong()).child(row).children(line).children(quality).children(toggle).into_any_element())
    }

    fn render_members(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.members.clone();
        let mut col = div().id("members").debug_selector(|| "member-list".into()).w(self.side_width(narrow::Side::Members)).h_full().bg(t::sidebar()).map(t::nest_pane).overflow_y_scroll().px_2().py_4().flex().flex_col();
        if let Some(sel) = self.selected_member.clone() {
            if let Some(mv) = list.sections.iter().flat_map(|s| s.members.iter()).find(|m| m.aci == sel).cloned() {
                col = col.child(forms::member_panel(self, &mv, cx));
            }
        }
        if let Some(v) = &list.removing {
            col = col.child(self.removing_card(v, cx));
        }
        // Core's sections: hoisted roles, the rest, then Offline.
        for (si, sec) in list.sections.iter().enumerate() {
            let offline_sec = sec.offline;
            col = col.child(
                div()
                    .pt_3()
                    .pb_1()
                    .px_2()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t::muted())
                    .child(SharedString::from(guild_core::lang::headed(&guild_core::bidi::apart(&sec.title.to_uppercase()), sec.members.len()))),
            );
            for (mi, mv) in sec.members.iter().enumerate() {
                let aci = mv.aci.clone();
                let selected = self.selected_member.as_ref() == Some(&mv.aci);
                let ring = if selected { t::selected() } else { t::sidebar() };
                let face = self.face(&mv.aci, &mv.name, 32., cx);
                let has_status = mv.status_text.is_some() || mv.status_emoji.is_some();
                let sub_line: AnyElement = if has_status {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .min_w(px(0.))
                        .text_xs()
                        .text_color(t::muted())
                        .children(mv.status_emoji.as_deref().map(|e| tw::emoji(e, px(14.))))
                        .children(mv.status_text.as_deref().map(|s| div().min_w(px(0.)).child(tw::line(s, px(14.)))))
                        .into_any_element()
                } else {
                    div().text_xs().text_color(t::faint()).min_w(px(0.)).child(tw::line(&mv.sub_line, px(14.))).into_any_element()
                };
                col = col.child(
                    div()
                        .id(("member", si * 1000 + mi))
                        .h(px(42.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .when(selected, |d| d.bg(t::selected()))
                        .when(offline_sec && !selected, |d| d.opacity(0.45))
                        .hover(|s| s.bg(t::hover_strong()).opacity(1.))
                        .child(div().relative().flex_none().child(face).children(presence::status_dot(&mv.presence, ring, 10.)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w(px(0.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(div().min_w(px(0.)).font_weight(FontWeight::MEDIUM).text_color(t::role_color(mv.color)).child(tw::line(&mv.name, px(16.))))
                                        .children(mv.badge_emoji.as_deref().map(|e| tw::emoji(e, px(14.))))
                                        .when(mv.is_owner, |d| d.child(div().id(("owner", si * 1000 + mi)).tooltip_text(guild_core::menu_words::SERVER_OWNER.text()).child(tw::icon("crown", px(14.)).text_color(t::warning()))))
                                        .when_some(mv.timed_out_until.and_then(crate::local_time::timed_out_line), |d, line| {
                                            d.child(
                                                div()
                                                    .id(("timed-out", si * 1000 + mi))
                                                    .tooltip_text(line)
                                                    .child(tw::icon("clock", px(14.)).text_color(t::danger())),
                                            )
                                        }),
                                )
                                .child(sub_line),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener({
                                let aci = aci.clone();
                                move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.open_member_menu(aci.clone(), true, ev.position, cx);
                                }
                            }),
                        )
                        .says_tab(mv.spoken.clone(), selected)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected_member = if this.selected_member.as_ref() == Some(&aci) { None } else { Some(aci.clone()) };
                            cx.notify();
                        })),
                );
            }
        }
        col
    }
}
