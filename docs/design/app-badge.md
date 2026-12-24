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
