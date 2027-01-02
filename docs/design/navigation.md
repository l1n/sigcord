## Navigation (`switcher.rs`, `app/keys.rs`, `app/spots.rs`, `lib/trays.dart`, `lib/quick_react.dart`, `lib/server_sheet.dart`, `engine/unread.rs`, `engine/acted.rs`, `app/unread.rs`, `lib/jump.dart`, `engine/inbox.rs`, `app/history.rs`)

* **One ranking.** The quick switcher's candidates and their order come
  from core (`guild_core::switcher::rank`, a pure function), so ⌘K on the
  desktop and the phone's switcher agree. A name scores by how it matches
  (exact, prefix, word start, substring, then letters in order), plus a
  boost for the chats opened lately (newest most) and for mentions and
  unread. Recent chats are core's (`Client::note_visit`), in memory:
  nothing is stored or sent (Notifications, one rule: Quick switcher
  recents).
* **Keys before bindings.** The desktop's shortcuts are a keystroke
  interceptor, so they work wherever focus is and win over the text box's
  bindings for the same keys (⌘⌥↑ adds a cursor there). Which keys are
  ours is a pure function of the key and what has focus (`keys::route`):
  ↑ and Esc stay with any text field that uses them, and an open dialog
  keeps everything. An input method still comes first: on a Mac GPUI hands
  it keys while it is composing, and keys the platform types text with
  (AltGr on Windows) are left to the field.
* **Typing finds the composer.** With no field focused and no dialog
  open, a key that types one printable character (not a space) focuses the
  composer, and the interceptor inserts the character itself: with nothing
  focused, the platform has no text input to give it to. Only while the
  composer was on screen at the last frame and you may post there. Keys
  held with ⌘, Ctrl or Alt never type there, so Option letters and AltGr
  stay out. The call keys (mute, answer) are ours only while a call is on
  or ringing; otherwise they stay the text field's.
* **Sideways drags and the gesture arena.** The phone's panels and swipe
  to reply share the screen with vertical lists, horizontal scrollers, text
  fields and Android's back gesture. Both use one recognizer
  (`SideDragRecognizer`) that claims a drag only once it is past the touch
  slop and clearly sideways (1.2 times as far across as up or down) and
  gives it up as soon as it is more vertical than that. Its slop is the
  device's, as the scroll views' is. Whatever is deeper in the tree sees
  each move first, so a horizontal scroller, a text field's selection drag
  or a message's swipe wins a tie over the panels. Swipe to reply takes
  only leftward drags, so a rightward one on a message still opens the
  channels. Drags starting in the system gesture insets are Android's back
  gesture, and a mouse or trackpad never moves the panels. When nothing
  else is competing, the arena hands the panels a pointer before they know
  it is a drag; they still wait for a sideways one.
* **Panels like drawers.** The panels keep a drawer's calls (open, close,
  is open) and, while one is out, a local history entry, so Back closes it
  first. Only the panel being shown is built. A new chat slides the chat
  home, except the first channel of a server picked on the rail.
* **The NEW line is fixed when a channel opens.** Before opening marks the
  channel read, core's `unread_marker` gives three things:
  * the first message from someone else after `read_up_to`;
  * how many messages there are since then;
  * how far back that first message is (`depth`, counted as `messages()`
    counts: thread replies out, a bot's private answers in).

  The app asks for `depth` plus 20 messages, so the line shows with some
  read messages above it. The app keeps the marker for the visit, so the
  line doesn't move as the channel is read. Opening still marks the channel
  read and sends the read receipt, so Mark as read only puts the bar away.
  Core looks back at most 2000 messages, loading older ones from disk 200
  at a time. Beyond that the bar says "2000+".
* **Acting reads the chat** (`engine/acted.rs`), as Signal and Discord
  do: sending (a reply, a file, a sticker, a GIF, a voice note, a poll),
  reacting, voting or editing marks read what the chat held when we acted,
  wherever we acted from (a notification's reply, the inbox). It's the
  newest message's time as the action starts, not our message's: what
  comes in during an upload stays unread. Our other devices and the
  senders hear it through the same `mark_read` as opening, read receipts
  and all. A message of ours from another device (Signal's sent
  transcript) reads the chat here up to it, telling nobody; a followed
  post or webhook post our app passed on there doesn't count. Signal's
  "marked unread" goes when we act here, as when we open the chat, but not
  for a transcript: the phone's own storage says when it's gone. The apps
  put the visit's NEW line and bar away once `acted_in` passes the
  marker's `acted`, since the chat has been read since it was taken.
* **Jumps reach back.** `message_depth` says how far back a message is, so
  the app can load enough history to show it and then scroll to it. This
  is used for a reply's original, and on the desktop for pins and search
  results too.
  * Phone: lists build rows lazily, so `ChatJumps` steps toward an unbuilt
    row, using the built rows' average height, until it's built. Then it
    lines the row up exactly.
  * Desktop: a scroll that's asked for is applied in the next render
    (`Jumps::want`), once the list is laid out. Opening a channel at the
    newest message therefore can't override a jump made in the same frame.
* **Following.** If someone else posts while you're scrolled up, both apps
  stay where you are and count the message on Jump to present. At the
  bottom, or when you post, they follow.
* **Notices keep clear of Jump to present.** A notice floating over the
  bottom of the chat sits just above the bar while it shows, never over
  its words or its button, and otherwise just above the composer, never
  over what you're typing (`present::notice_bottom`, 8 px above whichever
  reaches higher). The desktop's toasts rested 88 px up from the window's
  bottom, right where the bar's "Jump To Present" is; the phone's sat at
  the very bottom, over the composer, where the desktop's never did.
  * Desktop: the toasts are placed after the chat is drawn, from where its
    list ends (`Jumps::present_up`, `notify.rs`), and from where the
    composer starts (the list's bottom, `composer_top`). 88 px still
    clears a composer of one line; a reply or files above it lift them.
  * Phone (`lib/notice_lift.dart`): the bar and the composer's top
    (`NoticeClear.composerTop`) say after each frame how far up they
    reach, since the composer or the keyboard move them without building
    them again. The chat's Scaffold, a channel's, a DM's or a thread's,
    then floats its SnackBars just above. Screens with no composer leave
    them at the bottom, as Flutter puts them.
    Home's go over its trays too (`NoticeLift.over`): in the chat they were
    pushed aside with it, and with the channels out, where a server's pages
    are opened from, only an edge of "AutoMod saved" showed.
* **One "copied".** Android 13 and later shows its own confirmation,
  with a preview, whenever an app copies, and asks apps not to add theirs
  (Android's Copy and paste, "Avoid duplicate notifications"): ours
  stacked under it. So we say "Group link copied." (and every other
  copy's words) only where nothing else would, older Android, iOS and the
  computers (`copied::app_confirms`; the phone's `lib/copied.dart` asks
  Android's level once, as it starts). A notice that said more than
  "copied" moves what it adds onto the screen: a vanity name's "People
  join with it under Join a server." sits under it.
* **Secrets on the clipboard.** Every Copy names what it copies
  (`copied::What`), and core says how it goes (`copied::handling`). The
  backup's recovery key and a webhook's address are secrets: shown once,
  and whoever has them gets in. Links, ids, names and text aren't. A
  secret goes on with each system's marks and comes off after a minute,
  as Signal's own apps do for a recovery key (Signal-Android's
  `copyToClipboardSensitive`, 60 s; Signal-iOS's recovery key screens,
  local only and expiring after a minute; Signal-Desktop's backup key,
  45 s and at quit).
  * The marks: Android's `IS_SENSITIVE` extra (no preview in Android 13's
    confirmation, no keyboard suggestion; `SecretCopy.kt`, since
    Flutter's `Clipboard.setData` can't set it); iOS's `localOnly` (no
    Universal Clipboard) and `expirationDate`; the Mac's
    `org.nspasteboard.ConcealedType` and `TransientType`, on a pasteboard
    prepared for this computer only (`copied/mac.rs`, beside GPUI's
    writer); Windows' `ExcludeClipboardContentFromMonitorProcessing`,
    `CanIncludeInClipboardHistory` and `CanUploadToCloudClipboard` (0);
    X11's and Wayland's `x-kde-passwordManagerHint` = `secret`. GPUI's
    `ClipboardItem` carries only text and metadata, so the desktop marks
    a secret with the metadata `sigcord:secret`, which our vendored
    Windows and Linux platforms turn into theirs (their SIGCORD-PATCH.md).
  * Off only if it's still ours: something copied since stays, unlike
    Signal's, which clear whatever is there. iOS's expiry takes our item
    alone; the Mac compares the pasteboard's change count; Windows and
    Linux, the clipboard's text; Android, an extra of ours on the clip.
    Android lets only the app in front look at the clipboard, so a minute
    that ends with us behind another app waits until we're in front
    again. The computers also take it off as the app quits, if it's
    still ours.
  * The phone shows the key and the address as plain text, not
    selectable, as the computer does: the selection menu's Copy would put
    them on unmarked.
  * A field the key goes into: hidden, it copies nothing (importing
    Signal's backup); shown, what's copied or cut from it goes as the key
    does (the restore screen; `secret_field.dart`, `copied::field`).
* **Keeping your place.** Staying where you are takes work in both apps.
  * Phone: a list that grows up counts scroll offsets from the bottom, and
    Flutter keeps rows where their index was, with the newest message at
    index 0. So anything below what you're reading pushes it up: a new
    message, an image or link preview loading, reactions, or the typing
    line taking room under the list.
  * The fix: more than 48 px from the newest, the list's scroll position
    (`_Keeper` in `lib/jump.dart`) holds to the row edge nearest the top of
    the view, on every layout and whatever the cause. It moves pixels by
    however far that edge moved, less any change in the view's height,
    before the frame is painted.
  * It notes several edges, because a burst of messages can move the
    nearest one out of what the list lays out.
  * The edges are noted again after each layout, so drags and flings move
    freely; a fling that's corrected starts again from the corrected spot.
  * Our own jump animations aren't corrected; they line up again on their
    target when they end.
  * The rows are keyed by message, and the list finds each again by its key.
    Reused by position, every row became another message's when one came in:
    its picture loaded again behind a spinner, the list's height jumped until
    they were all back, and a spoiler opened in one message was open in the
    next.
  * Away from the newest, the list's layout starts from the rows on screen
    wherever they are now (`lib/held_rows.dart`). Flutter's list starts from
    the offsets its indexes had before, so with more new messages than fit
    on the screen it drops the very rows being read. The place was then
    searched for by the average height of the few rows in view, and often
    lost where heights are mixed (a photo among short lines). Now nothing is
    searched for, and new messages aren't laid out until they're scrolled to.
    A voice message's row is kept while it plays, since it stops when its
    row goes.
  * What has loaded before is drawn in a widget's first frame (`Loaded` in
    `lib/steady.dart`; a `FutureBuilder`'s own first frame is always empty).
    A picture stands in its box from the start: the size its sender said, or
    the one it had when it was last drawn. Only one nobody has measured
    changes height, once, when it's first drawn.
  * Desktop (`app/place.rs`): GPUI counts a list's place in pixels from its
    first row, so it's what's *above* that pushes: a picture nobody said the
    size of, a preview, older messages coming in, or a row out of sight that's
    made and isn't as high as it was taken for (docs/design/chat-list.md).
    The same rule as the phone's: scrolled up, the first row edge under the top of the view stays
    where it is, in the channel's list and a thread's, whatever the cause.
    The list is moved between its layout and its drawing, so no frame shows
    it slid. A thread also stays put when someone else writes; it went to
    the newest at every message. At the newest, that one stays in view when
    the list gets shorter, as a reply's line comes over the box.
  * Desktop: the list shows a number of the newest messages, so a new one
    would push the oldest off the top. When the view is staying put, the
    number grows to keep the oldest message (`message_depth`).
    Pictures, opened spoilers and GIFs are kept by file or message, so
    nothing loads again when one comes in.
    The phone's limit grows too, only as far as the message being read
    (`lib/held_messages.dart`), when enough have come in to push it out of
    what's shown.
  * Both let go of what's far from the reader (`lib/held_messages.dart`,
    `app/held.rs`). Every message held is made again in core at each change
    in the chat (and on the phone sent across and read), so scrolling up
    for long, or staying up in a busy chat, made it slower and slower. Past three pages it keeps one on either side of the message
    being read (`present::held`), and gets the rest back a page at a time
    at either end (`Client::newer_than`). While the newest aren't held, the
    end of the list isn't the chat's: Jump to Present stays, counting what
    came by core's count, and goes to the newest page at once; nothing
    there reads the chat as seen to its end; our own message goes down to
    it. A jump far back holds what's around its message instead of all
    that came since.
* **A jump holds its message** (`app/hold.rs`, `lib/jump.dart`). A picture whose
  size its sender didn't say is a box of ours until it has loaded, then its
  own height, and the message list keeps its place in pixels: a notification,
  a pin, a search hit or a quote went to its message and then slid some rows
  past it, as the pictures above came in. So the message gone to is put back
  at the top at each draw (near the end of a list, where it can't be yet, too), in the channel's list and a thread's, until the
  list is scrolled in any other way.
  The phone's list counts from the newest, so nothing above moves it, but
  what's below does, and `_Keeper` holds only what's further than 48 px from
  the newest: with two unread messages, a GIF that took its size pushed the
  NEW line up under the bar, and a chat read only at its newest message
  counted as read with the first unread one out of sight. So the message gone
  to (the NEW line, a jump's) is held on the phone too (`_Aim` in
  `lib/jump.dart`), as far as the list goes, until something else scrolls it.
  A message coming in at the newest lets it go, as those are followed there;
  so does the keyboard, as what's being answered is what to see then.
* **Each channel's place, for the session.** Leaving a channel scrolled
  up keeps where it was, in memory only; leaving it at the bottom forgets
  it, so it opens at the newest. Coming back with something unread opens
  at the NEW line instead, as before.
  * Desktop (`app/spots.rs`): the place is the message at the top of the
    view and how many messages were shown, not a pixel offset, because the
    list changes while you're away. It's kept only if the list last drew
    that channel: a call view, or two moves in one frame, leave the scroll
    handle laid out for another one.
  * Phone (`lib/jump.dart`, `ScrollSpots`): the place is the row edge
    `_Keeper` already holds to, noted at each layout and kept when the
    list switches chats or goes away. A chat opens at a message jumped to,
    then its NEW line, then its kept place, then the newest; the place is
    used only on arriving from another chat, never for a jump inside it.
* **Double-tap to react without a wait (phone, `lib/quick_react.dart`).**
  Flutter's double-tap recogniser holds the gesture arena until a second
  tap could come, so every tap inside a message (links, spoilers, the
  quote, images, polls) would wait 300 ms. Instead a plain tap on the
  message counts only when nothing inside took it, and two of those
  within 400 ms react. The cost: a double tap on a link or spoiler opens
  it rather than reacting.
* **One mention rule, for the badges and the inbox.** `Engine::mention_in`
  decides both what bumps a chat's mention count as a message comes in and
  what the inbox lists. It counts an @ of us, a role we have, @everyone or
  @here (`group_mentions`, so only from someone allowed to send them), and
  a reply to one of our messages. Replies don't count in 1:1 chats, where
  every message is for us, or when they quote a thread's root, which is how
  a thread reply looks to Signal. Unread in the inbox means after the
  chat's `read_up_to`, the same line the badge counts from, so the two
  agree. A reply counts for badges but doesn't get through a muted chat's
  notifications; only a real mention does.
* **The inbox reads, it doesn't load.** It looks at each chat's newest 300
  messages: from the store, plus what's pending and in memory, without
  bringing them into memory or changing which chats get trimmed. Mark all
  read is each listed chat's ordinary mark read, so Home chats send read
  receipts, as opening them does.
* **History is the desktop's alone.** Back and forward keep the places you
  went (server, chat, thread), as a browser does: 50 back, forward cleared
  by a new visit. A move that takes several steps (the switcher opening a
  server, then a channel, then a thread) is one visit (`nav.going`). Closing
  a thread replaces the current place rather than adding one. Places you
  can no longer open are skipped and dropped. The phone already has
  Android's back, which closes screens and trays and then opens the channel
  list. Only a chat reached by a jump (the inbox, the quick switcher, a
  notification) gets one extra step: back to the chat you were in.
  A whole history there would fight the trays for what back means.
  iOS has no back of its own there: pushed screens close with its swipe
  from the left edge (Flutter's Cupertino routes), but in the chat that
  swipe is a drag that opens the channel list. So in a chat reached by a
  jump, a drag starting within 20 points of the left edge is back instead
  (`Trays.canEdgeBack`): the chat follows the finger with nothing under it
  and, let go a third of the way across or flicked, returns to the chat you
  were in. Without a jump, or once used, the same swipe opens the list.
  Android keeps those edges for its own back gesture.

### Mark Unread (`mark_unread.rs`, `engine/mark_unread.rs`, `client/mark_unread.rs`, guild-ffi `mark_unread.rs`, `app/mark_unread.rs`, `lib/mark_unread.dart`)

* **From a message, Discord's.** Its menu (the computer's right-click,
  the phone's long press) and the computer's Alt+click (⌥-click) put the
  chat's read position just before the message: it and everything after
  count as unread again, mentions too (the badge, the inbox), and the NEW
  line and its bar ("3 new messages since …") start there at once. Only on
  someone else's message: ours never count as unread, so marking from one
  would mark nothing that Mark Unread on the next one doesn't. Not in a
  thread's view: the read position is the channel's, and a thread's
  messages don't show there. On a later message than the NEW line it moves
  the line down, as Discord's does.
* **From a chat's menu, Signal's.** Discord has no Mark Unread on a
  channel, so Signal's is the one to follow: a mark on the chat, its read
  position left where it was. It shows as Signal's own mark does here
  (`marked_unread`: a bold name, unread-only folders and their tab counts,
  Mark As Read offered) and adds to no count, as there's nothing new to
  count. Moving the read position back instead would bring back some run
  of old messages and mentions nobody picked. The menu offers Mark Unread
  where it doesn't offer Mark As Read (`can_mark_unread`), as Signal's does.
* **It stays unread while you look at it.** Both apps read the open chat
  each time they show its messages; that now goes through core's
  `read_open`, which leaves a chat marked unread during this visit
  (`MarkedUnread::held`), whatever comes in meanwhile. A visit starts when
  a chat is opened (`open_chat`, which also takes the NEW line, before the
  read): from another chat, from the list, the open chat tapped again, or
  at start. Each visit's line is the one `open_chat` gives then, so the
  open chat tapped again once it's read has none: both apps drop the old
  line (the phone kept it) and stay where they were. So, as in Discord, it's read when you leave and come back, or
  at once by Mark As Read (the menu, the bar, Esc, a notification's), by
  acting in it (engine/acted.rs), or by a read on another of our devices.
  `mark_read` reads whatever the mark; only the open chat's own reading
  holds back (When a chat is read, below). Neither app reads the open chat while it's out of sight
  (the phone's app in the background, the computer's window behind
  another): what comes then stays unread, sends no read receipts and
  notifies, and is read when it's in front again. The computer read it
  regardless, so a message there while you were away was never unread.
* **Nothing is sent.** Signal's read sync only moves forward and we never
  write its storage service (Signal's chat organisation), so a mark stays
  on this device: no read receipt, no sync message. Reading the chat again
  later reports only what Signal hadn't heard read before the mark
  (`Mark::told`), so nobody gets a receipt or a sync twice. Moving the line
  down past messages that came in meanwhile reads those here without
  telling anyone, which nothing else here does; it's rare, and telling
  would break the rule above.
* **The newer read wins.** A read on another device after the mark (a
  read sync past it, or a message of ours from there) reads the chat here
  too and the mark goes: that device saw the chat. A sync for messages
  before the mark changes nothing. Our other devices never hear of the
  mark, so they show the chat read: the cost of not writing to Signal.
* **It lasts.** The read position is saved in the store, as any is; the
  mark (`ChatsState::marked`) with the engine's state. Whether it holds is
  in memory: a restart is a new visit, so a chat the app reopens at start
  is read then.
* **Signal's own mark.** A chat the phone marked unread in Signal is
  hidden here once read here (`ChatsState::unmarked`), saved, until
  Signal drops the mark (see Signal's chat organisation: Marked unread);
  we can't clear it in Signal, so it didn't show forever.

### When a chat is read (`engine/read_at_newest.rs`, `client/mark_unread.rs`, `app/reading.rs`, `lib/store.dart`, `lib/read_at_newest.dart`)

* **As it opens.** An open chat is read as soon as its messages show with
  the app in front, all of it, wherever it's scrolled: as it opens at its
  NEW line, and as messages come in below while you read further up. As
  Signal's and Discord's apps mostly do, and as ours always did. Behind
  another app or window, or under the friend map, nothing is read until
  it's in sight again. A thread's messages are read with its channel, and a
  forum by being opened.
* **Or only at the newest message.** A setting (Privacy & Safety, or the
  phone's settings), off unless turned on: the chat stays unread until its
  newest message has been in view. Until then the badges, the inbox, the
  senders' read receipts, our other devices and its notification are all
  left as they are; then all of it is read at once. It's for whoever opens a
  chat to look and wants to find it unread again.
  * *All or nothing.* Reading only as far as was scrolled would be finer,
    but nobody could tell what was read, and it would send a receipt for
    each message that went by. "Read once you've been at the bottom" can be
    known without looking.
  * *At the newest* is the 40 pixels Jump to Present goes by
    (`present::AT_NEWEST`), so a chat that fits its window is there as it
    opens. The apps only say where their list is (`read_open`'s
    `at_newest`), once it has settled: a chat on its way to its NEW line
    isn't at its newest for a frame first.
  * *The bar* ("4 new messages since …") goes when you scroll down to the
    newest: there's nothing left for its Mark As Read to do.
  * *Unscrolled.* Mark As Read (the menu, the bar, Esc, a notification's)
    and acting in the chat (engine/acted.rs) read it at once: those are
    asked for.
  * *No alert* for what comes into the chat while it's open in front and
    waits: you're looking at it. A notification already up stays up.
  * *This device's*, as "Hide and mute plain Signal chats" is: how you read
    on a phone and at a computer can differ.
* **Back to an open chat.** With the app in front again, what came meanwhile
  gets the NEW line before it's read (`back_to_chat`; it was read without
  one, so there was no telling where it began). A chat left at its newest
  goes to that line, and one left scrolled up stays where it was. It isn't a
  new visit: a chat marked unread keeps its mark and its line.
* **Straight there.** Going to a chat in another server opens that one
  alone. Both apps used to open the server's first channel on the way,
  which read it.

### A server's and a channel's menus (`app/rail_menu.rs`, `app/chan_manage.rs`, `lib/server_sheet.dart`, `lib/admin.dart`)

* **A server's, from the rail.** The computer's right-click on a server's
  icon is the phone's long-press sheet: Mark As Read (resting when there's
  nothing to read), Mute Server with its lengths and levels (or Unmute
  Server, at once), Server Settings, Copy Invite Link, and Leave Server
  after core's question, in the sheet's order, then Developer Mode's ids.
  Each goes by the flags the sheet reads from that server's tree, for any
  server, open or not: `can_mark_read`, the invite link where `can.invite`,
  not `is_owner`. It had only the ids. The words and lines are Discord's;
  Discord's other items there (Invite People, Hide Muted Channels, Create
  Channel) aren't in the sheet, so neither app has them here: the server
  menu has what it has.
* **Server Settings differs on purpose.** The sheet asks `caps.overview`,
  since the phone's Server settings is the overview page and each other
  page is an item of its own in the server menu. The computer's is one
  dialog of every page, so its item shows when any page is ours
  (`settings::available_in`, from the same `caps`), as the server menu's
  does. Both open the server first.
* **A channel's.** For who manages channels, after the notification
  items: Edit Channel, Permissions (with Manage Roles too: overrides are
  manage_roles in core) and Delete Channel (core's question first), as
  the phone's channel sheet has them, by the tree's `can`. They open the
  forms the channel's gear opens. Follow is core's `can_follow` on both
  (Scale and storage, Opt-in channels).

### The sidebar's width (`guild_core::pane_width`, `app/pane_handle.rs`, `app/narrow.rs`)

The channels' edge towards the chat can be dragged on a computer, and so can
the member list's, a thread's and that of what a search found. A double click
puts it back.

* **Core has how far each goes** and who gets what's there when it isn't
  enough, the app the handle. Pixels are the window's own, so zoom makes
  them bigger with the rest:

  | | least | usual | most |
  |---|---|---|---|
  | the sidebar, the member list | 200 | 240 | 400 |
  | what a search found | 360 | 420 | 800 |
  | a thread | 360 | 440 | 800 |

  At the least, everything to press in it is still whole, in the made-up
  longer words too: a call's buttons go below the name there, and a row's
  words are cut or wrap. The server's menu is wider and goes over the chat.
* **The chat keeps its 440** ([zoom.md](zoom.md), A narrow window). A window
  that hasn't room for all that was picked holds the right side in first,
  then the sidebar, each down to its least; only then does one of them go.
  What was picked stays picked: with room again it's as wide as it was. A
  drag picks only what's seen, so pulling at an edge that can't go further
  changes nothing.
* **Kept on this computer** (`panes.json`), one width for every server and
  Home, read before the first window opens. It's written as the handle is
  let go, not on the way.
* **The handle is all inside its pane**, 6 pixels of the 8 that every row
  there leaves free. So the chat beside it has its own edge to itself, its
  scroll bar too when the handle is a thread's. The wheel on it turns the
  list, and it ends under the title bar, which moves the window.
* **A frame for each whole pixel**, none for what the pointer does between
  two or past the limit. The chat's rows are measured again at each new
  width as when the window is resized: those in view and a screenful either
  way ([chat-list.md](chat-list.md)). In a server of 200 channels a frame at
  a new width took 20.6 ms and one at the old 16.9 (the middle of 200 and
  100, the demo's build on a busy Mac, 2027-01-01; `SIGNAL_GUILDS_LIST_LOAD`
  times both). While it's held, nothing else lights up under the pointer.
* **Without a mouse** it's the sidebar's last stop for Tab: ← and → move it
  by 10, Enter puts it back. A screen reader has it as a splitter with its
  name ("Sidebar width"), what it's at and its limits.
* **Which edge** is one function (`at_left`), for when the app is laid out
  from right to left; nothing on the desktop is yet
  ([languages.md](languages.md)).
* The phones have drawers, as wide as the screen lets them be.
