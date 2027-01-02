## Spoilers outside their message (`rich/cover.rs`, `message_line.rs`, `app/reply_bar.rs`, `lib/reply_bar.dart`)

In its message a spoiler is covered until you tap it. Its words also got
out in every other place that shows a message's text, as those took the
text without its styles: a quote, a notification on a locked screen, the
row of a forum post. Now `rich::cover` is the one function that makes a
message's text into plain text for somewhere else, for both apps.

* **"■■■■", whatever is under it**, as Signal Desktop does. A cover as long
  as the words would say how long they are. Spoilers that touch are one
  cover, else their number would tell.
* **Where the styles are drawn, the cover is one to tap**: search, pins, the
  inbox of mentions, scheduled messages. Blocks are for plain text only.
* **A message has one line that stands for it** (`MessageView::in_a_line`):
  its text covered, or a word for what it is where there's no text ("Photo",
  "Sticker", a voice message's never its file's name). The apps use it for
  the bar over the box while you reply, the delete question and a new
  thread's name. Its `line` is only set where it's not the `body`.
* **A reply names whom and what on both apps** (`composer::replying`):
  "Replying to **Ada**: owls?", on one line, cut with "…". The phone said
  only whom.
* **A screen reader says "spoiler"** for the blocks (`spoken::aloud`), not
  four squares.

What each place does:

| Place | A spoiler in it |
| --- | --- |
| Quote over a reply, one from Signal's own apps too | ■■■■ (a click goes to the original) |
| Bar over the box while replying, chat and thread | ■■■■ |
| Notifications on every system, and their grouped lines; a reaction's ("to: …"); webhook and bridged posts | ■■■■ |
| A forum post's row, a thread's preview | ■■■■ |
| A new thread's suggested name | left out ("…"), as the name is everyone's to read |
| The delete question (desktop quotes the message) | ■■■■ |
| Search results, pins, inbox of mentions, scheduled messages | covered, to tap |
| A forwarded message, a followed channel's copy of a post | keeps its spoiler |
| A bridged channel's other side | Discord's own spoiler, or ■■■■ from a Fletcher that knows none ([bridges-markdown.md](bridges-markdown.md)) |
| Copied text, editing, the search index, a bot's command on a message, a report to moderators | whole: asked for, or there to be judged |

The chat list, the forward sheet, reminders and the phones' widgets show no
message text at all.
