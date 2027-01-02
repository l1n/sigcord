## The way in (`guild_core::entry`, `linking`, `lib/entry/`, desktop `link.rs`)

From the first screen to a linked account. A tester's first ten minutes used
to be a QR code on a phone that can't look at its own screen.

* **One source.** The steps, their words, which choice comes first and what
  each button does are core's (`entry::screen`). An app keeps where it is
  (`At`) and what it knows (`Facts`: Signal is on this phone, a tablet, the
  demo is offered) and draws what it's given. So the phone and the computer
  can't say different things, and the tests of the words are core's.
* **One question, by what's at hand.** "Which other screen do you have
  here?" A computer with sigcord is first, since the code pops up there by
  itself; a tablet, or a phone without Signal, starts with "My Signal is on
  another phone". "Only this phone" says why that can't work, which is
  Signal's rule and a good one.
* **"Open Signal"** opens Signal with a link of the right shape that isn't a
  code (`OPENS_LINKED_DEVICES`). Signal answers any such link with a warning
  and a button to its linked devices. Neither app offers a way straight to
  its camera. We say beforehand that it will warn, and that this code is
  ours. Without Signal on the phone we say that instead, with where to get
  it. This was read in both apps' sources (Android 8.40.2) and never tried
  in the real ones.
* **The look** is one for every theme, coral on cream or near black as the
  device is light or dark: nobody has picked a theme yet. Someone who linked
  before sees the app's own opening screen, in their theme.
* **A small or zoomed window** (zoom.md) has one column, the code before
  its steps, and leaves out the picture that moves, as a phone's screen
  does where the steps need the room.
* **Beside the old Android app** the first screen welcomes them back
  instead, and says what linking first is for (`Old`; updates.md, The move).
* **What went wrong** is one of a few things someone can do something about
  (`linking::Trouble`), each a step with its own words. Signal's and the
  library's words for it are in the debug log only.
* **An account without a phone number** can't be linked yet, and the screen
  says so (`Trouble::NoNumber`). Signal's server takes them, and
  Signal-Android 8.40.2 has the screens for it, switched off while they're
  unfinished. Such an account has no PNI either, and no keys for one.
  libsignal-service and presage take both for granted, down to what they keep
  on disk (`RegistrationData`), so it's better done there, once such accounts
  exist to try it on. Then we also declare `optionalPhoneNumber`, without
  which the server refuses the link.
* **No silent wait.** A code that doesn't come says what it waits for after
  5 seconds, and what to do after 30 (`lib/slow_wait.dart`). A button that
  can't do its thing says why.

### A code lives 90 seconds

Signal's server closes a code's connection 90 seconds after it opened,
scanned or not. Nothing makes it longer, but an account's codes don't
exclude each other. So `linking::codes` shows a new one every 30 seconds and
goes on listening to the old ones until their own end: whatever was
photographed has a minute left. That took splitting presage's linking in two
(third_party/presage/SIGCORD-PATCH.md, Linking).

* The time left is for the code in the photo, not the newest one. A screen
  reader hears it three times and at the end, not every second
  (`entry::countdown`).
* "I have the photo" pressed just after a change means the code before it:
  the one they photographed.
* What's sent somewhere is a brand new code, so it has its whole time.
* The iPhone stops an app in the background within seconds, and Signal then
  drops the code. We ask iOS for time while Signal is in front, 25 of the 30
  seconds there are, as it ends an app that's late (`Linking.swift`). Coming
  back to a code that ran out, we take it away and ask for a new one, while
  core listens to the old ones on: the phone's yes may be among what came.

### A computer shows the code

sigcord on the phone sends its code to Note to Self through Signal's own
sharing, as text with the picture (the iPhone's sheet takes only text), and
the computer opens it large at once (`Change::LinkCode`). A notification
says so if the window isn't in front; the window doesn't jump forward.

**Only a code this account sent to its own Note to Self is ever drawn or
opened**, and only while it's good (`link_code::drawable`). Getting someone
to scan your code is how accounts are taken over, which is why Signal links
by camera alone. Core decides, not the app, and the card says "Didn't just
do this? Then don't scan it". The code's end travels in the text
(`&until=`), since a message doesn't say how old its code was; it can only
make a code's time shorter.

### The pictures that move

How a code gets from one screen to Signal's camera is easier seen than read.
Core makes each picture once (`entry::moving`): paths, and where every part
is in each of its frames, 30 a second for 6 to 10 seconds. The phone's
`CustomPainter` and the desktop's canvas only draw, so they can't differ.

* No words are in the picture: the line under it is the phase's (`says`),
  and a screen reader gets one description and no news each time round.
* It starts at the phase the person is at: with the photo taken, it doesn't
  show taking it again.
* With Reduce Motion it stands still on the frame that says each phase best,
  and a tap goes to the next.
* It asks for no frames when nobody can see it: scrolled away, another
  screen over it, the app or window in the background.

### Trying it without an account

`{"mode": "link_demo"}` starts guild-ffi with nothing linked and codes that
link nothing; `link_demo` then plays the phone that scans them
(`integration_test/link_test.dart`). guild-presage's `offline.rs` runs the
real linking against a stand-in server.
