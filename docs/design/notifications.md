## Notifications, one rule (`notify_fold.rs`, `engine.rs::maybe_notify`, `app/notify.rs`, `lib/notify.dart`)

The desktop and the phone used to fold notifications each their own way:
the desktop dropped a channel's messages for 5 s after it alerted, the
phone counted every one; a burst became "6 new messages / In #a, #b and
#c" on one and "sigcord / 6 new messages in 3 chats" on the other; Do Not
Disturb and AutoMod's hidden text were the desktop's alone. Now core does
all of it and the apps only post what it says (Shared logic).

- **Core picks.** `maybe_notify` applies the settings, mutes and Do Not
  Disturb (our state, while we share it, as Discord's: unread counts and
  mention badges still change; event reminders hold too), then the
  notification profile that's on, if one is
  ([its own note](notification-profiles.md)). A message
  AutoMod or the spam check flagged notifies as "Flagged by AutoMod",
  never its text. Each `Notification` carries the chat's read marker then
  (`read_up_to`).
- **Core folds.** `notify_fold::fold` is pure: the apps gather a burst for
  `GATHER_MS` (400 ms), fold it with the state the last fold gave them,
  and post `shown`. One notification per chat, replaced by its newest
  message: "Ada: hi (+2 more)", the count since the chat was last read
  (so neither app keeps "seen" counts), without the sender's name in a
  1:1. The chat in front of the user is skipped. More than four chats at
  once become one summary. An event reminder stands alone, even with its
  channel open. Both apps post under core's `tag` (an event's is
  `event:{id}`: the desktop's was its server's, so two reminders from one
  server replaced each other), and take a chat's down when it's read
  (below).
- **A reply that didn't go** has a notification of its own, under core's
  tag for it (`notify_fold::reply_failed`: `reply-failed:{group}`, the
  phone's id), beside the chat's, and on the phones in a stack of its own
  (`Shown::stack`): in the chat's, the next message covered it. The
  desktop posted it under the chat's tag, so it took the place of the
  chat's messages, and the chat's next message took its place. A tap
  opens the chat, where the reply waits with Retry; Mark as Read reads it.
  A press gives the desktop only the tag back, so it finds the chat from
  it (`tag_chat`).
- **Held, not dropped.** A chat alerts at most once every 5 s; what comes
  sooner is held and shown when that's up (`wake_at`: the apps fold again
  then, with nothing new). The desktop used to drop it, so a quick reply
  after a message never showed. Showing it by replacing the chat's
  notification needs no quiet-update API on any OS.
- **Bounded.** The state keeps 64 chats and a chat's 8 newest messages
  (its conversation: Android's MessagingStyle, iOS's sender photo); it is
  JSON, so the phone keeps it as core gave it.
- Each `Shown` says whether Reply works (not for a message request or where
  we can't post) and who each message is from, a bridged author apart from
  their host's account (`sender`, `seed` for their colour).

### Read somewhere else (`engine/read_notes.rs`, `Folded::gone`, `Shown::quiet`)

A chat's notification went only when the chat was on screen here, or by a
press on it. Read on the phone, or here from a menu, it stayed up with
nothing in it unread. Signal's apps take it down, each its own way (their
source, December 2026):

- Signal Desktop has one notification at a time. A read sync closes it if
  it's of a message read (`ReadSyncs.onSync`, `removeBy({messageId})`), then
  reading the chat that far closes it if it's of that chat at all, a newer
  message still unread included (`markConversationRead`).
- Signal-Android makes them all again from what's unread
  (`handleSynchronizeReadMessage`, `updateNotification`): a chat with
  nothing left is cancelled (`cancelOrphanedNotifications`), and one read in
  part is posted again with what's left and its number, silently
  (`NotificationFactory.notify24`, `setOnlyAlertOnce`).
- Signal-iOS has one for each message, and takes away those read
  (`OWSReceiptManager.markMessageAsReadOnLinkedDevice`,
  `cancelNotifications(messageIds:)`); the newer stay.
- All three keep a read sync that comes before its message, and read the
  message with it once it's here. Muting a chat takes nothing down by
  itself in any of them.

Ours is one for each chat with a count, as Android's, so that's the rule,
on every app:

- **Core tells it with the messages.** Whatever reads a chat (a read sync,
  our message from another device, Mark As Read on a chat, a server or the
  inbox, acting in it, opening it) puts a `Notification` with `read` (how
  many are left) among the messages', from under the engine's lock, so the
  apps hear both in order and gather and fold them alike.
- **The fold decides.** `gone` is what to take down, by tag. What was read
  while gathered or held is dropped, never posted late. Read in part, a
  chat's comes again with what's left, `quiet`: the apps put it in the
  place of the one that's up, with no sound or banner, and nowhere if the
  user had swept that away. With something held, it waits for that.
- **A summary** says what came at once, not what's unread: reading some
  of its chats leaves it as it is, and it goes with the last of them. A
  failed reply's, a ring's and an event's reminder have tags of their own,
  and reading the chat leaves them.
- **From before a restart** only the tag is known. With nothing left
  unread in its chat, it goes; until then it stays, as what it says may
  be what's unread. As an app starts it asks for every chat with nothing
  unread (`notes_at_start`; `read_chats` if it falls behind and drops some), for reads
  that were through before it listened. So the phones' ids come from the
  tag by a hash of our own: Dart doesn't promise its `hashCode` to be the
  same in the next run.
- **A read that comes first** is held (the last 500) and reads its message
  as it comes: not unread, not notified. One of an edited message names it
  by the edit's time (an iPhone names only the newest message it read, that
  way), so unread messages' edits are kept by theirs. Both are saved with
  the state: a phone's app seldom runs from an edit in the morning to the
  read at noon, or till a sender who was away sends again what couldn't be
  decrypted. (Signal Desktop and Signal-iOS save them; Android doesn't.)
- **In order.** A chat's notification takes a while to make (its sender's
  picture), and one read meanwhile isn't posted: `notify/making.rs` on the
  desktops, `_making` in `notify.dart`. A quiet one that overtakes one still
  being made alerts, as nobody has heard it yet. On the Mac and iOS the next
  waits until the system has the last, so it can be taken down.
- **By system.** Android updates in place (`setOnlyAlertOnce`), macOS and
  iOS put a quiet one into the list alone (`passive`), Windows too
  (`SuppressPopup`). On Linux replacing one is silent by the spec and on
  KDE's desktop, but GNOME's pops it up again, so there one read in part
  stays as it was. KDE's says one's closed when its time is up, yet keeps it
  in its list: we remember its number, to take it from there too.
- On Android a notification that was replied in stays, showing the reply,
  as Signal's does (its "sticky" chats), until the chat's next message or
  it's opened.
- iOS suspends us in the background, and nothing wakes us for a read
  (we've no push): there it goes when the app next runs.

### Another device in use (`engine/elsewhere.rs`, `Notification::wait`, `notify_fold::ELSEWHERE_MS`)

While you're writing at the computer, the phone needn't buzz for a chat
you're about to read there. When another of the account's devices was in use
in the last minute, a new message's notification waits five seconds; read
there meanwhile, it's never posted. Signal's phones do this (their source,
December 2026):

- Signal-Android: 60 s and 5 s (`DefaultMessageNotifier`,
  `DESKTOP_ACTIVITY_PERIOD`, `DelayedNotification.DELAY`), from when it last
  saw a sent, read, viewed or view-once sync (`SyncMessageProcessor`,
  `lastSyncMessageSeenTimeMs`). No exemption for mentions. As it's written,
  the delayed task asks again whether a device is in use, so it waits
  another five seconds each time, up to a minute after the last sync.
- Signal-iOS: 60 s and 20 s (`NotificationPresenterImpl.notify`,
  `kNotificationDelayForRemoteRead`), from any sync message, only for
  messages and reactions and not with the app in front.
- Signal Desktop: nothing of the kind, but its 1 s gathering.

Ours, on every app:

- **Core says which wait.** What counts is Android's list, by when we hear
  of it, so a catch-up after a while offline waits for the reads among it.
  Not what our app does by itself (control messages, a followed post passed
  on): two computers left running would hold each other's up for good.
  Reading or writing here isn't another device.
- **The fold holds them**, beside its five seconds between a chat's alerts
  and by the same `wake_at`. A chat's wait runs from its first message
  still unread: more messages don't put it off (Android's does), nor does
  reading some. Then it alerts as any other.
- **Never held:** a call's line, a ring, an event's reminder, a failed
  reply's. Mentions are, as in Signal. The unread count and the badge
  change at once.
- **Not lost.** The apps hold it in memory, so the chat remembers what it
  owes (`Activity::owed`) until the app has had time to show it, and the next
  run gets it first (`notes_at_start`), if it's unread. That can buzz twice
  if the app ended just after showing it.
- **In the background** the phone keeps us running for it ("hold"): on
  Android a wake lock, or the phone could sleep with the timer; on iOS a
  background task for each. iOS gives about 30 s in all, and ends an app
  that begins one after, so with too little left for the wait what's held
  shows at once.
  (Signal-iOS gives iOS the time instead, as its extension ends right
  away; we've none.) The Mac doesn't put us in App Nap meanwhile.
- **The clock.** A time ahead of now is from before the clock was put back,
  and counts as over: early beats held for hours.
- A read being gathered as the wait ends goes first.

### Reactions to your messages (`engine/reaction_notes.rs`, `notify_fold/reactions.rs`)

A reaction to something you wrote showed only on the message. Signal's
phones notify for one, Discord does for 1:1 chats unless told otherwise. One
setting, beside the other reading ones, on this device only: Everywhere,
Direct messages and groups (the default: a server's reactions are many and
mean little), Never.

- **One for each message**, not each reaction: "Ada and Linus reacted 👍 ❤️
  to “see you at…”", under a tag of its own (`reactions:{group}:{sent_at}`)
  beside the chat's. It's made again from the reactions that remain, so it
  never says one that was taken back; with none left it goes. Many at once
  are one summary, as chats are.
- **It alerts once.** Another reaction says more without a sound
  (`Shown::silent`: posted even if the last was swept away, as it's news),
  and one taken back, less (`quiet`: only in the place of one still up). A
  chat's alert at most every five seconds holds for these too: too soon, it
  comes without a sound rather than late.
- **What stops a message's stops these**: the chat's mute, its setting at
  Nothing, Do Not Disturb, someone blocked or not yet accepted, the chat in
  front, and the wait for another device in use (above). What you wrote is
  quoted as a message's text is, so one AutoMod flagged isn't. "Only
  @mentions" doesn't stop them in a plain chat: it's about your own words.
- **Not old ones.** Nothing from history, a backup, or before the chat's
  read marker; nor one made over a day before it came (`STALE_MS`), which is
  how the phone comes back from a week in a drawer. They still show on the
  message.
- **Looking at the chat takes them down**, here or on another device.
  Signal's own read syncs name one of our messages when a reaction to it
  was read (it has an author like any other), and ours do the same.
  Signal-Android sends nothing when a chat with only a new reaction is
  opened, so after that ours stays until the chat's opened here.
- **No count.** A reaction isn't a message: unread counts and badges leave
  it out, and Android's channel for them ("Reactions to your messages") shows
  no dot. They have no buttons: there's nothing to mark read, and a reply
  from there would answer nobody. A tap opens the chat at the message, or
  its thread.
- Reactions to stories were told already, by the story (Stories), and stay
  so.
- What it says is saved with the state, so a restart in between neither
  loses one nor leaves one up for good (`notes_at_start`).

### What a tap opens (`engine/arrive.rs`, `lib/notify.dart`, `lib/arrive.dart`, `MainActivity.kt`, `app/reading.rs`)

* **Its chat, at what's new**, whatever state the app was in: closed, in the
  background, on another chat, or on that one (then it goes to the NEW line
  for what came). Only that chat is opened, so no other is read on the way,
  not even the one that was open as the app comes to the front.
* **Nothing is left over it.** On the phone what was open closes as Back
  would close it (a photo, a sheet, settings, a thread, the map), and a
  screen that asks first, over unsaved changes, still asks and may stay. The
  computer closes the viewer, stories, the inbox, the switcher, the call
  view and the map; its dialogs stay, as the chat shows around them and they
  may hold words. The chat used to open out of sight underneath.
* **The thread, if that's where the message is.** A notification shows its
  chat's newest message from someone else, and a reply in a thread doesn't
  show in the chat. Core says which thread when it's tapped
  (`notified_thread`), rather than when it's posted: macOS and Linux give
  back only a notification's tag.
* **The message, for reactions to one of yours**: the tag says which.
* **A chat that's gone** (left or deleted while its notification was up)
  leaves the app where it was, with core's words for it. The phone went to
  an empty Home.
* **An event's, a ring's, the map's** go where they did. At a cold start on
  the phone they wait for the home screen, which they were lost for.
* **A share from another app** comes the same way, over whatever was open;
  a newer one takes the place of one still asking where to go.
* **While App lock has sigcord locked** nothing opens until it's unlocked:
  then the newest of what was tapped does, once ([App lock](app-lock.md)).

## Mute and notification menus (`notify_menu.rs`, `app/notify_menu.rs`, `lib/notify_menu.dart`)

The desktop had "Notification Settings" and "Mute Server" opening one
page, every choice inline in a channel's menu and none in a category's;
the phone had one "Mute and notifications" row opening a sheet of both.
Now core's `notify_menu::entries` gives each place its rows, words and
order, and its pages, as Discord's menus have them: Mute Server (or
Channel, Category, Group, @name for a 1:1 chat) opens its lengths; while
muted it's Unmute … with "Muted until …" under it, and acts at once;
Notification Settings opens the levels, first the default it follows
("Use Category Default" for a channel in a category, "Use Server
Default" for one outside any and for a category; a server's and a
group's have none), with the note that a mention still notifies while
muted. A 1:1 chat has only its mute, as Discord's and Signal's (a level
set before still shows the row, so it can be put back). Discord's pages
are submenus; the desktop shows one in its menu's place with a row
back, the phone as a sheet. The lengths are Discord's six: it added For
3 Hours.

- **A category's setting** is everyone's (its menu was the managers'),
  kept under `category_target` ("category:{server}:{category}") with the
  others. A channel follows its own, then its category's, then its
  server's (`notify_chain`), and a deleted server's go with it.

## Our own status (`presence.rs::my_view`, `Client::my_presence_view`)

- The line under our name and our avatar's dot are core's, on both apps:
  "Not connected" (red), else our custom status, else our state when we
  share it ("Invisible" for our offline), else "Connected to Signal"
  (green), or on the demo's made-up network (`Backend::made_up`) "Demo:
  nothing sent" (grey). The dot shows only when we share; there's
  nothing else to show. The phone used to say "admin backend · tap to set
  a status".
- A custom status is shown and sent with sharing off too (the desktop
  always did; the phone greyed it out). It disappears at `until` without a
  restart: `my_view` drops one that ran out, and the phone asks again then.
- The picker's states, names and hints and the "Clear after" choices are
  core's, in Discord's order (Today, 4 hours, 1 hour, 30 minutes, Don't
  clear), Today first and the default. Today is local midnight where it's
  set (`clear_at`, with the offset the app passes). The phone's "This week"
  is gone: Discord has none.

## Quick switcher recents (`switcher::Recent`, `Client::note_visit`)

- Core keeps the chats and threads opened lately (30, newest first, in
  memory); the apps say when one opens (`note_visit`) and what's on screen
  when they ask (`open`), which is left out of the boost so the top of an
  empty switcher is where we were before. The phone used to send its own
  list, and forget threads opened other than through the switcher.
- Both show 30 results, with core's words when there are none
  (`switcher::empty_words`). Message search asks for 50 on both and says
  "50+ Results" when full (`search::count_label`); the phone asked for 100.
