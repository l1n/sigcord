## Developer Mode (`engine/copy_ids.rs`, `client/copy_ids.rs`, guild-ffi `copy_ids.rs`, `app/copy_ids.rs`, `lib/copy_ids.dart`)

Discord's Developer Mode puts "Copy … ID" in every right-click menu. People
who run bots, bridges or scripts against a server need those ids, and
reading them out of a debug log isn't a way to get them. So the same
switch, in the same place: User Settings' Advanced section on the
computer, Settings on the phone. Off by default, and kept on this device
only, in core's saved state (`developer_mode`), as plain chats' hiding is.

* **One list, in core.** `copy_items(target)` takes what the menu is
  about (a server, category, channel or chat, thread or forum post,
  message, person, role, custom emoji or sticker pack) and gives the
  items in order, each a label and the text to copy. Both apps draw that
  list as it comes: right-click menus on the computer, long-press sheets on
  the phone. So the two offer the same items in the same words, and a
  new kind of id is added once.
* **What each id is.** Named for what it really is, one item per id, so a
  click copies one thing. A channel has our id and its Signal group's (in
  base64, as everywhere in sigcord); a server, ours and its control
  group's. Signal names a message by its author and the time it was sent,
  so a message offers both (and the server's GUID for it when it came
  with one), not a made-up message id. A 1:1 chat is the person it's with.
  A bridged or webhook post's author is the account that posted it, and
  its label says so.
* **Copy Text is there too.** A message's text was the phone's only copy
  item, with its own rule in Dart for what has text; the computer had
  none. It moved into the same list, with Developer Mode or without, so
  both apps offer it for the same messages.
* **Where a thing had no menu.** A message, thread or forum post had no
  right-click menu on the computer, and a category (for most people), a
  thread, a post or a role had no long-press sheet on the phone. Each
  gets one, of only these items, and opens only when there's something in
  it, so with Developer Mode off nothing changes there except a message's
  Copy Text.
* **Nothing leaves the device.** An id goes to the clipboard and nowhere
  else; nothing is fetched to offer one.
* **Not here yet.** A bridge's Discord ids (a post's, its channel's, its
  author's) stay in guild-admind's store: members' apps never see them,
  so there's no "Copy Discord ID". Bringing them would take a field on
  bridged posts. And there's no link to a message (sigcord has no message
  link scheme), so no Copy Message Link.
