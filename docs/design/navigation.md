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
  * Desktop: the list shows the newest `msg_limit` messages, so a new one
    would push the oldest off the top. When the view is staying put, the
    limit grows to keep the oldest message (`message_depth`).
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
