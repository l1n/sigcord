# Arabic and Hebrew, and both ways in one line

What people write from right to left, in an app that goes from left to right
(the app itself turned round is in [languages.md](languages.md), From right
to left). Until 2026-12 the desktop drew a message a word at a time in a row
that wraps, so an Arabic sentence had its words in the order of an English
one. The phones laid it out as one text, and still had it from the left:
"שלום!" with its mark before it, a list's dashes at the wrong end, and a
mention in the middle parting a sentence in two that were each in order.

## What Signal does

- **Android** gives each paragraph its own way, by its first letter, and
  starts it at that edge: its text view's default, which the app leaves. A
  name among its own words is a run of its own (`BidiUtil.isolateBidi`).
- **The computer app** takes the first letter of the whole message, with
  mentions, links and emoji left out (`getTextDirection`), and aligns by it.
- **iPhones** align by the language most of it is in.

We do as Android does, on all three, leaving out what the computer app leaves
out: "https://… שלום" is a Hebrew line that begins with a link. That's
Unicode's own rule too (UAX 9, P2 and P3).

## The rules (`guild_core::bidi`, `rich::right_to_left`)

- **Each line by itself.** Its first letter says which edge it starts at and
  which way it goes. One without letters ("(2)", a picture) goes with the
  line before it.
- **A mention, a link, code and an emoji are runs of their own.** What's in
  them doesn't turn what's round them, nor the other way: `owl_count(3)`
  keeps its brackets in an Arabic sentence. Signal knows nothing of code
  here; with it as plain text the brackets come out turned.
- **The order is Unicode's**, from the `unicode-bidi` crate, row by row: where
  a row ends decides what stands on it. So "See … אחרי הצהריים (2)" has its
  "(2)" at the left of the Hebrew, as on Android: a number goes with the
  letters before it, and its brackets with the number.
- **What fits on one row stays at the left edge**, outside a message: a
  name, a preview, a poll's answer, each read its own way. What wraps (a
  toast, a topic, a bio) starts at the right when it's Arabic or Hebrew.
- **A name doesn't turn our words round.** In a notification, the typing
  line, a reply's line, a role's heading and a search's, it's marked as a run
  of its own (`bidi::apart`), and a phrase in another language does so with
  all its parts (`lang.rs`). In English the computer's other phrases that
  begin with a name don't yet; the phones read all of ours from the left
  (`EmojiText.ours`).

`MessageView::right_to_left` has an answer for each line, and is empty for a
message without a letter of those scripts. That's nearly every message, and
it's drawn just as it was: the apps look whether the list is empty and do
nothing else.

## The desktop (`both_ways.rs`, `app/rich.rs`)

Two ways were open.

- *The message as one GPUI text with runs.* GPUI has no pictures, pills or
  buttons inside a text, takes no direction for one, and wrapped it from the
  left (below). Every message would be drawn a new way for the sake of a few.
- *The words as they were, put in order.* Taken. `BothWays` is a wrapping row
  like the other: GPUI lays the pieces out and breaks the rows, and then each
  is moved along its row to where core says. A piece is a word, a space, or
  the marks at a word's end, which are turned here ("(" for ")"), since a
  piece that's only marks has nothing in it to say which way it's read.

The pieces are still drawn one after another as they're read, so Tab and a
screen reader go through the links in the order of the sentence, and a click
meets what it did. Copying takes the message's text, as before; a part of one
can't be selected on the desktop, in any language.

**GPUI's own wrapping** was wrong too, for toasts, topics, link cards, all
text that takes more than one row: it shapes the whole and cuts it by where
the glyphs are, from the left, so the *last* words were on the first row. Our
copy (`third_party/gpui-pre`, `text_system/both_ways.rs`) cuts it as it's
read and shapes each row by itself, and aligns it by its first letter. All
other text goes through what it went through.

**What it costs the rest: nothing that can be measured.** 400 English lines
on an M3 Mac with people's build settings (chat-list.md, Measuring it), the
middle of the runs' middle frames, in milliseconds:

| | channel, before | after | thread, before | after |
|---|---|---|---|---|
| a step of the wheel | 8.4 | 7.9 | 8.0 | 7.9 |
| drawn again | 5.7 | 5.7 | 6.0 | 5.9 |
| a key typed | 5.9 | 5.8 | 9.6 | 9.9 |
| a message came | 7.2 | 6.8 | 6.9 | 7.1 |

Old and new in turn, 3 pairs in the channel and 19 in the thread; the old one
against itself differs as much from run to run. A chat full of Arabic hasn't
been timed.

The box a message is typed in had it right already: gpui-component's goes by
the first letter of what's in it, and the arrow keys with it.

## The phones (`rich.dart`, `emoji.dart`)

Flutter knows Unicode's rules but takes the direction from whoever asks, and
nobody did. A message is now a text for each run of lines that start at the
same edge, with mentions, links and code between Unicode's marks for a run
of its own. `EmojiText`, which draws names, previews and titles, asks core
(`Pure.fromRight`) about a text that has such letters; the message boxes go
by what's typed. Where a message is cut off after a few lines (the inbox,
search) it's one text, by its first line.

## Tests

`bidi/tests.rs` runs 494 of Unicode's own cases (`unicode_cases.txt`), and
the whole file of 91,707 with `SG_BIDI_CASES` naming it. Beside them,
whatever is written is drawn once, in any rows. In the apps:
`clicks_ui_tests/right_to_left.rs` (GPUI's wrapping too, though with a
shaper that knows no right to left: the pictures are what shows that, and
on Linux a test with its own, whose glyphs came in another order: a toast, a
topic or a poll's question from the right was one row there, cut off), and
`mobile/app/test/right_to_left_test.dart`.
Pictures of the same made-up messages: `./dev shots --only '15rtl*'` and
`./dev itest android right_to_left_test.dart`.

## Not done

- The app itself from right to left, for when it speaks Arabic or Hebrew.
- On the computer, names in the rest of our English phrases ("{name} removed
  you"): `tr!` is `format!` in English. It matters where the name comes first.
- Plain `Text` on the phones, where a name isn't drawn by `EmojiText`.
