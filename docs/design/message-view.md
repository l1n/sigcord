## The message view (`views/message.rs`, `engine/message_actions.rs`, `rich.rs`, `media::kind`, `lib/message_view.dart`)

A message row is drawn the same on the desktop and the phone because both
draw one view of it, `MessageView`, and decide nothing themselves. Each app
once had its own rules, and they drifted: the phone offered Edit on a
photo's caption (an edit carries text alone, so it would have gone out
without the photo) and Create thread where we couldn't post; both offered
Pin while timed out; a link ended in a different place on each; the phone
lit "@Night" inside "@Nightly" and only in the role's own case, and
neither lit "@here" (it came to them as "everyone"); a file called
`clip.mp4` was a video on the phone and a file on the desktop. Core now
says, on the view, and holds to it.

* **What we may do: `actions`.** `can_reply`, `can_edit`, `can_delete`,
  `can_pin`, `can_thread`, `can_report`, `can_react`, decided per message
  for the one looking (`Engine::message_actions`). The apps show what's
  allowed and nothing else, and core refuses the rest:
  - Reply: where we may post (`can_send`), as the composer it goes in is
    open only there. Both apps offered it everywhere, so a reply could be
    started in an archived thread, or while timed out, with nowhere to go.
  - Edit: our own text only. Not a message with files, a sticker, a poll,
    view-once media, Signal's special content, a call, or a webhook's or
    followed channel's post we only carried. `edit_message` checks the
    same (`Engine::may_edit`). In a thread too, as Discord allows. A
    picture or files pasted into an edit wait to go as a new message
    instead, and core says so (DESIGN.md, Pasting pictures).
  - Delete: ours, or anyone's as an admin of the Signal group (moderators
    are, after reconciliation). `Client::can_delete` is the same rule.
  - Pin: anyone in the chat, but not while timed out (a timeout holds
    everything but reading; `pin` refuses it too).
  - Create thread: where we may post (`can_send`: joined, allowed, not
    timed out, rules and onboarding done, an announcement channel's
    admins), in a server's text or announcement channel, once per message,
    never view-once, never inside a thread.
  - Report: someone else's message in a server, not a webhook's (it has
    no member behind it). A crosspost can be: its carrier is reported.
  - React: the chat's `can_react`. With it off a reaction chip does
    nothing, not even take ours back: a timeout holds that too, and
    `react` refuses it.
  - Save a GIF (`save_gifs`): the attachments that can be kept as
    favourites (`media::saveable_gif`), each one, never view-once media.
    The computer stars each; the phone's sheet has a Save for each. The
    phone offered the first GIF alone, by a rule of its own.
  None at all for a deleted message, a call, an ephemeral answer (ours
  alone) or one still sending (its strip has Cancel, Retry and Delete).
  An archived thread is read-only until someone who manages it unarchives
  it (its composer is closed on both apps), so in its view
  (`views::message::read_only`) nothing takes a reply, a reaction or an
  edit, root included, as Discord has it. Delete, Pin and Report stay:
  taking a message back or moderating it doesn't wait for an unarchive.
  The root in the channel is the channel's, and keeps its actions but
  Reply: a reply to a root lands in its thread, so core refuses it too.
  Posting and reacting are one rule (`Engine::channel_rights` for a
  server channel, `group_rights` for a plain group or 1:1 chat), used by
  `channels_view`'s `can_send` and `can_react`, these actions and a
  notification's Reply, so the composer, the menu and the notification
  never disagree; a stage test checks them under a timeout.
* **Grouping: `grouped`.** One rule for a channel and a thread: under the
  one before, by the same author through the same webhook, both or
  neither imported, neither a call nor a crosspost, not a reply, within
  five minutes. A mention of us doesn't break it (Discord's). In a thread
  the first reply starts afresh under the root, and a reply to the root
  loses its quote of it (it says so by being there). The apps still
  break a group at a line they draw above a message (NEW, the end of
  shared history).
* **Big emoji: `jumbo`.** Nothing but 1 to 27 emoji and space, none of
  them under a spoiler (Discord's).
* **Links and group mentions are spans.** `rich::render` marks each web
  link (`Span::link`) and each @everyone, @here and @Role that counted
  (`Span::group`, its place in `group_mentions`), outside code. Links are
  Discord's: `http(s)://` up to a space, `<` or `>`, without the
  punctuation that ends a sentence, or a closing bracket it didn't open.
  Group mentions use the matcher that decides who's notified
  (`Manifest::group_mention_ranges`): the longest name wins, so
  "@Night Shift" is never "@Night" too, any case, and none in code, which
  neither notifies nor lights up.
* **Which edge a line starts at: `right_to_left`.** An answer for each line
  of a text with Arabic or Hebrew in it, and empty for all others
  ([right-to-left.md](right-to-left.md)).
* **Files: `kind`.** Each attachment's JSON has `voice`, `gif` (Signal's
  looping video), `video`, `picture` or `file` (`media::kind`): by its
  type and Signal's flags, never its name. A picture is what every app
  can draw (PNG, JPEG, GIF, WebP, BMP); HEIC is a file on both.
* **Words.** The view-once bubble's label (`OnceView::label`), a link
  card's site and title (`host`, `display_title`: the link when it has no
  title), a select menu's rule and how many it takes (`rule`,
  `max_picks`), the sending strip's words and figures (`SendingView`'s
  `label`, `percent` and `bytes_label`) and the typing line
  (`typing_line`, through `sg_pure` on the phone) all come from core.
* **Avatars.** A message's avatar is its author's own, coloured by
  account (`fmt::avatar_index`) as everywhere else; a role's colour is
  the name's (Discord's), never the avatar's.

The fields ride on the views the apps already ask for (`messages`,
`thread_messages`); the extra JSON is added as they're written, so what's
stored and sent is unchanged.
