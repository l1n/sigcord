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

- core's `tests/vectors.rs` runs each case through core;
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
  Twemoji. Questions only one app asks (the phone's Unban, Unfollow,
  Stop following, Reset link, Delete invite, Delete webhook, Remove
  commands, End stage; the computer's Delete Thread, Cancel and Delete
  Event) are still worded there: making the other ask too is a choice
  per question, not a move.
