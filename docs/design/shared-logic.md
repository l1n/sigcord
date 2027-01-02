# Shared logic: core decides, the apps draw

The desktop calls core directly; the phone reaches it through guild-ffi's C
door. Where an app drew only what core handed it, the two agreed. Where it
had to work something out (a label, an order, a permission, a size, a
time), each app wrote its own, and they drifted: a cross-platform audit
found about 90 such pieces written twice, and about 65 that already gave
different answers for the same input. The cause wasn't carelessness. A core
call from Dart was asynchronous, needed a running session and couldn't run
in a unit test, while a Dart copy was one function, synchronous and
testable. So the rule needs a cheap way to keep it.

**The rule.** Logic lives once, in core. The apps draw what it gives them.
Something an app shows that depends on state (a permission, an order, a
badge, a line of words) is a field on core's view (`views.rs`), which the
desktop reads and guild-ffi serialises. Something pure (a size, a clock,
a summary) is a core function, which the desktop calls and the phone calls
through `sg_pure`.

## The pure door (`guild-ffi/src/pure.rs`, `lib/pure.dart`)

`sg_pure(request)` takes the same JSON as `sg_call` (`{"method": ...}`),
with no session and no runtime, and answers at once. Dart calls it
synchronously on the UI isolate, as it already calls `sg_log_info`: the
helpers take microseconds, so a widget can ask while it builds, with no
`Future` and no cached field. `sg_call` answers the same methods by name,
so older callers keep working (`automod_presets` and `story_backgrounds`
moved here).

Under `flutter test` the same Dart opens a host build of the library
(`cargo build -p guild-ffi` in `mobile/rust`; the app ships only on
Android and iOS, so any other platform is a test). `./dev test-all` builds
it and points `SG_FFI_HOST_LIB` at it, so Dart's tests call core for real
instead of faking it. Since B4 the app's own widgets ask core as they draw
(an avatar's letters and colour, a size, a time), so most widget tests need
the host library too: build it before `flutter test` by hand
(`cargo build -p guild-ffi --lib --offline` in `mobile/rust`). The vector
tests alone skip without it, saying why.

### Times

Core's time words (`guild_core::when`) are pure: each moment comes with
the UTC offset where it's read, at that moment (`when::Local { ms,
offset }`), so a label across a daylight-saving change uses the right
offset for each side, and no time zone database is needed in core. The
desktop asks chrono for the offset at each moment; the phone asks Dart
(`DateTime.timeZoneOffset`). A 12- or 24-hour clock follows the device
(macOS's region and 24-hour switch; Android's and iOS's setting).

A choice that ends at local midnight ("Until tomorrow", a status's
"Today") can't take the offset at "now": on a night the clocks change,
midnight's is another. Core names the moments it needs
(`when::midnight_probes`), the app returns each with its offset there,
and core picks the real midnight (`when::next_midnight`), one that a
change skips included.

### Adding a helper

Four steps, none in `lib.rs` or `store.dart`:

1. The function in core, with its unit tests.
2. A `PureReq` variant and its line in `answer()` in `pure.rs`.
3. A one-line wrapper in `pure.dart`'s `Pure`.
4. Golden vectors for it (below), naming it as `"pure"`. guild-ffi's test
   fails for a method without them.

Then delete the Dart copy, and its line in `dart_logic.rs` (below).

## Golden vectors (`crates/guild-core/tests/vectors/`)

A file per function: what it is, the core function, its `sg_pure` method,
the Dart copy, and cases, each an input and core's answer. Three tests read
them:

- core's `tests/it/vectors.rs` runs each case through core;
- guild-ffi's `pure.rs` runs each through `sg_pure`;
- the phone's `test/vectors_test.dart` runs each through the Dart copy, and
  through `Pure` (from the host library).

Where an app's copy disagrees today, its case is skipped for that app,
naming the batch that fixes it (`"skip": {"dart": "B4: ..."}`), so the
disagreements are listed in one place and each fix turns its skips back on.
A copy with no core function yet would have `"core": null` and a `todo`,
and the desktop's own tests would check its copy against the same cases;
none is left (Home's hidden line is `HomeView::hidden_line`, a text
story's colours `stories::text_colors`).

## The drift lint (`guild-ffi/tests/dart_logic.rs`)

It reads `mobile/app/lib` and fails on a Dart function shaped like logic
(ranking, matching, formatting, parsing, words, permission predicates), or
one whose doc says it copies core's or the desktop's, or a list sorted in
Dart, unless it's listed with a reason: it draws, it's the phone's
platform, it's phone-only, it's vectored, or the batch that moves it into
core. So a new copy can't land unreviewed, and the list is the backlog.
It also checks that each Dart copy a vector file names still exists.

## The batches

The audit's plan, which skip notes and the lint's reasons name:

- B1: these guard rails, and one-line fixes.
- B2: what other people receive: one text preparation for sends, edits and
  captions; replies with files; mention candidates and encoding.
- B3: the message view model: message actions, grouping, attachment kinds,
  the sending strip's words from `SendingView`, link and group-mention
  spans.
- B4 (done): shared words and formats: sizes, clocks, durations, times,
  avatar colour and initials, refusal words (`ClientError::user_text`, sent
  as `text` beside `code`), call words, friend map words, emoji search.
- B5: server and member views: moderation actions, permission flags,
  badges, invites, the audit log, the small admin helpers. Done in
  `admin_view.rs`: what we may do to a member and across the server (its
  settings pages exactly what `validate_update` lets us change), the role
  editor, invite status and choices, invite candidates and audit words;
  badges and the Offline section on the views.
- B6: notifications, presence and app-owned groups, and update parsing.
  Done: Do Not Disturb and AutoMod's hidden text applied by core, one
  notification fold (`notify_fold`), our own status line and picker
  (`MyPresenceView`), the switcher's recents and both apps' result limits
  (docs/design/notifications.md).
- B7: the call state reducer. Done: `calls::GroupCallState` holds the
  calls for both apps (the phone through `call_state`): the group call
  we're in, its stage, the rings coming in and a 1:1 call, with
  `people_of`, `CallLog` and `ChannelView::can_call`, and their words
  (`calls::words`: ring notifications, a 1:1 call's status, the video
  reaction button) (docs/design/calls.md, One call state and One call
  at a time). Left: the phones' native engines still turn a 1:1 call
  away busy themselves when one of theirs is on, which core's state
  agrees with but doesn't decide.
- The backlog (done): what was left outside the batches. View-once's
  file rule (`outbox::view_once_ext`), sticker pack links
  (`PackRef::from_link`), the composer's @query (`mention::query_at`),
  Shift+Esc's whole server read (`Client::mark_server_read`), New
  Message's people and search (`new_message`), Report Spam's place
  (`ChannelView::can_report_spam`), and the reports inbox's actions with
  their labels and questions (`ReportView::actions`), whose time out,
  kick and ban take a reason, as from the member menu.
- Polish (done): the rest of a chat's menu (`ChannelView::can_block`,
  `has_safety_number`, `can_delete_chat`, `can_set_timer`: no Block or
  safety number in Note to Self, no timer with someone blocked or in a
  request), a question's colour (`Confirm::danger`), the story composer's
  text layout (`Pure.storyTextLayout`) and Twemoji's file names
  (`twemoji_files`), each once in core.
- Polish 2 (done): the last visible differences. Mark As Read in a
  chat's or channel's menu where `ChannelView::can_mark_read` says
  (something to read), Note to Self drawn as its note wherever it shows
  (`ChannelView::note_to_self`, `SwitchItem::note_to_self`, New
  Message's `me`), a timer we can't change in words that say what would
  let us (`ChannelView::timer_note`: unblock, accept, or Signal's app),
  Kick, Ban and a report's Delete red by `Confirm::danger` on both apps,
  and a call turned away busy missed at once (`calls::log_busy`).
- Questions (done): the words before something hard to undo live in
  `asks.rs`, each a `Confirm` with `danger` set where it deletes,
  removes, blocks or gives something up: Block, a request's answers,
  Delete Chat, Leave Server (Discord's words, for Signal groups), Report
  Spam (a `SpamConfirm` on `spam_target`'s answer: Report Spam, and
  Report Spam and Block), Delete for everyone (our own message too, as
  Discord and Signal ask), deleting a channel, category or role (the
  role editor carries its `confirm`), removing an emoji, Transfer
  Ownership, ending a poll, and the stories' turn off, hide and delete.
  The phone draws each through `confirmAsk`, titles and bodies in
  Twemoji. The questions one app used to ask alone (the phone's Unban,
  Unfollow, Stop following, Reset link, Delete invite, Delete webhook,
  Remove commands and End Stage; the computer's Delete Thread, Cancel
  and Delete Event) are core's too now, and both apps ask them: a
  question on one app only is a difference like any other. End Stage
  leaves the call after, on both (the computer used to stay in it).
  Only the phone's onboarding editor's Discard changes is its own; the
  computer's editor shows Discord's unsaved-changes bar instead.
- Pickers and limits (done): the lists both apps offered and the words
  the phone still wrote. `choices.rs` has a timeout's lengths, a mute's,
  slowmode's, a disappearing timer's, AutoMod's timeout and the
  notification levels, in Discord's words, each keeping a value set
  elsewhere in its place (a bot's 45 s slowmode, a 2-day timer) so
  saving another change can't wipe it; `limits.rs` has the numbers core
  checks that the apps' boxes and buttons draw (a profile's 26 and 140,
  a listing's 300 and 5, a poll's 2 to 10). Signal's refusal of a pin,
  delete, edit, vote or reaction says which (`Attempt`), not "Couldn't
  send"; a notification's failed Reply, Verify's words and a closed
  composer's reason (`ChannelView::send_refusal`) are core's, and the
  desktop's slowmode exemption is `ChannelView::slowmode_exempt`.
- Rules each app kept (done): what each app still decided alone, now
  once in core. The composer's held words (`composer_note`: a timeout's
  gate naming the server, in place of a channel's or a thread's box, and
  slowmode's note saying whether it holds us, with the box's short "Wait
  9s"); one file-type table (`file_types`: an .m4v goes as video/mp4, and
  a media post's picture-or-video rule), which the demo's network and
  presage's uploads go by too (`sent_type`); the limits only the phone kept
  (a server's 25 rules, a nickname's 32, a custom status's 128, which
  core now refuses past) and the numbers each app wrote twice (the
  older-messages page, 200, the most members share in one, and its 6 s
  wait; a video's 25 MB download; a group call's ring, 2 to 16); a mute
  menu's words, cased as Discord's (now `notify_menu::entries`); the
  disappearing timers longest first, as Signal's own apps list them;
  a view-once's failure (`view_once::open_failed`). Invites' words
  (`invite_words`: a link's preview line, Join's progress, a spent or
  off link's advice); events' rules (`event_rules`: Discord's caps and an
  end after the start, which core refuses past, the next whole local
  hour, a card's line, the events row); the channel editor's kinds
  (`channel_editor`: Discord's six, one at a time, Directory only for
  text and announcement channels, no webhook into a forum or media
  channel, both refused by core) and its overrides' names; a plain
  group's "who may" answers; Leave (`ChannelTree::can_leave`) and the
  role form's start and swatches from core's views. A poll's words, vote
  toggle and form (`poll_words`, Signal's 100 characters); search's
  filters and help; the debug log's questions, 200 KB copy and Clear's
  question; a thread's suggested name, Discord's 100-character name, its
  count and list line (`thread_words`); the inbox's place, why and
  preview (`InboxItem`); AutoMod's mention limit, Discord's 1 to 50
  (`automod_mentions`); the story composer's choices and words
  (`story_compose`); Jump to Present (`present`); the friend map's share
  editor (`friend_map::share_editor`); and where Follow shows and when
  it's waiting (`ChannelView::follow_waiting`).
- Core rules 3 (done): the composer's placeholder (`app_words::placeholder`:
  "Message #general", "Message @Ada", a thread's name; the computer said
  "Message") and the menu words the phone wrote in sentence case (Mark As
  Read, Mark Unread, Jump To Present, Pinned Messages, the server menus'
  rows), Discord's casing in `app_words`; one permission table in
  Discord's Title Case for the role editor and a channel's overrides; a
  channel pick's name (`ChannelPick::label`: no "#" before a voice
  channel or stage) and an event's channel kind for its icon; a webhook's
  line (`WebhookView::line`); Discord's 300-character rule, refused only
  when setting rules; the server menu's Settings row for any settings
  page (`ServerCaps::settings`), the phone's dialog without the overview
  for who has only other pages; a Directory dropped when its channel
  becomes a kind that can't have one; and midnight across a change of
  the clocks (Times, above).
- Core rules 4 (done): a chat notification's buttons
  (`notify_buttons`: Mark As Read, the menus' word, where Android and iOS
  said "Mark read" and the Mac's own center "Mark as Read"; Reply, Send
  and the reply box's Message), which the phones' native code asks of
  core itself, before Dart runs: Swift through `sg_pure` (Runner/Pure.h),
  Kotlin through a JNI door to it (Pure.kt). A 1:1 chat's words
  (`dm_words`: a message request's and a blocked chat's bar, Signal's
  sentence for a request; Block and Unblock without a name, on the
  member menus and blocked lists too; Delete Chat; View safety number
  and the number's words, Signal's); New Message's words and its
  username search's answer (`new_message::words`, `Client::find_person`,
  which says why no one was found instead of each app reading the
  error); a plain group's rows in Signal's words (`plain_group::words`);
  and which icon a chat gets (`channel_icon`), which each app maps to its
  glyph once (desktop `channel_icons.rs`, phone `core_icons.dart`), where
  six maps disagreed.

  **A chat's words** (`chat_words`, `gif_words`, `search`,
  `inbox_words`): a message's actions in Discord's menu words (Create
  Thread, Pin Message, Edit Message, Delete Message, Report Message; the
  phone said "Edit message" and "Delete for everyone", the computer
  "Edit" and "Delete"); a reaction's tooltip, Discord's "Ada and Bo
  reacted with", super reactions first; the mention popup's header;
  search's box, where it looks, nothing found and a hit's preview
  (`SearchHit::preview`, the inbox's too: the phone said only
  "Attachment"); the empty inbox and the GIF favourites; a chat's
  welcome (a voice channel without "#", a plain group as Discord's group
  chats); "Add a caption" and the line under waiting files, now on the
  computer too; and the attach menu's rows with Signal's 100 MB and a
  poll's 2 to 10 answers. What else a chat's screens say is in
  `chat_pages`, a file for each: a plain group's page, GIFs, stickers,
  emoji, pictures and videos, voice messages, finding, Home, a bot's
  commands and forms. Each file says where the two apps differed and which
  won. An error in any of them is a whole sentence in core's words
  (`outcome.rs` on the computer), never the log's.

  **Threads, forums, events, rules, stages and calls** (`thread_words`,
  `forum_words`, `event_rules`, `rules_words`, `stage_words`,
  `automod_notice`, `ChannelView::join_note`): each app wrote these and
  they differed in words and casing. A thread's composer gives way to
  core's gate on both: on the phone, rules not agreed to now say so with
  Read Rules, where core used to refuse the reply after it was typed.
  The forum filter takes several tags on both, a picked file titles a
  new media post, the call button's "open" goes back to the call's view,
  AutoMod's save says what it now does, a channel we're not in yet has
  core's note, and a listener's hand on a stage says Request to Speak.

  **Menus, member rows and the server's pages.** The words of a
  channel's, a category's and a member's menus, the member list's crown
  and timeout marker, the report form, the server's settings pages and
  the audit log are core's (`menu_words`, `report_words`,
  `server_pages`). Each app had its own: casing differed ("Edit channel"
  against "Edit Channel"), so did which rows named the member, and the
  app someone uses was "the official Signal app" on one and "the regular
  Signal app" on the other. Discord's words and casing win. Rules moved
  with them: Leave Server goes by the tree's `can_leave` (the menus used
  `!owner`), a member's Apps by `apps_shown`, and "Timed out until …" by
  `timed_out_line`, which also says when a timeout is over. Rows that
  name a member, and the nickname form, ride on `member_actions`
  (`labels`, `nickname_form`). The form holds the nickname alone with
  the Signal name as its placeholder, so saving it unchanged no longer
  turns the shown name into a nickname. The member list's view carries
  `client_line`, which the computer's profile card draws as the phone's
  sheet does, and the report audience its `title`.
