## Server folders (`server_folders.rs`, `engine/server_folders.rs`, `client/server_folders.rs`)

As in Discord, the server list can be put in any order and servers grouped
into folders with a name and a colour. It's one person's arrangement: no
other member sees it, and it's no part of any server's manifest.

* **Where it's kept.** In the engine's saved state, with notification
  settings and the like, and so in backups. Unlike those it's the same on
  all of someone's own devices, since it takes effort to make and a list in
  another order on the phone is a nuisance. It goes round as an app payload
  to ourselves (`sgfld1`, padded as the friend map's), which no Signal app
  shows; nothing is written to Signal's storage service. signal-cli can't
  carry payloads, so there it stays on the device. Whether a folder is open
  is each device's own, as in Discord.
* **Two devices at once** (`Layout::merge`). The arrangement is a set of
  small facts: where a server is, a folder's name, its colour, its place.
  Each has the time it was said and the device that said it, and the last
  word on each wins, so any order of hearing them ends the same
  (`props.rs`, our_devices_settle_on_the_same_folders). A change is stamped
  later than everything it knew of, so a slow clock can't lose to what it
  was changing. A rename here and a new colour there both stay; a server put
  in a folder while another device removes that folder keeps the folder,
  with that server in it.
* **Places are strings** (`between`), each between its neighbours', so
  moving one server says nothing about the others. Two devices can land on
  the same place: then the ids decide, and the next drop there gives that
  list new places.
* **Every message is the whole arrangement.** It's small (300 servers in
  30 folders fit several times over), one lost is made up for by the next,
  and restoring an old backup can't undo anything newer, as each fact brings
  its own time. A device that hears less than it knows answers; ours is then
  the more, so that ends. A device that has just been linked, linked again
  or restored asks, by saying what it has; one with something arranged also
  asks after a week without a word, in case Signal dropped a message.
* **When it goes.** A drag changes nothing until it's dropped, and what's
  changed goes once a tick of the save loop (1.5 s) has passed with nothing
  more, so quick changes are one message. It's marked untold until sent, and
  goes after a restart if it couldn't before.
* **Older versions** (up to release 93) drop a payload they don't know
  unseen, as they do Signal's own padding: `app_payload.rs`,
  a_newer_versions_payload_passes_unseen.
* **Nothing arranged: by name**, as it always was. After that, a server
  joined later comes first, as in Discord. A server left or deleted loses
  its place (`Layout::forget`: every device that hears writes the very same
  fact, so they needn't tell each other), and a folder with no servers
  isn't shown. It's still known, since another device may just have put one
  in it.
* **Dragging and not.** `side` says what a drop would do from how far down
  the row it is: the middle of a server or folder is on it, its edges beside
  it, and inside an open folder only beside. An open folder's own tile has
  its servers right under it, so low on it is in, and "after the folder" has
  a place of its own under them all: without one, nothing could be dragged
  below an open folder that's last. All of it is in the menus too
  (`menu`), for whoever uses a keyboard, a screen reader or a switch. Both
  give an `Op`, and `Layout::apply` does it, so the apps decide nothing.
* **What a closed folder says**: its servers' mentions added up, and the
  unread mark if any has something unread in a channel that isn't muted.
  Without a name it's called by its servers' names.
