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
  Name with an APP tag, in any channel. A header from anyone else is just
  text. Official Signal users see the header line.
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
  Codes live in memory for 30 minutes; the agreement is kept. Discord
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
  results, the mentions inbox and pins (with the author's name and the
  APP tag, never the host's), on notifications, and on the author's card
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
* **Copied history** (`Client::bridge_import`): Fletcher sends a channel's
  past oldest first, in batches. Each message is stored as the bridge
  account's own old post, at its original time, headed with its author,
  and is never sent through Signal: no flood, no notifications. Members get
  it the way new members get history, marked imported, in place. Official
  Signal apps never see it. Files in it are links, since signal-cli's
  attachment ids can't be shared.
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

The sidecar can't delete members' messages yet (signal-cli has no admin
delete), so a member's message deleted on Discord stays on sigcord.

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
