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
over its shares and any On My Way trip (`Handoff`). These go to
ourselves, which a NullMessage can't (libsignal-service turns what we
send ourselves into sync messages), so presage sends them in the padding
of a sync message with nothing else in it; Signal's apps have nothing in
it to act on. Only a sync message from our own account with nothing but
padding is read, and only claims and handoffs are taken from it, never a
location. A handoff can be large (one share per friend), so own-device
payloads pad up to 4, 16 or 60 KB. The mock delivers to our other
devices. Backends hand back only bytes with one of our magics
(`is_app_payload`); anything else is Signal's own padding. presage
deletes its stored copy of each one sent, so no location trail builds up in
its database. The mock delivers per device. signal-cli can't send one
(`Unsupported`), and the map says so once.

The cost: libsignal-service sends every message as `urgent`, so each
payload wakes the friend's phones, their official Signal app included,
which decrypts it and throws it away. That's why the rates below are low.

**Rates** (`Timings`, `rate::Caps`):

* A heartbeat every 15 minutes. A move of 200 m (at most once a minute)
  or a change of settings sends at once. Approximate locations go out at
  most every 5 minutes, on their own schedule, so crossing into a new cell
  isn't given away by when it's sent.
* Live: one location every 5 s to a friend while they look at our pin.
  Their "watching" is renewed every 30 s and lapses after 60 s without
  renewal, so a closed app stops it.
* A buzz needs 10 s between buzzes, and at most 20 go out an hour.
* Hard caps on everything sent: 15 a minute and 400 an hour to one friend,
  60 a minute and 1200 an hour in all. "Stop" and a trip's arrival get
  through regardless. Inbound, at most 30 a minute are taken from one
  friend; the rest are dropped. At 12 a minute, live sharing to one friend
  hits the hourly cap after about 33 minutes of watching, and then falls
  back to the heartbeat.

**Privacy model.**

* Per friend: precise; approximate (the centre of a 0.03° grid cell,
  about 3 km, never jittered, so averaging gives nothing away); frozen (a
  fixed spot, with no speed, weather or place); ghost (on the map, no
  location); or off. Each is for an hour, until tomorrow, or until stopped.
  An expiry or a stop sends "Stop", and the friend's map forgets us.
* Place names go only to friends we chose to send them to (precise only).
  Weather is a separate opt-in per friend. It comes from Open-Meteo, asked
  for a point rounded to 0.1°, at most every 30 minutes, and goes out as a
  temperature and a WMO code.
* Payloads are taken only from people we're not blocking who aren't
  message requests, or who already share with us or we with them. A
  stranger can't put themselves on our map.
* Visits, named places, the footprint (zoom-15 tiles we've been in) and
  our own track never leave the device. They're kept in
  `friend-map.json.z` in the data folder, which backups leave out.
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

**Tile pipeline** (`crates/guild-map`). OpenFreeMap's vector tiles,
OpenMapTiles schema: the "liberty" style JSON gives the TileJSON, which
gives the tile URL template. The template is kept for a day, and read
again sooner if tiles start coming back 404 (OpenFreeMap answers any
date with its latest planet, so they don't).
Tiles are fetched only once the map is on, through `Client::map_tile_get`,
which refuses any host but `tiles.openfreemap.org`. On presage that's the
same plain, credential-free `http_get` as GIPHY's, with a generic
User-Agent. It follows a redirect only over https to GIPHY's or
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
structs. `style` turns 27 passes (water, landuse, parks, buildings, countries'
borders, roads by class, rail) into a draw list: fills and lines in tile
units with RRGGBBAA colours, a width and a per-zoom growth, plus up to 40
place and water labels, countries before cities before states (a world
tile has a thousand states). `draw` encodes it in a compact binary form
("SGMT", little-endian). The desktop paints it as GPUI paths; the phones
get it from `sg_map_tile` (freed with `sg_free_bytes`) on a tile isolate,
and a `CustomPainter` draws it. Past zoom 14 (OpenMapTiles' last) the
z14 tile is drawn larger. While a tile loads, its parent's part is drawn
in its place, or its children if those are what's cached. The
credits are always shown, each a link (`source::CREDITS`): OpenMapTiles'
and OpenStreetMap's licences ask for theirs. A friend's weather has
Open-Meteo's under it, as its CC BY 4.0 data asks
(`friend_map::weather::CREDIT`). In a dark theme the map is drawn in night
colours: `style::NIGHT` swaps each of the style's colours for a dark one
(`style::night`; the phones get the table from `map_look`). Pins, rings,
cards, the fog and the On My Way line use the theme's colours. The demo
and tests use recorded fixtures (the style, the TileJSON and four z14
tiles of the Marina in San Francisco, in `crates/guild-map/tests/fixtures`)
and never go online. `guild-presage`'s `live_map.rs` checks what our
requests carry, and, by hand, asks both services about a few landmarks.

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
