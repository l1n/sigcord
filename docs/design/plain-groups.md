## Plain Signal groups (`plain_group.rs`, `client/plain_group.rs`, guild-ffi `plain_group.rs`, `app/plain_group.rs`, `lib/plain_group.dart`)

A plain group is a Signal group outside any server, as Home lists it.
Signal's own apps manage it from the group's settings; we do the same, so
someone who moved here loses nothing: add people (from contacts, or by
search), remove them, make or remove admins, the group link (on or off,
"Approve new members", copy, share, reset), requests to join, name,
description and photo, who may edit details and add people, who may send,
and leave. `Client::plain_group(&GroupId)` is the settings screen, and its
methods are the buttons; both apps draw it.

* **Signal's rules, checked first.** `plain_group::refusal` says what
  Signal's group server would refuse, in plain words ("Only admins can add
  people to this group."): only what's left to do is checked, so a change
  that's already there isn't refused. The mock network refuses with the
  same rule, so tests can't pass on something Signal would turn down. The
  view carries what we may do (`powers`, each member's `can_remove` …), and
  the apps show only that.
* **What's ours alone.** Approving or denying requests, removing people,
  admins, the link and who may do what are an admin's. Adding people and
  editing details follow the group's access ("All members" or "Only
  admins"), Admins until we know better, so we never offer what Signal
  refuses.
* **Leaving last.** The only admin of a group with others in it is told to
  make someone else an admin first, as Signal's apps say.
* **The link.** Turning it on keeps "Approve new members" as it was (off,
  for a new link: Signal's default). Reset gives a new password, so links
  given out stop working. It's only offered to those who may add people.
* **Questions.** Remove someone, remove an admin, reset the link and leave
  ask first, in core's words (`asks.rs`), as the server menus do.
* **Conflicts.** Each change goes through `GroupChange::left_to_do` and the
  409 retry (DESIGN.md, Reconciliation): two admins at once both land.
* **Where.** The chat's menu in Home (right-click on the computer;
  long-press or the header's ⋮ on phones): Invite people, Copy group link
  (when it's on and ours to share) and Group settings. The computer's chat
  header has Invite people and Group settings buttons too. Settings is a
  dialog on the computer and a screen on phones, with the same rows and
  words; phones also Share the link, as Signal's phone apps do.
* **Not 1:1s.** A 1:1 chat has no group settings and no invite; server
  channels' groups are the server's, managed from its settings.
* **Backends.** presage sends Signal's own actions (access, link approval,
  photo upload, and reads the photo back). signal-cli does all but the
  photo.

## Starting one (`new_group.rs`, `client/new_group.rs`, guild-presage `new_group.rs`, `app/new_group.rs`, `lib/new_group.dart`)

New Group (beside New Message) makes an ordinary Signal group: pick people,
name it, a photo if you like. "Introduce to…" (a person's menu, and their
1:1 chat's) makes the same with three people and posts a suggested,
editable message. One screen and one path for both,
`Client::create_plain_group`; the words, whom it offers and the suggestions
are core's.

* **What Signal's apps make.** All members may add people, edit details and
  send; no link; we're the only admin. Read from Signal-Android's
  `createNewGroup`, Signal-Desktop's `createGroupV2` and Signal-iOS's
  `defaultForV2`.
* **One form, one group.** A form has a key, and the key a group's secret,
  picked before anything is sent. A second press waits for the first and
  gets its answer; a try whose answer was lost finds the group it made. It
  lasts while the app runs: a form opened again is a new group.
* **The message is never lost.** Once the group is there, the introduction
  goes through the usual send queue, so a failed one waits in the chat with
  Retry. Before that, the form stays as typed.
* **Who couldn't be added.** Signal needs someone's profile key to add
  them. Without it they're invited, as in Signal's apps, and see no
  messages until they accept: a notice says who. presage writes to members
  only, so we tell the invited ourselves. A network error while asking
  stops before anything is made, rather than inviting someone we could add.
* **Whom it takes.** People we know, or by username; never us, someone
  blocked, or one person twice. Suggested names are their Signal names, or
  what we call them, never a phone number.
* **A group we already have.** With exactly those people, New Group offers
  to open it, and an introduction goes there unless unticked.
* **They'll see each other.** Members of a group hold each other's profile
  keys, so both see the other's Signal name and photo. The confirm says so.
* **The default timer.** A new group starts with the account's
  disappearing-message timer ("Default timer for new chats"), as Signal's
  own do: `ChatOrganisation::default_timer`, read from the account record
  with the rest. Not read yet (just linked), it starts with none.

## A person's menu (`person_menu.rs`, `app/moderation.rs`, `lib/person_menu.dart`)

A right-click on someone's name or picture in a message opened the
message's menu: theirs came from the member list only, so nowhere outside a
server. Now a right-click (a long press on phones) on a message's name or
picture, on who a reply quotes, or on a mention (the computer) opens the
person's; the rest of the message keeps its own.

* **Core's rows.** `Client::member_actions` answers with the rows, their
  order and words, in a server and outside one. Kick, Ban, Time Out, the
  nickname, Transfer Ownership, Report and the bots' commands are a
  server's only. The apps draw them and say what each opens.
* **Not a person.** A webhook's or a bridge's post has a name, but its
  author is whoever hosts it, so the message's menu opens there.
* **Invite to Server.** The servers where we may invite and they're neither
  a member nor banned, on a page of the menu (a sheet on phones). A click
  does what the server's Invite dialog does with its box as it opens
  (they're added to the sync group too), at once: the dialog doesn't ask
  either. With no such server, no row.
* **Buzz and Share Location** (`friend_map/person.rs`), there and on the
  profile card. Buzz when the friend map is on and they're on it, by its
  limits and in its words. Share Location for anyone the map may share
  with: not ourselves, someone blocked, or a stranger, whose app would
  ignore ours. It only opens the map's settings for them, so nothing is
  shared until a mode is chosen there. A map that's off asks to be turned
  on first, and one another device sends for offers to take over first.
  The map's own card has Buzz already, and gets neither.
* **It answers.** `Client::invite_told`, behind both, waits a moment for
  the server's Signal groups and says what they made of it: invited, asked
  by Signal first (pending), not let in yet (no profile key known for them:
  tried again by itself), or waiting for an admin's sigcord when we may
  invite but not change the groups. After four seconds it's "Invited" and
  the rest goes on alone.

## Built-in slash commands (`slash_builtin.rs`, `client/slash_builtin.rs`)

Discord's own commands, where sigcord can really do them, offered in the
slash popup with bots' and apps' commands and labelled "Built-in", with
their options as a bot's are. `Client::run_command` runs one with the same
checks and questions as the menus; any other text that starts with "/"
is sent as typed, as before.

* **A bot's command wins.** If the server's bot or an installed app has a
  command of the same name, the built-in one isn't offered there and the
  use goes to the bot: the server chose that bot, and people on Signal's
  own apps typing it reach the bot anyway.
* **Where.** Servers have them all, as far as our permissions go. Plain
  groups: /invite, /kick (an admin's remove), /leave, /topic (the
  description) and the message ones. 1:1 chats: only the message ones,
  /giphy and /msg. A thread's composer has its channel's, but /thread and
  /giphy (composing.md, Threads and posts).
* **What they send.** /me and /spoiler style the whole message, /shrug and
  the table flips append Discord's faces as plain text (never read as
  formatting, so ¯\_(ツ)_/¯ keeps its backslash), all through the usual
  send queue.
* **Names with spaces.** A person's whole name, the longest that fits, or
  a mention, is read before the options, so "/kick Ada Lovelace spam"
  finds Ada Lovelace. Two people of the same name need a mention.
* **Left out.** /nick in a plain group (Signal's member labels aren't
  nicknames), /ban and /timeout there (Signal has neither), /thread outside
  servers' text channels, and Discord's commands for things we don't have
  (/tts, /gift, /poll's own command, voice ones).
