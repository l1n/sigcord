## Storage, automatic downloads and photo quality (`data_settings.rs`, `auto_download.rs`, `photo_quality.rs`, `keep_messages.rs`, `storage_use.rs`, `store/usage.rs`, `store/files.rs`, `client/data_settings.rs`, `engine/data_settings.rs`, guild-ffi `data_settings.rs`, `app/data_storage.rs`, `app/downloads.rs`, `lib/data_storage.dart`, `lib/downloads.dart`, `Connection.kt`, `Connection.swift`)

Settings, Data and storage, as Signal's: what downloads by itself, how big
the photos we send are, how long messages stay, and Manage storage, what
takes the room. All of it is this device's alone, as in Signal. Core has the
page (`data_settings::Page`), its rows and its words; the apps draw them.

### Automatic downloads

* **What was here before.** Pictures and videos up to 25 MB were fetched as
  the chat drew them, whatever the connection, from anyone. Voice messages
  and files came when they were opened, or never, once Signal's servers had
  dropped them. Each app had its own idea of it, in some ten places.
* **One question** (`Client::comes_by_itself`): the file is here; or its
  kind is on for the connection, it's not over 25 MB, it wasn't deleted here
  by hand, and its chat isn't a message request. Every place that draws a
  file nobody asked for goes by it: a message, a chat's photos, a forum's
  covers, a story's thumbnail. What's opened (the viewer, a story, a press on
  the button) was asked for, and is fetched whatever the settings say.
* **Signal's four kinds by its three connections**, with its defaults: all
  on Wi-Fi, photos and audio on mobile data, nothing when roaming. A GIF is
  a photo. Voice messages under 100 KB always come, as there. The computer
  has one set, as Signal Desktop has, and is taken to be on Wi-Fi.
* **25 MB where Signal has 200.** We fetch what's shown, not what arrives,
  so a limit that high would be a scroll's cost. Over it there's the button.
* **The phone says what it's on** ("signal_guilds/connection"): Wi-Fi or a
  cable, mobile data, or roaming. iOS doesn't tell apps that it's roaming, so
  the iPhone has two rows and a line that says so. No file is asked about
  until the phone has said, as core would take it to be on Wi-Fi.
* **One that waits** shows "Download · 2.5 MB" in the box the picture or
  video will have, so the chat doesn't move when it comes. A voice message
  has it beside its name, and a file on its tile.
* **Files and voice messages are fetched when they're shown**, where they
  may be. They were only fetched when opened, and by then the servers might
  not have them.
* **The little pictures round a message aren't asked about**: stickers,
  profile photos, link previews, a contact card's photo.
* **A shared post's video goes by the same choices**, when our own app fetches
  it to send it along with the card: [Card videos](card-videos.md), "What it
  may cost".

### Photo quality

* **Photos were never made smaller before**: `clean_media` takes the notes
  out and leaves every pixel. They still go through it, after this.
* **Signal's two levels.** Standard is at most 2048 pixels and 1.5 MB, High
  4096 pixels and 3 MB, JPEG at 75. (Signal has a smaller Standard, 1600
  pixels and 1 MB, which its servers turn on by country. We'd have to ask
  them, and pick the bigger.) Too big still at its size, the next one down
  is tried, as Signal does.
* **One that fits goes bit for bit.** So does what moves (a GIF, an APNG),
  what we can't draw, and a photo that would come out bigger. A PNG with
  see-through parts stays a PNG.
* **The setting is the default; a choice above the composer** shows where a
  photo waits, and goes with those files: into a draft, a scheduled message,
  and back above the composer if the send is refused.
* **Where it isn't asked**: a story's photo goes at the setting's quality.
  A forward, a bot's file, the bridge's and a voice message go as they are.
* **Videos go as they are.** Signal's apps encode them again before they
  send. We have players and no video encoder, so High and Standard are the
  same for a video, and the note under the setting says so.

### Manage storage

* **What takes the room**, in Signal's fixed order: photos, videos, audio,
  files, then stickers and GIFs, maps, messages and the rest. The page adds
  up what the store holds by each message's file, not by the messages'
  promises, plus the folders beside it. The room the database file has free
  is its own line, since it only goes back when the app next starts.
* **The store grows** with what's downloaded, now that a message's files
  stay (What goes by itself, below). This page is what's for that.
* **What isn't offered**: files on their way out or waiting for their time
  (they're the only copy; sending-files.md, Scheduled messages).
* **Deleting asks first**, and the question says it's this device only, that
  the message stays, and whether each can be had again: Signal's servers keep
  a file for about 45 days, and what came from a Signal backup is nowhere
  else. (After that someone else may still have it: files-again.md. It isn't
  promised here, as nobody may.) Copies made for a player or another app go with it.
* **Deleted, it stays gone** (`LET_GO`): the chat shows it with its size and
  the button, on Wi-Fi too. Otherwise the next scroll would fetch it all
  again.
* **Signal has no "keep media for…"**, only the limits on messages below.

### What goes by itself

* **A message's files aren't a cache.** They were: over 512 MB the oldest
  went without a word, though Signal's servers had dropped them long before.
  Now nothing of a message goes unless the person says so, or a limit they
  set does.
* **Any other download is.** Stickers, their packs, GIPHY's, a story's photo:
  they can be fetched again, so the least recently used go beyond 512 MB.
* **The store knows which is which** (`file_of`): a row for each message a
  file is of, kept in the write that stores the message. A store from before
  gets them in the background, with the index of chats' media, some thousand
  messages a write. Until that's done no file goes for want of room, as
  nobody could say whose it is.
* **A file goes with the last message that has it**: deleted for everyone,
  disappeared, past a limit, or edited to link elsewhere. A story's goes with
  the story.
* **What's fetched for somewhere else isn't kept here too**: an update, which
  the updater writes to its own folder, and what the bridge hands to Discord.
  A message in the update group has the file, so each release would have
  stayed for good, 83 MB of it on Android. Those already here go.

### Chat limits

* **Keep messages** (Forever, 1 year, 6 months, 30 days) and **Chat length
  limit** (None, 5000, 1000, 500, 100), Signal's choices and words, for every
  chat. Signal's Custom length isn't here.
* **They delete messages, with their files**, from this device: at the
  start, once an hour, and when they change. A stricter choice asks first;
  a looser one doesn't.
* **What's cut stays cut.** Members' history, fetched as we scroll up, would
  bring it back, so each is remembered as gone, as a disappeared message is.
* **Finding them reads every message's key**, so the store is looked through
  with the engine free, and nothing goes if the limits changed meanwhile.
* **What a server is made of doesn't go**: its control group's messages
  aren't a chat.
