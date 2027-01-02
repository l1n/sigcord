# Words that mustn't change with the language

Kept beside [languages.md](languages.md), which says how words are
translated. Lines are as of 2026-12-31; the names beside them last longer.
Short names: base, signal, screens, engine, friends, files are
`crates/guild-core-NAME/src`, core is `crates/guild-core/src`, admind
`crates/guild-admind/src`, presage and ffi `mobile/rust/guild-*/src`, desk
`apps/desktop/src`, dart `mobile/app/lib`.

## Words that leave the device

**Fixed**: an older app, another device or a program goes by these very
words. They stay English for good, or until what reads them goes by
something else. **Sender**: people read them, and nothing else does, so they
could be in the language of whoever's device writes them. All of them stay
as they are today until somebody decides otherwise: none goes through `tr!`.

### Fixed

| Where | Words | What goes by them |
|---|---|---|
| base/control.rs:24 | `🛡sg1 ` and what follows | every sigcord |
| screens/planner.rs:20, 24, 68 | `[signal-guilds control]`, "Anyone with its link is let in.", "Settings sync for the “…” server. …" | core/client.rs:5186 to 5193 finds the marker, whether one may walk in, and the name between `“` and `” server` |
| screens/planner.rs:16 | "sync (mute me)", at the end of a control group's title | core/client.rs:5196 takes it off |
| screens/planner.rs:59 | "Channel of “…”, a sigcord server.", in each channel's description | every admin's app compares the description with its own and puts it right: two admins with two languages would do that to each other for ever. Only a language kept in the server's settings could change it |
| core/updates.rs | "sigcord update mac 1.2 (2045)" and `sig=`, in the update group | every build there is, the oldest too; scripts/bot.sh, publish-update*.sh |
| base/lib.rs:91 (`EPHEMERAL_HEAD`) | "🔒 Only you can see this · " | engine.rs:4083, 5011, late_history.rs:130 |
| base/invite_code.rs:43 | "🎟️ Asking to join with your invite …" | invite_code.rs:48 |
| base/app_invite.rs:14, 20 | "🤖 Add to …: …", "🤖 … · …" | app_invite.rs:26, core/client.rs:5256 |
| base/activity.rs:17 to 79 | "🎮 Started … (an activity by …): ", "Activity: " | `parse_start`, `parse_listing_line` |
| core/client.rs:5207 to 5223 | "🤖 …", "Commands: ", "Works anywhere: install it for yourself" | core/client.rs:5237 to 5256; admind/bot.rs compares it whole |
| core/client.rs:4355 to 4367 | "🧭 …", "Tags: ", "Join: ", "Join by name: " | core/client.rs:5301 to 5310 |
| core/client.rs:4287 | "join", sent to a vanity name's host | engine.rs:1966 |
| core/client.rs:5203 (`APPS_ROLE`) | the role "Apps" | found by its name (4641): in another language there'd be two |
| base/manifest.rs:1144 | "@everyone", "@here" | who is told |
| base/slash_builtin.rs, desk/app/apps.rs:119, dart/store.dart:1105 | "/command" and its options | bots, and ours |
| base/webhook.rs:104, base/bridge.rs:25, engine.rs:5196 to 5339 | "🪝 …", "📢 … · …": shapes, with no words in them | the engine |
| friends/friend_map: `Loc.pl`, from desk/friend_map/mod.rs:904, dart/friend_map.dart:997 | the places "Home" and "Work" | **a friend's app** turns them into "At home" (`life.rs`, `status.rs`). Drawn translated (`places::said`), sent as they are |
| friends/friend_map: `TripWire.n` (`places::SOMEWHERE`, `places::PICKED`; the phones send the second themselves, dart/friend_map.dart:1015) | where a trip goes: "somewhere", for a spot kept from who's told; "a spot on the map" | a friend's app draws both in its own language (`places::said`), and an older one as they came |
| friends/friend_map: a protected area's name (`places::A_SPOT`) | "A spot", for one nobody named | our other devices, which draw it in their language |
| presage/contacts.rs:64 to 101, ContactPicker.kt:46, ContactPicker.swift:62 | "Home", "Mobile", "Work" on a contact card | made Signal's own kinds of number; another word goes out as a label somebody typed |
| desk/app/debug_log.rs:80, ffi/debug_log.rs:100, crates/guild-log/src/lib.rs:305 | the debug log's message and header | admind/devbot/logs.rs:24, scripts/bot.sh:390 |
| user agents, key labels, magic bytes, `Hello`'s "signal-guilds/…", "sigcord:secret" | | servers, files, older apps |
| ids in the server document (permissions, "profanity", "dnd", "spam", …) | | keys: what's drawn for each is translated |

### Sender

| Where | Words | Who reads them |
|---|---|---|
| core/client.rs:1322, base/automod.rs:33 to 50 | "🛡️ AutoMod flagged a message from … in #… (…)" | the moderators' channel |
| engine.rs:5499, 5502 | "Join … on Signal (someone lets you in): …", "… isn't taking new members just now." | who asked by a vanity name, often on Signal's app. Ours shows the second's first line as the reason |
| screens/new_group.rs:148 to 156 | "…, meet …!", "You two should meet!", the group name "Introduction" | the two people; the sender sees and edits it first |
| screens/server_words/invites.rs (`share_text`), from dart/invites.dart | "Join … on Signal: …" | whoever it's shared with |
| core/client.rs:3412 to 3480 | a new server's "Text Channels" and "general" | its members |
| screens/notify_profiles/page.rs:51 | suggested profiles: "Work", "Sleep", … | our own devices |
| core/client.rs:5086, admind/bridge/emoji.rs:182, ffi/lib.rs:1954, desk/settings.rs:713 | sticker packs: "… emoji", "… stickers", "Stickers" | anyone with the pack |
| base/webhook.rs:104 | "Webhook", for one with no name | the channel |
| screens/views/sticker_pack.rs:16, sent by core/client/stickers.rs:295 | "Sticker pack", for one with no title that's added to a server | the server's members, in its picker. The view of it here is translated |
| admind/bot.rs:265 to 300, base/options.rs (`parse`) | "⚠️ … is needed. Try: /… …", "Busy just now: try again in a moment." | who used the command; the language of the bot's host, not of a reader. What's wrong with its options is said as it's typed, too: translated there, and in `lang::english` where the engine reads a command for our bot |
| dart/stickers.dart:35 | "Stickers", put in the box for the name of a pack without one that's being added to a server | the server's members; whoever adds it sees it and can write over it |
| admind/bridge/mod.rs:134 to 142, 631 to 937, 1028 to 1043 | "📎 … (… KB): …", "🧵 …", "This channel is no longer bridged to Discord.", "[sticker …]", the answers to a code | Signal's side of a bridge, and Discord's |
| admind/devbot/signup/ | the sign-up's notes and pages | testers |
| desk/places.rs:79, dart/entry/link_flow.dart:156 | "sigcord on …" | Signal's list of linked devices |
| files: "voice-message.m4a", "photo.jpg", "pasted-….png", "sigcord-….sgbackup", "…-template.json" | | files go between people and systems: plain letters, left as they are |

Nothing of ours goes out as words for forum posts, polls, pins, view-once,
stickers, stories, scheduled messages, the soundboard, reactions, a quote of
a photo, a member's label or a call link without a name.

**"User ab12cd"** (`engine.rs:1542`) is drawn like any name for somebody
Signal hasn't named yet, and then goes into sticker packs' authors and the
audit log. It stays English until the two are apart. So does "You", which the
same function gives for ourselves.

### What keeps them so

`guild_core::lang::english(|| …)` is for a text that leaves the device and is
made with functions that also make what's shown (a time, a size, a list of
names). One does: what's wrong with a command's options. What uses `fmt` and
`when` is all drawn.
`crates/guild-core/tests/it/words_that_leave.rs` holds it: both apps in the
made-up language, one of each kind of thing sent over the mock network, and
no made-up letter in what was carried, in the groups, or in what's kept. A
`tr!` in the wrong place fails it, with where it turned up.

## Words kept on the device, and shown later

Finished words in a file stay in the language they were written in. That's
right for what happened then, and wrong for what's still to be shown.

| Where | What | When it's translated |
|---|---|---|
| base/audit.rs (`describe`), kept by the engine | the audit log's details ("name: A → B, permissions +kick_members", "until …", "(cleared)") | **done**: they're kept in English as ever, for they're older than this app too, and screens/admin_view/audit_detail.rs reads them back and says them at the page. A new detail wants an arm there, or it shows as it's kept |
| screens/notify_fold.rs (`FoldState`) | each chat's name, and its messages' "📷 Photo", "Flagged by AutoMod" | leave: it lives for minutes |
| signal/outbox.rs (`Saved::error`), presage/group_send.rs:218 to 412 | why a message wasn't sent | keep which reason it was |
| screens/scheduled.rs:278 to 298 (`missed`; `title` and `server_name` are only names) | why a scheduled one wasn't | the same |
| screens/history_progress.rs:19 to 125 | why older messages stopped coming | the same |
| friends/friend_map/widget.rs, WidgetCopy.swift, MapWidgets.kt | the widgets' copy: lines, distances, ages, buttons | write the copy again when the language changes |
| Later.swift | reminders iOS holds | again at the next start |
| Android's notification channels | their names | made again after a change, which Android takes as a new name (done for messages and reactions) |

Messages, calls, polls, removals, reports and the share inbox are kept as
data: their words are made as they're drawn.

## Other programs' English

Left alone, always: presage/tap.rs:339 to 410, spam_token.rs:47,
lib.rs:1110, profile_misses.rs:51, admin.rs:210, guild-signalcli/src/lib.rs:176,
signal/linking.rs:98 (SQLite's "disk is full") and
desk/friend_map/location_linux.rs:234 (GeoClue's) tell errors apart by a
library's, the system's or signal-cli's words. An error is translated after
that, never before.

## Code that reads back words we made

What's sent and read back is above. Words on the screen that some code went
by were listed here, some forty places in twenty files. They were mended on
2026-12-31: two would have crashed in another language (the map's "Last seen
…", and "This Mac sends nothing"), the rest would have been wrong without a
sound. In English nothing looks any different.

| What code went by | What it goes by now |
|---|---|
| one of our words, compared with another ("Offline", "just now", "Wants to compare with you", "you") | a flag, an age or an `Option` beside the words |
| a list's open tab, an element's id or a test's handle, by its label | a `key` or its place in the list |
| one word for both the key and the heading (emoji's "People" to "Flags") | small keys, and `emoji::category_name` |
| a phrase cut up, or begun small or large to fit another ("Last seen at home", "13°C, cloudy", "Usual: roughly") | each whole, through `tr!`; English's own "Ada's" and "James'" are two phrases |
| an error made a sentence, in eight places | `lang::sentence` (and `begun`, `ended`, `after_colon`): a capital and a full stop as the language has them |
| a space in why a call ended, to tell words of ours from the engine's reason ("RemoteBusy") | a space, or a letter no reason has |
| a name taken out of a finished line (a scheduled message's server, a call without its 📞) | a field of its own; the line kept by an older version is read as it was |

Left as they are:

| Where | What it goes by | Why |
|---|---|---|
| base/lang/lists.rs (`said`) | " · ", said as a pause | `facts` puts it there in every language that keeps it; where one has something else, that's read as it is |
| screens/admin_view.rs (`default_category`) | a category its owner called "Voice" | it's the owner's word, often from a template. One that holds only voice and stage channels does as well, whatever it's called |
| desk/app/events.rs | the "9:00 PM" it filled into the event form | people write over it, so it stays English |
| search's `from:`, `has:` (engine/search.rs:88), "yes" and "on" (base/options.rs:211), slash commands' names | what people type | still English; take the translated ones too, one day |
| presage/lib.rs:124, read by guild-map/src/source.rs:58 | "HTTP 404", of ours | never shown, and no words in it |

About 65 headings on the desktop, 13 on the phones and 2 in core are put in
capitals, by hand or with `to_uppercase()`: `lang::capitals` knows which
languages that's wrong for.

### Words kept while the app runs

A language chosen while it's open doesn't reach these:

- dart: some 25 `??=` in pure.dart (`Pure.forget()` empties them all now);
  the same in store.dart:264, expressions.dart:485, entry/look.dart:22,
  entry/moving.dart:40; `late final` words in backup_import.dart:25,
  map_card.dart:227, map_stickers.dart:137, forms.dart:46, onboarding.dart:72
  and 605, webhooks.dart:193, whose screens are opened anew;
- desk: the Mac's menu bar (main.rs, zoom.rs), its notifications' buttons
  (app/notify/mac.rs:177), and what an empty text box says where that's set
  once (app/gifs.rs:47, app/emoji_search.rs:59, app/stickers.rs:161,
  friend_map/mod.rs:392, and some 35 in dialogs, which are opened anew);
- the phones' own: channels (Background.kt, CallForegroundService.kt,
  Location.kt, PressHold.kt, Updater.kt), iOS's notification buttons.

### Tests and scripts

All of them run in English, and stay so: a test is in English unless it says
`lang::with`. Nothing has to change for a language, only where the English
does. What goes by words, counted with grep on 2026-12-31 (names and
messages of the demo among them): `find.text` and its like 1,930 in
mobile/app/test and 170 in integration_test; about 30 of the desktop's
`*ui_tests`, mostly screen_reader.rs (it goes about by what's said aloud);
261 golden vectors; some 1,000 lines of unit tests; update-itest.sh 84 lines,
device-itest.sh 31, notify-itest.sh 21 (and "memes, 4 unread messages" taken
apart at 204), emu.sh and readme-gifs.py one each ("Just look around"); iOS's
NotifyUITests 49 and DeviceUITests 85. These also press the system's own
buttons ("Allow", "Install", "While using the app"), so the emulator and the
simulator have to be in English for them.
