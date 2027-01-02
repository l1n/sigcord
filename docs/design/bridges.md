## Bridges to Discord (`bridge.rs`, `engine/bridge.rs`, `client/bridge.rs`, guild-admind `--bridge`)

Fletcher (a Discord bot) can mirror a guild to a sigcord server and carry
messages both ways. Our half is `guild-admind --bridge`, which Fletcher runs
as a child and talks to in JSON lines on stdin and stdout
(`crates/guild-admind/src/bridge/`, ops listed in `mod.rs`). It's a mode of
guild-admind, not a binary of its own: the bridge needs what guild-admind
already is (a headless client on signal-cli with a data folder, online all
the time, owning servers and reconciling their groups), and one signal-cli
account can only be driven by one process. It runs on an account of its
own, never a person's.

* **The bridge account** owns the server it makes for a guild (or is let
  into one, below), and lists
  itself in the manifest's `bridges` (`id`, `name`, `host`, `created_by`;
  at most 10, added by someone with manage_webhooks, with themselves as
  `created_by` and a member as `host`). Its posts headed `🪝 Name` show as
  Name with Discord's mark (below), in any channel. A header from anyone
  else is just text. Official Signal users see the header line.
* **Layout:** Discord categories and text, announcement and forum channels
  become ours (`bridge_layout`, one manifest edit). The server's own first
  category and channel are taken over by the first ones mirrored, so it
  has no `#general` the guild hasn't. A channel @everyone can't read on
  Discord is visible to the server's admins only. Discord threads become
  threads on their starter message, or on a `🧵 name` line if it isn't
  bridged, dated as on Discord so what was said in them since counts.
* **Into a server that's there** (guild-admind `bridge/attach.rs`): by
  default the bridge makes a server for a guild and owns it. With `attach`
  it bridges into one whose admins added its account instead, with Manage
  webhooks (for its `bridges` entry) and, to make the channels that server
  hasn't got, Manage channels. One account bridges every guild Fletcher is
  in, so a guild's admins alone mustn't be able to send it into someone
  else's server: the sidecar answers with a code, and goes ahead only once
  someone with Manage server there sends the bridge account that code 1:1.
  Codes live in memory for 30 minutes; the agreement is kept. Only the
  bridge has signal-cli's 1:1 messages (`SignalCliOptions::direct`), and
  they stop at it (tap.rs): what people write to the account is looked
  through for a code and kept nowhere. Discord
  channels go to the server's own of the same name (any case) or the one
  named for them, and a missing one is made, in the category of the same
  name. The server stays its admins': the bridge never renames it, never
  edits, moves, re-permissions or deletes its channels or categories
  (`LayoutCategory::keep`), leaves its invite link and emoji as they set
  them (emoji only with Manage emoji), and doesn't take its members'
  messages down for Discord. A private Discord channel never goes into one
  everyone there reads, and history is copied only into channels the
  bridge made, unless someone asks for one. Unbridging the whole guild
  detaches it and deletes nothing; the sidecar names the channels it made
  (`ChannelState::attached` tells them apart) for the admins to keep or
  delete, and attaching again needs them again. A server takes one guild,
  and a channel one Discord channel.
* **The invite link** never goes in a Discord channel: Fletcher DMs it to
  the admin who bridged, and to an admin who asks. Posted where everyone
  reads it, it would let anyone in (or ask in); who gets it is for the
  guild's admins to choose. An attached server's link is its admins': the
  sidecar hands it over only while they have invites on.
* **Live posts** go out as ordinary messages from the bridge account, with
  replies as quotes, and edits, deletes and reactions following them. One
  reaction per emoji, however many Discord users made it. A tap on the
  backend (`tap.rs`) hands the bridge every event. It passes on members'
  messages, edits, deletes and reactions in bridged channels and ignores
  its own account's, and Fletcher ignores its own webhook's posts, so
  nothing comes back. Disappearing and view-once messages stay on Signal.
  Members' reactions go to Discord as our apps show them: their Signal
  reaction and our overlay (read from the control group) merged per
  message as `reactions.rs` merges them (`bridge/reactions.rs`), so
  several each, and custom ones, arrive as they are rather than as the
  one fallback Signal carries. An official Signal user's new reaction
  still replaces their old one.
* **Pictures:** a `Persona` control event carries an author's picture (an
  image, at most 1 MB) from a bridge or webhook host. Apps keep them per
  server (at most 2,000, oldest dropped) in the engine snapshot and give
  them as `MessageView::webhook_avatar`, and on the post's notification
  (`Notification::webhook_avatar`, under the author's name, without the
  header). It's an attachment pointer, so the apps fetch it through
  `Client::attachment` and it's cached with other media; nothing ever
  goes to Discord's CDN. Our apps draw it beside the post, in search
  results, the mentions inbox and pins (with the author's name and its
  mark, never the host's), on notifications, and on the author's card
  (desktop and mobile: a tap on the picture or name), which says what
  they were bridged from (`MessageView::bridged_from`) and by whose
  account, and opens the host's own profile. The initial stands in when
  there's none or it won't load. The demo has one: Dee, bridged into
  #general by Ada's account, who we answer and who answers us.
* **Quotes:** a reply to a bridged post quotes the bridge account's
  message, header line and all; that's what official Signal shows, and
  we send it unchanged. Our apps read such a quote as Discord does,
  "@Dee …" (`QuoteView` takes the name from the header and drops it),
  and "Replying to Dee". Only a bridge or the channel's webhook host gets
  a name from a quoted header, as with posts.
The sidecar can't delete members' messages yet (signal-cli has no admin
delete), so a member's message deleted on Discord stays on sigcord.

### Copied history

(`Client::bridge_import`; guild-admind `bridge/files.rs`; guild-signalcli
`uploads/`.) Fletcher sends a channel's past oldest first, in batches. Each
message is stored as the bridge account's own old post, at its original
time, headed with its author, and is never sent through Signal: no flood, no
notifications. Members get it the way new members get history, marked
imported, in place. Official Signal apps never see it.

* **No gaps:** an oldest-first copy would hand a member who asks midway the
  newest 200 copied so far. What's copied after that would fall between
  those and the live messages, where no request for older pages reaches.
  So while a channel's copy runs, copied messages from before its live
  start are held back from history answers (`set_history_hold`). When the
  copy is done, the bridge sends `HistoryReady {groups}` to the control
  group. Members' apps take it from the owner or a Signal admin of those
  channels, forget when they last asked, and ask again.
* **No duplicates:** the sidecar keeps where each Discord message went
  (`bridge.redb`: Discord id to group and time, and back). A message is
  placed once, whatever is resent (a retried batch, a copy resumed after a
  restart). Copied times stay below the channel's live start and move up a
  millisecond when two would collide. The engine also skips old messages
  it already has. A batch is saved to disk before it's recorded as placed,
  so a crash in between means a resend that's skipped.

* **Its photos and files are Signal attachments**, as a live post's are.
  signal-cli uploads only what it sends, so the sidecar uploads these
  itself: encrypted as Signal's apps do it (padding, AES-256-CBC,
  HMAC-SHA256), with the login in signal-cli's own account file, and named
  by the same pointer guild-presage makes, byte for byte, as its tests
  check. The server has one file at a time and keeps none: Fletcher fetches
  it from Discord into the outbox and gives it over (`file`), it's cleaned
  as a live post's is (`Client::bridge_file`: place, camera and dates out),
  uploaded, and deleted, and only then comes the next. The batch's messages
  follow (`history`) and take their files by Discord's ids. A file that
  Discord or Signal won't give or take after some tries, or that's too big,
  is a link to its message, and the copy goes on. An older Fletcher or
  sidecar makes links of them all: `ready` says whether files are taken.
* **How fast.** Signal counts an account's uploads, live posts' among them:
  some in hand, and one back every so often. Its source says 50 and one
  every 1.2 s, and 1 GB and 1 MB back a second (Signal-Server at 6bfe101c,
  `service/src/main/java/org/whispersystems/textsecuregcm/limits/RateLimiters.java`,
  lines 22 and 23, asked by `controllers/AttachmentControllerV4.java`, lines
  84 to 132), but its servers can be told otherwise: on 2027-01-01 it was
  some 60 in hand and one every 7.5 s. So ours go one at a time, behind
  everything else (No room on Signal's servers, below), at most 700 KB a
  second, and one each 10 s to begin with. Each makes that a little
  shorter, and when Signal says to wait, it's measured: from one refusal to
  the next it gave back as many as went. After a refusal they rest until ten
  are in hand again, as many as a Discord message has. In other trouble a
  file is tried for some 20 minutes, and a broken upload goes on from where
  it broke. So 15,000 messages take 10 minutes and their files come on top:
  1,000 in some 2 hours, if few are over 5 MB.
* **How big.** Signal takes 100 MiB, encrypted and padded (its
  `global.attachments.maxBytes`; the apps' own default, as
  Signal-Android's `RemoteConfig.kt` at c05596c6, lines 1053 to 1057), which is a
  file of some 97 MB. Live posts' `file_limit` is the same now, and a
  message with such a file has a quarter of an hour to go.
* **How long they're there.** Signal deletes a file after some 45 days. For
  each the sidecar keeps, beside the Discord message, its pointer and its
  seal (`bridge.redb`, `files`): 20 bytes, the IV and the length, with which
  the same file makes the same encrypted bytes. So one that's gone can be
  fetched from Discord again and shown to be the same
  (`Bridge::file_again`). Nothing asks for that yet. It rests on
  `Client::bridge_file` making the same bytes every time, so a change to how
  files are cleaned costs the files uploaded before it.
* **Bridged first, copied later** (`--no-history`, then
  `!sigcord-history --all`): someone may have written in an old thread
  meanwhile, which then hangs off a `🧵 name` line, newer than what was said
  in it. That line is placed under its first message's id but doesn't count
  as that message (`Bridge::has_old`), so the copy still brings it; and a
  thread shows what's in it from when it began, not from its root
  (`Thread::since`). Apps from before that don't show the older part.
* **Few control messages.** Every member's app gets each of those, and
  official Signal apps too. Old threads are added to the server 50 at a time
  (`State::unnamed` keeps those to come over a restart), and the last once
  the channel is done. Authors' pictures are one message each, so Fletcher
  sends them 5 s apart beside the copy, and only of those who are still in
  the guild: 200 authors make at most 200, over 17 minutes. 1,000 messages
  by 20 people with 60 old threads make 24: 3 for the threads, 20 pictures,
  and the word that it's done (`bridge/tests/quiet.rs`). None goes in the
  channel.
* **Who hands it on.** A member's app asks in the control group, and the
  server's owner answers at once: the bridge, in a server it made. Pointers
  go on as they are, opened or not. What someone got as history isn't taken
  from them as history by the next, so the bridge alone hands on the copy,
  and while it's down newcomers wait for it. In a server it was let into, the
  owner answers first, with what was said there since; the copy comes as
  they scroll up to it.
* **Not done yet: live posts' files for those who join later.** The bridge
  answers them, and its own copy of a live post has no file (signal-cli
  names none it sent), nor can anyone open the file ids it has for members'
  posts. They get the words. It's to upload each such file once more and
  keep that pointer and seal.

`guild-admind --account … --upload-check FILE` puts a file of yours on
Signal's servers with the account's login, fetches it back and says whether
it's the same; no message is sent.

### No room on Signal's servers

(guild-signalcli `uploads/room.rs`, guild-admind `bridge/refused.rs` and
`bridge/tell.rs`.) What signal-cli uploads comes out of the same allowance:
live posts' files, answers to apps that ask for history, authors' pictures,
and words over 2,000 bytes. When there's none left, its `send` fails with
"Retry after 4 seconds", and the message would be lost, words and all. On
2027-01-01 that was the answers to the first channel copied: the copy was
done, and nobody saw it.

* **It goes again.** signal-cli uploads everything before it sends anything
  (`AttachmentHelper.uploadAttachments`), so after that error nothing has
  arrived, and a second try can't make a second message. After any other, a
  timeout say, it may have, and it isn't sent again. signal-cli asks for all
  of a post's files at once and starts over when one is refused, so for
  several we wait until there's room for all.
* **In order.** Live posts, then history, then pictures, and old files when
  nothing else waits; but one that has waited a minute goes before all but
  live posts, for members may ask for history all day.
* **A live post, for 45 s.** Then it goes as words with a link to it on
  Discord; words too long for a message are cut, with the same link, and so
  is an edit. Fletcher's requests go one at a time, so that a delete can't
  overtake its post: one that waits holds up those behind it, of other
  channels too, and Fletcher gives each 120 s. So live posts wait for 75 s in
  all within any two minutes. Files going up don't count: Fletcher gives
  their time on top, and a big one ahead costs nobody their wait.
* **History, for just under ten minutes,** when the app may ask again. If it's
  lost after all, in whatever trouble, the apps are told once more that
  there's history (`HistoryReady`), which makes them ask: each channel every
  ten minutes at most, and not while Signal has no room for over a minute.
  `told` in the store says that a channel needs it no more; it's missing for
  those copied before this, and so they're told again, once.
* **A picture, for 100 s,** beside Fletcher's other requests. One that can't
  go is asked for again with its author's next post.
* **When it's stopped** nothing waits any longer: a live post goes as words,
  what Fletcher asked for is answered (for 10 s at most), and an answer
  that waited is given up, its file removed, and the apps told again after
  the start. A crash leaves the file, which goes at the next start.

### Discord's mark (`name_tag.rs`, `Bridge::channels`)

Who a bridge brings is a person, not an app, so Discord's logo stands
where a webhook's post has APP: after their name in the chat, search, the
inbox, pins and their card, and where they're replied to. A bridged
channel has it too, in grey, after its name in the list and over the
chat. Core says which mark a name gets and its words (`MessageView::tag`,
`QuoteView::tag`, `ChannelView::bridged`: "from Discord", "bridged with
Discord" for a screen reader and the tooltip); the apps draw it. It's
Discord's only for a bridge called "Discord", in any case: another
service gets a link and its own name. It's in Discord's blurple, or the
nearest to that it stands out in on the theme or the wallpaper, 3:1 as
any mark (`ink::mark_ink`).
Posts and threads of a bridged channel don't say it again. The logo is
Simple Icons' (CC0), one colour and unaltered: `assets/icons/discord.svg`,
and the same path in `name_tag.dart`.

Which channels are bridged only the bridge knows, so it says so, in
`channels` on its own entry of the manifest (`bridge/channels.rs`): after
a guild is mirrored, attached or unbridged, and once as it starts, for
those bridged before it said. That's one edit, or none when it's said
already, and it never fails what Fletcher asked for.

* **Empty isn't absent.** A bridge that carries nothing says `[]`. Left
  out, the field means a bridge from before it said, which is guessed at
  (below).
* **Older apps** drop the field, so it sits outside a change's id, and a
  snapshot's, as a moderator's reason does (Control group protocol): in it,
  they'd refuse the bridge's edit and everything after it. So they take the
  edit, show what they did before, and what they change themselves says
  nothing of `bridges` and leaves the list alone. Since they can't see it,
  nobody refuses a change over what it says, either; ids of channels that
  are gone just match nothing. A snapshot's list is only as good as whoever
  sent it, too: it decides a mark and nothing else. An older app that
  changes `bridges` (a second bridge that adds itself, of a version from
  before this) drops the list, and so does a whole snapshot that came from
  one, or that an app kept from before it was updated: that app guesses
  until the bridge next says something new.
* **The guess:** while a bridge doesn't say, a channel counts as bridged
  once we have a post it carried there. `BridgeState::carried` notes it as
  posts arrive, are imported or are loaded, and keeps it over a restart,
  so no chat is read for it: one that was bridged and quiet since before
  the app was updated has no mark until it's opened. It can't tell a
  channel that was unbridged, either. Once the bridge has a list, only
  that counts.

## Custom emoji on a bridge (`bridge_emoji.rs`, guild-admind `bridge/emoji.rs` and `bridge/reactions.rs`)

A bridged server's custom emoji are its guild's: Fletcher sends them
(`emoji_sync`, see [Fletcher's half](bridges-fletcher-emoji.md)) and the
bridge makes them the server's, under the hood the Signal sticker packs
every server's emoji are. Discord is where they're managed: a change made
to them on sigcord is undone at the next sync.

* **Names.** Ours are `[a-z0-9_]{2,32}`, Discord's `[A-Za-z0-9_]{2,32}`
  and not unique, so a name is lowercased, and the older of two that
  clash (by id), or one clashing with the server's own emoji, keeps it
  while the next is `pog_2`, `pog_3`… A name once given stays while
  Discord's does, so what was said with it keeps its emoji
  (`assign_names`). Each gets a fallback for official Signal: Fletcher's,
  or one its name names (`pepe_heart` ❤️), else 🙂.
* **Pictures.** Signal's stickers are PNG, APNG or WebP, still or
  animated, at most 300 KB (and 512 px is all they're drawn at). One that
  already is goes as it is; others (a GIF, a big one) are scaled down
  until they fit (`fit_sticker`, on `sticker_art::decode` and
  `png::encode_apng_timed`): a GIF becomes an APNG with each frame's own
  timing, and an animation too big at 48 px keeps its first frame. A
  picture is read only for an id not placed yet: Discord never changes an
  emoji's picture (a new one is a new id). Lottie stickers can't be shown.
* **Packs.** Signal takes 200 stickers a pack and a pack can't change, so
  a guild's emoji fill as many packs as they need (each `CustomEmoji`
  already names its own pack; the manifest needed nothing new), and its
  stickers have packs of their own. A pack nothing left keeps being used;
  one that lost an emoji is made again without it, with what's new; new
  ones fill the smallest pack when that saves one, so adding a few at a
  time leaves no trail of small packs (`plan_packs`, never more than one
  pack over the fewest). A rename is only the manifest. Each sync is one
  manifest edit: the bridge's emoji and packs out, the new ones in, its
  packs first on the server's shelf. The same set again (a hash of ids,
  names, flags and the server's name, checked against the manifest)
  uploads and edits nothing.
* **Beside the other requests.** A first sync of a big guild uploads
  hundreds of stickers, so `run` takes it off the request queue: posts
  don't wait, one sync runs at a time, and what it made is kept under its
  own store key (`emoji`), not in the state other requests save.
* **Text.** Discord writes `<:name:id>` (`<a:name:id>` if it moves). In a
  post, edit or copied message the guild's become `:ours:`, which our
  apps draw and official Signal shows as the name between colons, as for
  any custom emoji. Another guild's, or one not synced yet, becomes
  `:name:`, which is what Discord shows when it can't draw one. Going
  out, `:ours:` becomes Discord's markup; the server's own emoji stay
  `:name:`. An emoji of the guild's sent as a sticker goes as its markup
  (Discord draws it big); a sticker of the guild's goes as `[sticker
  name]` with `sticker: {id, name}` for Fletcher.
* **Reactions.** A Discord reaction with one of the guild's emoji is the
  bridge account's custom reaction here (official Signal sees its
  fallback); one with another guild's is skipped, as one Signal can't
  carry always was. A member's reaction with one goes out as its markup,
  with `custom: {id, name, animated}` for Fletcher; with the server's own
  emoji, as its fallback, as before.
