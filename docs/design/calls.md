## Calls (`BackendEvent::Call`, `guild_core::calls`, `crates/guild-calls`)

Every call is a line in the chat. presage maps a 1:1 `CallMessage` (offer → ringing,
hangup or busy → ended, `HANGUP_ACCEPTED` → answered on another device), a
group's `groupCallUpdate` (one line per era, its id an FNV-1a hash of the era
id) and the phone's `CallEvent` sync (the call log, our own calls included).
Call signaling is also carried whole, for the calling engine:
`BackendEvent::CallSignal` (offer, answer, ICE candidates, busy, hangup with
its kind and device, and group calls' opaque messages, with the sender's
device and the device it's for) reaches `Client::call_signals()`, except
from people we've blocked and offers from message requests we haven't
accepted, and `Client::send_call_signal` sends one as an ordinary Signal
message. presage maps both ways (`mapping::call_signals`,
`call_message_of`); the mock carries them between accounts.

**1:1 calls (desktop, real Signal).** `crates/guild-calls` drives RingRTC
v2.78.2 (AGPL-3.0, as this project is) with that signaling: RingRTC's
`CallManager` and `NativePlatform` on their own thread, signaling out one
message at a time in RingRTC's order, in with both identity keys (the 32 key
bytes after the type byte, as Signal's apps pass them; `Client::call_keys`)
and our device. Media goes only through Signal's relays by default
(`Client::call_relays`, fetched as a call starts), so the other side never
learns our IP address. There's always a video track (off), because the offer
must list video codecs. It's built only into the Signal desktop build, in
the desktop's workspace: `PRESAGE=1 apps/desktop/build.sh` sets `OUTPUT_DIR`
so RingRTC's build fetches Signal's prebuilt, checksummed WebRTC into
`target-signal/webrtc`, and `build.sh test-calls` runs its tests: two mock
accounts call each other over this machine (ring and decline; answer, mute,
deafen, hang up) with no microphone or speaker chosen, so RingRTC opens
neither.
The apps see `guild_core::calls::{CallControl, CallEvent, CallPhase}`; in
demo mode `DemoCalls` acts calls out. Each engine writes the call's line
when it ends (`calls::log_call`), except when another of our devices took
it (the phone logs that).

**Group calls and voice channels.** A group call is RingRTC's group call
client against Signal's call server (`https://sfu.voip.signal.org`). It
needs the group's token from Signal's group server (`GET /v1/groups/token`,
a `GroupExternalCredential` whose token string is the proof; guild-presage
reads it by hand) and each member's ACI encrypted with the group's secret
params (`Client::group_call_auth`; the engine reuses them for five minutes).
RingRTC's own HTTP goes out through reqwest, its group messages (media keys,
rings) as opaque call messages to each member. `peek_group` sees who's in a
call without joining. A **voice channel** (`ChannelKind::Voice`) is an
ordinary open Signal group whose call is the voice room, as Discord's: its
chat is the group's chat, and Signal's apps see a group with a call. RingRTC
lives for the process once started (as in Signal's apps): a group call's own
thread can still be inside WebRTC after it's told to go, so `Calls` never
closes it. Tests run a group join against a fake call server on this machine
(the request must carry the token as RingRTC sends it) and peeks against
404 and 403 answers.

**Signal's roots.** The call server's certificate is from Signal's own root
CA, which no public trust store has, so with the system's trust every peek,
join and call link failed ("Trust anchor for certification path not
found"). Signal's apps pin their servers to that root; so do we. RingRTC's
requests to `*.signal.org` trust exactly Signal's three roots (the one in use
and its two successors of 2026, Ed25519 and ML-DSA-87), never the
system's, so no other CA can vouch for Signal; other hosts (the tests' fake
call server) keep the system's trust. The roots' one copy is
`crates/guild-calls/certs` (where they come from, and their fingerprints);
the desktop builds them in (`guild-calls/src/tls.rs`, a reqwest client of
its own), Android has them as assets (`SignalTls.kt`, an `SSLContext` for
those hosts), iOS as resources (`SignalTls.swift`, the session's server
trust check with them as the only anchors). Hostnames are still checked.

The newest root can't wait until Signal uses it. Signal's server picks its
certificate by the signatures a client offers, and since 4 December 2026 it
can have an ML-DSA one (`BoringSslServerKeyManager`). Our TLS library (rustls
on aws-lc-rs) offers ML-DSA unasked, so without that root we'd be handed a
chain we don't know and couldn't connect at all, though the old one is still
there. libsignal has the root since 0.109.2, and so do Signal's own apps. It
goes for all we ask of Signal, not only calls: presage's connections and the
sidecar's uploads have lists of their own, and a test holds all five to the
same roots (guild-signalcli's `tests/signal_roots.rs`). The Rust ones are
tried against a server here that picks as Signal's does
(`guild-calls/tests/tls/picks_chain.rs`).

On the phones the call server's requests go through the system's TLS, and
only those. Tried on Android 14 and iOS 26.3: both take the newer roots into
their trust without complaint, but offer neither ML-DSA nor Ed25519, so they
get the oldest chain and the newer roots do nothing for them yet. libsignal
can already be told from afar to stop trusting the RSA root, and then the
Ed25519 one. If the call server ever drops its RSA certificate, the phones'
calls need a TLS of our own (rustls, as the rest has).

**Signal's call server.** It answers 400 to any request without a
User-Agent, before it looks at the token (401 once there is one, for a
made-up token: checked against it, unauthenticated, in December 2026). Every
Signal app sends one (Signal-Desktop names itself; Android's and iOS's HTTP
send their platform's), and so do our phones' engines; reqwest sends none
unless told, so every desktop peek and join got 400. The desktop's clients
say `sigcord-desktop/<version>` (`tls::USER_AGENT`), ours rather than a
Signal app's. When the server turns a join away, RingRTC's reason
(`SfuClientFailedToJoin`) doesn't say how, so the desktop's engine adds the
status it saw (`SfuClientFailedToJoin/400`, `calls::refused_reason`) and
logs the server's answer (status, path, the start of its body; never the
request, which has the token). A refusal ends the try with its words
("Couldn't join: Signal's call server refused the request (400)"), and
core's `GroupCallState` holds Join for that group 5 s, doubling to 2 min
while refusals go on: pressing it sooner says why and how long, with no new
RingRTC client and no requests (one implementation, so the phones wait too).
Before, each press made a new client at once, and the old one's token and
members, still on their way from Signal's group server, reached RingRTC
after it had ended ("Group Client not found", three a try); now nothing
reaches a client once it's ended (`Glue::with_client`), and the join's own
token, minutes old, answers RingRTC's asks as it connects. Looks into a
group's call that keep failing back off the same way, from every 30 s to
every 10 minutes (`calls::peek_wait_ms`; the desktop, and the phones'
`PeekPacer`), where before a refused look was asked again every 30 s for
hours. Tests run peeks and joins against a fake call server
(`guild-calls/tests/sfu.rs`: the request as Signal's apps send it, the
refusal's one end, nothing after it) and the token from a libsignal-made
group (guild-presage, `call_auth_from`).

**Video and screen share.** The app captures (a camera or a
screen: desktop-capture.md) and hands frames to `push_frame` (BGRA is swapped to
RGBA); `set_video(on, screen)` turns the track on, marks a screen share
(content hint, `presenting` in group calls, `sharing_screen` in 1:1) and
tells the other side. Remote video comes back through RingRTC's `VideoSink`,
copied out of the decoder at once as upright RGBA, to the app's sink keyed
by `VideoFrom::Peer` (1:1) or `VideoFrom::Device(demux)` (group calls, where
`CallPerson::demux` says whose). In group calls the engine asks the call
server for the video of everyone sending it (screen shares at 1080p, cameras
as tiles). A loopback test sends red BGRA frames and checks they arrive red,
the size sent. Group calls' emoji reactions are RingRTC's (`react`,
`CallEvent::Reactions`). RingRTC drops an answer given before a call rings,
so `accept` holds an early one until it does.

**Call links.** A link (`https://signal.link/call/#key=…`) is a root key
(RingRTC parses and makes them; newer ones carry the server's epoch). The
call server takes a zkgroup presentation, tied to the link's key, of today's
call-link credential: Signal's chat server gives those beside the group
credentials (`callLinkAuthCredentials` in `GET /v1/certificate/auth/group`,
which libsignal-service doesn't read, so guild-presage does). Making a link
takes a one-time create credential for its room (`POST
/v1/call-link/create-auth`). Both are under Signal's *generic* server params
(from Signal-Desktop's production config, as the endorsement key is from its
server params). The proofs are tested offline against params made in the
test; the call server's side against a fake one (the request carries the
credential as RingRTC sends it, for the right room).

A link we made has an admin passkey: without it nobody can ever rename,
delete or run the link, and Signal hands none out again. Core keeps them,
by room, in messages.redb (`client/link_passkeys.rs`), so every app has
them after a restart, they're written as the rest of our data is, and our
own backups carry them to a new device. One is saved before its link is
made: if it can't be, the link isn't. One goes only with its link (below).
Before December
2026 Android kept them in SharedPreferences, iOS in UserDefaults and the
desktop for one run only. The phones move theirs over at each start
(`call_link_keys.dart`): core saves them and reads them back, and only
those that came back the same are dropped from the preferences.

*Those we made.* The list, each link's state, what may be done with it and
every word are core's (`calls/links.rs`, `client/call_links.rs`); the
desktop asks through `CallControl`, the phones through `call_links` with
their own RingRTC in between (`link_start`, the call server, `link_done`).
Beside each passkey core keeps how the link was when last seen, and an open
list asks again about once a minute. Nothing shows as changed before the
call server has said so: a rename turned down leaves the old name, and a
deleted link's passkey goes only with the server's yes, or its word that
there's no such link. A delete refused because someone is in the call (409)
says that. A link can be live, not looked up yet, turned off (Signal's
server can say so, though no app does it), expired, or gone; one that's gone
stays in the list until it's removed, so nobody wonders where it went.
Without its passkey a link says so and offers nothing that can't work. Links
made before core kept the list have a passkey but not their key, which the
room can't give back: they join the list when looked up again.

*Our other devices.* Signal's apps tell each other of a link they made or
changed with a `CallLinkUpdate` sync (root key and passkey, no name), and
keep a `CallLinkRecord` in the storage service, the only place a deletion is
told. guild-presage reads both (`call_link_sync.rs`), so links made on the
phone are in our list, and sends the sync for ours, as Signal Desktop does.
We never write the storage service, so a delete here isn't told: the other
devices find it gone when they next look (Signal's apps treat 404 as
deleted). Another device's word that it deleted a link only makes us look
again: Signal Desktop writes that before the server has agreed. Told of a
link, Signal's phone app puts it in its Calls tab and writes it to the
storage service, where only deleting the link takes it out: so there's one
switch for telling them, `TELL_OTHER_DEVICES`.

*Who gets in.* On a link that needs approval we're `Waiting` until its admin
lets us in (it used to look like joining). As its admin (we joined with the
passkey) the call state has `requests`, who's asking, and lets us answer
them, or remove someone or block them from the call: only then, so the apps
draw nothing for anyone else. These go to the call server inside the call,
not over HTTP. A link's call has no Signal group, so RingRTC hands our media
key to `send_call_message_to_adhoc_group`, with everyone it's for; until
December 2026 every app dropped that, and nobody in a link's call could hear
us. We send it one by one, as RingRTC does for anyone it has no endorsement
for; Signal's apps use the endorsements for one sealed send.

**Stage channels.** `ChannelKind::Stage` is a voice channel where only
the speakers talk. `Manifest::stages` maps each stage to who's on it,
never an empty set. Validation lets moderators (manage_channels or
moderate_members) add or remove anyone, and lets anyone remove
themselves. A rebase merges stage edits person by person, so a
moderator bringing Bo up while Ada steps down keeps both. In the call,
hands are RingRTC's (`raise_hand`, `CallEvent::RaisedHands`).
Enforcement is cooperative but reaches Signal's apps. Our apps keep
listeners muted: a listener joins with the microphone off
(`join_group`'s `muted`, so not a moment of sound goes out), can't
unmute or send video, and a speaker taken down is muted at once. A
moderator's app asks each unmuted listener (`stage_to_mute`) to mute
through RingRTC's remote mute request, which Signal's apps obey, again
every 5 s while they talk. We obey it too, and say who asked
(`CallEvent::MutedBy`). End Stage asks first (`asks::end_stage_confirm`)
and then leaves the call, on both apps: Discord's disconnects everyone,
and we can only take ourselves out.

**One call state.** The calls we're in are `calls::GroupCallState`, for
both apps: the group call, its stage, the rings coming in, and a 1:1
call (`direct`, calls/direct.rs). Engine events and button presses go
in (`on_event`, `on_input`), with what the call can't know (whom we've
blocked, Do Not Disturb, whether a [notification
profile](notification-profiles.md) holds a ring back), and `CallAction`s
come out for the app to do.
The desktop holds it (`app/call_state.rs`); the phone keeps it as JSON
between steps through `sg_pure`'s `call_state` (`calls::door`, which
also reads the bridge's event shapes, since the phone's events come
from Kotlin and Swift), so the two can't drift. Its view says which
card is on top (`card`: a 1:1 call ringing us goes before a group's
ring) and what the ring's notification is for (`notice`). Its choices,
Discord's where Discord has one: a stage's audience sends no video; a
ring from someone blocked never shows (core drops their call signals
too); on Do Not Disturb a ring shows silently, with no ringtone or
notification; a group's ring while we're in another group call shows,
and joining it switches; joining another voice channel leaves ours
first and joins once it's let go (or after 3 s). `people_of` makes one
entry per person from a call's devices (muted only if every device is),
for guild-calls and the phone, and `CallLog` tracks each 1:1 call by id
for its chat line. A 1:1 chat's call button follows
`ChannelView::can_call`: not Note to Self, someone blocked, or a message
request we haven't accepted, as Signal won't call those.

**One call at a time.** Signal has no call waiting, so neither do we. A
1:1 call coming in while another call has us (a 1:1 call placed or
answered, a group call, a switch) is turned away busy: the caller hears
we're on another call and it never rings here (`CallAction::Busy`,
`CallControl::busy`: guild-calls sends busy and drops it, as the phones'
engines already did; RingRTC does so itself for a second 1:1 call). Its
line in the chat says missed at once, on both apps: whichever engine
turns it away sends the busy through core (`Client::send_call_signal`),
which writes the line as it goes (`calls::log_busy`; the demo's
`DemoCalls` does too). The caller sends the busy device no hang-up, so
waiting for one left the ringing line up for its minute; our other
devices do hear the caller's hang-up. A group's ring
during a 1:1 call doesn't show (RingRTC answers it busy). Placing a call
while in one is refused ("You're already in a call."), and joining a
group call from a 1:1 call says to hang up first; joining one while a
1:1 call only rings us declines it, a call link's too
(`CallInput::JoinLink`). An engine lets a call that only rings us give way
the same way: it may have come in while the app asked for the microphone
or the group's credentials, and core turns it away busy as the engine
says it rings, so `busy` also drops it in the engine. The phones' engines
once kept it, and refused the join as "already in a call". Muting or
deafening in that same wait holds, from the call's first sound: the app
tells the engine a call begins (`CallControl::begin`, with the microphone
off for a stage's audience) before it asks for anything, and the engine
keeps that and every Mute and Deafen after it, and starts the call so.
Only `begin` starts them afresh: not a call's end, nor another ringing. Call events and signaling go through
`guild_core::feed`, which never drops one. Mute and Deafen are a 1:1 call's
once we've placed or answered it. Why it ended stays 2 s, or 5 s for
bad news (missed, no answer, busy, failed), on both apps. The words are
core's (`calls::words`): the status ("Calling…", "Ringing…",
"Connected · 0:42"), why it ended, and the ring's notification (a 1:1
call: who, "Incoming voice call"; a group's: where, "Ada is calling
you"). The phones' native code plays the ringtone only when core's
state says (`IncomingCall`, `Ringing`), and stops it as a call ends.
A ring rings once: core keeps the last few that rang (`rung`), so the
same 1:1 call or group ring said again, while it rings or after, neither
rings nor shows. Decline lets a 1:1 call go at once, and one ringing us
runs out after 65 s, missed, should the engine's word never come. The
ring's notification is core's `ring_notice`: one for each ring, by its
key, changed in place. Android takes it down while the app's in front
and puts it back quietly: only its first showing is full screen. A
full-screen intent each time once opened the app under the lock screen,
which paused it at once and put the ring back, twice a second. Call ids
are 64-bit and half are past 2^63, so the JSON the phone keeps between
steps carries them as text: Dart reads bigger numbers as doubles, and a
call log that then failed to read once dropped a call's end, so it rang
on for hours.

**Offers turned away.** An offer RingRTC turns away (too old, while
busy, both calling at once) never began, so it never ends the call we
have. The phones' engines report it with the offer's own id (RingRTC's
Android and iOS events name only the remote, so the offer's id rides on
it), their native code no longer treats it as the call's end, and core
ignores a turned-away offer that has an id. Android's engine once
reported it with the live call's id, so an old copy of the ringing call's
offer, or a second one from the same person, ended a real ring. Only a
call the engine couldn't place ends as `Rejected`, and it has no id yet.

**A ring's notification.** Its tag is the ring's own key, never its
chat's: on the desktop it once shared the chat's tag, so a message could
take its place, and it stayed up after the ring was over. The desktop
posts one for each ring (`ring_note.rs`) and takes each down exactly when
core no longer lists its ring (`GroupCallState::ringing_keys`): answered
or declined here, cancelled, taken on another of our devices, or let go,
as Signal Desktop does. A click opens the call's chat.

**The call over the lock screen.** On Android, as in Signal's own app, a
ring's full-screen intent opens a screen of its own over the keyguard
(`CallScreenActivity`: shown when locked, turning the screen on, in its
own task and out of Recents), never the app: chats, servers and settings
stay behind the lock. It draws core's `calls::screen`
(`GroupCallState::call_screen`, the `call_screen` pure method): who's
calling with Decline and Accept (Join for a group's ring), then the
call's status with Mute, Speaker and Hang Up (Leave for a group), then why
it ended. Dart (`lock_call.dart`) sends it on as it changes, each second
while the timer runs, and does what its buttons say as the app's own
do. "Open sigcord" asks to unlock first (`requestDismissKeyguard`).
Unlocked, a tap on the ring or the call's notification opens the app as
before, and the app in front closes the lock-screen one. iOS wakes only
Signal's own app for calls, so ours rings only while it's open.

**The call screen goes with its call.** The phone app's call screen, and a
group's ring over everything, are up only while the call state has
something for them (`CallRoute`, call_route.dart): the route itself asks,
from the moment it's pushed, each time the calls change. The screen used to,
from its first frame; but the service keeps the app running in the
background, where a ring still pushes the screen and no frame is drawn. So a
call that rang and ended there, its last words already over, opened with
the app on a call with nobody: "Someone", no status, and an End with nothing
to end. The same way a call core refused, or a call link that couldn't be
looked up, left one open: now there's no screen until there's a call. It
takes itself away, never the sheet or menu that's over it, and fades out as
it last was. A missed call is still said where it always was: its line in
the chat, and its notification. And Answer on a group's ring is for that
ring only: one over before its screen was drawn once left the Answer
waiting, and a later ring was joined with nobody asked.

**Soundboard.** Signal has no soundboard, so a sound is a group-call
reaction whose value is the sound's emoji. Our apps play the sound;
Signal's show the emoji. Core synthesizes the seven sounds (sine waves,
noise and envelopes; deterministic, so every app plays the same one),
so there are no recordings to license or ship. The emoji are kept apart
from the reaction bar's.

**Reactions in our video (1:1 calls).** RingRTC's reactions are only
for group calls, so a 1:1 call's reaction is drawn into the video we
send, as Google Meet does. The emoji is Twemoji's picture, never a
font. It rises from the bottom of the picture and fades over 2.5 s.
Whoever we call sees it in any app, with no protocol change. It's drawn
before the frames go two ways, so our preview has it too. Desktop draws
in `our_frames` and `made_up`, just before `push_frame`, rather than in
`guild-calls`, which never sees the preview. The drawing itself is a
pure function (`guild_video_reactions::draw`) over RGBA, BGRA, NV12 or
I420, with each plane's stride and the frame's rotation, in a crate of
its own with no GPUI in it. That way iOS draws with the desktop's
tested code rather than a Swift port: guild-ffi exposes it as C
(`sg_video_reactions_*`), drawing into a pixel buffer's planes in place.
The FFI's clock is the caller's milliseconds, so adding and drawing
agree and the tests needn't sleep. iOS draws in `CameraTee`, in place,
since the camera's buffers are new each frame and only ours. The screen
share's frames are drawn into a copy, because a still screen's last
frame is sent again and must stay clean. Android draws in `LocalVideo`'s
capturer fork (`VideoReactions.kt`), upright for the frame's rotation.
It isn't on the shared code yet: Kotlin would need a JNI entry into
guild-ffi, which exists only in the presage build. Frames go
through untouched unless a reaction is showing. On Android, while one
is, each is read back as I420 and drawn into a copy. That costs a GPU
read per frame for 2.5 s, and a hardware encoder restarts when the
buffer type changes. With both camera and screen off there's nothing to
draw into, so React is greyed out and says to turn the camera on.
That's simpler than an emoji nobody would see. When the button shows
and why it rests is core's (`calls::words::video_react`). Group calls keep
RingRTC's reactions, which Signal's apps already show, so they don't
appear twice. Our preview is mirrored, so the emoji is mirrored there
too: both phones draw it unmirrored and the preview mirrors it.

**Speaking and ringing.** The call engine asks RingRTC for audio levels
every 200 ms. A level of 1000 (out of 32767) counts as talking, and
someone stays talking for 600 ms after their last sound.
`CallEvent::Speaking` is sent only when the set of talkers changes, so
apps redraw rarely. Group rings are RingRTC's. `ring_group` rings the
members of the call we're in, and `decline_ring` declines. The ring
updates come back as one `CallEvent::GroupRing`. A remote mute is
honored with RingRTC's "muted remotely", so the others' apps learn who
asked.

**Mute and Deafen.** Discord's pair: deafening silences the call and
turns the microphone off; undeafening gives the microphone back as it
was. That memory lives once, in `guild_core::calls::MuteState` (the
phone's `mute_state.dart` copies it), and the apps tell the engine only
what changed: `set_muted` for the microphone, `set_deafened` for what we
hear. Deafened is ours alone: Signal's calls carry audio and video muted,
presenting and sharing, but nothing for deafened, so others see us muted
and only we see the crossed headphones. We don't add a field of our own.
`CallControl::can_deafen` hides the button where the engine can't stop
playout. Upstream RingRTC's Rust build keeps playout private to each
connection, and group calls turn it back on themselves as people join, so
every app builds RingRTC from `third_party/ringrtc`: v2.78.2
with a small patch, marked `sigcord:` and kept as `sigcord.patch`, applied
to the desktop workspace through `[patch]` and taken by
`third_party/ringrtc-android/build.sh` and `third_party/ringrtc-ios/build.sh`
for the phones (`SIGCORD-PATCH.md` says how to carry it to a new version). A 1:1 call keeps its Deafen (`Call::set_deafened`),
so answering doesn't turn playout on; a group call's client keeps its own
(`set_deafened`), so people joining don't, and leaving clears it. Playout
is WebRTC's whole audio output, so nothing of the call plays; audio still
arrives and is decoded, so others' talking levels still show. Only
RingRTC's Rust is patched: the WebRTC under it is still Signal's prebuilt
one, from the same cache. guild-calls holds the app's Deafen until RingRTC
has made the call or client. On the phones, the patch adds
`CallManager.setDeafened` (the active 1:1 call) and `GroupCall.setDeafened`
(group and call link calls) to RingRTC's Java and Swift APIs, each through
to the same Rust calls, and `RtcEngine` holds the flag the same way. Each call
starts heard: the phone's Dart undeafens before it asks for a call, so a
Deafen pressed while it fetches keys or credentials still counts. iOS once
switched WebRTC's audio off instead, as CallKit's hold does, and then nobody
showed as talking.

**Calls on phones.** The phone runs Signal's own RingRTC, and the
Rust side only carries signaling. Android uses `ringrtc-android`
(`RtcEngine.kt`, `Calls.kt`) built from RingRTC v2.78.2's source with
Signal's prebuilt WebRTC, arm64 only, by
`third_party/ringrtc-android/build.sh`, and carries the same patch as
the desktop. Its Java API is Signal's 2.78.0 AAR's plus Deafen's two
methods; `sigcord.ringrtc.local=false` in the app's `gradle.properties`
brings Signal's AAR back, but the app no longer compiles against it.
iOS uses the same version and patch as a local Swift package
(`RtcEngine.swift`, `Calls.swift`): RingRTC's Rust built by
`third_party/ringrtc-ios/build.sh`, over Signal's prebuilt WebRTC, which
`mobile/fetch-ringrtc-ios.sh` downloads and checks. Both speak the
same `signal_guilds/calls` channel, with JSON both ways, so Dart has
one `RingRtcCallService`. The bridge's demo calls emit events in the
same shapes, so the UI can't tell the two apart. Each platform has a
self-test: two CallManagers in one process call each other, on the
device's own address (`./dev itest android|ios call_loopback_test.dart`).
Each microphone gives a made-up tone of its own, so the test hears who
hears whom: through connecting, Deafen and mute. Android swaps the samples
under WebRTC's own microphone and speaker code (debug builds only), so
those open as in any call; iOS puts a whole sound device in their place.
A second test joins a group call whose call server is a few lines in the
app: joining, who's there, the media keys and Deafen are real, but media
goes through Signal's server, so no sound or picture crosses. Audio switches on
only once a call connects: RingRTC makes a 1:1 call's microphone
track switched off, and the app turns it on (`setAudioEnable`,
`setLocalAudioEnabled`) when it hears the call connected, unless
muted. Android once missed this, and its 1:1 calls went out silent
until mute was toggled. `muted_by` may lack `by` when the asker
isn't known yet. Video on phones also goes straight
from RingRTC's sinks into Flutter textures: a SurfaceTexture fed by
WebRTC's EglRenderer on Android, and a CVPixelBuffer texture on iOS.
Dart never touches pixels. Each tile asks for video at its own size,
and a presenter's screen at 1080p. The camera is opened only when
someone presses Camera. Android shares the screen through
MediaProjection, under a foreground service of that type. iOS shares
it through a ReplayKit broadcast upload extension
(`ios/ScreenShare`), which Share Screen offers on iOS's broadcast
sheet. The extension passes frames to the app over a Unix socket in
the app group they share. It sends at most 15 fps, each fitted to
1920×1080, with the rotation as metadata and never any audio. The
app feeds them into the call's video source in place of the camera.
Every app says a share is one: `sharing_screen` in 1:1 calls, that and
`presenting` in group calls. Upstream's iOS API can't, so our patch adds
it. On Android, 1:1 calls need `setOutgoingVideoIsScreenShare` too:
`setVideoEnable`'s flag only tells the encoder. In 1:1
calls a gate keeps RingRTC from opening the camera while the screen
goes instead. The socket, wire format and scaling are tested on the
Mac (`swift test` in `ios/ScreenShare`). The share is built but
untested on a device. The self-tests send a four-colour test pattern across the
loopback call (on iOS as a share: a simulator has no camera) and check its
size and corners, and that a share is said to be one. The demo, tests and
screenshots never open a real camera.

We never answer a call message on the phone's behalf. As in Signal, someone
whose message request we haven't accepted can't ring us. A line ringing for over a
minute with no word reads as missed. Call lines never go into history answers.
