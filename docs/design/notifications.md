## Notifications, one rule (`notify_fold.rs`, `engine.rs::maybe_notify`, `app/notify.rs`, `lib/notify.dart`)

The desktop and the phone used to fold notifications each their own way:
the desktop dropped a channel's messages for 5 s after it alerted, the
phone counted every one; a burst became "6 new messages / In #a, #b and
#c" on one and "sigcord / 6 new messages in 3 chats" on the other; Do Not
Disturb and AutoMod's hidden text were the desktop's alone. Now core does
all of it and the apps only post what it says (Shared logic).

- **Core picks.** `maybe_notify` applies the settings, mutes and Do Not
  Disturb (our state, while we share it, as Discord's: unread counts and
  mention badges still change; event reminders hold too). A message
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
  channel open.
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

## Our own status (`presence.rs::my_view`, `Client::my_presence_view`)

- The line under our name and our avatar's dot are core's, on both apps:
  "Not connected" (red), else our custom status, else our state when we
  share it ("Invisible" for our offline), else "Connected to Signal"
  (green). The dot shows only when we share; there's nothing else to show.
  The phone used to say "admin backend · tap to set a status".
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
