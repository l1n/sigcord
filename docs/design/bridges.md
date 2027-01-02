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
  Discord is made for the server's admins only, and then opened to the
  roles that read it there (Discord's roles, below). Discord threads become
  threads on their starter message, or on a `🧵 name` line if it isn't
  bridged, dated as on Discord so what was said in them since counts.
* **Into a server that's there** (guild-admind `bridge/attach.rs`): by
  default the bridge makes a server for a guild and owns it. With `attach`
  it bridges into one whose admins added its account instead, with Manage
  webhooks (for its `bridges` entry), Manage channels, to make the channels
  that server hasn't got, and Manage roles, to bring Discord's roles and the
  channels they open. Administrator is a lot to give a bot, and it isn't
  needed: whoever gave it that can take it away once `administrator` in the
  answers says that no bridged channel would be lost to it. One account bridges every guild Fletcher is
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

### Embeds (`client/bridge_cards.rs`, guild-admind `bridge/cards.rs`)

What Discord shows under a live post goes along, as Discord has it: the
bridge asks no site for anything.

* **A link's embed is the post's card**, if the link is in the words: title,
  description and picture, in Signal's own fields, so Signal's apps show it
  too. A post takes one, the first. Any other embed (a bot's own, a second
  link's) is words in the post, quoted, as in copied history.
* **Its video** follows as in our own cards ([card-videos.md](card-videos.md)):
  a message of the bridge account's that replies to the post, which our apps
  show in the card, and Signal's as a reply with a video. Files over 16 MB,
  and embeds that are only a player's page (YouTube), stay a picture and a
  link.
* **Nobody waits for it.** The words go at once. An embed that Discord adds
  later comes as one edit, which our apps don't mark "edited", as no word
  changed (`Patch::Edit`); Signal's own do. With no room on Signal's
  servers, or while another file is asking for its place there (3 s at
  most), the card goes without its picture, and the video waits for its
  turn, after people's photos and before old files (`FilesTurn::Video`), ten
  minutes at most. Nor does a stop wait for it: the next sidecar is asked
  for it, and one that had gone already goes as the same message again, by
  its time.
* **What waits is kept.** Fletcher has the videos that are still to go in its
  state file (`videos`), and their files in the outbox, so neither a reload
  or restart of it nor a sidecar that's away for long loses one: each start
  of either takes them up again, for a day. One is lost if Discord doesn't
  give us its copy when we ask, which we do once, or if sending it fails for
  another reason than no room. The card stays, with its picture and link.
* **Taken away on Discord, taken away here:** the sidecar keeps which card a
  post has (`bridge.redb`, `cards`). When it's another or none, or the post is
  deleted, the video goes first, so it never stands alone. A video that was
  on its way meanwhile is taken back when it arrives.
* **No card on a post with files.** Signal's Android app would hide the
  files. Its embed goes as words.
* **Which link it's of** (Fletcher's `_link_of`): the one with the embed's own
  address, or the only one that shares a post's or video's number with it, as
  a mirror's does. In doubt there's no card but words, so no link gets
  another's title.
* **Plain words.** A card knows no formatting, so Discord's marks are taken
  out, and what's behind a spoiler shows as ▒▒▒. An embed whose link is
  behind one doesn't go.
* **Files come from Discord alone** (its two file hosts, https, no redirects,
  8 MB for a picture and 16 MB for a video, counted while reading), as they
  do in Discord's own app. The sidecar checks and cleans them again.
* **Fletcher's own previews** go without the line about Discord's buttons and
  with the link bare, as Signal's apps don't hide one behind a word:
  `https://fixupx.com/…`, and the card under it.
* **Copied posts** keep their embeds as words, in an edit too (`in_words`).
* **Older halves.** The sidecar says `cards` in its `ready`; without it
  Fletcher sends none, as before.
* **Members' cards** reach Discord as the link, and Discord shows its own
  embed. The video that follows from our apps isn't passed on: it's told by
  its name, which has a hash of the link in the words before it
  (`card_video::is_named_for`).
* **Not done yet:** who joins later has the cards without picture and video,
  for the reason live posts' files are missing (below).

### Discord's roles (`client/bridge_roles.rs`, guild-admind `bridge/roles.rs`)

The guild's roles are made in the server, and a channel only some can read
on Discord is open on sigcord to exactly the roles that read it there. One
rule is above the others: nobody reads more here than on Discord.

* **The whole picture each time.** Fletcher sends `roles`: every role that
  isn't @everyone's, a bot's or an integration's, and for each bridged
  channel whether everyone reads it or which roles do, each by itself
  (`permissions_for(role)`, to read and to read its past, as the past is
  copied). The sidecar changes what differs, in one manifest edit, as each
  channel's readers are a Signal group's members. So a change that got lost
  is made up for by the next picture: at every start, hourly, after a
  bridge command, and when Discord says something changed. What puts
  somebody out goes at once; what only lets people in gathers for 10 s.
* **The roles are the bridge's own.** They have Discord's name, colour,
  order, `hoist` and `mentionable`, and never a permission: being a
  moderator there is no power here. They sit below every role of the
  server's own, so nobody is out of its moderators' reach by one of them.
  A role of the server's own with the same name is somebody else's choice
  of people, so it's never taken for Discord's: ours has "(Discord)" after
  its name. People who link their accounts have theirs (below); the server's
  admins can give them to anybody else, and the bridge never touches whom
  they gave one.
* **What's chosen here stays.** The bridge keeps whom it last set as a
  channel's readers (`ChannelState::readers`, and `setting` while that's
  being done, so one cut off halfway isn't taken for somebody's choice).
  If it's anything else now, somebody in the server chose it, and it stays
  and is said. A role deleted here is made again only when an admin runs
  the command. One put above the bridge's role is out of its reach, and one
  given a permission isn't handed out by it any more, as a Discord role
  would then give power here; both are said. Gone from Discord, a role is
  deleted here too, unless somebody the bridge can't change has it (the
  owner, say): then it's emptied and opens nothing.
* **The account's own role.** To post in a channel that isn't for
  everyone it has to read it. In a server it doesn't own it makes itself a
  role, "Discord bridge", in the readers of each private channel it makes.
  Whoever else is given that role loses it with the next picture: it opens
  all of them.
* **Before anything private goes in** (`Bridge::gate`), its channel must
  have been compared since the sidecar started or the channel was bridged,
  and its Signal group must hold nobody who mustn't read it, as far as the
  bridge knows, nor owe a removal. Until then a post, an edit or a batch of
  history is answered `later`, and Fletcher tries again: the channel's
  messages wait in order, on disk too, other channels go on, and
  `!sigcord-status` says what's held, since when and why. Each of those
  requests says whether the channel is private on Discord as it goes
  (`private`), so one that has just turned private isn't posted into while
  it's still open here.
* **One line into each channel** (Fletcher's `_line`). A post or an edit is in
  its channel's line, on disk, from when Discord tells of it until the
  sidecar has answered. So nothing is lost while the sidecar, or Fletcher,
  is away: it goes in order once both are back, with the words it has by
  then, and what has been deleted meanwhile never goes. Deletions of what's
  here already have a line of their own, since nothing holds those. What a
  sidecar that went didn't answer is asked of the next one, and isn't posted
  twice: it saves where a Discord message went (`D2S`) as soon as Signal has
  taken it, before it answers. Only one killed in the instant between can't
  know: then the post comes twice, rather than perhaps not at all. Our own
  copy, which new members have their past from, is on disk before the answer
  too. (Until 2027-01-02 it was saved every 1.5 s, so what was posted just
  before a sidecar was killed was missing there, and what was deleted wasn't.)
  A stop
  waits for what was asked, and begins nothing that comes after it, which the
  next one is asked for. Reactions have a line of their own on disk, behind
  the posts they're to; only those made while Fletcher itself is away are
  lost.
* **What never gets an answer** is asked for once only, for the sidecar does
  one thing at a time and asked again it would wait behind itself. A try is
  150 s in which the sidecar is at it, not at what was asked before (signal-cli
  has 90 s for a post, after up to 75 s for room on Signal's servers, and more
  for big files). After five the sidecar is started anew and the post let go,
  which `!sigcord-status` links to. The count is on disk with the line. Time in
  which the sidecar is away, the channel held or Discord in trouble isn't
  counted.
* **A bridge that's broken keeps its line.** Once one is let go, no other is
  until something has got through to Signal: it isn't the post's fault then. So
  a signal-cli that hangs costs the one post it may have sent, one that's gone
  costs none, and neither does having no way to Signal: these are tried again,
  and the status says that they wait.
* **Never two signal-clis on one account.** Told to stop, the sidecar has 60 s
  (it needs 15 at most), then it's killed. What's left of its process group,
  signal-cli too, is given 5 s and killed before there's another sidecar.
* **Nothing left in /tmp.** signal-cli unpacks 200 MB at each start and leaves
  them there when it's stopped; on our server /tmp is in memory. So it has a
  folder in the sidecar's data, emptied before each start (`unpack.rs`).
* **A past that isn't everyone's.** A channel everyone reads on Discord, but
  without Read Message History, has no past copied: here it would be for
  all. What's posted from then on is there for whoever comes later, as in any
  channel here.
* **Somebody kept out by name** of a private channel that a role of theirs
  reads is, until their accounts are linked, let in here by that role: the
  bridge doesn't know who they are. Its admins shouldn't give it to them.
* **A channel of the server's own** is never changed. If everyone here
  reads one whose Discord channel turns private, nothing more goes into it
  (`held`), and that's said.
* **While Fletcher is away** the channels stay as they are. Closing them
  would put everyone out of a place where they're talking, and back in
  after. Somebody who loses a role on Discord meanwhile still has it here,
  but nothing new comes from Discord either, and the first picture comes
  before anything else does. What they could read before they've had.
* **A Discord post mentions as anyone may.** The bridge's account owns its
  server or has power in another, so a Discord member's "@everyone", or a
  role nobody may mention, would have notified people. What a bridge's
  account posts reaches only roles that anyone may mention
  (`group_mention_ranges`).
* **Names stay where they're known.** Fletcher says channels and roles as
  mentions, which Discord shows by name only to who can see them, or as a
  number, and the log has numbers only. On sigcord a private channel's name
  is in the manifest, as ever, which every member's app has.
* **Detached**, the roles and the channels they open stay, kept by nobody.
  They're remembered (`State::left`), so that a guild attached again takes
  them up as its own rather than leave them to whoever had them.
* **Older halves.** An older sidecar doesn't say `roles` in its `ready`:
  Fletcher leaves private channels to the admins, as before. An older
  Fletcher doesn't say `private`: it posts into channels for admins only as
  before, and is refused in one that's open to roles, as nobody would take
  them from who lost them.

### Linking two accounts (guild-admind `bridge/links.rs`)

Somebody on Discord can say which Signal account is theirs, and has their
Discord roles here from then on. Nothing else joins the two: Fletcher knows
nobody's Signal account.

* **A code, from Discord to Signal.** `!sigcord-link`, for anybody, has
  Fletcher DM them a code, and they send it to the bridge's account 1:1. So
  who asked is a Discord account, and who sent it a Signal account, and
  neither needs to be believed. The code is 8 of 29 letters and digits, for
  one person in one guild, once, for 30 minutes, kept in memory only. Another
  asked for voids it. It's never posted in a channel or logged.
* **One to one**, per guild, and for the server the guild is bridged into:
  into another one it comes without its links. A new link ends what either
  account had before.
* **Exactly Discord's, while linked.** Of the bridge's roles a linked person
  has those they have on Discord, and not one they were given here by hand.
  But a role here opens every channel it's in, and on Discord a person can be
  kept out of one, or let in, by themselves. So a role that opens something
  they can't read there isn't given, and what they read by none of theirs they
  read by "Discord access 1", a role for that channel alone that doesn't name
  it. It goes when nobody needs it. What each person reads is Fletcher's to
  say (`permissions_for(member)`), for the people `links` names, looked up
  afresh at each picture as its cache may be from before a restart.
* **Losing one is at once**: a role less on Discord, a link that's over,
  leaving the guild. Posts wait for it as for any other narrowing. A link
  that's over is noted before its roles are taken (`GuildLinks::over`), and
  private channels wait while there's one.
* **Whoever isn't linked is left alone**, and so is who ranks as high as the
  bridge's role here, or higher, as it can't change them: that's counted and
  said.

What somebody could try, and what stands against it:

* **Guessing a code.** One guess in 5·10¹¹ for each code out. An account has 20
  wrong ones in half an hour, each message counts as one guess at most, and
  then it isn't heard or answered, so it can't have the bridge write without
  end either.
* **Getting somebody's code**, by asking for it or by calling oneself what the
  bridge is called on Signal. That's the real one: whoever sends the code has
  that person's roles. So the DM says to give it to nobody and to open the
  chat from a message the bridge posted, the person is told at once whose
  account it was, by its name here, and `!sigcord-unlink` ends it. It's open
  from the theft to that answer, and what was read by then is read.
* **Getting somebody to send one's own code.** They then have the other's
  roles, which is nothing gained, but lose those of their own link. They're
  told whose Discord account it is, by the name nobody else can have rather
  than the one it shows, and "unlink" ends it.
* **Somebody else's Discord account**, taken over for a while, can link a
  Signal account that stays linked after. The DM about it goes to that Discord
  account too; the account that was linked before is told on Signal; and
  `!sigcord-link` says when there's a link already.
* **Two Signal accounts for one person** read no more than one.
* **Who's linked** isn't public. The bridge keeps the two ids. Fletcher says
  only how many, and tells each of the two the other's name. But who has which
  role here is in the manifest, as of anybody, and a linked person's roles are
  their Discord roles: somebody in both places may work out who they are.
* **While Fletcher is away** a role lost on Discord stays here, as said above,
  and a link ended on Signal is done all the same.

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
  channels, forget when they last asked, and ask again. A copy that's run
  once more says so only if it brought something: each app's answer is a
  file of its own, and all ask at once.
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
  sidecar makes links of them all: `ready` says whether files are taken,
  and until it has, Fletcher gives over nothing with a file.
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
  (`Bridge::file_again`), when a member asks for it (files-again.md). It
  rests on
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

**Not done: a copy up to now.** A copy ends where the channel went live.
What's posted while the sidecar is away waits in Fletcher's line, but what's
posted while Fletcher itself is away stays on Discord. A copy run by hand
could bring it, as the sidecar skips what it has, and it would make no unread
marks. What it takes:

* **The label.** Apps take all they get this way for history from before one
  joined. Among live messages, phones would dim each and say so under it, and
  the desktop above the last. First only what's before one's own first
  message may count as that.
* **The times.** `history` puts all before the channel's live start (`slot`).
  These need their own, and not the millisecond after a post with a card,
  which is its video's. A live post has the time it was sent, so one that's
  added may stand a little too early.
* **The line.** A post that's in it must be left out: once it's placed, the
  live one is skipped, and official Signal apps never get it.
* **The 200.** An app that has the chat asks for the newest page only
  (`history::MAX_ITEMS`), so what's missing further up doesn't reach it. Who
  joins later has all.

`guild-admind --account … --upload-check FILE` puts a file of yours on
Signal's servers with the account's login, fetches it back by the handle
alone, which it makes and reads with the apps' own function
(`Attachment::handle`, `pointer`), and says whether it's the same; no
message is sent. That guild-presage opens it is guild-presage's own test
(`opens_what_the_bridge_uploads`).

### Live posts' files

(guild-admind `bridge/later.rs`.) Those who were there have them. Who joins
later asks the bridge, and signal-cli never says where a file is on Signal's
servers: of one it sent it says nothing, and of one it received only what
it calls it itself. So the bridge uploads each once more, and puts that
pointer on the message it keeps (`Client::set_bridged_files`). Nothing is
sent to anyone.

* **Discord's:** once a post is out, its files are set aside (`later` in the
  data folder), since Fletcher removes its own, cleaned the same way again,
  and uploaded as an old one is.
* **Members':** the bytes signal-cli has, as they came. Once one is up its
  copy is deleted from the server (next section).
* **In its own time.** They wait in `bridge.redb` (`files_later`) and go one
  at a time behind whatever else is going up, old files too. One that
  Signal's servers have trouble with goes to the end and is tried for 14
  days; a restart loses none. So a live file counts twice with Signal.
* **Not everything.** A message that's deleted first, disappears or is
  view-once is no history, and its files don't go up. Live files from
  before the bridge did this, and any asked for before it's up (a few
  seconds, as a rule), stay missing for whoever got the message so: an app
  keeps what it got first.
* **When Signal has deleted one:** pointer and seal are kept as for old
  files, with the file's id on Discord if Fletcher says it, so
  `Bridge::file_again` can have Discord's again, and members can ask for them
  (files-again.md, The bridge). Members' files have theirs kept too, but
  nothing can use them yet.
* **A member's file that never came** (`bridge/files_out.rs`): signal-cli
  tries a download once, and then it no longer knows where the file was. So
  asking again is no use, and the post on Discord says that it's missing.
  It doesn't count as our network failing, or three in a row would have the
  bridge fetch nothing for a minute, files that did come among them.

### What signal-cli keeps

(guild-signalcli `received.rs`, guild-admind `bridge/later.rs`.) signal-cli
keeps every file it receives for good, in `attachments` in its folder, those
of disappearing and view-once messages too. It fetches all of a message's
files before it tells us of the message, for every chat or for none
(`--ignore-attachments`), and has no command that deletes one (0.14.11). So
with `--bridge` we delete them:

* **Nobody reads it:** gone before the message is passed on. That's what comes
  1:1 or in a story, a quote's or link's picture, a contact's, a long
  message's words, the small preview of any file. `--ignore-stories`,
  `--ignore-avatars` and `--ignore-stickers` keep away what we can do
  without altogether.
* **An ordinary message's** are held until the bridge is done with it:
  they're with Fletcher, or it's not for Discord (another group, one that
  disappears or is view-once, an edit). Those that go up for who joins later
  are held until then, or until the message is deleted.
* **A control message's** (the client reads it) and **a debug log** (the dev
  bot does): once it's been read.
* **At each start,** before signal-cli runs: everything but what's listed in
  `files_later`. So nothing is left of a message that came and wasn't passed
  on when we were killed; signal-cli has told Signal that it has that one, so
  it doesn't come again, as before.
* **For what was missed,** every ten minutes: what nobody holds after an
  hour, anything after 15 days, and over 2 GB in all the oldest.

Only plain files right in that folder can go, never through a link, and
nothing if the folder is itself a link. If the folder has more than one
account (`accounts.json`), only files named to us go. Without `--bridge`
nothing is deleted: that may be a person's own signal-cli.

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
* **A file that can't go at all,** as one that's damaged, so that its notes
  (where a photo was taken) can't be taken out, is its name and the same
  link, beside the words and the files that do. An edit keeps that line
  (`Placed::instead`). The other way, Discord is told that a member's file
  is missing (`files_out.rs`).
* **A voice message on Discord is one on Signal,** in Signal's own apps too:
  signal-cli is told (`voiceNote`). It marks a whole message, so one with
  other files goes as they do. A member's is a sound file on Discord.
* **How many were live posts** is in the log: `Signal took N messages with
  files (M of them live posts; …)`, every ten minutes if it has changed.
* **History, for just under ten minutes,** when the app may ask again. If it's
  lost after all, in whatever trouble, the apps are told once more that
  there's history (`HistoryReady`), which makes them ask: each channel every
  ten minutes at most, and not while Signal has no room for over a minute.
  `told` in the store says that a channel needs it no more; it's missing for
  those copied before this, and so they're told again, once. So are those
  that a bridge with a fault since mended told of (`ROUND`): until
  2027-01-01 a request that came before our copy of the channel's group had
  caught up was dropped, and another app's answer made it look as if
  everyone had theirs. All of a server's channels go in one word, for which
  each app makes one request within the minute, and gets one file: five apps
  take five places, 38 s at one each 7.5 s, whether for one channel or 27.
  In an answer for 27 channels each has its latest 148 messages
  (`history::per_channel`), and scrolling up brings more.
* **A picture, for 100 s,** beside Fletcher's other requests. One that can't
  go is asked for again with its author's next post.
* **It says so:** with no room for over a minute, `!sigcord-status` tells
  until when, and the copy's progress message that it's waiting for Signal.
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
* **Older apps** drop the field (and `guests`, from [other servers'
  emoji](bridges-fletcher-emoji.md)), so it sits outside a change's id, and a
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
  any custom emoji. Another guild's ([guests](bridges-fletcher-emoji.md)), or
  one not synced yet, becomes `:name:`, which is what Discord shows when it
  can't draw one, in the letters it'll have here if its picture comes. Going
  out, `:ours:` becomes Discord's markup; the server's own emoji stay
  `:name:`. An emoji of the guild's sent as a sticker goes as its markup
  (Discord draws it big); a sticker of the guild's goes as `[sticker
  name]` with `sticker: {id, name}` for Fletcher.
* **Stickers** (`bridge/stickers.rs`). A live post's sticker, once the
  guild's are here, is a Signal sticker, by its author as any bridged post
  is. It's a message of its own, also if the post has words: each of Signal's
  apps shows either a sticker or a message's words, and Android and the
  iPhone differ in which. Its words are the author and `[sticker: Wave]`, for
  who sees only those; our apps leave the name out (`beside_sticker`). The
  first sticker of a post with nothing else is the post; any other follows
  it, and in a thread it answers the thread's first message, as what's in a
  thread does. The bridge keeps which messages are a post's, so that what's
  said to a sticker is said to the post, and a deleted post takes them
  along. An edit is the words'. A post that's only a sticker can get words on
  Discord later. Signal's iPhone app takes no edit of a sticker, and its
  Android app would have the words in the sticker's place, so they go as an
  answer to it, in a message that later edits change, and that's deleted if
  they're taken out again. An edit that changes no words (Discord
  calls more than that one) sends nothing. A sticker that isn't here (another guild's, a
  drawn one, one Signal refuses just then), and all in copied history, are a
  line of words; where other guilds' are wanted too, one of those is its
  picture, a file of the post's, until it's here.
* **Reactions.** A Discord reaction with one of the guild's emoji is the
  bridge account's custom reaction here (official Signal sees its
  fallback). Until that's here, and for another guild's, it's the nearest real
  emoji, by Fletcher's choice. A member's reaction with one goes out as its markup,
  with `custom: {id, name, animated}` for Fletcher; with the server's own
  emoji, as its fallback, as before.
* **Who reacted.** On either side all of the other's reactions are one
  account's. On Discord, Fletcher's List Reactions (`!reactions`) says who
  on sigcord is behind them: by the names they have here, each emoji as
  Discord has it. It asks the sidecar (`reactions`), which keeps both of
  Signal's layers per message. What's in a private channel is told only to
  who reads that channel on Discord. If the sidecar is away, or from before
  this, Fletcher says so.

  In our apps the list of who reacted has the bridge's account for everyone
  on Discord. The sidecar has their ids, but each member's app would need a
  name for each: a control message for every Discord reaction, where now
  only an emoji's first and last make one. Not done.
