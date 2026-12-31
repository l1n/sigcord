## The app badge (`engine/app_badge.rs`, guild-ffi `app_badge.rs`, `lib/app_badge.dart`)

The Mac's Dock showed a number; the phones' icons showed none. The
desktop counted it itself (`dock_count`), so a phone would have had to
copy the rule. Core counts it now, and both read it.

* **What it counts** (`app_badge::count`): what the server rail badges.
  Every unread message under Signal (Home), leaving out muted chats and,
  with "Hide and mute plain Signal chats", all of them; and mentions in
  servers, muted or not, as Discord counts them. One number for the
  Dock, Android's launcher and the iPhone's home screen.
* **Each chat's share** (`Engine::chat_badge`): a Home chat's unread
  (none if muted or hidden), a server channel's mentions. The shares add
  up to the count, which a test holds to.
* **iOS** sets the icon's number (`setBadgeCount`, from iOS 16;
  `applicationIconBadgeNumber` before), whenever the rail's counts are
  new. Notifications don't carry it: SpringBoard puts a notification's
  number on the icon when its banner is done, seconds later or when the
  app goes to the background, over any newer count, and the app sets only
  changes, so a chat read meanwhile left the icon high (seen on the
  simulator, 2026-12-21). Asking for notifications already asked for
  badges.
* **Android** has no call for the icon's number. Launchers draw a dot for
  a channel's notifications (the Messages channel shows badges), and
  those that show a number add up the notifications' own numbers. As
  Signal's app does (its conversation notifications carry
  `setNumber`), each chat's notification carries its share, so the number
  is core's count for the chats notified. Signal's app also uses
  ShortcutBadger for some makers' launchers; we don't. A chat read
  elsewhere loses its notification, and its number with it; read in part,
  its notification comes again with the new one (notifications.md, Read
  somewhere else).
* **The demo badges too** on the phone; the desktop badges only a real
  account's window, not the demo's or the screenshots'.

### Who's waiting (`engine/waiting.rs`, `views/waiting.rs`, `app/title_bar.rs`, `lib/home_button.dart`)

Home's button was an "S" on the computer and a speech bubble on the phone.
It's sigcord's icon now, and while its count shows, the faces of who is
waiting: on the phone's round button up to three, on the computer, where
it's in the title bar and has the width, a row of up to five.

* **From the count's own chats.** `servers_view` hands `Engine::waiting` the
  chats it has just counted, so the two can't disagree. A 1:1 chat gives its
  person, a group whoever wrote its newest unread message, as its
  notification does (core reads no group photos). When the count is of
  mentions in muted chats (it's whichever is more), it's who mentioned us.
* **One face for each person**, at their newest message, the newest first
  and in front. The order is by message, so it stays as it is until
  something new comes or is read.
* **Initials for a message request**, never the photo, as in its
  notification. Nobody blocked: what they wrote before still counts, so with
  only that left the count is beside the icon.
* **Core places the phone's** (`Spot`, in the button's 48 points), so it's
  one picture on Android and iPhone. The front one is at the top right:
  the count has the bottom right corner and grows to the left, so "99+"
  would be over half of one at the bottom left. There's no "+2", as the
  count says there's more; a screen reader hears up to five names "and
  others".
* **Not while Home is open**, as the count: the chat list beside it says who
  wrote, and the faces would jump about as each chat is read.
* **Not slower.** The list is made with every message. Chats are looked at
  newest first until nobody later can be left, so on a big account that's a
  few reads, not one for each chat with something unread (`./dev load`
  times it).
