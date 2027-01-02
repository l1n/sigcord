## History for new members (`history.rs`)

Signal gives a new group member nothing from before they joined. Our app
asks for it instead:

* **Asking:** our app sends a `HistoryRequest` to the control group when
  it joins a channel's group, or when it first learns a server. A newly
  linked device first learns every server it's in, so it asks for all its
  channels at once. The request holds the channels, a request id and a
  fresh X25519 public key. It's rate-limited to once per channel every ten
  minutes. It asks for the latest messages, whatever the asker's clock says.
  Ones it already got through Signal are skipped.
  Whoever lets us into several channels does so one after the other, so
  those are asked for together: 5 s after the last, or 30 s after the first.
  The one that's open doesn't wait.
* **Older pages:** scrolling up past the oldest message sends the same
  request with `before` set to where what we have begins (What's above,
  below).
* **Asking again** (`engine/history_again.rs`): an answer can get lost
  without a word, and nobody says that there's nothing to share. So a
  channel whose history hasn't come is asked for again after 10 minutes, 20
  more and 40 more, a server's channels together, and then no more. Not
  sooner, for an answer may itself wait nearly ten minutes until Signal has
  room for its file (bridges.md, No room on Signal's servers). Opening an
  empty channel asks too: after 10 minutes, or once an hour when we've
  stopped. Where only we ourselves could answer, we ask once. Offline
  nothing is asked, and no try is used up. None of this
  is kept across a restart, after which opening the channel asks at once.
* **Told that there's some:** a bridge says so when a channel's copy is done
  (`HistoryReady`), and everyone in it hears that at once. Each answer is
  sealed for the one who asked, so it's a file of its own to upload; that's
  why each app asks at some time within the next minute. If the open chat
  is among those channels and empty, or is opened meanwhile, it asks at once.
  A channel with a page of newer messages isn't asked for: its latest would
  be nothing new. What's before those is, once it's opened.
  *Not done:* one file for several askers. Ten devices cost ten of the
  places Signal has for an account's uploads, some 75 s of them (one each
  7.5 s on 2027-01-01), so it matters from several dozen apps in a server.
  It would take a random key for the file, wrapped for each asker in a new
  field of the request and the answer, and the bridge uploading the file
  itself, for signal-cli uploads it anew with each message.
* **Asked too soon** (`engine/early_asks.rs`): somebody given a role is let
  into its channels one after the other, and their app asks for each one's
  past at once. The app that's letting them in reads the groups again only
  when it's done with all, so by its own copy they aren't in yet. Such a
  request is kept for ten minutes, if they may read the channel, and looked
  at anew when our copy has changed: only then is it decided whether we
  answer, as for one that has just come. One request's channels go in one
  file, unless a group stays behind the others for a minute.
* **Who answers:** a Signal admin of a channel, or another device of the
  asker's own, and only if the asker is in the channel's group and may see
  it. The owner answers at once. Everyone else waits
  `admin_reconcile_delay`, then skips the channels someone has already
  answered for that request. A channel that's bridged is the bridge's to
  answer for, at once and whoever else has: it has the copied past, and the
  owner's app only what came while it ran. What the bridge can't have is
  what people wrote there before it came. So after its answer the others
  still give theirs, but only from before the bridge's first post, and the
  asker takes both.
* **The answer:** a `HistoryRef` in the control group that names the
  channels it covers, and in `all` those of which nothing's older than
  what's in it: only a bridge says so, of what it carries. Its attachment
  holds up to 200 messages per channel,
  and at most 4,000 in all. They're deflated and encrypted with
  ChaCha20-Poly1305 under an HKDF-SHA256 key from X25519 between a fresh
  answerer key and the request's key, bound to the request id. Each answer
  uses a fresh key pair, so the fixed nonce is safe. From 27 channels on
  the `HistoryRef` takes several messages, and the file goes with the last.
  (Until 2027-01-01 only its first part was sent: nobody who asked for 27
  channels at once got anything, and no log said so. Now a control message
  that has to fit in one is an error if it doesn't, `control::encode_one`,
  and `engine/pieces.rs` logs what came in part.) Other members see that
  the request was answered but can't read it, which matters for role-gated
  channels.
* **Trust:** the history is only as honest as its answerer, so the
  messages are stored with `imported` (who shared them) and shown that
  way. Disappearing, view-once, deleted and imported messages are never
  passed on. Their files are where Signal had them, so an old message's may
  be gone: then it's asked for like any other (files-again.md). Imported messages don't count as unread or notify.

### What's above (`engine/above.rs`)

Until release 101 an app asked for more only above a message that had come
as shared history. So a channel with over 200 posts since the copy never
showed any of its past: a page of its latest messages had none of it, and the
first message there had come live. And above it stood the channel's welcome,
which says that it begins there. Core decides now, for both apps, what's
above the first message it has (`Above`), and an app shows the welcome only
for `Start`. Otherwise it shows core's line, and when someone reads up to
there it calls `reached_top`.

* **A bridged channel** may have more above any message, until the bridge
  says that there's none (`all`). Its pages are asked for one after the
  other: the first from before the bridge's first post that came live, or
  from before we were let in, and then each from where the bridge's last one
  began. Nothing else counts as having come so far: what the owner's app has
  from before the bridge leaves gaps. Opening the channel asks for the first
  by itself, reading up for the rest.
* **Any other channel** has more above only if its first message came as
  shared history, as before. Nobody says there that they have nothing older.
  So less than a page, or no answer within 6 s, is "That's everything shared
  so far", and not the welcome. Who reads up still asks: someone else may
  have more.
* **Not over and over:** the same page is asked for after 10 minutes, then
  20, 40 and so on up to most of a day, and that's kept across a restart. Any
  page is asked for at most every ten seconds; whoever reads faster gets the
  next when it's time. Being told of more (`HistoryReady`), or let in anew,
  starts over.
* **When a bridge says `all`:** when its copy is done and nothing's left, of
  a channel it made. In one that was there before the bridge only if its
  first message is from before anyone was in the server: otherwise people may
  have written there that it never saw.
* *Not known:* a bridge from before this never says `all`, so there "There
  may be earlier messages that haven't come yet" stays at the top.
