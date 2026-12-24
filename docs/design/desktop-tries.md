# Tried in the running app (`real_input.rs`, `app/nav_probe.rs`, shots 91 to 96)

The key routing, the back-and-forward history, the NEW line and the
reply jump all had unit tests, and still nobody had pressed the keys in a
window. Pressing them found what the tests couldn't: ⌘E opened the emoji
picker, whose search box takes the keyboard, and from there ⌘E routed as
"another field" and did nothing (`keys.rs`, `KeyState::picker`); and
"Original message was deleted" floated over the unread bar
(`unread.rs`, `notes_top`). Pasting a file manager's copied files on
Linux put their paths in the message, since GPUI's Linux clipboard never
asked for the files' list (`third_party/gpui-pre-linux`). And a voice
message's notification named its file, where Signal's says "Voice
message" (core's `preview`). Shots 91 to 94 are those tries, kept so they
run again: `./dev shots --only '91*'` on a Mac, `./dev linux shots` and
`./dev windows shots` on the build server.

## Sent as the OS sends a person's

Each try sends real input to the window, then reads back what a person
would see (`nav_probe.rs`: the open chat, what has the keyboard, the bar,
the NEW line, a flash, a note), polling until it shows or 3 s pass. Every
try logs `SGTRY ok` or `SGTRY FAIL` with what the window showed, and each
part ends with a count and a last picture (`91z-keys-tried` and so on),
so asking for that picture plays every try.

- **Linux**: XTEST through `xdotool`, to Xvfb. The X server delivers the
  keys and buttons to GPUI's X11 event loop exactly as a keyboard's and a
  mouse's: xkb turns key codes into keys, buttons 8 and 9 are back and
  forward.
- **Windows**: `SendInput`, under Wine. Wine queues it as hardware input
  for the window in front, and GPUI gets WM_KEYDOWN, WM_XBUTTONDOWN and
  the rest from its message loop.
- **Mac**: NSEvents made with a US keyboard's key codes and modifier
  flags, given to GPUI's view as AppKit would: modifiers as flagsChanged,
  ⌘ and Ctrl keys as key equivalents first, then keyDown. GPUI parses them
  as it parses a keyboard's (its keyCode and layout lookup, the IME's turn
  for keys without text). The window server isn't used: that would type
  into whatever the person has in front of them on their own Mac. The
  side buttons are AppKit's own event for "other" buttons with the button
  number a mouse's driver sets (3 back, 4 forward).

## The clipboard and sound

Paste (93) puts things on the system clipboard as other programs do,
then presses Ctrl+V: on Linux an X selection owner on a connection of its
own answering each request (a browser's Copy Image, a bitmap, a file
manager's copied files), on Windows the Win32 clipboard (PNG with a DIB,
a DIB alone, CF_HDROP, text). Never on a Mac: its pasteboard is the
person's own, so 93 isn't one of the Mac's states.

Sound (94) clicks a voice message's Play and has a group call ring, with
sounds on (shots otherwise keep quiet). On the build server
`apps/desktop/sound-sink.sh` gives the run a private PulseAudio whose only
output is a null sink, records that sink, and writes when it wasn't
silent and how loud (`build/out/linux-shots/sound.txt`, beside the WAV);
the app logs `SGSOUND` times in the same clock, give or take parec's
50 ms. Wine plays through it too (winepulse). A Mac plays nothing in
shots: the clock runs alone.

Videos (96) are told by their colours: the test video is red, green, blue
and white, a second each, so each pixel read back from the window says which
second is drawn, to hold against where the player says it is
(docs/design/desktop-video.md). Its tone goes to the same null sink, and
`SGSOUND` lines say when each second began. A Mac plays the same video with
its sound track taken out.

## Not covered

Wayland (no compositor on the server), real Windows, a real desktop's
sound devices, input methods and keyboard layouts other than a US one,
and the Mac's window server path (what a real keyboard goes through
before AppKit).
