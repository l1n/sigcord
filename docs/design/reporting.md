## Reporting (`report.rs`, `client/reports.rs`, `client/report_spam.rs`, `engine/report_spam.rs`, guild-presage `report_spam.rs` and `spam_token.rs`, guild-ffi `reports.rs`, `app/reports.rs`, `lib/reports.dart`)

Two kinds of report, as in the apps they copy. Discord's Report message
and Report member go to the server's moderators. Signal's Report spam
goes to Signal.

### To the server's moderators

Discord's reports go to Discord's Trust & Safety team. A sigcord server
has no company behind it, so a report goes to the people who run the
server. Those are its **moderators**: the owner and anyone whose roles
can kick, ban or time out. Report message is in a message's menu (the
flag on desktop's hover bar, the message sheet on phones). Report is in a
member's menu, card and sheet. Both ask why: spam or scam, harassment,
hate speech, sexual content involving a minor, self-harm or suicide,
violence or threats, or something else. A note is optional.

* **Who sees it, said first.** The form names the moderators it will
  reach: "Goes to Night Owls' moderators: Ada. They'll see the message,
  your reason and note, and that you sent it. No one else gets it: not
  the channel, not Signal, not sigcord's developers." Moderators who use
  only Signal's own app are counted and named as missed. With no one to
  reach, the form says so and won't send.
* **Not anonymous.** Signal tells the receiving app who sent each
  message, so a report can't hide its sender. The form says so rather
  than pretending otherwise.
* **The wire.** A report is one of our app payloads
  (`Backend::send_app_payload`, as the friend map's; see DESIGN.md,
  Friend map). It rides in the padding of a 1:1 NullMessage to each
  moderator, end to end encrypted, and Signal's apps drop it unseen:
  `"sgrpt1" | u16 length (big-endian) | JSON | zeros`, padded to 1, 4 or
  16 KB. The JSON is `{"t":"r", id, server, reason, note?, member,
  message?: {group, sent_at, channel, quote?, files?}, at, to}`. When a
  moderator deals with a report, `{"t":"x", server, id, action, at}` goes
  to the other moderators in `to` and to their own other devices. The
  first resolution wins.
* **Why not the manifest or a channel.** The control group and AutoMod's
  alert channel reach everyone in them, including people on Signal's own
  app and members who aren't moderators. A report must reach the
  moderators alone, so it goes 1:1. A new message type in the control
  group would have needed a new wire format anyway.
* **What travels.** The message's text, cut to 1000 characters, and how
  many files it had. Files never go. A view-once message goes without its
  text. The note is cut to 500 characters. The report links the message
  by group and time, so Jump and Delete work where the moderator has it.
* **Who may send.** A member may report a message in a server channel,
  not their own, that's still there, or report a member. Not yourself,
  and not someone who isn't a member. A message report goes only to
  moderators who can read its channel (the owner always can). Five a
  minute from one person at most.
* **Who keeps one.** The receiving app checks the report against its own
  copy of the manifest. It keeps the report only if it is a moderator
  there now, the report names it in `to`, the sender is a member and not
  the person reported, and the channel exists and it may read it. Reports
  from blocked people are dropped. The same `(sender, id)` is kept once.
  At most 20 open reports from one person are kept, and 500 reports in
  all (`reports.json`). A member who stops being a moderator sees none:
  the list is read through the same check.
* **What moderators do.** Reports (desktop: the server menu; phones: the
  server sheet, with a count of open ones) lists them, open first, newest
  first. The actions are Jump, Delete message (needs Signal group admin
  of the channel, as any delete of someone else's message does), Time out
  (an hour), Kick, Ban and Dismiss. Each is offered only when this
  moderator may do it under the manifest's rules (the permission, and
  ranking above them). The other moderators see "Kicked by Ada". Core
  gives each action its label and question (`ReportView::actions`), so
  both apps ask the same: Kick and Ban the member menu's own questions,
  and Time out, Kick and Ban a Reason box, which goes to the audit log
  as from the member menu. Delete asks with no reason: deleting a message
  for everyone isn't a manifest change, so nothing would carry one. A
  question's button is red where core says (`Confirm::danger`): Delete,
  Kick and Ban; not Time out, which ends by itself (as Discord's).

**Sexual content involving a minor** points the reporter beyond the
server too. The form shows NCMEC's CyberTipline (report.cybertip.org,
1-800-843-5678), INHOPE's hotlines (inhope.org), not to save or forward
the content, and Signal's Report spam and support.signal.org. It shows
them as text, not links. Moderators see the same text with the report.
**Self-harm** shows 988 and findahelpline.com.

### Signal's Report spam

Signal's apps offer Report spam on a message request and in a chat's
menu. Ours does the same, on a request's bar and in the menu of a 1:1
chat or plain group (not Note to Self), with Report spam and block beside
it. Where it shows is core's `ChannelView::can_report_spam`.

* **The request**, as Signal's apps make it: `POST
  /v1/messages/report/{sender ACI}/{server GUID}`, body `{"token":
  <base64 reporting token, or null>}`. One request goes for each of up to
  three of the sender's newest messages in that chat, as Signal's apps
  send. The GUID is the id Signal's server gave the
  envelope. Messages now keep it (`MessageMeta`/`StoredMessage`
  `server_guid`), for others' messages only. Nothing that was said goes,
  and Signal can't read it anyway. The dialog says exactly that.
* **Whom.** In a 1:1 chat, the other person. In a group, whoever added
  us, as Signal's apps report it (`Backend::group_inviter`). Report spam
  and block blocks that person with the block we already have.
* **The reporting token.** Signal's server puts a `report_spam_token` on
  some envelopes (1:1 sends, sealed or not, when its spam checker gives
  one; never group sends). Signal-Android keeps the latest per sender,
  once it has opened the envelope, and sends it with the report; with
  none, `null`. presage (81815ab) decodes and
  opens envelopes itself and drops the field, and no log line of
  libsignal-service's carries it. tungstenite's does: it logs each frame
  it reads at TRACE, payload in hex, and libsignal-service's websocket
  task runs on the presage thread. So guild-presage's `spam_token.rs`
  makes a subscriber of ours that thread's default, as tap.rs's is while
  the receive stream is polled. It hands everything on to the app's
  subscriber and reads those lines itself: a whole envelope request with
  a token leaves (server GUID, token) waiting, and when presage yields
  that envelope's message, the token goes under its sender, in
  `spam-tokens.json` beside presage's database (ours alone to read, the
  latest for 500 senders). The cost: the `log` crate's level goes to
  TRACE, so every `log` call asks the app's subscriber (which still drops
  it), and tungstenite spells out each received frame in hex. A message
  split over several frames is skipped, and its token with it.
* **Our other devices.** Signal's apps tell them with a
  MessageRequestResponse sync naming the chat: SPAM, or BLOCK_AND_SPAM
  when they also block (`MultiDeviceMessageRequestResponseJob`), sent
  through the session lock (see DESIGN.md, Broken sessions and retry
  receipts) as every send is. So do we (`Backend::spam_reported`). In a
  1:1 chat BLOCK_AND_SPAM is the block too: no Block goes beside it. In a
  group the sync names the group (its 32-byte identifier, our `GroupId`)
  and stays SPAM, because we block whoever added us, not the group (a
  group BLOCK_AND_SPAM would have the phone block a group we're still
  in); that person's block goes as its own Block. One from our other
  devices does here what it does in Signal's apps, less their "reported
  as spam" chat event, which we don't show: BLOCK_AND_SPAM blocks, SPAM
  changes nothing, and one naming a group changes nothing (we don't block
  groups; a group left there reaches us as its own change). A sync that
  fails after a report is logged and the report stands; one that was the
  block fails as the block would.
* **What's different from Signal's apps.** Signal's apps send over their
  authenticated websocket (Signal-Android's `MessageApi.reportSpam`). We
  send the same REST call over HTTPS with this device's credentials, as
  our other REST calls do: presage keeps its websocket to itself, and a
  second identified websocket would displace presage's receiving one.
  Signal's server serves the same request either way. Signal's apps
  block a group (and leave it) for a group's "and block"; ours blocks
  whoever added us.
* **Limits.** presage's copy of a group keeps who invited each *pending*
  member, not who added a full one. So on presage a group shows an
  inviter only while we're still invited; once we're in, there's no one
  to report, and we say so. If this device kept no GUIDs from them (older
  messages, history from the phone), nothing goes to Signal and the app
  says so; "and block" still blocks.
* **Tests.** guild-presage's offline tests build the request through
  `PushService` with made-up credentials and check its method, URL,
  headers and body without sending it. Others write envelopes with and
  without a token as Signal's server frames them, read them with
  tungstenite in a task of their own as libsignal-service does, and check
  the token is kept for the sender once the message is opened, and that
  the app's subscriber saw none of it; and build both syncs, for a person
  and a group, and read them back as our other device would. The mock
  network stamps GUIDs on delivered messages, checks that each one
  reported came to us from that sender, and logs each sync, with a linked
  device that blocks on BLOCK_AND_SPAM. Nothing here has been sent to
  Signal's real server.
