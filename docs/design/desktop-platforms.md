# Desktop on Linux and Windows (`places.rs`, `sound.rs`, `dock.rs`, `guild_core::desktop_os`)

The desktop app is one GPUI app for macOS, Linux and Windows. GPUI draws
with Metal on a Mac, Vulkan through wgpu on Linux (X11 or Wayland) and
Direct3D 11 on Windows, so the app's views, its logic in guild-core and its
tests are the same everywhere. What differs is only what the OS does
differently, each in a small `cfg` split beside the code that uses it. The
Mac build is unchanged by any of it.

## What each platform does

| Piece | macOS | Linux | Windows | Where |
|---|---|---|---|---|
| Data and cache folders | `~/Library/Application Support`, `~/Library/Caches` | `$XDG_DATA_HOME`, `$XDG_CACHE_HOME` | `%APPDATA%`, `%LOCALAPPDATA%\…\cache` | `places.rs` |
| The app's folders are this account's alone | Library already is; ours too | ours are made so at start (0700): a home folder may be open to others | AppData already is | `places.rs` |
| Linked device's name | "sigcord on" the Mac's name (`scutil`) | the pretty hostname (`/etc/machine-info`), else the hostname | `COMPUTERNAME` | `places.rs` |
| Notifications | our own (UserNotifications), with Reply, Mark As Read and the sender's photo | our own (org.freedesktop.Notifications over D-Bus), the same, as far as the desktop's server goes | our own (toasts), the same | `app/notify.rs`, `app/notify/` |
| The key to encrypted files | the Secure Enclave; the login keychain once signed by a team | the Secret Service | DPAPI | `crates/guild-keystore`, encryption-at-rest.md |
| Unread count | the Dock badge | the window title, "(3) sigcord" | the window title | `dock.rs` |
| Closing the window | hides it; the Dock brings it back | quits | quits | `main.rs` |
| Shortcuts | ⌘ | Ctrl (Ctrl+Q quits) | Ctrl | `app/keys.rs`, `main.rs` |
| Sounds (call tones, the soundboard) | `afplay` | `pw-play`, `paplay` or `aplay`, the first there | `PlaySound` | `sound.rs` |
| Playing voice messages | `afplay`, the file itself | core's WAV of it through `pw-play`, `paplay` or `aplay` | core's WAV of it through waveOut, our own player | `app/voice.rs`, `sound.rs`, `voice_play` |
| Recording voice messages | `AVAudioRecorder`, AAC as the phone's | cpal (ALSA's default device), AAC by core (`voice_m4a`) | cpal (WASAPI), AAC by core | `app/voice_rec/` |
| Reduce Motion | the Mac's setting | GNOME's `enable-animations` | client-area animations off | `app/burst.rs` |
| 12- or 24-hour clock | the Mac's setting | the locale's `LC_TIME` | the locale's time format | `local_time.rs` |
| Pasting pictures and files | GPUI's reader, plus a file copied in Finder | GPUI's reader (image targets first), files from our copy of it | GPUI's reader (PNG, GIF, JPEG, DIB, Explorer's files) | `app/paste.rs`, `third_party/gpui-pre-linux` |
| Videos and video GIFs | our AVFoundation player | core's player, its sound through cpal (ALSA's default device) | core's player, its sound through cpal (WASAPI) | `player.rs`, `app/playback.rs`, `video_play`; see Videos on Linux and Windows |
| Our camera | AVFoundation | V4L2 | Media Foundation | `webcam.rs`, `app/own_video.rs`; see desktop-capture.md |
| Sharing our screen | macOS's own picker from macOS 14, else ours, and ScreenCaptureKit | the desktop's portal through PipeWire, else the X server | our picker, then Windows.Graphics.Capture, else GDI | `screen_share.rs`, `app/own_video.rs`, `app/video.rs`; see desktop-capture.md |
| Sharing our location | CoreLocation | GeoClue | Windows' location service (Geolocator) | `friend_map/location*.rs` |
| Battery (for the friend map) | IOKit | `/sys/class/power_supply` | `GetSystemPowerStatus` | `friend_map/location.rs`, `battery.rs` |
| Calls (presage build) | RingRTC | RingRTC: Signal ships Linux's WebRTC | RingRTC, with Signal's WebRTC for Windows; see windows-calls.md | `main.rs` |
| Updates | signed zips of sigcord.app posted in the update group | signed zips of the app's folder, the files its manifest lists swapped one by one (the person's own beside them stay put) | the same | `updates/`, `guild_core::updates` |
| Idle time (for an update's restart) | the HID system's count | the X server's (XScreenSaver); unknown under Wayland, so busy | `GetLastInputInfo` | `updates/idle.rs` |
| `./dev shots` pictures | GPUI renders off screen | read back from the X server (Xvfb) | GPUI renders off screen (Direct3D; under Wine on the build server) | `shots.rs` |

GPUI's Linux clipboard readers (X11 and Wayland) asked only for pictures
and text, so a file manager's copied files pasted as their paths, where
Finder's and Explorer's attach. Our copy (`third_party/gpui-pre-linux`,
its `SIGCORD-PATCH.md`) reads the files' list first.

Closing quits on Linux and Windows because GPUI's `hide` does nothing
there: a hidden window could never come back, and the app would run on
unseen. The title carries the count because neither has a badge every
desktop shows (Unity's launcher API reaches only some docks; Windows'
taskbar overlay is a later job).

## Saying what's missing (`guild_core::desktop_os`)

A button that does nothing is worse than one that says why. Each feature a
platform lacks has one sentence in core, named after the build ("Camera
isn't in the Linux build yet."), and the app shows it where the feature
would be: Share Screen in a call, and where a call would start. No build
lacks anything now (December 2026), so nothing says it. A new gap is a `Feature`
in core, not a string in the app, so a future phone or web client says the
same.

## Notifications on Linux and Windows (`app/notify/own.rs`, `linux.rs`, `toast.rs`)

GPUI posts notifications on both, but on Linux can't take one back, and on
neither has a typed reply or a picture. So, as on the Mac
(scale-and-storage.md, Mark read and Reply on notifications), we post them
ourselves, here all of them: a chat's, a ring's, an event's, the friend
map's, an update's. GPUI posts none, and has one small patch, for a click
under Wayland (below).

What's the same everywhere is said once. Core gives the words, the tag and
the fold (`notify_fold`), and the buttons, their order and what a press
asks for (`notify_buttons::chat`, `press`); `notify.rs` acts on it: Mark
As Read reads the chat, a typed reply goes through the outbox and then
reads it, a click opens the chat, and a chat's goes once it's read, here or
on another device (notifications.md, Read somewhere else). A message request shows the sender's initials, and their photo
isn't even fetched. All are silent, as the Mac's (a call has its own
ringing). `Center` hands posts and withdrawals to the system in order; a
chat seen while its picture was still being fetched (up to 3 s) isn't
posted after all. One the system can't show appears in our own window, as
a bare Mac binary's do.

- **Linux.** The spec leaves much to each desktop's server, so it's asked
  (`GetCapabilities`, again when another takes its place) and gets only
  what it can show. Reply is typed in the notification where the server
  says `inline-reply` (KDE Plasma), else it's a button that opens the chat
  with the composer ready (GNOME has no typed reply for these). The body
  is escaped where the server reads markup, since other people write it,
  and sent as it is where it doesn't. The picture goes as pixels in the
  message (`image-data`), so no file is written. We keep the server's
  number for each tag, to replace it and to close it, also where one whose
  time is up counts as closed but stays in the server's list (KDE's). Numbers that aren't
  ours are ignored: servers may tell every app of every press. Quitting
  closes ours, since nothing could answer their buttons. On Wayland the
  server's `ActivationToken` lets the window come forward for a click
  (`third_party/gpui-pre-linux`, its `SIGCORD-PATCH.md`).
- **Windows.** A toast is XML with a text box, core's buttons and the
  picture, under a tag and group, so a newer one takes its place and
  either can be removed, from the screen and from Windows' list. The
  picture must be a file for as long as the toast is up: each is a PNG in
  the cache folder's `notification-photos`, deleted with its toast
  (read, replaced, pressed or swept away), and all when we quit. A
  leftover from a crash goes at a later start, after an hour. A press
  comes back by the toast's own event while it's on screen, and through
  COM once it's in the list: we answer for the class our app id names
  (`CustomActivator`), and its `LocalServer32` starts us if we aren't
  running, as a click on the Mac's does. Both can tell of one press, so
  each toast is numbered and its first press counts. The keys are the
  person's own (`HKCU`), written at each start.

Tried on the build server. Linux: against a stand-in server on a private
D-Bus (`notify/linux/tests.rs`, and the whole app in `own_ui_tests.rs`),
and by hand (December 2026) the demo with two real servers, dunst 1.13 on
Xvfb and mako 1.11 on a headless sway, where a click brought the window
forward from another workspace. GNOME's and KDE's own are untried; the
typed reply has met only the stand-in. Windows: under Wine only as far as
Wine goes, which is COM's way back and the registry keys. Wine has no
toasts, so the XML is checked by reading it back, and how one looks, its
box, its picture and its removal are untried until real Windows.

## Location on Linux and Windows (`friend_map/location_linux.rs`, `location_windows.rs`)

The friend map decides when to look, how often and what's sent; the
platform gives a position or a reason there's none (friend-map.md,
Location capture). As on the Mac, nothing is asked of the system before
the map asks for a location, which is only once the person has chosen this
computer to share from. Until then there's no connection to GeoClue, and
Windows hasn't been asked for access.

Each reason is core's (`friend_map::no_location`: switched off, a no, no
agent, no service, no position), and says that nothing is shared, because
our phone has stopped sending by then. It stands where the map says who's
sending. A reason that can pass is looked at again each minute; a no
stands until they stop and share again.

- **Linux** asks GeoClue (the system bus's `org.freedesktop.GeoClue2`),
  naming itself with the bundle id. Since GeoClue 2.5 (2018) its agent asks
  the person only for sandboxed apps; for one like ours the desktop's
  location switch decides, so our own button is the question. Every no is
  one D-Bus error, told apart by its text (`why_denied`). With no agent on
  the desktop GeoClue never answers at all, so after 10 s we say so, and
  still take the answer when it comes. We always ask for its best: asked
  for less it moves some positions kilometres off at random, and how
  coarse a location goes out is core's to decide.
- **Windows** asks `Geolocator.RequestAccessAsync`, which goes by
  Settings › Privacy & security › Location (and asks the person the first
  time on Windows 11 24H2). A no with a switch off there is "switched
  off"; while it is, Windows isn't asked again, as that could put its
  question up each minute.

Linux's is tested against a stand-in GeoClue on a private D-Bus, and by
hand (December 2026) against GeoClue 2.8.2 itself with a made-up place
and a stand-in agent, on a bus of its own with no network: no service, no
agent, the switch off, on and off again, a place and a move
(`a_real_geoclue`, an ignored test, is our side of it). That's how the
unanswered call and the moved positions were found. No real desktop's
agent yet. Windows' is tested with a stand-in service; Wine's Geolocator
is a stub, so there the map says there's none, and real Windows is
untried.

## Building them (`./dev linux`, `./dev windows`, `scripts/desktop-port.sh`)

Both build on the Linux build server, not the Mac. `./dev` sends the
working tree (a git archive, so ignored files stay home) and builds at
nice 10 with at most six jobs, waiting while the server is busy, because
other services live there. Each build, test and demo runs in a systemd scope
that may take 10 GB of memory (`niced`): one without a limit left the server
2.8 of its 31 GB. Temporary files go to `~/.cache/sigcord/tmp`, emptied at
each start, since `/tmp` there is memory too; only the X server's, Wine's and
D-Bus' sockets stay in `/tmp`, whose places aren't ours to choose. The server's Rust is our own
rustup under `~/sigcord`, pinned to `rust-toolchain.toml`, never the
system's.

- `./dev linux shots --only …` runs the demo under Xvfb with Mesa's CPU
  Vulkan (lavapipe), a private D-Bus and a private HOME, and fetches the
  pictures. GPUI's Linux windows can't render off screen, so `shots.rs`
  reads the window back from the X server. Its sound server is its own
  (`apps/desktop/sound-sink.sh`); a video's sound reaches it through
  ALSA's PulseAudio plugin (the server's `alsa-plugins` package).
- `./dev linux test` runs the desktop tests `./dev test-all` runs
  (guild-desktop and guild-map, GPUI's test platform), under Xvfb. The
  Mac updater's tests that make, sign and open real `.app` bundles
  (`codesign`, `ditto`, `open`) are ignored off the Mac.
- `./dev windows build` cross-compiles `guild-desktop.exe` for
  Microsoft's target (`x86_64-pc-windows-msvc`) with clang-cl and lld-link
  (windows-calls.md, which also says why no longer MinGW).
- `./dev windows shots --only …` builds it with `screenshot` and runs the
  demo under Wine on Xvfb, in a Wine prefix beside the build, and fetches
  the pictures. GPUI's Direct3D renderer draws each state off screen, as a
  Mac's does, here through Wine's wined3d on Mesa.
- `./dev windows test` builds the same tests as `linux test` and
  runs them under Wine on Xvfb (GPUI's test platform, so no window
  and no Direct3D; ALSA's null device stands in for a sound card, so the
  voice player's test plays). The updater's tests that need Unix (file
  modes, a link, a shell script waiting on a process) are left out there.
  `--calls` runs guild-calls' loopback calls: RingRTC and WebRTC with a
  made-up network between two of them.

The server runs one of these at a time. Each command holds a lock there
(`flock` on `~/sigcord/desktop-port/lock`) from sending its tree to
fetching its last picture, and a second one waits, saying whose run it
waits for; `status` shows who holds it. Without it, one worktree's send
replaced the source another's tests were compiling, and that run passed
on the wrong tree. A folder per checkout would have let them run side by
side, but a target per checkout grows to 22 GB each on a disk with 68 GB
free (December 2026), one target for several source folders builds our
own crates once for each and still shares their final binary, the Wine
prefix is one (`wineserver -k` ends every Wine program in it), and two
builds at once would double the load on a machine other services use.
Under one lock the target stays warm: only the files that differ between
two trees are rebuilt. The lock is held by an ssh session that lasts as
long as the command, so it goes when the command ends, however it ends.
The command's other sessions (send, run, fetches) share that session's
connection: the server refuses a sixth new ssh connection from one
address in 30 s, and a command that opened one per step went over it as
soon as two started at once. At the end each command checks that the
server's source is still the tree it sent (`src/.tree` names the send)
and fails if not, so a send that skipped the lock can't pass silently.

GPUI compiles its Direct3D shaders with Microsoft's `fxc.exe` at build
time, and only on Windows: a cross build gets empty placeholders (debug)
or stops (release) unless `GPUI_SHADERS_DIR` names compiled ones.
`./dev windows build` compiles them with vkd3d's HLSL compiler (the same
entry points and shader model 4.1), so both build.

Under Wine the window draws through our copy of GPUI's Windows platform
(`third_party/gpui-pre-windows`, its `SIGCORD-PATCH.md`). Wine 11 lacks
four things GPUI used: looking a font up by family in a font set (every
font failed, so GPUI panicked on its first text), a line's trailing
spaces in the runs it draws (words in messages ran together), and
DirectComposition and Direct Manipulation (without them no window opened). The
patch falls back where each is missing and leaves Windows' own path as
it was. The prefix gets the server's free DejaVu and Liberation fonts,
standing in for Segoe UI, Consolas, Arial and Courier New through Wine's
font replacements. Toasts don't show under Wine (it has no WinRT toasts
or XML), so there they show in the window (below).

Windows gives a program's first thread 1 MB of stack, the Mac and Linux 8.
That thread draws, and GPUI lays out by recursion: a debug build ran out in
the settings and just ended. `apps/desktop/build.rs` asks the linker for 8
there too, and `./dev windows shots` prints what the program got ("its
stack"). Wine's debugger hung on that crash until the run's timeout, so the
pictures run without it: when the app dies, the run fails at once and says
which picture it was at.
What only a real Windows machine shows is still untried: DirectComposition,
touchpad gestures, Windows' own fonts, toasts.

## Real Signal on Windows

`./dev windows build --presage` builds with real Signal and
calls. Three things are its own:

- **Calls** (`guild-calls`: RingRTC, WebRTC, cubeb) are why it's built for
  Microsoft's target (windows-calls.md).
- **SQLCipher** gets its AES from an OpenSSL we build with it
  (`openssl-src`, Apache-2.0), as on Android: Windows has no CommonCrypto.
  Its names are changed, because WebRTC brings BoringSSL.
- **GPUI's screen capture** is the Mac's here, but the feature is named on
  `gpui-pre-macos`, which on every OS turns on GPUI's own and with it
  `zed-scap`. Its Windows side doesn't compile (it's written against an
  older `windows-capture` than the one Cargo resolves), and nothing used
  it, so Windows leaves that crate out.

If the calling engine doesn't start, the app is as it is on signal-cli,
on every desktop. A call
that comes in rings the phone as always; here its line in the chat says
"Answer on your phone" (or "Join on your phone", for a group's), and a
minute later, or once they hang up, that it was missed. The call's own
messages have no one listening and are dropped (`Client::call_signal`).
`app/calls/no_engine_tests.rs` plays that through.

- `./dev windows run --link` starts the release build under Wine with no
  account, twice, as far as the link code Signal gives it, closes it and
  checks that it ends by itself. The code is never scanned.
- `./dev windows test --presage` runs guild-presage's offline tests under
  Wine. `tests/encrypted_store.rs` is the store's: written with a key, it
  isn't SQLite to look at, opens again with that key, and with no other.

The app itself keeps its store encrypted, with a key DPAPI wraps
(encryption-at-rest.md).

What stops the app before it has a window (the store won't open, it's
already running) shows in a message box on Windows, whose release build
has no terminal to print to.

## Ending under Wine (`wine_exit.rs`)

Under Wine the app ends itself with TerminateProcess once main's own
cleanup is done, rather than returning into ExitProcess. Wine's
ExitProcess stops the other threads with SIGQUIT, each unwinding from
wherever it was, then calls glibc's `exit`, which runs the Linux
libraries' exit handlers. wined3d's thread can be inside Mesa then,
compiling a GL program and holding the lock of its glibc malloc arena.
What runs as it unwinds (a Mesa destructor, or glibc's own thread
cleanup) frees into that arena and waits for the lock forever, and so
does the first exit handler that frees memory there. Half a second later
wineserver kills the app, which exits 137 instead of 0: `./dev windows
shots` failed that way about one run in 20 (December 2026).
TerminateProcess on ourselves goes straight to `_exit`, with no handlers
to wait for. On Windows itself main still returns as before.

## Packaging and updates

Linux and Windows update as the Mac does, from the same group with the
same key (docs/design/updates.md, Linux and Windows from the same group).
The package is the app's folder, `sigcord/`, zipped: the program,
Twemoji, the cutout model and `sigcord-build.json`, the manifest that
says what Info.plist says on a Mac and lists every file in the package.
It runs wherever it's unzipped, with no installer and no admin, and an
update moves only the files listed, so whatever else is in or beside
that folder stays. `./dev linux package` and `./dev windows
package` build it; `apps/desktop/publish-update-desktop.sh` signs it and
prints the post. Linux's zipped to 89 MiB (December 2026: a 209 MB
program with its symbols, the 44 MB model, 16 MB of Twemoji), under
Signal's 100 MiB for an attachment, which the script checks; stripping
the program's symbols is the room left if it grows.

Not done: a `.desktop` file and icon on Linux (launchers don't list the
folder, and notifications have only the sender's picture), a Start menu shortcut on
Windows, Authenticode (SmartScreen warns once per build; our Ed25519
check is what an update trusts, as with the Mac's ad-hoc signature), and
store packages (Flatpak, `.deb`), which would update through their store
and only say a newer build exists, as iOS does.
