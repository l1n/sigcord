# Screen readers

Someone who can't see the screen should be able to read and send messages,
move between servers, channels and chats, take a call and change settings,
with TalkBack, VoiceOver on an iPhone and, as far as GPUI allows, VoiceOver
on a Mac. Until 2026-12-26 many controls had names, but nobody had gone
through either app the way a screen reader does: Home was read only as its
unread number, a message came in six pieces, and reacting or replying could
only be done by swiping or holding.

## The words (`guild_core::spoken`)

Core writes them, as it writes the words shown (docs/design/shared-logic.md),
so both apps say the same.

- A message is one line: "Ada, 8:55 PM, replying to Grace, “who's up?”, on my
  way, 2 reactions, 👍 2". Who, when, what, then what became of it (edited,
  pinned, not sent). A deleted, hidden or system message says so. Spoilers
  stay "spoiler" until they're asked for, and what a link card, a file or a
  poll adds is in the line too.
- A server, a channel, a folder and a member say their state after their
  name: "Night Owls, 1 mention, unread, muted", "general, text channel".
- What shows only a picture has a name in `Words` ("Show spoilers", "Record
  a voice message"), or, where it's of something, in `spoken::does`:
  "Profile of Ada", "Invite, Linus". A colour is "dark teal", not its hex;
  a chat colour or a wallpaper is its name and what it looks like: "Ember,
  orange to dark red". The wallpaper behind a chat isn't said at all.
- Which messages are said by themselves as they come is `spoken::news`:
  others', at the end of the open chat. When more than three come at once
  (back from a tunnel) only the newest is said.

Left out on purpose: that a message disappears isn't said on each (the chat's
header says it), nor who a message was read by, nor anything a picture only
decorates.

## The phones (`lib/screen_reader.dart`)

- `Said` makes a row one stop in core's words and leaves out what's drawn in
  it. `MessageStop` does it for a message: tapping twice opens its menu, and
  everything a swipe, a hold or a double tap does is a named action (Reply,
  React with 👍, Go to the message replied to, Show spoilers). One that isn't
  sent yet has its strip's buttons as actions instead (Retry, Delete, Verify,
  Cancel upload): which there are is core's (`send_offers.rs`), for the
  strip, the actions and the computer alike.
- What was only behind a hold has an action or a button: a channel's and a
  server's menu, moving a channel or a folder (Move Up, Move Down, in place of
  dragging), recording (tap to start, tap to send, as a tap can't be held).
- Stories and pictures are adjustable: swiping up or down goes to the next.
  A story doesn't move on by itself while a screen reader is on.
- Whether one is on is `accessibleNavigation`. On Android Flutter turns that on
  for anything that reads the tree, a password manager's service or uiautomator
  too, so `ReaderOn` holds it to when touches explore, as TalkBack makes them.
  Without that, those people couldn't drag a channel, and the list lost its
  rows whenever something began to read it.
- What turns up by itself (a message in the open chat or thread, a notice, a
  send that failed) is a live region. Flutter says those on iOS, but on Android
  never tells the phone a node is live, so `SaidAloud` finds the new ones and
  has them announced. An announcement cuts off what TalkBack is saying; Google
  would rather have live regions, so take it out once Flutter has them.
- A button that goes away as it's pressed takes the reader's cursor with it, to
  the top of the screen. Send does (it turns into the microphone), so sending
  puts the cursor on the message box (`readerTo`).
- A slider goes by steps worth a swipe, core's: a colour's hue by 10 of its
  359, and it says "210, blue", not a percentage.
- Developer Mode's ids, where holding is only for them (a thread, a forum
  post, a role), are an action, "Copy ID" (`HeldIds`). With the mode off
  there's neither the action nor the hold, which did nothing.
- A spot on the friend map is picked by holding it. With a screen reader on
  there's a button that picks the one in the middle, where a place or a
  friend gone to stands.
- A tooltip isn't read on top of its button's name (`excludeFromSemantics`).

## The desktop

### What GPUI gives (gpui-kit 0.13, gpui 0.3.16, AccessKit 0.25)

GPUI hands macOS a tree made afresh with each frame. In it is each element
with both an id and a role; its name, value, state (on, selected, open) and
whether it can be pressed or focused come along. Nothing else is there, and
no text drawn as a plain string is.

So the app does the rest:

- `says.rs`: every control drawn by hand gets a name, a role, a stop for Tab
  and, while the keyboard is on it, a line round it, the only change to how
  anything looks. It's drawn only when the last thing used was the keyboard.
  What scrolled away is brought back into sight, which GPUI doesn't do.
  `words` draws text just as `child` does and has it read; inside a button or
  a row `child` is right, since its name says it all.
- Dialogs, buttons with labels, switches and text boxes are gpui-kit's, and
  come with theirs. A text box is called what its empty text says unless it's
  given a name, so one under a label has the label's (`aria_label`).
- A colour being made says what it comes to as a slider moves ("blue to dark
  pink"), from a live region: gpui-kit's sliders tell only their number.
- `popup.rs`: a menu or panel opened from the keyboard takes it, keeps Tab
  inside, closes on Esc and gives the keyboard back to where it was. So does
  one opened with the mouse while macOS says something reads the tree, since
  GPUI makes VoiceOver's press a click of the mouse: a menu would open in
  silence. Window managers and the like read the tree too, and with them the
  one change is where the keyboard is while a menu is open. A person's card
  beside the member list takes it and gives it back, but Tab goes on.
- `app/by_keyboard.rs`: the way round without a mouse (below).
- `app/news.rs`: a new message in the open chat, one of ours that didn't go,
  a notice, a toast (each waits for the end of the sentence) and a call (it
  doesn't). GPUI can't mark what it draws as live, but gpui-kit's
  `LiveRegion` can mark itself, so the words are put for four seconds in one
  that draws nothing.

### Without a mouse

| Key | Does |
|---|---|
| F6, Shift+F6 | next or previous part: a ringing call, servers, channels, messages (at the newest), message box, call or map, side panel |
| Tab, Shift+Tab | next or previous control, a message's own buttons too |
| ↑ ↓ | next or previous control; from a message, the next message |
| ← → | into a message's buttons, links and reactions, and out again; on the edge of the sidebar, the member list, a thread or what a search found, move it |
| Enter, Space | press it |
| Ctrl+Enter on a Mac, Shift+F10 or the menu key | what a right click does |
| Esc | close what's open, then back to the message box |
| any letter | types it in the message box |

A button that goes as it's pressed (Retry, once the message is sent) gives
the keyboard back to its message, and a message that goes (Delete) to the
message box: it was nowhere, and F6 started again from the first part.

A message is one stop. Its buttons show and are stops only while the
keyboard is on it: as stops always there, a chat of fifty messages would be
four hundred presses of Tab, and all of them read. A press of the mouse
leaves the keyboard in the message box, as before.

### What GPUI can't do

Each of these needs a patched GPUI (or AccessKit's macOS adapter), and none
was worth one yet:

- **A menu asked for from VoiceOver** (VO+Shift+M). AccessKit's macOS adapter
  passes on only a press, focus, a new value, a selection and scrolling. It
  would take its `accessibilityPerformShowMenu` and an action in GPUI.
  Ctrl+Enter does it instead.
- **Named actions on a message** (VoiceOver's rotor), as the phones have:
  AccessKit has custom actions, GPUI doesn't pass them. A message's buttons
  are read after it instead.
- **A press on what's out of sight.** GPUI turns VoiceOver's press into a
  click at the control's middle, so what's scrolled away or covered isn't
  pressed. Focus goes there first and scrolls it into sight.
- **Where one is in a list** ("3 of 40"): GPUI can say it, the Mac adapter
  drops it. Only what's drawn is in the tree at all. A chat's messages out
  of sight have something there in their place while a reader is on
  (docs/design/chat-list.md, Screen readers), so they're all there; the
  long lists that draw a screenful at a time (photos and files, stickers) are reached by scrolling.
- **Selected on a plain button.** The Mac adapter has it only for tabs, so
  servers, channels and members are tabs.
- **Headings and landmarks**, for the rotor. The adapter calls a heading
  "Heading", not macOS's "AXHeading", so by its source it would do nothing;
  a section's title is read as text. The parts F6 goes through aren't named
  aloud as they're entered.
- **The browser demo** (docs/design/web.md) has no adapter at all: a canvas,
  silent to a screen reader. The keyboard works there.

## The tests

No screen reader runs in them. They read what the system is handed.

- Core: `tests/it/spoken.rs` goes through every server, channel, member and
  message of the demo, so a kind of message nobody thought of can't come out
  as nothing; the golden vectors hold for both apps.
- Phones: `test/screen_reader.dart` lists each stop of a screen in order,
  with its words, state and actions. `screen_reader_test.dart` opens every
  main screen on core's demo and fails on anything that can be pressed and
  has no name, says it can be pressed and can't, or is read twice.
- Desktop: `clicks_ui_tests/screen_reader.rs` does the same with GPUI's tree
  for some ninety places, and goes about by keyboard alone. With
  `--nocapture` it prints what's read.
- For what no test opens, one test on each side reads the source: a tap
  (`onTap`, `on_click`) with no name fails. One that's rightly silent says why
  in a comment starting `Spoken:`.

Turning VoiceOver on isn't part of any of it: it would talk on someone's own
Mac.

TalkBack can be tried without a person or a sound: the Android emulator has it,
and `./dev emu` runs with no audio. It's worth it, since the tree doesn't show
what the phone does with it: that's how it came out that nothing was said by
itself, and that Send lost the cursor. Turn it on with adb (`settings put
secure enabled_accessibility_services`), read its words from logcat with its
`pref_log_level` at 2 ("Speaking fragment text"), and swipe by writing to the
emulator's touch device as root: `input swipe` goes past TalkBack.

## What only a person can judge

- Whether it's pleasant: how long a line may be before one swipes past it,
  whether time comes too early in it, whether a busy chat talks too much.
- How each reader says emoji, "·", "9+", all-capital headings and times, and
  names in other languages.
- Whether the news interrupts at the right moments, above all in a call,
  where it's heard over people's voices.
- The rotor, braille, and Switch and Voice Control, none of them tried.
- On a Mac, whether the reader wanders from an open menu or panel into what's
  behind it: gpui-kit's dialogs are marked modal, ours aren't.
- On a Mac, whether VoiceOver's own cursor and ours keep together as lists
  scroll, and whether it reads a live region that draws nothing (AccessKit
  says it does).
