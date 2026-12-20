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
v2.78.1 (AGPL-3.0, as this project is) with that signaling: RingRTC's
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
requests to `*.signal.org` trust exactly Signal's two roots (the one in use
and its 2026 successor, as libsignal-service trusts both), never the
system's, so no other CA can vouch for Signal; other hosts (the tests' fake
call server) keep the system's trust. The roots' one copy is
`crates/guild-calls/certs` (where they come from, and their fingerprints);
the desktop builds them in (`guild-calls/src/tls.rs`, a reqwest client of
its own), Android has them as assets (`SignalTls.kt`, an `SSLContext` for
those hosts), iOS as resources (`SignalTls.swift`, the session's server
trust check with them as the only anchors). Hostnames are still checked.

**Video and screen share.** The app captures (a camera, or GPUI's screen
capture on macOS) and hands frames to `push_frame` (BGRA is swapped to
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
credential as RingRTC sends it, for the right room). A link made here keeps
its admin passkey for this run only.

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
(`CallEvent::MutedBy`).

**One call state.** The calls we're in are `calls::GroupCallState`, for
both apps: the group call, its stage, the rings coming in, and a 1:1
call (`direct`, calls/direct.rs). Engine events and button presses go
in (`on_event`, `on_input`), with what the call can't know (whom we've
blocked, Do Not Disturb), and `CallAction`s come out for the app to do.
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
1:1 call only rings us declines it. Mute and Deafen are a 1:1 call's
once we've placed or answered it. Why it ended stays 2 s, or 5 s for
bad news (missed, no answer, busy, failed), on both apps. The words are
core's (`calls::words`): the status ("Calling…", "Ringing…",
"Connected · 0:42"), why it ended, and the ring's notification (a 1:1
call: who, "Incoming voice call"; a group's: where, "Ada is calling
you"). The phones' native code plays the ringtone only when core's
state says (`IncomingCall`, `Ringing`), and stops it as a call ends.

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
draw into, so Reactions is greyed out and says to turn the camera on.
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
the desktop and Android build RingRTC from `third_party/ringrtc`: v2.78.1
with a small patch, marked `sigcord:` and kept as `sigcord.patch`, applied
to the desktop workspace through `[patch]` and taken by
`third_party/ringrtc-android/build.sh` for Android (`SIGCORD-PATCH.md` says
how to carry it to a new version). A 1:1 call keeps its Deafen (`Call::set_deafened`),
so answering doesn't turn playout on; a group call's client keeps its own
(`set_deafened`), so people joining don't, and leaving clears it. Playout
is WebRTC's whole audio output, so nothing of the call plays; audio still
arrives and is decoded, so others' talking levels should still show. Only
RingRTC's Rust is patched: the WebRTC under it is still Signal's prebuilt
one, from the same cache. guild-calls holds the app's Deafen until RingRTC
has made the call or client. On Android, the patch adds
`CallManager.setDeafened` (the active 1:1 call) and `GroupCall.setDeafened`
(group and call link calls) to RingRTC's Java API, each through JNI to the
same Rust calls, and `RtcEngine.kt` holds the flag the same way. Each call
starts heard: the phone's Dart undeafens before it asks for a call, so a
Deafen pressed while it fetches keys or credentials still counts. iOS
switches WebRTC's audio off, as CallKit's hold does, and leaves out others'
levels meanwhile, since they come from what plays.

**Calls on phones.** The phone runs Signal's own RingRTC, and the
Rust side only carries signaling. Android uses `ringrtc-android`
(`RtcEngine.kt`, `Calls.kt`) built from RingRTC v2.78.1's source with
Signal's prebuilt WebRTC, arm64 only, by
`third_party/ringrtc-android/build.sh`, and carries the same patch as
the desktop. Its Java API is Signal's 2.78.0 AAR's plus Deafen's two
methods; `sigcord.ringrtc.local=false` in the app's `gradle.properties`
brings Signal's AAR back, but the app no longer compiles against it.
iOS uses SignalRingRTC 2.78.0 as a local Swift package
(`RtcEngine.swift`, `Calls.swift`), whose binaries
`mobile/fetch-ringrtc-ios.sh` downloads and checks. Both speak the
same `signal_guilds/calls` channel, with JSON both ways, so Dart has
one `RingRtcCallService`. The bridge's demo calls emit events in the
same shapes, so the UI can't tell the two apart. Each platform has a
self-test: two CallManagers in one process call each other. On
Android it connects. In the iOS simulator it runs signaling only, so
it doesn't trigger macOS's local-network prompt. Audio switches on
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
SignalRingRTC's iOS API has no way to mark us presenting or sharing
the screen, so others see the share as our camera's video. In 1:1
calls a gate keeps RingRTC from opening the camera while the screen
goes instead. The socket, wire format and scaling are tested on the
Mac (`swift test` in `ios/ScreenShare`). The share is built but
untested on a device. The self-tests send a four-colour test pattern across the
loopback call and check its size and corners. The demo, tests and
screenshots never open a real camera.

We never answer a call message on the phone's behalf. As in Signal, someone
whose message request we haven't accepted can't ring us. A line ringing for over a
minute with no word reads as missed. Call lines never go into history answers.
