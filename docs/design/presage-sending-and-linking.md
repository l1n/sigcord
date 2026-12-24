## Sending to groups on presage (`guild-presage/src/group_send.rs`)

presage sends a group message to each member in turn: no sender keys and no
multi-recipient send, so a channel with 40 people is 40 sends. Each goes
sealed (sealed sender) when presage has the member's profile key, and in the
open otherwise. Signal limits open sends to people an account hasn't talked
with: past that it answers with a spam check (a captcha) or a rate limit, and
presage fails the whole send on the first such answer, though earlier members
already have it.

A newly linked device has profile keys only for the contacts the phone
synced, so in a server's channels most sends went in the open. Signal's apps
take a member's key from the group's member list when they have none of
their own; before each group send we do the same, once per group revision. A
key presage already has (from the person) is never replaced.

What else keeps a send from hanging or failing quietly:

- Typing indicators go to every member too. They used to be waited on, on
  the same serial worker the app sends through, every five seconds while
  typing, so a message in a big group queued behind whole fan-outs. Now the
  backend answers at once and sends in the background: one at a time, never
  while a message is going, cancelled by any message, and not at all when
  typing indicators are off in Signal's settings. presage has no send lock,
  and two sends encrypting for the same person at once can use the same
  message counter, so one wouldn't decrypt; a cancelled typing indicator
  only leaves a counter unused, which Signal tolerates.
- A send that takes far longer than its group's size explains (45 s plus 2 s
  a member, at most 10 minutes) is given up with an error; libsignal's gRPC
  sends have no deadline of their own.
- Each failure becomes words saying what to do (a rate limit and when to
  try again, an unlinked device, no connection, a changed safety number),
  which the app shows on the message that failed. Signal's spam check
  comes back as the challenge itself, which the app answers with Verify
  (see DESIGN.md, Spam checks).
- Each step logs a line: a short group tag (from its id, never its key),
  member and sealed counts, keys filled in, timings and an error kind. Never a
  message, a name or a number; error text is stripped of anything id-like.

## What a linked device restores (`restore.rs`, `chats.rs`, `transfer.rs`)

A linked device gets no message history from Signal's servers. What it can
have, and where from:

- **Storage service** (always): contacts, groups, pins, folders, the
  archive, and who we accepted ("profile sharing", `whitelisted` in the
  record). Pinned 1:1 chats show at once, with no messages, as on Desktop;
  an accepted person's chat is never a message request.
- **The phone's transfer** (when the phone offers it at linking): every
  chat's messages. A 1:1 chat shows even when none of its messages are kept
  here (all disappeared, or only chat updates), and pinned ones even without
  any. The phone's profile keys and the names it showed (nickname, address
  book, then profile) fill in what presage lacks, so those chats aren't
  nameless and sends to those people go sealed.
- **Reactions and link previews** come with their messages, as Signal
  Desktop takes them: each person's latest reaction (ours too), and a
  preview's URL, title and description. They ride inside the message they
  belong to, so a message left out (gone, or in a chat we can't have)
  takes its own with it, and nothing lands on another. A reaction from
  someone the archive doesn't name by ACI, or that isn't one emoji, is
  counted and dropped, as live. One that came live before the transfer
  landed is newer and stays. A preview's image comes only when the phone
  sent it (the same transit-tier fetch as attachments); one it didn't
  could only fail, so the preview shows without it. A preview's date isn't
  kept: our previews have none, live either.
- **When.** Linking is over once Signal has registered this device; the
  storage service is read after that, in the background and timed in the
  log (it took 84 s on one phone, all of it looking like a link that
  hadn't worked). A `link-setup` file beside the store has it read again at
  the next start if it was cut short.
- **Not restored**: 1:1 chats with no messages, not pinned and no transfer
  (Signal Desktop doesn't list those either; the person is a contact to start
  a chat with), and chats with someone known only by number: a recipient
  frame with no ACI (an SMS thread, or a PNI from a request they never
  answered). Our 1:1 chats are named by the peer's ACI, and the phone has
  none for them to give. Anyone the frame gives an ACI is a chat like any
  other, number, PNI or unregistered since. Group changes and safety-number
  changes aren't lines in our chats live either (a new safety number is a
  banner), so the transfer leaves them out too.

Each step logs counts only (contacts, with profile keys, groups, pinned and
accepted chats, chats and messages from the transfer), so a shared log says
what came back.
