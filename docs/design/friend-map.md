## Friend map (`guild_core::friend_map`, `crates/guild-map`)

An opt-in map of friends who choose to share where they are with each
other. It's off until turned on, and turning it on shares nothing: each
friend has to be picked, one at a time.

**Carrier.** Payloads ride in the padding of a 1:1 Signal `NullMessage`:
`"sgloc1" | u16 length (big-endian) | JSON | zeros`, padded to 512 bytes (1024
for a rare long one), so the size doesn't say whether it's a location, a
buzz or a "watching" (`friend_map::wire`). NullMessages exist to mend
sessions, and every Signal app drops them unseen. So a friend's official
Signal apps show nothing, and neither do our own. A data message, even
an empty one, would show up there, or as "unsupported". Nothing a friend
sends may be over 1024 bytes. `Backend::send_app_payload` is the generic
hook.

**One device sends our location.** Every one of our devices with the map
on would otherwise send on its own, so exactly one is the *source*: a
phone by default, and a computer only once it's chosen there ("Share My
Location from This Mac"). The others send nothing, capture nothing, and
show who we share with as chosen on the source. Choosing a device sends
`Claim { at }` to our own other devices; the newest claim wins. The old
source stops without telling friends (the new one carries on) and hands
over its shares and any On My Way trip (`Handoff`); whoever was chosen on
the new one since (`MapState::chosen`) stays as chosen, as an old source
that was asleep answers late. A claim counts on a device whose map is off,
so turning it on doesn't take the location back. A claim or a handoff that
didn't get out is said again, as a "Stop" is (below), after a restart too, while
it's still so (`own_devices.rs`): a lost claim left two devices sending. And the
source tells the others whom our location goes to, whenever that changes
(`Sharing`; one that doesn't know asks, `Whom`, once a run): to them, someone who
doesn't share back was a stranger to the map, and their buzz was heard on the
phone alone. These go to
ourselves, which a NullMessage can't (libsignal-service turns what we
send ourselves into sync messages), so presage sends them in the padding
of a sync message with nothing else in it; Signal's apps have nothing in
it to act on. Only a sync message from our own account with nothing but
padding is read, and only claims, handoffs and the like are taken from it, never
a location. A handoff can be large (one share per friend), so own-device
payloads pad up to 4, 16 or 60 KB. The mock delivers to our other
devices. Backends hand back only bytes with one of our magics
(`is_app_payload`); anything else is Signal's own padding. presage
deletes its stored copy of each one sent, so no location trail builds up in
its database. The mock delivers per device. signal-cli can't send one
(`Unsupported`), and the map says so once.

**Urgent and not** (`friend_map::urgency`, `Backend::send_app_payload_as`).
What Signal's server does with a payload, from its own code
(`MessageSender`, `PushNotificationManager`, `PushNotificationScheduler`):

| | device connected | not connected |
|---|---|---|
| urgent | at once | kept, and a high-priority push now |
| not urgent | at once | kept, and a quiet push, one per 20 minutes at most |
| `ephemeral` | at once | dropped, no push |

So "not urgent" is no slower for an app that's connected, and that's the only
kind of app of ours there is: a linked device of ours has no push token.
Android keeps its connection with a foreground service, a computer while it's
open, and an iPhone only while the app is open; asleep, it hears nothing
either way until it's opened, and then gets what was kept. What an urgent
payload wakes is the friend's *official* Signal app, which has a token,
decrypts it and throws it away. libsignal-service sends everything as urgent,
so until now every location did that. Now:

* **Urgent**: a buzz, a burst's first count, a trip setting out and its end,
  "Stop", an ask and its answer. Rare, and a person's doing. It gains our own
  apps nothing today; it's what they'll need once they can be pushed.
* **Not urgent**: every other location, settings, stickers, a burst's last
  count, what our own devices tell each other.
* **For now or never** (`ephemeral`): live locations, "watching", a burst's
  counts in between and a shake. Late, each says something untrue. When live
  ends, one ordinary location follows, for a device that dropped off.

`guild-presage` posts the last two itself, over the same gRPC calls (and
tests) as a retried message (`retry::post`), so the vendored presage is as it
was. Its connection is kept 20 s after the last payload: long enough for live,
short enough that an idle one doesn't wake the radio every 30 s. They aren't
in the send log, so one that can't be decrypted isn't sent again; the next
location mends that.

**Choosing whom** (`person.rs`, `Client::map_pick`): "You share with" lists
only those who get something. "Share with someone…" opens the app's people
picker, New Message's search over the people we've a 1:1 chat with, most
recent first, then our other contacts. The list of everyone it replaced was
long, and it was easy to pick the wrong one of two people with one name. So
each row, there and in the list and settings, has their photo and their
number; without a number, the groups we're both in, if someone else listed
has the same first name. On My Way ("Who should know?") and a sticker's form
tick several in the same picker (`Client::map_tick`): they were bare lists of
checkboxes. A trip offers the same people as sharing does, as it is a share; a
sticker, friends on our map. Those ticked stay listed whatever's searched for,
so nobody is told unseen.

**Rates** (`Timings`, `rate::Caps`):

* A location that didn't send doesn't count: it's tried again after 15 s,
  then 30 s, and so on to 15 minutes, and so is a "Stop" (which would
  otherwise leave us on their map). One on its way when the app is closed for
  good is owed again at the next start (`MapState::stopping`). Who's about to
  get a location is on disk before it goes (`leaving.rs`): else a Stop owed to
  someone who got one within seconds of the app's end was never sent. Each row of
  "You share with" says when
  one last went, or that none has (`words::went`): sent is all we know, as
  nothing comes back.
* A friend we'd nothing from who now shares with us has just turned their
  map on, perhaps after off (which forgets everyone): they get our location
  at once. One who doesn't share back waits for the heartbeat. Neither gets
  a ghost or a frozen spot again (below).
* A heartbeat every 10 minutes (it was 15), and a move of 100 m at most every
  30 s (it was 200 m and a minute): a street, not a neighbourhood, and enough
  to tell a walk from a wait. A change of settings sends at once. Approximate locations go out at
  most every 5 minutes, on their own schedule, so crossing into a new cell
  isn't given away by when it's sent.
* Live: one location every 5 s to a friend while they look at our pin.
  Their "watching" is renewed every 30 s and lapses after 60 s without
  renewal, so a closed app stops it.
* What it costs. The friend's phone: nothing that wakes it, where before each
  location did. Ours, per friend: a payload is about 1 KB sealed for each of
  their devices. Lying still, 144 a day (it was 96); walking for an hour, about
  50 (it was 25); live, 720 an hour. All that's due goes at once, so ten
  friends wake the radio as often as one. The location itself is the larger
  cost, and the phones don't ask for it more often: Android gave one each 100 m, at
  most a minute apart, already, and only live asks for GPS. These are counts, not measurements:
  nobody has measured a battery yet.
* A buzz needs 10 s between buzzes, and at most 20 go out an hour. One
  that didn't send says so (`map_buzz` answers once it's gone) and doesn't
  count. While someone looks at our pin, locations fill a friend's caps,
  so a buzz isn't held to those, nor is setting out on a trip or a change
  of what we share. Whoever is on our map may buzz us, so Buzz is on a friend's card,
  and for someone we share with who doesn't share back, who has no card,
  beside their name in "You share with" (`ShareView::can_buzz`).
  On the computer the answer to one ("Buzzed Ada") and a moment ("You're
  with Ada") share the line over the map: a moment that comes while an
  answer is up waits for it, or neither could be read. The phone's moments
  are notifications.
* The debug log says, without who, when a buzz was sent, or why not, and
  when one came in, was ignored and why, and was shown or held back. So it
  does for locations, but for live ones: which kind, to how many.
* Hard caps on everything sent: 15 a minute and 800 an hour to one friend,
  60 a minute and 2400 an hour in all, of which 12 and 100 are kept for
  what the person does. "Stop" and a trip's arrival get
  through regardless. Signal allows an account a message a second, with
  60 saved up, so all of it stays under that with room for chats. Inbound, at most 60 a minute are taken from one
  friend (live, and a burst held, are 42); the rest are dropped, but for a buzz or a "Stop" (a phone
  that slept hears hours of locations at once, and those among them count).
  Live used to hit an hourly cap of 400 after 33 minutes and freeze; 800 holds
  a whole hour of it, and "watching" besides. Three friends can be live at
  once, all the way.

**Privacy model.**

* Per friend: precise; approximate (the centre of a 0.03° grid cell,
  about 3 km, never jittered, so averaging gives nothing away); frozen (a
  fixed spot and since when, and nothing else); ghost (on the map, and
  nothing else); or off. Each is for an hour, until tomorrow, or until stopped.
  An expiry or a stop sends "Stop", and the friend's map forgets us.
* **A ghost and a frozen spot are said once** (`still.rs`), when they're
  chosen: the ghost with nothing else, the spot with when it was frozen. Not
  again for a longer time, a restart or a friend who turns up; only a failed
  one is retried. They used to go every 10 minutes that the app ran, as it
  started, and whenever the friend turned their map off and on, with the
  battery: all of which say when a phone is used, which a frozen spot is there
  to hide, and the last let anyone ask. We show neither battery nor time from
  an older build's, and neither mode is ever "Out of reach".
* So that one still shows on a map turned on later, **the friend's own app
  keeps it** (`held`): the last ghost or frozen spot from each person while the
  map is off, or while their chat is a request, up to 100 people, and nothing
  else anyone sends. It shows once it may; the sender isn't asked and can't
  tell. A Stop, any other location or a block removes it.
* What that costs: a friend who moves to a new phone or reinstalls, or whose
  older build doesn't keep it, sees it only once we choose again. A late Stop
  from a device of ours that used to be the source removes it too. Someone who
  uninstalls without stopping stays on the map, as a ghost or at that spot.
* **A location is forgotten after 24 hours in which nothing newer came**
  (`forget.rs`), precise or approximate: off the map and out of
  `friend-map.json.z`, with its trip, battery and place name, "with you", and
  their day. Nothing tells the friend. What we share with them stays, and we
  may ask them for their location again; the next one brings them back. It
  used to stay for good if their Stop never came.
  * It's a day since Signal took the last one, by our clock. The time in it has
    no say: someone who sits still repeats an old one at every heartbeat. One
    that waited a day for this device isn't shown, so a laptop opened after a
    week doesn't bring back what the phone has forgotten; it does end a ghost
    or a frozen spot from before it. If our clock was ahead, it's a day from
    when it was put right. With a clock over a day fast, a device shows nobody.
  * Checked every second, and as the app starts, before the map can be drawn.
    An app that isn't running deletes nothing, and until it runs again a
    home screen widget shows its copy, with how old that is.
  * Only an app that runs has a heartbeat. So whoever shares from a computer
    that's asleep, from a phone that's off, or from an iPhone that lies still
    with sigcord closed, is gone after a day, till it moves or they open it.
  * A ghost and a frozen spot aren't forgotten: nobody can tell one that
    stands from one whose Stop was lost, and saying it daily would show when
    the phone is used.
  * "How they see you" goes on showing what went last to someone whom a rule
    gives nothing now, however old: we can't tell whether their app forgets.
  * Kept: the totals we compare and their stickers, which they sent by
    themselves (a sticker lasts a day anyway), whom we met in *our* day,
    and map tiles, which are of what was looked at, for whoever it was.
* The end of a timed share still goes when the app next runs after it, once.
* Place names go only to friends we chose to send them to (precise only).
  Weather is a separate opt-in per friend. It comes from Open-Meteo, asked
  for a point rounded to 0.1°, at most every 30 minutes, and goes out as a
  temperature and a WMO code.
* Payloads are taken only from people we're not blocking who aren't
  message requests, or who already share with us or we with them. A
  stranger can't put themselves on our map.
* Visits, named places, the footprint (zoom-15 tiles we've been in) and
  our own track never leave the device. They're kept in
  `friend-map.json.z` in the data folder, which backups leave out. Only
  the move to the new Android package takes it along, on the same phone
  (docs/design/updates.md, The move).
* "On My Way" shares precisely with the friends picked until arrival
  (100 m) or a stop, with the distance as the crow flies and an ETA from
  the last 5 minutes' speed.
* "Together" (Bump's bump): within 50 m of a friend for 2 minutes, until
  150 m apart. Counted on both sides from the same locations. Nothing
  extra is sent.
* The demo makes its friends and paths up, and reads no location until
  the person starts a share or a trip there and allows it, through the
  same questions a linked account gets (so it can be tried, and reviewed
  for Google Play). Then the phone's location goes to its made-up friends,
  on the mock network: it never leaves the phone. Tests never read one.

**Stickers** (`friend_map::stickers`). A sticker is put at a spot, for the
friends ticked (nobody is to begin with), or by one friend's pin, for them
alone. Its maker drags it, picks one of three sizes or takes it down, and
it's gone after a day; a friend can hide it on their own map. (Bump's go to
one friend at a time, from their pin, as a burst; we found no sign there of
one left at a spot. Ours do both: see Bursts.)

* **What's sent** is its name, never a picture: an emoji, or a Signal
  pack's sticker by the pack's id and key, which the friend's app fetches
  from Signal as for one in a chat. So keeping a friend's is the pack view's
  "Add to my stickers". Only packs installed in our own Signal are offered:
  sending a key hands over the whole pack, and a server's own isn't ours to
  hand out with a tap. Three more payloads: `st` (new or changed; the
  highest `v` wins), `sx` (down) and `so` (the whole of it, to our own
  devices). Builds before them read an unknown `t` as nothing.
* **A spot gives itself away**, so the editor says who sees it and how
  exactly. It's rounded to 4 decimals (about 11 m) before it's kept: what
  its maker sees is what's sent, and the receiver rounds again. One by a pin
  carries no place; each map draws it by the pin it has, or only lists it
  while there's none. Neither ever carries, or starts looking up, where we
  are. Friends aren't told who else a sticker is for.
* **Who may**: friends on our map, either way round, as for a buzz.
  Strangers, message requests and blocked people can't, and a blocked
  person's go from the view at once. When someone leaves our map theirs go
  too, and turning the map off takes
  ours down on every map (on a device that isn't the source, only there).
* **Limits**: 20 up at once and 20 new an hour; 20 friends each; from
  friends, 20 kept each and 200 in all. A drag's changes go out every 3 s
  at most, the last one last, under the same caps as everything else.
  Taking one down isn't held back. A notice is for a new one only, at most
  every 10 s and 20 an hour per friend. The day runs from when it was put
  up, by the receiver's clock if the sender's is ahead, and no change
  extends it.
* Our devices tell each other, and the one it's changed on tells friends.
  One switched off meanwhile gets the message when it's back, as Signal
  keeps them.

**On the home screen** (`friend_map::widget`, `map_widgets.dart`,
`MapWidgets.kt`, iOS's `MapWidget` extension). One friend, with a small map
drawn from our own tiles (`map_picture.rs`; a widget can't run the app's
painter), or several, closest first. A tap opens the map on them.

* A widget can't run core, so the app leaves it a copy of what to say, with
  the words for every age ("as of 10 min ago"). It's left while the app is
  awake for something else, and only while a widget is there: nothing
  wakes the phone, or a friend's, for one. A status goes without its "for
  2 h", which would be wrong by the time it's read. Android's words move on
  by an alarm that doesn't wake it either. So a widget is as old as what we last
  heard, and says so.
* Buzz: on Android it's sent without opening the app, held as a
  notification's button is. On iOS only the app can send, so it opens (iOS
  17; before it there's no button). A link never buzzes: any app can open one.
* iOS doesn't tell an app a widget was added, so a new one has nothing to
  show until the app is opened, and says so. In the gallery it's a shape
  without names.
* Where a phone shows widgets while locked, ours have no names or places
  unless that's chosen.
* The copy holds what the map shows and goes with it: when the map's off,
  or the account closes. The map in the picture is one friend's (or those a
  widget was given to), to the nearest 100 m or so.

**Explored** (`friend_map::explored`, `atlas`). The footprint, uncovered on
a map of its own: a veil thin enough to see the coast through, lifted where
we've been, with a glow along the edge. It opens by flying to where we've
been most, not to where we are, which may be nowhere new. Finer squares
(zoom 17) are kept where a fix was good to 100 m; further out they're
grouped. Countries, regions and cities come from
a file in the app (`assets/places`, Natural Earth, public domain), so nobody
is asked where someone has been. Its borders are good to about 1.5 km and
are drawn as each place is governed now; a city counts within 4 to 25 km of
its middle, by size, and small towns aren't in it. A month to look back on
can be shared as a picture: names can be left off it, and the squares are
off until asked for, as a shape without a map. Until then the picture is a
pattern made from the numbers beside it, so it tells nothing more.

*Comparing* sends five totals (squares, km², countries, regions, cities) in
`xt`, to a friend we chose, once they've chosen us too, at most once a day.
It gives away how much someone gets about, and by the day's change that they
travelled; never where. Stopping takes the numbers back.

**Closest friends** (`friend_map::closeness`). Days we met on the map, wrote
to each other or called in the last 90, halved every 30, so a hundred
messages in a night count as one day. It orders lists and widgets, stays on
the device, and can be turned off.

**What we're listening to** (`friend_map::listening`, `NowPlaying.kt`). Off,
friend by friend. `mu` carries a title, an artist and when: it gives
away taste, and that someone is awake with music on. Never the app, album or
position. It's sent after 20 s of playing, at most every 10 minutes a friend
(30 s while they look at our pin), and taken back after two quiet minutes.
Only music apps count: a browser's title could be anything.

A song says what we're doing, so it goes only where our exact place does by
our own choice: never to someone we ghost, freeze for or share roughly with,
nor to someone muted or blocked, and a trip shown to them doesn't change
that. When it stops being so, it's taken back; the choice stays, and says why
it's held. Explored totals stop at a ghost too, who says nothing but that
they're on the map.

* Android shows an app others' media sessions only with notification access,
  which could read every notification. So it's explained first, and the
  listener asks for no kind of notification and lets go when it's connected.
* iOS tells an app nothing of what others play, but for Apple Music while
  ours is open. That's too little to be worth asking for, so an iPhone shows
  friends' music and sends none.

Both payloads are read as nothing by builds from before them.

**Protected areas and close friends** (`friend_map::gates`). Rules of ours
that make a share say less by where we are and how close someone is. Off until
set up. They only ever lower a share, and everything is decided on the device
that sends, before anything goes out. Nobody is told that there's a rule.

* **A close friend** is marked by hand, for us alone. It isn't "Closest
  friends" above, which a score decides: who sees our home mustn't change by
  itself. The rules below don't apply to them. Blocking takes the mark away.
* **A protected area** is a saved place, or a protected one since removed.
  There, whoever isn't close gets it roughly or gets nothing, by area. Home
  saved elsewhere takes its protection along, and the old spot keeps its own
  until it's taken away.
* **In another city**: by default for all who aren't close, or for one
  person, roughly or nothing while we're apart. It's plain distance, and says
  so: within 25 km counts as the same city, until it's over 30, with both
  sides' uncertainty added. It goes by what they share with us. Nothing from
  them, a ghost, a frozen spot, or not a word for 12 hours means we can't
  tell, and that counts as apart. It's when they last said it that counts:
  a phone that lies still repeats an old location, and an iPhone closed says
  nothing at all, so a shorter time, or the location's own, had two friends
  at home in one city lose each other every evening. But one their phone took
  over a day ago says nothing however often it comes: a phone whose location
  was switched off repeats its last. What that leaves: a friend who goes away
  with their phone off, in flight mode, or an iPhone that may use location
  only while sigcord is open, still counts as here for up to 12 hours.

*What they see.* **Roughly** is Approximate, and in an area always the one cell
round the area's middle, so it moves with nothing we do there. **Nothing** is
silence, not "Stop": what they had stays and ages, and we end up "Out of
reach", as with a phone that's off. A Stop at each arrival would announce it.
Only when what they hold is something a rule made just now forbids does a Stop
take it back. Ghosts and frozen spots say nothing of where we are, so no rule
moves them; but a spot in a protected area can't be frozen at for someone who
isn't close, and one frozen at earlier becomes the area's cell, or a Stop.

*Side channels*, and what's done:

* The last exact point before an area. It would circle the home, so an area
  reaches past its size: 150 m, and 600 m round a middle set off at random by
  up to 600 m. The offset is kept and used again for the same spot, or several
  would average out. An uncertain fix that may be inside is inside; leaving
  takes 150 m more, so a phone lying at the edge doesn't go in and out.
* The moment of going in. The rough location waits its turn (5 minutes after
  the last), so driving through shows only a gap. Leaving shows at once.
* Battery, charging and weather: not sent with an area's cell to someone who
  gets us exactly elsewhere, as charging says we've settled. Someone who
  shares roughly always got them, and would miss them, so they stay.
* Speed, heading, live, "at home", a place's name, distance and "with you":
  only ever in an exact location. A protected place's name isn't sent even
  from where its circle reaches past the area.
* The last 24 hours is kept by them from what they were sent, so it has
  nothing to hide; what we show ourselves as "given" follows the same.
* A trip: rules hold on it. To a protected place it's "somewhere", with no
  spot, distance or time, and its end isn't told where a rule holds.
* Stickers can't be put or moved into an area for someone who isn't close.
  What we listen to and what we've explored wait while someone gets nothing.
* Looking at our pin doesn't make us live for someone who gets nothing.
* "How they see you" is worked out from what went to them, rules applied.

*Asked at the time.* On My Way is an explicit act, so it's neither overruled
nor let through: if a rule would hide part of it, we're asked whether to keep
to the rules or show the whole way, for that trip. Saying yes to someone who
asks where we are opens their share editor, which says what a rule makes of it
now, with the switch for a close friend beside it.

*Our other devices.* The rules go to them with each change, and with a
handover. Each entry goes by its newest change, the stricter on a tie. The
device that sends our location confirms them; until it has, the page says that
it may share as before, and the rules are sent again every 6 hours. A device
too old for rules that takes over is handed each share as low as a rule could
ever make it, and its own back as they were later. What's chosen by hand there
is out of our reach.

*What remains.* An exact location that someone has, from before a rule held or
we stopped, goes when their app hears of it. If it never does (our phone was
lost, or sigcord taken off it first), it goes a day after our last word;
an app older than that rule keeps it until they turn their map off or block
us. The day and about when we entered the wider area, and the
direction of the last exact point. That we're awake: a buzz, a burst or an ask
still goes when we send one. A trip's end can be guessed when someone who only
follows us for the trip stops hearing. A friend may lie about where they are to
seem near. Someone with us in the area may share their own location. Two people
who both chose "nothing" in another city never hear that they're near again,
until one shares otherwise: comparing in private would need a protocol of its
own, so "Roughly" is the better choice between two who both set it.

**What the screens read** (`friend_map::shape`). An ask's `at`, a burst's
`id` and a story item's `id` stay the same for as long as they're there.
Everything below comes
worked out and worded; an app draws it and calls back. All of it is in
`Client::map_view` (`map_view` over the FFI, polled as before) but for the
two that are asked for, a story and "How Ada sees you". A field marked `?`
may be null.

* **Status**: `friends[].status?` and `me.status?`: `{icon, line, short?,
  full, since?, aside?}`. Draw `full`, spans of `{text, bold}`: `line` is
  the bold one, and how long goes where a language has it; `aside` smaller,
  if there's room; `short`, or else `line`, where there's little (under a
  face, the strip). Icons: `home work place friend_home spot walking
  cycling driving train plane with on_my_way arriving offline approximate
  frozen ghost`.
* **Places**: `places: [{id, name, said, kind, lat, lon, radius_m}]`. Draw
  `said`; a trip there sends `name`, which is English where it's ours
  (languages-lists.md).
* **Who's looking**: `looking?` for the map ("Ada and Bea are looking"),
  `friends[].looking?` for a card. `intro: [{icon, title, text}]` is the
  introduction, with `pick looking story stop` as icons.
* **Stories**: `stories: [{aci?, name, count, unseen, line, at, when}]` (no
  `aci`: ours), `friends[].story: {count, unseen}` for the ring. `map_story
  {aci?}` → `{aci?, name, title, items, empty?, note}`, oldest first, each
  `{id, kind, line, detail?, at, until?, when, lat, lon, path: [[lat, lon]],
  with: [{aci, name}], with_us, seen}`; kinds are the status's place and journey icons
  and `trip arrived met`. `map_story_seen {aci, item?}` as they're opened.
* **Bursts**: `map_burst {aci, art: "buzz" | {emoji} | {sticker}, taps}` →
  `{id, count, counter, full}`, called for each tap and, while held, every
  `burst_rules.hold_ms`; `map_burst_end {aci}` on letting go. An app never
  thinks about sending. `bursts: [{aci, name, mine, id, kind, art?, count,
  counter, line, going, full, at}]` has theirs and ours, for as long as they
  should show; the `burst` event says each time one grows. `burst_rules:
  {hold_ms, press_ms, idle_ms, most, quick: [{emoji, files, sticker?}],
  quick_most, quick_title, quick_reset, hint, mute, unmute, buzz_back}`.
  `map_burst_quick {art: [{emoji} | {sticker}]}` changes `quick`, on this
  device only; an empty list puts ours back. A sticker whose pack is taken
  out of our Signal drops off the wheel. `map_mute {aci, on}`.
* **What we may do**: `friends[].play` and `shares[].play`: `{buzz, burst,
  ask_hang, ask_location, muted}`, a button each.
* **Asks**: `map_ask {aci, kind: "location" | "hang"}` → what to say.
  `map_ask_pick {query?}` → whom a location may be asked of, as `map_pick`.
  `asks: [{aci, name, kind, mine, at, title, body, answers: [{id, label,
  short?}],
  answer?}]`. `map_answer {aci, kind, answer: "yes" | "later" | "never"}` →
  `{open_share, said?}`: with `open_share`, open the share editor for them.
  `refused: [{aci, name}]`, undone by `map_allow_asks {aci}`.
* **Shaking**: `map_shake` → `{near, bumped, line}`; `shake: {title, steps,
  every_ms}`.
* **How Ada sees you**: `map_seen_as {aci, share?}` → `{aci, name, title,
  line, pin?, story}`; `pin` is a friend's shape, `story` a story's. With
  `share` (as `map_share` takes it) it's what she would get with that
  choice, for a preview while choosing: nothing is kept, sent or looked up.
* **The share editor**: `map_share_editor` takes `name?` and also gives
  `{title, save, stop, unsaved}`: what Save does with the mode chosen, stopping at
  once, and what to say to someone who leaves without saving.
* **Rows waiting** (pure): `map_waiting {n}` → `{more?, say?}`, "2 more" and
  "3 waiting" for 3 rows, the shown one counted.
* **Buttons**: `play_words: {hang, ask_location, ask_someone, seen_as,
  your_story, refused, allow, change, save, send}`; `ask_someone` opens
  `map_ask_pick`, `refused` heads that list.
* **Moments**: events `burst {from, id, kind, emoji, count, first}`, `ask
  {from, kind}`, `answered {by, kind, yes}`, and `bump` with `shaken`; `title`
  and `body` only where one is worth a notice.

**What a friend is doing, and their day** (`life`, `status`, `story`,
`days`). Nobody sends a status. Whoever reads it works it out from the precise
locations they got, so it gives away nothing a friend's app couldn't already
tell, and says so to everyone at once: "How Ada sees you" runs the same code
over what went to Ada.

* One `Life` per person: stays, journeys, trips, arrivals and meetings. A stay
  ends 120 m from its middle; five minutes in one spot, or eight with nothing
  heard, ends a journey (and if it turns out they were on their way all along,
  it never ended). How they travel goes by speed, faster only after two
  locations in a row and slower after three and two minutes, so a red light
  isn't a walk. What a speed can't tell isn't said: a car, a bus and a slow
  train are all "On wheels".
* A place is called what they call it, if they share place names; else what
  *we* call it ("At your place"), else whose home it is, if that friend said
  so today. Those names are ours and stay here.
* Friends are "with" each other when both share precisely with us and are
  within 50 m for two minutes, as for a bump.
* Unheard for 45 minutes is "Out of reach", with where they last were. An
  iPhone in a pocket sends only when it moves, so it says that at home too:
  it's what we know, and "At home, for 3 h" would be a guess. After 24
  hours they're off the map (Privacy model, above).
* A day is kept 24 hours, in `friend-map.json.z` and nowhere else. It's
  forgotten at once when a friend stops or shares less exactly, with their
  name in anyone else's day, and all of it when the map goes off. Approximate,
  frozen and ghost make no day: a day of grid squares would say when they
  crossed each one, which the schedule above is there to hide.
* A phone that slept gets its friends' locations of those hours at once. They
  don't count to the inbound limit if they're over a minute old and 20 s
  apart, so the day is whole and the newest isn't the one dropped.
* "How Ada sees you" can't show the names she has for places herself.
  We read it, so what tells her "with you" says "with Ada" there.

**Who's looking.** "Watching" was always sent while a pin is open; now the
friend sees it said, and the introduction says so before anyone turns the map
on. It carries on or off, and nothing else.

**Bursts** (`burst`). An emoji, a sticker or a buzz, tapped fast or held, with
a count that grows on both sides. The app counts; core sends the count so
far, the first at once, then every 2 s, then the last. A held heart is one
payload every two seconds, not seven a second, and a lost one is made good by
the next.

* What it tells the friend: which emoji or sticker (a pack's id and key, as a
  sticker's), how many, and when it began and ended.
* Against pestering, held at both ends, so an app that ignores its own limits
  gains nothing: 200 in one, 20 an hour from one friend, one notice a burst and
  no closer together than buzzes are, none under Do Not Disturb. Blocked, or not
  on our map: nothing. **Muted**: a friend's buzzes and bursts do nothing here,
  and their asks wait without a notice. They aren't told, and nothing they get
  back says so.
* The wheel is chosen per device, and kept there: which emoji someone likes to
  throw isn't worth a payload between their own.

**Asks** (`ask`). "Share your location with me?" and "want to hang out?", with
yes and maybe later. An ask carries its kind and a number, never a location.

* A location may be asked only of someone we've a 1:1 chat with, who isn't a
  request or blocked, once a week each and five a day in all; their device
  holds to the week too. It can be refused for good, and the asker hears "maybe
  later", the same bytes as anyone's. Yes opens the share editor and sends
  nothing: the answer is our location, once we've chosen how much.
* Hanging out is for friends on the map, once in three hours, and open that
  long.
* An ask reaches only someone whose map is on: anyone else's Signal drops it,
  and so does our app with the map off. We can't tell which, so it says "They'll
  see it if they use the friend map".

**Bumping by shaking** (`shake`). Two phones shaken within 8 s of each other,
by friends who share precisely both ways and are within 150 m, have met at
once, rather than after two minutes. The payload says only "I've just shaken
my phone", to at most five friends that near, who can see where we are
already. Times are when each arrived here, as clocks differ. A meeting going on
isn't counted again, but the shake still shows on both phones, once for each
shake. The phone's shake reaches it from
the app (`shake.dart`), with the map open.

**Against an app that keeps none of these limits** (`hostile_tests.rs`), ours
holds to them as it receives: 20 buzzes and 20 bursts an hour from one friend,
an ask of each kind in its time, one notice in ten minutes that they've
arrived somewhere (they can make up trips), and a day's worth of old
locations an hour past the inbound limit. Someone who only shares with us,
unasked, is on our map and may do all that, once we've a chat with them:
muting or blocking them ends it, and stopping our own share doesn't.

* **Muted**: what we send is the same, byte for byte, so they can't tell.
* **Refused**: they get the "maybe later" anyone would, then nothing.
* **Stopped, or a ghost**: from then on they get one payload: a Stop, or that
  we're on the map. Looking, shaking or buzzing brings nothing back. If we
  look at a pin they still share, they do see that.
* **Blocked**: a Stop, and nothing after. Their pin, day, asks and bursts go.
* **A clock that's wrong**: asks, bursts and shakes go by when they arrive
  here. A friend's locations go by their clock: ahead counts as now, behind
  makes "for 3 h" too long, and one set back begins their day afresh.
* **An older build** drops these payloads and says nothing, so we can't say it
  hasn't seen them.

**What each payload gives away.** All of them: that we use the map, and when.

| `t` | when | what it says |
|---|---|---|
| `bu` | a burst | the emoji or sticker, how many |
| `ak` | an ask | which of the two |
| `an` | an answer | yes, or later (which may be never) |
| `sk` | a shake | that we shook the phone, near them |

Builds from before these read each as nothing at all.

**Sleep is left out.** What we have is where a phone is, its battery and
whether it's charging. A phone lying still on its charger at home looks the
same whether its owner sleeps, reads or went out without it, and nothing we
have tells those apart. "Asleep" would be a guess said as a fact about
someone's nights, to their friends, so nothing says it. "At home, for 8 h"
is what's known.

**Tile pipeline** (`crates/guild-map`). OpenFreeMap's vector tiles,
OpenMapTiles schema: the "liberty" style JSON gives the TileJSON, which
gives the tile URL template. The template is kept for a day, and read
again sooner if tiles start coming back 404 (OpenFreeMap answers any
date with its latest planet, so they don't).
Tiles are fetched only once the map is on, through `Client::map_tile_get`,
which refuses any host but `tiles.openfreemap.org`. On presage that's the
same plain, credential-free `http_get` as GIPHY's, with a generic
User-Agent. Its requests share one client (guild-presage `web.rs`), so a
screenful of tiles comes over the connections of the first, not one of its
own each; a request that fails drops it, and the next starts afresh, as on
another network. It follows a redirect only over https to GIPHY's or
OpenFreeMap's own hosts (`*.giphy.com`, `*.openfreemap.org`), at most five. OpenFreeMap sees the IP address and the area looked at, as
with any web map; the onboarding screen says so. Every request asks for
gzip, which halves a tile (a city's is half a megabyte plain); reqwest's own
gzip feature would also turn it on towards Signal's servers. Tiles are
cached on disk, gzipped, under a cap (desktop 200 MB in
`~/Library/Caches/signal-guilds/map-tiles`,
phones 150 MB next to the account), with 160 decoded in memory. A tile
that's refused waits 60 s before a retry; with no answer at all, nothing
is asked for 10 s, so the rest of a view doesn't wait its turn to time
out. Meanwhile the map says why parts of it are missing
(`source::Trouble`): it can't be reached, or it isn't sending maps. `mvt` decodes them with our own prost
structs. `style` turns 28 passes (water, landuse, parks, buildings, countries'
borders, roads by class, rail) into a draw list: fills and lines in tile
units with RRGGBBAA colours, a width, a per-zoom growth and the zoom it
shows from, plus up to 40
place and water labels, countries before cities before states (a world
tile has a thousand states). `draw` encodes it in a compact binary form
("SGMT", little-endian). The desktop paints it as GPUI paths; the phones
get it from `sg_map_tile` (freed with `sg_free_bytes`) on a tile isolate,
and draw it into pictures (Frames, below). Past zoom 14 (OpenMapTiles' last) the
z14 tile is drawn larger. While a tile loads, its parent's part is drawn
in its place, or its children if those are what's cached. The
credits are links (`source::CREDITS`; Credits, below). A friend's weather has
Open-Meteo's under it, as its CC BY 4.0 data asks
(`friend_map::weather::CREDIT`). Pins, rings,
cards, the fog and the On My Way line use the theme's colours. The demo
and tests use recorded fixtures (the style, the TileJSON and four z14
tiles of the Marina in San Francisco, in `crates/guild-map/tests/fixtures`)
and never go online. `guild-presage`'s `live_map.rs` checks what our
requests carry, and, by hand, asks both services about a few landmarks.

**A calm map.** Friends' faces are what the map is for, so the ground
stays quiet under them. Footpaths, drives and houses show only from about
zoom 15.5, when one is looking at a street; further out they were a grey
noise as strong as the streets. Road edges are a hair wider than the road
and near the land's own shade, main roads are a little brighter than
side ones, and water, parks and blocks differ enough to tell at arm's
length. A draw list says the zoom each item shows from (`Item::from`), so
both apps leave out the same things.

**The stage** (`guild_core::map_stage`). How the map moves is worked out
once for both apps: fingers go in as `Act`s, and a `Frame` comes out with
the camera, the tiles, where each pin is, who's gathered into one, who's
off the edge and which way, and when to draw next (nothing moves, nothing
is drawn). The app draws it and holds only the opaque state; the phone
asks through `sg_pure`, so there's no lock and no clock in between. What
covers the map's sides is part of the question, so whoever's looked at
stands in the middle of what's left, whichever card is open. We are a face
among the others: with a friend the two are one pin, side by side, and
whoever we look at has us beside them, never under them.

**On the desktop** (`apps/desktop/src/friend_map`). The map takes everything
right of the server rail; it was a dialog, which made it a thing to look
into and not a place to be. The chat it was opened over stays as it was
underneath, and isn't read while it's covered: what comes there notifies.
Escape closes what's open on the map, the newest first, and then the map;
going to any chat leaves it too. One panel over the left side holds the
friends and the search, and in their place a friend's card, sharing or
the settings, so a face is never under two layers; the stage is told its
width (`View::left`) and keeps whoever we follow in the middle of the rest.
←/→ go from friend to friend, a drag with Shift turns the map, and bursts
and asks show on the map instead of as notifications while it's in front.
What's pressed in a share's editor stays under the pointer as its choices
change: the words under the modes take the room of the longest, the line over
them in their row keeps its place, and a chosen button is as wide as the
others.

The ground is made of pictures (`friend_map/cells.rs`), as on the phone and
for the same reason: drawn anew each frame, a city's streets take most of
the time a frame has (figures below). So it's cut into squares, each drawn off that thread by tiny-skia (GPUI's own
SVG drawing already brings it), fog and all, for the next half zoom up, and
then only moved and made smaller. All tiles of a level are one path for each
pass, so that a street has no seam where tiles meet. Under the squares lie a
few from two zooms wider: a flick or a zoom out always has something to
show. Only the first moments of a view nothing covers are still drawn in
the window, plainly.

GPUI can't turn a picture, so while the map turns, its squares are read at
an angle into one picture of the window (`guild_map::spin`), by all cores
and within the frame: made in the background it would trail the faces. It
has one pixel for each of the window's, half a sharp screen's, and fewer
still on a machine too busy to keep up. It's sharp again when it stops.

The pictures hold about 1 MB each on a sharp screen: some 130 MB in a full
window, in memory and again on the graphics card, and more only while a
window needs it. They go when the map closes.

What a frame costs the window's thread while the map moves, in ms: the
usual one, and what 1 in 20 are over. A 1728 × 1080 window on a sharp
screen, an M3 with other builds running, optimised code, the demo's tiles
(`SIGNAL_GUILDS_SHOTS_CLOCK=real ./dev shots --only '83zz*'` prints them,
`SGPERF map`):

| | from pictures | drawn anew |
|---|---|---|
| streets, panned | 1.0, 1.7 | 4.6, 5.1 |
| streets, zoomed | 2.2, 4.4 | |
| streets, turned | 4.1, 6.1 | 5.7, 6.4 |
| downtown, panned | 1.1, 1.5 | 9.2, 10.1 |
| downtown, turned | 5.0, 5.8 | 11.1, 12.1 |
| explored, panned | 0.9, 1.7 | 10.8, 11.2 |

A frame has 16.7 ms on most screens and 8.3 on a 120 Hz one. Measure with
App Nap held off, as the shots do: with none of our windows in front, macOS
made the same work take several times as long.

A street's name is a picture of its letters, turned: GPUI has no turned
text. Each name seen stays in its atlas, so a long look round a city costs
memory. The browser build leaves street names out.

A story, where we've been and how a friend sees us each have the map to
themselves: with friends' pins about, it isn't clear which face is the
story's. ←/→ and Escape are the story's while it plays, and it holds still
while a reply is written. A month's card is one SVG, shown as it is and
saved as a PNG, so what's seen is what's sent. A browser gives us no font to
write on it with, so the browser build has no months. What we're listening
to isn't sent from a computer: it has no way to know that asks nothing more
of its owner. Friends' songs show.

**Names from a wider tile** (`Tiles::labelled`). Where a tile hasn't come,
the ground is a wider one's, and so are the names: a map with streets and no
words looks broken, however briefly.

**A card says a thing once** (`map_stage::look::rest`). What they're doing,
how far, how fresh and a battery worth a mention stand at the top; the list
under them has only the rest.

**Words by a pin** (`map_stage::captions`). What a friend is doing is what
the map is for, so their words move before they're dropped: under the
photo, else over it, else to a side, wherever no other photo or words are.
The line goes before a name does: nearest first, each friend's is written
only where it costs no one after them their name, and a mark on their face
stands for it otherwise. Hemmed in on every side, a name lies across the
foot of its own photo, so everyone at a party has theirs. How wide words
are is worked out from what they say (`captions::wide`). Our own pin never costs a friend theirs; it lies beneath
them. Large text counts as larger words. Several at one spot carry marks
for what each is doing, and a screen reader is told each one's line.

Under a face and in the strip along the bottom there's room for a few
words, so each status also has a short form, made in core
(`StatusView.short`): "Cycling" for "Cycling, probably", "On the way" for
"On the way to" somewhere. The list and the card say it whole.

A friend off the screen has a marker at its very edge, in their direction,
clear of the corner buttons and of every face (moved along the edge, never
in from it); words keep clear of markers and buttons, and
markers that would touch become one with a count.

**Frames.** On a phone the streets of a city can take longer to draw than a
frame lasts, as each of a tile's thousands of lines was drawn
again whenever the map moved a pixel. So each part of a tile is drawn once
into a picture (`map_cells.dart`), and only the picture is moved, scaled
and turned. Pictures are made for the next half zoom up and shown up to a
third smaller, never larger, so they stay sharp between zooms. A few are
made in each frame, from the middle out, with whatever is at hand drawn in
their place; what's just off the screen is made when there's time. Some
five screens of them are kept. Where a tile isn't here (on its way,
offline, or refused), the nearest wider one is drawn larger in its place,
and its own fades in over it: rough streets are better than a hole. So
that there is one, those two and four levels wider than what's in view
(a few tiles) are asked for along with it. Without them, zooming out over
the bay showed squares of bare land in the water.

A frame's time says as much about what else the machine is doing as about
the map, so debug and profile builds also count the work (`map_meter.dart`,
over the VM service as `ext.sigcord.map`), and can switch the pictures off
to compare the two in one run.

Compared so on an emulator on a quiet Mac (four rounds, turn about, the
Marina's demo tiles), the two tie. Both keep 60 frames a second in every
gesture: 16.7 ms between frames at the median, 17.3 to 17.9 at the 90th
percentile. Of 116 gaps over 25 ms (53 with pictures, 63 without) one came
after a slow frame; the others are pauses in the scripted touches. Pictures
save 2 ms of building a frame in a pan, and drawing when the map only moves
or turns. A pinch is where they cost: about 1.5 new ones a paint, and 13 of
770 frames over 18 ms of raster, against none of 748. They keep up to
some 95 MB. (A raster time near 16 ms is mostly waiting for the screen: the
same gesture gave 3 in one round and 16 in the next.)

Pictures stay for now: they've no more dropped frames, and stand-ins and
fades are theirs alone. A Mac is no phone, though, and the Marina is half
water. Next: give drawing anew the same stand-ins, and compare the two on a
real phone, downtown. If they tie there too, the simpler one stays, and
`map_cells.dart` goes.

**Names on the map** (`guild_map::labels`). Streets along their
straight stretches, parks, stations, museums, and close in, shops and
cafes. Which show is decided once for both apps from all the tiles in view
(`labels::place`, the phone's `map_names`): the most important first, none
over another, a street once in a place, and none under a face or a
friend's words: the friend wins, and the place's name goes. Names showing now win over
newcomers of their kind, so they don't flicker as the map moves. Asked a
few times a second while the map moves; in between, each stays on its spot.

**Map colours** (`guild_map::palette`). The style's colours are one
palette, Paper. The others (Harbour, Peach, Ink, Night, Dusk, Deep) are
tables from the style's colours to their own, so a tile is styled once and
drawn in any. "Auto" is Paper on a light theme and Night on a dark one.
The choice is the device's (`map-colours`, beside the account's data): it's
about a screen, not a person. A test holds every palette to readable names
and streets that stand off the land.

**Credits.** OpenMapTiles' and OpenStreetMap's licences ask for theirs.
OpenStreetMap's attribution guidelines want them seen without asking, and
let them fold on the first touch of the map or after five seconds if they
can still be found behind an "i": the phone does that.

**Search** (`map_stage::search`). Friends, by name or by where they say
they're going, then our saved places. There's no search of the world's
places: OpenFreeMap has none, and every keystroke of one would tell some
server where we're thinking of going. It would take a service (Photon or
Nominatim, run by us or paid for, as OpenStreetMap's own forbids searching
as one types), a host for `map_tile_get` to allow, a line in the
onboarding and in Play's data form, and a setting that's off until it's
turned on. The names in the tiles on screen could be searched with none of
that, but only what's in view, which reads as a broken search.

**Location capture**, only with the map on (in the demo, only once
allowed there), only on the device that is our location's source, and only as much as
`Client::map_capture` asks: `off` when the map is off,
`foreground` when sharing with nobody (which the apps run only while the
map is on screen), `background` when sharing a location with anyone, and
`live` while someone watches a precise pin or on a trip. Android uses the platform's `LocationManager`
(no Google Play services), asks for while-in-use and background
separately, each after saying why, and runs a `location` foreground
service while sharing in the background. Anything less stops that
service even when nothing else changes: after an update by itself the
new version starts it again before Dart has said a word (updates.md,
Installing by itself), and if sharing ended meanwhile that word is
"off". Live is GPS; the rest asks the
fused provider (Android 12 and later), else the network provider. Fused
costs the same but also takes satellite fixes the phone already has
(another app's, or ours from a trip) and starts with the last one, where
the network provider alone can stay silent, with no Wi-Fi or cell fix to
give. The emulator's location is GPS only, so neither moves there: its
tests feed them through test providers (`./dev itest android location`).
iOS uses CoreLocation
significant changes in the background, which needs "Always" but no
background mode. Live updates run only while the app is open, with the
significant changes still under them, so a trip put away in the
background still arrives. macOS uses
CoreLocation through objc2, with battery from IOKit, following the same
rules, and only in the presage build. Linux asks GeoClue and Windows its
location service, by the same rules; where they give nothing the map says
why (desktop-platforms.md, Location on Linux and Windows).

**Asking for the location** (`mobile/app/lib/location_disclosure.dart`),
only when a share or an On My Way trip starts, in the order Android and
Google Play's User Data policy want. First a short explanation, then the
system's while-in-use prompt (precise or approximate). Only once that's
allowed, a screen of our own says the location is used in the background:
Play's "prominent disclosure", opening with Play's sentence pattern
("sigcord collects location data to enable … even when the app is closed
or not in use"), then who gets it, Open-Meteo and OpenFreeMap, the
notification, and what saying no means. It takes a tap on Continue; back
or Not now is a no. Then the system's "Allow all the time" (Android 11+
sends the person to Settings for it; iOS asks to change to Always). No to
the background still shares: a location foreground service started while
the app is open keeps its access until Android stops the app. Android 9
and older have one grant for both, so there the disclosure comes first,
and no means no sharing. Both Android flavours ask the same way.
`docs/release/google-play.md` quotes the sentence in Play's declaration,
so change them together.
