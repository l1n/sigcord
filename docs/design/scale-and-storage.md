## Scale and storage (`store.rs`, `engine.rs`, `planner.rs`)

`./dev load` measures all of this at 100k channels × 1000 members.

* **Messages live in redb** (`messages.redb`). Memory holds a window of the
  newest messages (300) of the channels you have open, within a budget
  (30k messages): the least recently viewed channels drop out of memory.
  Messages for closed channels go straight to disk. `ClientOptions::limits`
  lowers these on small devices.
* **Writes are batched.** The engine collects changes and the client
  commits them in one transaction (one fsync) per save tick
  (`save_interval`, 1.5 s). Changes are coalesced: 100k reactions to one
  message are 67 row writes. Background apps can raise the interval.
  The write happens outside the engine's lock, so until it lands the
  engine keeps what it carries for closed channels, and erasures, where
  loading a channel looks (`Engine::outbox`, then `written`). Dropped at
  the start of the write, a channel opened meanwhile came up without them
  and stayed so: a bot answered history requests without the messages it
  had just stored.
* **Events are batched.** The client handles every event that's already
  waiting (up to 1024) under one lock and notifies the UI once, so a
  burst is one redraw.
* **The state file** (servers, groups, contacts) is deflated JSON, written
  only when those change: 1.4 MB for a 100k-channel server, against 68 MB
  rewritten on every message before.
* **Reconcile is incremental.** `planner::affected_groups(old, new)` names
  the groups an edit can change (a property test checks it misses none),
  and the planner precomputes everyone's permissions once per manifest
  and shares member sets between channels with the same visibility.
* **Offline.** Memory is only a cache; history is on disk. Downloaded
  attachments and sticker images (custom emoji) are kept in the same
  database, so what you have seen stays readable with no network. A
  message's files stay as long as it does; what no message has (stickers,
  GIPHY's pictures, a story's photo) has a budget (`blob_budget`, 512 MB,
  least recently used first; storage-and-downloads.md, What goes by itself).
  `stages.rs::offline_after_restart_shows_everything_seen` restarts a client
  on a backend where every network call fails and pages back through the
  whole history. Attachments never shown or opened aren't downloaded. A newly linked device has no history from before it was
  linked unless the phone transfers it (below).
* **The desktop as a Mac app** (`apps/desktop/bundle.sh`). `./dev signal`
  and `./dev install` wrap the presage build in signal-guilds.app, put it
  in /Applications and register it with Launch Services. It is ad-hoc
  signed, with Info.plist camera and microphone strings, Twemoji in
  Resources, and the phone's icon. That puts it in Spotlight and gives
  it system notifications (GPUI needs a bundle for those). On a real
  account, closing the window hides the app, as Signal Desktop does, and
  ⌘Q quits. A lock file allows one copy per account. It logs to the
  terminal, if any, and always to ~/Library/Logs/sigcord (see Debug
  log). The copy
  is put together beside the build and swapped into place, so a running
  copy keeps its files. Ad-hoc signatures change with every build, so
  macOS may ask again for camera and microphone after a rebuild; signing
  with a developer certificate would stop that.
* **Linking codes** (`guild_core::link_code`, the link screens). Signal
  drops an unscanned code after about 90 s; both apps then show a fresh
  one, and leaving the screen drops the future, which cancels the code on
  presage's thread. A phone can't scan itself, so the phone shares a
  fresh code (to Note to Self, say). The desktop draws your own recent
  codes in Note to Self as QR codes, and nobody else's.
* **Staying connected on Android** (`mobile/app/android/.../Background.kt`,
  `Native.kt`, `lib/background.dart`). Signal's servers push only to
  Signal's own apps, so, as Molly-FOSS does, a foreground service of type
  remoteMessaging keeps our process and its Signal connection up while the
  app is closed. The Flutter engine belongs to the process (`Native.kt`),
  not the window, so swiping the app away leaves Dart and the bridge
  running. Notifications start with the account, not the home screen. The
  setting is on by itself once a linked account opens, and never in the
  demo. It starts again at boot and after an update. A service started
  with no linked account to open stops itself, so the "Connected"
  notification never shows for nothing. The start screen reopens a linked
  account by itself; an unlinked store opens with no network traffic. A
  ring while the app isn't in front (`GuildStore._ringNotice`) becomes a
  CallStyle notification with a full-screen intent. Answer opens the app,
  which answers (a group ring's screen joins). Decline goes through a
  broadcast receiver without opening the app. MainActivity never shows over
  the lock screen, so Answer asks to unlock first. iOS has no equivalent:
  it gives VoIP pushes only to Signal's own app.
* **Sharing in from other apps** (`ShareActivity.kt`, `ios/Share`,
  `ShareIn.swift`, `lib/share_in.dart`). Both phones end in the same Dart:
  the platform says `shareReady`, Dart asks `takeShare` for the text, the
  files (already copied into the app's cache) and how many couldn't come,
  then asks which chat (any server's channel or a 1:1) and fills its
  composer. The limits are Android's: ten files, 100 MB each. Closing the
  picker deletes the copies. On Android a translucent activity takes SEND
  and SEND_MULTIPLE. The read grant on a shared file belongs to the
  activity that received it (Android doesn't carry it over to another
  activity of the same app, and it ends when that activity finishes), so
  ShareActivity copies the files into the cache itself, off the main
  thread, then hands MainActivity paths.

  On iOS a share extension is its own process with about 120 MB, and
  can't run our Flutter engine or Signal, so the Share extension only
  copies what was shared into an inbox in the app group's container: a
  folder per share with a `manifest.json` (text, files, how many failed),
  written under a `.tmp-` name and renamed when complete, so the app never
  reads half a share (`ShareInbox.swift`, which both compile). Its
  activation rule takes what Android's filters take, one to ten items.
  Then it opens the app with `sigcord://share`, which carries nothing.
  Apple gives share extensions no way to open their app, but the
  extension's responder chain ends in its own UIApplication, whose
  `open(_:options:)` does (the older `openURL:` does nothing since iOS 18);
  apps that hand off to their app this way rely on that. It works on the
  iOS 26 simulator. If it doesn't answer yes within two seconds, the
  extension says the share waits in sigcord instead. Flutter's deep
  linking is off, or it would push the link onto the Navigator as a
  route. Whenever the app comes to the front with a share waiting
  (`UIApplication.didBecomeActiveNotification`, launch included) it says
  `shareReady`; `takeShare` merges every share waiting (oldest first, ten
  files in all), moves their files into tmp/outgoing like a picked file's
  and empties the inbox. Until an account or the demo is open nobody
  asks, so a share waits, across restarts too. A `.tmp-` folder left by
  an extension that died is deleted after an hour. A build without the
  app group (signed without it) gets no container: the extension says it
  can't take shares and writes nothing. A device build has the app group
  only when signed by a team (`./dev ios-adhoc`; see
  docs/release/ios-ad-hoc.md, How the signing works). The simulator reads
  entitlements only from a signed build, so `./dev ios-sim` builds
  signed: on the
  simulator Xcode signs ad hoc ("Sign to Run Locally"), with no team or
  profile.
* **Mark read and Reply on notifications** (`Notify.kt`, `Notify.swift`,
  `lib/notify.dart`, `apps/desktop/src/app/notify.rs`). As in Signal, a
  chat's notification has Mark read, and Reply where we can post (not a
  message request or an announcement-only group). The phones handle both
  in Dart (`GuildStore.markReadIn`, `replyIn`), so the platform side only
  queues presses until Dart asks for them (`takeActions`). iOS runs both
  in the background and starts the app if it isn't running. A background
  task (about 30 s) keeps it up until Dart says it has finished: the
  answer to a live "action", or `actionsDone` after the queued ones. The
  sender's photo on iOS is a communication notification (an incoming
  INSendMessageIntent, donated with the sender and chat but no message
  text). Its entitlement can't be signed by a free (personal) team, so a
  device build carries it only from `./dev ios-adhoc`, signed by a paid
  team (RunnerCommunication.entitlements); the simulator signs with
  `$(SG_RUNNER_ENTITLEMENTS)`, the plain Runner.entitlements by default.
  Without it iOS shows the plain notification. On the Mac, GPUI's system
  notifications take buttons but
  no typed reply and no picture, and macOS allows one notification
  delegate per app, which GPUI sets once, when the app first asks it for
  responses. So, without patching GPUI, chats' notifications are posted by
  our own code (`notify/mac.rs`, presage build) under our own categories,
  with a text-input Reply and the sender's picture attached, and a thin
  delegate of ours goes in front of GPUI's right after GPUI sets it. Ours
  keeps the typed text and passes every call on to GPUI's unchanged (all
  but showing one of ours that says less than before, which GPUI would put
  up as a banner again: notifications.md, Read somewhere else), so
  GPUI still delivers each response and the app picks the text up from
  there: one delegate on the center, adding to GPUI's rather than fighting
  it. If ours ever stopped being the center's delegate, posts fall back to
  a Reply button that opens the chat, so a text field is never shown where
  we couldn't read it. GPUI must then never post with buttons (its
  category would replace ours); calls, the friend map, event reminders and
  summaries go through GPUI without them. A typed reply is sent and the
  chat marked read without the window coming up, as `replyIn` does on the
  phones; one that fails says why in a new notification. The picture is
  the sender's photo cut round, else their initials on their colour, drawn
  with GPUI's own image decoder and SVG renderer. A message request gets
  the initials, as Signal blurs a stranger's photo until it's accepted.
  Core reads no group photos, so a group's shows the sender, as on iOS.
  macOS attaches a file: each is a PNG in
  `~/Library/Caches/signal-guilds/notification-photos` (0700, files
  0600), which macOS takes; leftovers go after an hour.
* **Asking again for a server** (`Engine::ask_unknown_servers`). A member
  in a control group without its manifest asked once, when they joined. If
  nobody answered (or the answer didn't hold up), the save loop asks again:
  at once after a start, then 1, 2, 4… minutes apart, at most hourly.
* **Saying hello we never said** (`Engine::greet_servers`). A server that
  names us, whose control group Signal lists us in, but that never had our
  Hello (noted in `ServerState::clients`, which is saved) gets it once,
  with a sync request and a history ask, at start or on the save loop.
  Joining does this as it happens, but a saved state can have missed it:
  the bridge ran for a while taking its PNI for its ACI, so it never saw
  itself join, and once it knew itself the groups it had kept were no news.
  A start's read of groups that fails is logged and tried again every 30 s,
  as nothing else would bring a group we were added to while away.
* **Installed sticker packs** (`Backend::installed_sticker_packs`). presage
  keeps the packs the phone syncs (StickerPackOperation); a device linked
  earlier has none, so it sends a configuration request, which makes the
  phone resend every installed pack.
* **Mending broken sessions** (guild-presage `retry.rs`). A session one
  device of a pair has lost or got out of step fails every later message
  on it. We answer Signal's retry requests and send our own, archiving
  only the one device's session; see "Broken sessions and retry receipts".
* **1:1 disappearing timers** (`guild-presage/src/timers.rs`). presage puts
  each 1:1's stored timer and its version on everything we send there, and
  Signal's apps take a message whose version is at least theirs as setting
  the timer. A contact presage learned from the storage service is stored
  as "off, version 2", a default the phone never said, so our first message
  could turn a chat's timer off. On every start, such defaults become
  version 0, below any real one, and the history transfer's per-chat timers
  (Backup.proto's `expirationTimerMs` and `expireTimerVersion`) replace them.
* **HTTPS from Rust on Android** (`Tls.kt`, `CertificateVerifier.kt`).
  presage fetches link previews with reqwest, whose certificate check on
  Android (rustls-platform-verifier) calls into the JVM and panics unless
  given the app's context first. That panic took the whole send with it:
  no message with a link went out from Android. `Native.engine` gives it the
  context before Dart starts. The Kotlin half it calls is ours, a small
  class with the crate's expected names that asks Android's own trust
  manager (system and user CAs, the app's network security config),
  instead of the crate's prebuilt AAR from a Maven repository on GitHub.
  Revocation isn't checked, as Android's own HTTPS doesn't by default.
  `--dart-define=SG_TLS_SELFTEST=true` checks it on a device: a good
  certificate passes, an expired one and a wrong host fail.
* **History transfer when linking** (Signal's link-and-sync,
  `guild-presage/src/transfer.rs`). The link URL adds
  `capabilities=backup5`, so the phone asks "Transfer message history?".
  If you choose Transfer, its provisioning message carries an ephemeral
  backup key. We then long-poll `GET /v1/devices/transfer_archive`
  (50 s at a time, up to an hour from linking) for `{cdn, key}`, and
  download `/attachments/<key>` from that CDN to a file next to the
  store. Before decrypting, we check the HMAC over the whole file. The
  keys come as libsignal's: backup id = HKDF(key, "20241024_SIGNAL_BACKUP_ID:"
  ‖ ACI), then HKDF(key, "20241007_SIGNAL_BACKUP_ENCRYPT_MESSAGE_BACKUP:" ‖
  backup id) = MAC key ‖ AES key. Then we stream it: AES-256-CBC, gunzip,
  varint-delimited frames. We read only the fields we use from Signal's
  backup.proto. Messages reach core in batches of 500 as
  `BackendEvent::History`. `Engine::transferred` adds them as Signal's own
  history (not "imported"), read as far as the phone had read them. A 1:1 we wrote in, or whose
  contact we'd shared our profile with (and not blocked), counts as
  accepted. We keep every message the phone shows that we can show the
  way the live path does: text, quotes, stickers, polls with their votes,
  call lines, contact cards, payments (with the amount, which a live
  message doesn't tell us), gift badges, story replies and reactions
  (without which story it was: the archive doesn't say), a newer Signal's
  placeholder, and view-once and deleted-for-everyone messages as theirs.
  A pinned message is pinned here, in the order the phone pinned them, and
  our voice messages keep who played them (`engine/from_phone.rs`). An edited message keeps its first version's time, which
  live edits, quotes and reactions name. Disappearing messages keep their
  timers (`HistoryItem::expires_in`/`expire_start`, from the frame's
  `expiresInMs`/`expireStartDate`), so they go when they would have on
  the phone. One already gone is left out, both in the importer and in
  `add_old`. One unread on the phone starts when first seen here, and
  ours started when sent, Signal's rules. Attachments: on the transit tier with the
  sender's digest, a pointer presage fetches; on the transit tier with
  the plaintext hash instead (the phone had downloaded it, the usual
  case), a `transfer-file:` id that `transfer::attachment_file` fetches,
  checking the MAC and then the hash, since presage needs a digest; not
  on the transit tier, a `transfer-gone:` tile that can't load, so a
  photo with no caption isn't lost with its file. Chats with people the
  phone knows only by number are left out: our 1:1 chats are keyed by the
  peer's ACI, and such a chat is SMS or messages to someone who never
  answered, which can't be carried on in Signal anyway. Chat updates
  other than calls and payment requests are left out, as live. So is what the live path acts
  on and never keeps: server control messages, invite-code claims, and
  an app's answers for you alone. Live messages keep coming while the
  phone packs its archive, so a live delete, edit, unpin or viewed receipt
  can come before the phone's copy of its message: the engine keeps it
  (`early_patches` and the like, saved, as a backup may be imported any time later) and
  applies it when the copy lands. A transfer may also land long after it
  was packed (resumed, or by linking again over what's here), so
  `engine/late_history.rs` has one rule for any source of these frames: it
  adds what's missing and undoes nothing done since. A block, a deleted
  chat, an unread mark, a message we hold (even one whose file is missing)
  all stay. What was left
  out, and why, is logged as counts (`transfer::Skipped`). The
  transfer-only fields of `HistoryItem` are refused in someone's shared
  history (`Engine::history_arrived`), as we never share those; all but
  a timer, which only hides more.
  `CONTINUE_WITHOUT_UPLOAD` means the phone chose not to send it. For `RELINK_REQUESTED` we offer Link Again, rather than
  unlinking unasked.
  **Carrying on** (`transfer/run.rs`): the key exists only in the
  provisioning message, so what the transfer needs (the key, when we
  linked, whose account and which device, where the archive is) is written
  to `history-transfer` beside `store.db` the moment Signal registers us,
  before anything slow. Leaving the link screen, a restart, a kill and a
  cut-off download (HTTP ranges) all carry on from it, within the hour.
  The key opens the whole history, so the file goes through the `Vault`,
  only this account can read it, and it's never logged. A failure deletes
  the key and archive at once and leaves only how it ended; success
  deletes all of it once core has flushed (`Backend::history_settled`),
  since events queued to a client that dies are lost. A new link deletes
  an old one's; one for another account or device is dropped.
  **Leaving the link screen** (`guild_core::linking`): going back stops a
  code, but once Signal has registered this device it's on the phone's
  list, so the link is kept and used at the next start.
  **What you see** (`guild_core::history_progress`): a card over the chat
  from linking until it's over: setting up, waiting for the phone (how
  long so far; the phone gives no amount), downloading (a bar, if the
  server says the size), adding, then how it ended. A notice would be gone
  before anyone looked, or sent before a window was there, so the card is
  state in the engine: an app asks for it on opening and again on
  `Change::HistoryCard`, a few times a second at most. An ending is saved
  until dismissed. Its stages say nothing about a phone except in the
  words a source gives, so another importer can use it.
  **Link Again** (its button after a failure, or when Signal has unlinked
  us): `Client::link_again` unlinks, then leaves a `link-again` marker, which
  makes the next start show a code. Dying between the two leaves an
  unlinked account, which gets this same card. Contents and
  settings stay, and the old messages come in among what's here. Linking
  another account instead moves the last one's files to
  `other-account-<time>`: mixed together they'd be a leak, and deleting
  them can't be undone. Only for a backend that links by a code
  (`Backend::may_change_account`): a bot's folder stays its own when `me`
  goes from its PNI to its ACI. Tests:
  libsignal's own encrypted test backup decrypts to its four frames.
  `tests/res/transfer-frames.txtpb`, encoded by protoc against
  backup.proto, covers every kind of message, what's kept and what's
  dropped, and that every frame decodes with our structs.
* **Opt-in channels.** `Channel::opt_in` puts only followers
  (`Member::follows`, which each member edits for themselves) in the
  channel's Signal group; managers already in it stay to run it. Following
  never grants access: you must still be able to see the channel. This is
  what lets a 100k-channel server work: nobody is in every group. So
  Follow is offered where we can see the channel and don't follow it yet
  (`Manifest::can_follow`, which both apps read as
  `ChannelView::can_follow`), not by whether it's role-gated: the
  computer hid it on every role-gated channel, those whose role we have
  too, and the phone's channel sheet offered it to a channel manager who
  lists one without its role, which core then refused.
* **Disappearing messages stay gone** (`engine/erased.rs`). Signal names a
  message by its author and timestamp, and a copy can come again: Retry
  sends under the same timestamp so whoever got it drops the copy, Signal
  delivers again what it wasn't told we got, and a changed app could put
  one in shared history. We dropped a copy only by matching a message we
  still had, so one that had disappeared came back, notified again and
  not counting down. Now erasing one keeps its key (the store's `erased`
  table, which backups carry; with no store, the state file), and a copy
  is refused live, in shared history and in the phone's transfer. Keys
  are kept for good.
* `tests/it/store_props.rs` runs random histories through a 3-message window
  and checks the result matches an engine that keeps everything in
  memory, across flushes, evictions, scrollback and restarts, and with
  saves still on their way while it goes on.
