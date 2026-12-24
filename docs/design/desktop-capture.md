## Our camera and screen on a desktop (`guild_core::capture`, `webcam.rs`, `screen_share.rs`, `app/own_video.rs`)

What we send in a call is the same on every desktop: the camera at
1280×720 or the nearest it has, 30 a second, our own preview mirrored and
what's sent not. Core says which camera, which of its modes and every
sentence for when there's no picture (`capture.rs`). A system only lists
its cameras and gives frames. With several, the check in Settings has a
button for each, and the choice stays on this computer (`camera.json`);
until there is one it's the system's first, which on a Mac is macOS's own
default.

All three work alike above the system (`webcam.rs`):

- Nothing is asked of a camera, not even its name, before the person turns
  theirs on. That's why the list appears only once the check has run.
- One open camera serves the call and the check, since most can be opened
  only once. It closes when the last of them lets go: turned off, the call
  ended, Settings closed, or the app quitting, for which the app's quit
  hook holds the view (closing the window quits, and the view would have
  gone by then).
- One in use is tried again for a second and a half (ours may still be
  closing), then it says so. One that goes (unplugged) or gives nothing
  for six seconds is turned off, and says why: in the call's note, or in
  the check's box.
- The others hear that our video is on at its first frame, so a camera
  that can't open is no blink to them.
- Frames are unpacked by us (`webcam/unpack.rs`: NV12, YUYV, I420, BGRx and
  JPEG), the same code on Linux and Windows, so there's no codec of the system's to be
  missing. The bytes are the device's: sizes are checked against how many
  there are, and a frame cut short is passed over. JPEG goes through
  `zune-jpeg`, the Rust decoder GPUI's pictures use.

**macOS** is AVFoundation (`webcam/avfoundation.rs`), which unpacks its
frames itself. macOS asks the person about the camera the first time;
nothing is asked of a camera until they've said yes, and a no is said
where the picture would have been (`System::access`). A camera pulled out
is heard of from its notification, and looked for too while no frame
comes. AVFoundation lists cameras by an old call: the new one wants the
kinds of camera by name, and naming those newer than macOS 12, the oldest
we run on, would keep the app from starting there.

**Linux** reads V4L2 (`/dev/video*`), not PipeWire's camera portal. A
camera's device file is there on any Linux; the portal needs PipeWire, its
session manager and a desktop's portal running, and what it adds is a
permission for sandboxed apps, which ours isn't. What that leaves out:
laptops whose camera has no plain V4L2 picture (Intel's IPU6 and other
MIPI sensors), which only libcamera reads, through PipeWire. They'd be a
second `System` in `webcam.rs`. An account the device file doesn't let in
hears about the "video" group.

**Windows** reads Media Foundation, loaded when a camera is asked for and
never linked: Windows' N editions don't have it, and a program that links
it doesn't start there. The camera switches in Settings › Privacy &
security › Camera are read first (`windows_privacy.rs`).

## Sharing the screen (`screen_share.rs`)

At most 15 frames a second and no bigger than 1920×1080, the pointer in
the picture and no sound. The system's own dialog asks which screen or
window, where it has one; else our picker does. The camera
goes on while the dialog is up; the first frame of the screen takes its
place. A still screen's last frame goes again twice a second, for whoever
joins later, and each time while a reaction floats up it: systems send one
only when something changes. The system's Stop button, and what's shared
going away, end it with a note in core's words. Quitting closes it, with
the camera.

## Single windows in our own picker

Windows, and X11 without a portal, list windows after the screens. A
system only says what it sees (`SeenWindow`); core decides which count,
their order and the words (`capture/share_list.rs`), so both lists are
alike. Left out: sigcord's own (a second sigcord's too), minimised ones,
those not drawn anywhere (cloaked on Windows, on another workspace on X11),
tool windows, panels and menus, and any without a title. The frontmost
comes first. Another program writes the title, so it's cut to one line and
loses what would turn text round. The app's name is under it: X11's class,
or the program's file on Windows. A lone screen still goes out at once if
there's no window to pick.

**Only that window, whatever's over it.** Each system gives a window's own
picture, not the part of the screen it's on. Where neither could, no window
would be offered.

- **Windows.Graphics.Capture** (`CreateForWindow`), as for a screen.
- **PrintWindow**, where only GDI works (Windows before 1903, Wine): the
  window draws itself into our bitmap. Offering no windows there was the
  other choice. We took this one since it can't show another window, and
  since it's the only way Wine can try the rest. Its price: the program
  draws itself up to 15 times a second, one that draws with the graphics
  card can come out black, and a hung one is passed over. Copying from the
  screen was never a choice: what's over the window would be in it.
- **X11's Composite extension** keeps the window's picture apart. Without
  it, or Damage, the picker has screens only. One trap: a new picture
  *starts as a copy of the screen there*, others' windows included, until
  the program draws. That's at the share's start, at each new size and on
  coming back from minimised. We count what's been drawn since (Damage). It
  waits half a second for all of it, and then what's still missing is sent
  black.

A window's number is used again once it's closed, so its process is
checked too before it's opened. The pointer is in the picture only while
it's on the window. Menus and dialogs that are windows of their own aren't
in it. The picture follows the window's size. Minimised, the last picture
goes on; closed, the share ends with core's words, as on a Mac.

A GTK program that draws its own shadow has it in its X11 window, so it
comes with a dark edge.

## Sharing the screen on a Mac (`screen_share/mac.rs`)

**From macOS 14, macOS's own picker** (`SCContentSharingPicker`,
`screen_share/screen_capture_kit.rs`), for a screen or a single window.
The other way was windows in our own picker, and here it would be worse: to
list them an app needs Screen Recording, which shows it every window's
name and lets it read them all, for good, and from macOS 15 macOS asks
about that again every month. With macOS's picker we see only what was
picked, no permission is asked for, and it comes with pictures of the
windows. It's also what Linux's portal does, so the two share their flow.
Signal Desktop uses it too, from macOS 15, and its own list before.

**Before 14**, our own picker of whole screens, and macOS asks for Screen
Recording the first time. No windows there: we run on macOS 12 and later,
but have no such Mac to try more on.

The frames are ScreenCaptureKit's, asked for by us: GPUI's own capture
gives screens only and never says that one ended. The stream's delegate
says when the Stop button in the menu bar was pressed, and from macOS 15.2
when the shared window closed. On 14.0 to 15.1 a closed window ends the
share only if macOS stops the stream for it, which its documentation
doesn't say. A window is drawn in a part of its buffer once it changes
shape, and only that part is read, as on Linux.

Another screen or window is another share (`allowsChangingSelectedContent`
is off), as on Linux.

## Sharing the screen on Linux

Two ways, tried in this order:

- **The desktop's portal** (`screen_share/portal.rs`,
  `org.freedesktop.portal.ScreenCast`), the only way under Wayland. The
  desktop's own dialog asks which screen or window, and nothing of either
  exists for us before the person answers; Cancel says nothing. The
  desktop's own Stop button (the session's `Closed`), the portal or
  PipeWire going away, and what's shared closing all end the share, with a
  note. A grant is never kept: `persist_mode` 0 and no restore token, so
  the next share asks again. Hanging up while the dialog is up takes it
  away.
- **The X server** (`screen_share/x11.rs`), on an X11 desktop with no
  portal, or without PipeWire. Any X11 program may read the screen, so our
  own picker asks which one, or which window. The
  picture comes through shared memory where the server is this computer's.
  Never under Wayland, whose X server shows black.

The portal offers windows as well as screens. A window comes as a part of its buffer (PipeWire's crop), and only
that part is read.

The frames come through PipeWire (`screen_share/pipewire.rs`). Its library
is loaded when a share is asked for, not linked, so the app starts and
calls on a desktop without it, and says it's missing in core's words. Its
functions and structures are written out by hand, and the little of its
data format we need (`spa.rs`). We ask for shared memory, which GNOME, KDE
and wlroots all offer; reading graphics memory would take a GPU context.
PipeWire runs streams that aren't real-time one round behind
(`node.async`), so a frame would only reach us with the one after it; ours
says no to that, or a still screen's picture would never come. `zed-scap`, GPUI's own capture on Linux, wasn't used: as
GPUI builds it, it reads X11 only, and its Wayland half links PipeWire.

## Sharing the screen on Windows (`screen_share/windows_screens.rs`)

Our own picker lists the screens and windows, as on X11: Windows asks nobody
when a desktop program reads the screen. The same 15 a second, size,
pointer and no sound. Two ways:

- **Windows.Graphics.Capture**, from Windows 10 1903. It reads the graphics
  card's picture, so video and games are in it, and Windows draws its
  yellow border round the screen, which we leave on: it's how the person
  sees they're sharing.
- **GDI** where that's missing or fails (older Windows, Wine): the screen's
  picture copied, and the pointer drawn on it by us.

DXGI duplication was left out: it does what the first does, without the
border, and stops at each change of resolution or full-screen game.

A screen that goes (unplugged) ends the share with core's words.

## Tests

Neither the tests nor the shots touch a real device. Linux's cameras are
a library (`stand-ins/cameras.c`) that answers for `/dev/video*` as
drivers do, loaded into a copy of the test program; it's in C against the
kernel's header, so our own reading of that header is checked too.
Windows' is a media source of our own behind the system's source reader
(Wine's, on the build server). Its screen share reads Wine's own desktop
through GDI, with a window of four colours on it. Wine has no
Windows.Graphics.Capture, so for that way only what reads its pictures (a
Direct3D texture) is tried, on one of our own: that it takes a window at
all, follows its size and hears it close is untried until somebody uses it
on a real Windows. Both cameras give a picture with a colour in each
corner, so the tests and shots 97 tell by colour that it arrived, whole
and the right way round.

A Mac's camera and screen are tried only from stand-ins for the system
(`webcam/made_up.rs`, `screen_share/mac/stand_in.rs`), since the Mac that
builds this is somebody's: its camera, its screen and its permissions are
theirs. In a test build the real ones can't be reached at all. What reads
AVFoundation's and ScreenCaptureKit's own objects is given frames, errors
and notifications made in the tests. So untried until somebody uses it:
macOS's picker itself, a real camera pulled out, the Stop button, and a
shared window closing.

On Linux sharing is tried against a portal of our own on a private D-Bus, whose
frames come through a real PipeWire with nothing else on it, from a small
compositor's stand-in (`stand-ins/compositor.c`, against PipeWire's own
headers). It needs `pipewire` and a C compiler. X11's is read from the
tests' Xvfb.

Single windows are tried there too, with windows of the tests' own under a
magenta one that must never show: resized, minimised, in a window manager's
frame, slow to draw, closed. Xvfb has no window manager and no compositor.
Under Wine it's PrintWindow (which copies what the window last drew, where
Windows has the window draw), on a window of the tests' own under another,
and on Wine's Notepad, which is also what the list and a share's end are
tried on.

`a_real_desktop`, an ignored test, is for a desktop that's
really there. It has passed on sway without a display, with wlroots'
portal and WirePlumber (December 2026), which is how `node.async` was
found. Once in several runs wlroots' first frame went before we were
listening, and then the picture comes with the screen's next change; a
desktop in use has one at once, if only the pointer. GNOME, KDE, a real
camera and a real Windows are untried.
