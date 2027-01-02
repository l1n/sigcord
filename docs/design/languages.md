## The words people read, in their language (`guild_core::lang`, `crates/guild-tr`, `words/`)

Every word the apps say is to be somebody's own, on a computer, Android and
iPhone, from one place. This is how, and what goes through it so far:
Settings' own list and Appearance, times and sizes, notifications, Android's
channels and why iOS asks for the camera. No language has been picked yet, so
people see what they saw: English, word for word, and no Language in
Settings. What leaves the device, and what reads words back, is listed in
[languages-lists.md](languages-lists.md).

### How a phrase is written

English stands in the code, where the phrase is said:

```rust
tr!("Mark As Read")                                  // &'static str
tr!("Kick {name}")                                   // String; {name} as in format!
tr!("Zoom {percent}", percent = label(step))
tr_n!(n, "1 new message", "{n} new messages")        // counted
tr!("Light", in "a theme")                           // told apart from another "Light"
const REPLY: Word = word!("Reply");                  // in a const or a table: REPLY.text()
```

* **A phrase is whole.** Where a language puts a name, a count or a time is
  the translator's: "Kick {name}" is "{name} hinauswerfen". So a phrase isn't
  put together from pieces, and a `tr!` that starts or ends with a space
  doesn't compile.
* **A count is `tr_n!`**, never an `if n == 1` or an "s". A language has as
  many forms as it has (Polish three, Arabic six, Japanese one), and its file
  says which goes with which number.
* **The same English twice** is one phrase. Where it isn't (a theme's
  "Light", a month alone and in a date), `in "…"` says what it's for, and the
  translator sees that. `// For translators: …` above it adds more.
* **What's wrong doesn't compile**: a part that isn't given, one given and
  not used, `{}`, a counted phrase without its count.
* **Dart, Kotlin and Swift have no words.** They ask core, as they ask for
  everything else ([shared-logic.md](shared-logic.md)): a `words()` struct
  for a screen, a field of the view for what depends on something.
* **Words that leave the device** are made in `lang::english(|| …)` where the
  same function also shows them, and are plain strings where it doesn't.
  A comment says so: `// Not translated: it goes to Signal.`

### In a row

A phrase is whole. But how many names, facts or sentences there are, one
after the other, isn't known where a phrase is written. Each way of putting
them in a row is a phrase of its own, in `lang/lists.rs`, and nothing else
joins words: no `join`, no `format!("{a} · {b}")`, in no app.

| | In English | For |
|---|---|---|
| `list` | Ada, Bo and Cy | names in a sentence; `list_some`, `and_more` and `and_others` where some aren't named |
| `commas` | Ada, Bo, Cy | names that stand alone: tags, a tooltip |
| `facts` | 3 members · Signal group | facts on one line |
| `said` | Ada, online, typing | what a screen reader says of one thing |
| `sentences` | It's off. Turn it on. | sentences |
| `headed` | Roles — 3 | a heading, and how many are under it |
| `because` | Couldn't remove Ada: Signal didn't allow it | what happened, and why |

* **A screen reader's line stays a list.** Its facts are there or not (a
  status, a count, a mute), and a phrase for every mix of them would be
  hundreds. What's a language's own is what stands between two: "{line},
  {next}" is "{line}、{next}" in Japanese and has another comma in Arabic.
  The order is the same in every language, as it isn't grammar: the name
  first, for who goes down a list and wants only that.
* **Each thing in a row is whole**: "3 unread messages", never "3" and
  "unread". What's empty is left out.
* **A button on a row says what it does and to whom** ("Kick, Linus"). That's
  one phrase for each button, with the name in it: `spoken::does`, and a
  report's `ReportAction::spoken`. So is who did what in the audit log.
* **A name drawn bold** doesn't cut its phrase up: `lang::bold(&name)` goes
  into `tr!`, and `Line::marked` gives what to draw, in the order the
  language has it. `Line::of` does it for a phrase of ours with `**stars**`.
* **Dart** has them as `Pure.facts`, `said`, `commas`, `sentences` and
  `headed`, kept, so a row drawn again asks nothing. They're for two things
  that come from core apart; where core can give the line, it does.
* **In the made-up language** these have no brackets, as there isn't a letter
  in them: "[Åð…] · [Åð…]" is right, if each bracket could stand alone.

### Why this, and not

* **Fluent** (Mozilla's, `fluent-rs`) keeps the words in files of its own,
  under names: `kick-person = Kick { $name }`. It's the best there is for
  grammar. But the code would say `kick-person` in 7,400 places, each wants a
  name thought up and kept, nothing checks at compile time that it has one,
  and every word comes out as a `Cow`, where thousands of ours are `&'static
  str` in consts, tables and structs. What its grammar gives beyond plurals
  (cases, genders) a file of plain phrases gives by more contexts.
* **gettext itself** has the shape we want, and the tools: Weblate, Poedit,
  Lokalise and Crowdin all read a `.po`, and so does every translator. But
  its library is C, looks files up at run time, and checks nothing.
* **`tr` with `xtr`, `rust-i18n`**: gettext's shape in Rust, but each word is
  made at run time as a `String`, English too, and parts are checked when
  they're drawn, if at all.

So: gettext's shape and files, and a small thing of our own under it: a
macro crate without dependencies (`guild-tr`), 400 lines in `guild-core-base`
(`lang.rs`), and a tool in the same crate. gpui-component has a few words of
its own (a date picker's) in `rust-i18n`; it's told our language.

### How it works

A phrase's key is a 64-bit hash of its context and its English, made as it
compiles. `words/<language>.po` is packed into the app by `guild-core-base`'s
`build.rs`: sorted keys, and the words, deflated. In English `tr!` loads one
atomic and is the literal, or `format!` of it. In another language it's a
binary search; a phrase with no translation, or one whose parts don't match,
stays English.

Measured on this Mac (release, 2026-12-31), one phrase:

| | plain Rust | `tr!`, English | `tr!`, another language | Fluent |
|---|---|---|---|---|
| whole | 0.3 ns | 0.3 ns | 23 ns | 30 ns |
| with a part | 28 ns | 28 ns | 87 ns | 100 ns |
| counted | | 54 ns | 104 ns | 324 ns |

The desktop makes its words anew for every frame: a screen of a thousand is
0.02 ms more, of 8. A language takes 1.2 ms to unpack, once, and 120 KB in
the app for 4,465 phrases (made up, as long and as varied as German): some
200 KB when everything's through. A place where words are made is 130 bytes
bigger than a plain `format!`; all of them would be under 1 MB of an app
whose core is 100.

### The made-up language

`en-XA` is English with something on every letter, a third longer, and
brackets round each whole phrase: "[Ṁååŕķ Ååš Ŕééååð]". A letter without an
accent is a word nobody can translate yet; a bracket missing at the end was
cut off; two phrases side by side were glued. It's made from the English as
it's asked for, so it's never out of date, and it's only in debug builds and
tests. The name is Android's own for the same thing, so its words come on
with ours.

* Desktop: Settings › Language, or `SG_LANGUAGE=en-XA ./dev ui` (and
  `./dev shots`).
* Phones: the Rust library is a release one in every build, so
  `SG_MADE_UP_WORDS=1` goes before `./dev apk debug`, `./dev ios-sim` or
  `./dev itest ios|android language_test.dart`, which chooses it in Settings
  and reads the whole list. Or from outside, as the system would:
  `adb shell cmd locale set-app-locales <app> --locales en-XA`, and on a
  simulator `simctl spawn <id> defaults write app.sigcord AppleLanguages
  -array en-XA`.
* In a test: `lang::with(lang::MADE_UP, || …)`, for that thread alone.

### Nothing new stays bare

`./dev words` reads the sources and says what's through `tr!` and what isn't.
What isn't is in `crates/guild-tr/left.txt`: a number for each file. A test
fails when a file has more than that, or is new and has any, and when one
that's done is still listed; `./dev words lower` writes the numbers down, and
never up. What looks like words and isn't for people (a log line, SQL, a
font's name) is mostly known; the rest says why, in a comment above it: `//
Not translated: …`, for that line, that function, or as `//! Not translated:`
at the top, the file.

`./dev words pot` writes every phrase for a new language, `./dev words po de
Deutsch` makes `words/de.po` or brings it up to date with its translations
kept, and `./dev words native` the phones' own files from it. Tests check
that each language's file is whole, has no phrase the app hasn't, and that
each translation has the parts and the forms it should.

### 1. Words that leave the device

All stay as they are: English, whatever the sender reads. They're in
[languages-lists.md](languages-lists.md) with what each goes by. Three kinds:
what code reads (the control marker, the role "Apps", an activity's "Started")
can never change; what somebody in a group or on Signal's own app reads
(AutoMod's notice to the moderators, a new server's "general", an
introduction, a bridge's notice) has readers in several languages, and whose it should be is the owner's to say; what only we read (a
debug log) stays English.

A test sends one of each kind in the made-up language and finds none of it
in what the network carried or the store kept
(`crates/guild-core/tests/it/words_that_leave.rs`).

### 2. Code that reads words back

There was some in forty places, two of which would have crashed in another
language: all mended, and what each goes by instead is in the lists. Nothing
new may: a view that's told apart, sorted or kept by something says it in a
field of its own (a `key`, a flag), beside the words.

A refusal of core's (`ClientError`) is a whole sentence ("There's no such
channel."), as the apps mostly show it by itself; those that several calls
give are written once (`client/refusals.rs`). After a colon English may begin
it small (`lang::after_colon`). A library's or a system's error comes as it
is, small and without a full stop: where it stands alone it's
`lang::sentence(…)`, which knows that Japanese ends with "。" and Thai with
nothing. It's one function for every app (`Pure.begun` and `Pure.ended` in
Dart).

### 3. Words kept in files

Outbox errors, a missed scheduled message, contacts' labels ("Mobile") and
what a notification said are kept as they were said, in the language of that
day, and shown so later. That's right for a label people could have typed.
An error should be kept as what went wrong (`ClientError` has a code for
each) and said when it's shown; until then it's in an old language for a day
or so after a change, which nobody will mind.

### 4. Which language

The first of these that there is: **Settings › Language**, the app's own in
the system's settings, the system's list, English. `lang::best` picks:
"de-AT" gets German, "pt-PT" Brazil's if that's all there is, "zh-TW"
traditional characters. Settings' choice is kept in `language.json` beside the
theme, on each device.

| | Where it's from | While it runs |
|---|---|---|
| Mac | `AppleLanguages`, which has System Settings' own choice for the app first | the system's: the next start. Ours: at once |
| Windows | the display languages | the same |
| Linux | `$LANGUAGE`, `$LC_ALL`, `$LC_MESSAGES`, `$LANG` | the same |
| Android | the configuration's list, with App languages' (13 and up) first; `App.onCreate`, so a button or a widget without Dart has it | at once: `App.onConfigurationChanged`, and Dart's `didChangeLocales` |
| iPhone | `Locale.preferredLanguages`, with Settings › sigcord's first; `AppDelegate`, before Dart | iOS starts the app again. Ours: at once |
| A browser | `navigator.languages` | the next load |

On Android that loads our library (100 MB) before the first window does, and
costs a start with one nothing: App lock loaded it a moment later, also on
the main thread, and then finds it there. On the emulator, twelve starts
each way: 5.6 ms in `App.onCreate` and 0.4 in App lock's, or 5.7 in App
lock's alone. `am start -W` says 356 ms with it and 362 before it (ten
each). Only a start without a window, for a button or a widget, pays the 6 ms.

It's one language for a process. Android's service, widgets and notification
buttons are the app's process, so they have it. iOS's extensions (share, the
map's widget) are others, without our library in them: the widget gets its
words from the app, in the copy it's drawn from, and is right once that's
written again; the share extension has a dozen of its own, which will come
the same way, through the app group. iOS's own questions ("Allow sigcord to
use your location?") take our reason in the *phone's* language: on a
simulator with only the app's set, it stayed English; with the phone's, it
was the made-up one. A choice in our Settings draws
everything again and has the system's copies made again (Android's channels,
both phones' and the Mac's notification buttons, the Mac's menus). Words a
view or Dart keeps for longer than a frame don't follow: the lists say which.

### 5. Dates, numbers, sorting, search

* **Dates and times** are phrases of ours (`when.rs`): "{weekday}, {month}
  {day}" is a translator's to turn round, and a month has two forms, in a
  date and alone, as Polish and Greek need. 24 hours or 12 stays the
  system's setting, not the language's. No ICU: these
  are some forty phrases.
* **Numbers**: a decimal comma comes with the language (`lang::tenths`);
  thousands aren't separated anywhere today.
* **Capitals**: `lang::capitals` for a heading. Greek, Turkish, Azeri and
  Lithuanian keep theirs small, as `to_uppercase` gets them wrong.
* **Sorting** is by Unicode's order of the small letters: "Ä" comes after
  "Z". It's as wrong today for a German's contacts in English. Right needs
  the Unicode collation (ICU4X has it; what it weighs is to be measured); it's
  a step of its own, for `matching.rs`.
* **Search and matching** fold case by Unicode's simple rule: "İ" becomes
  two letters and doesn't find "i", "ß" doesn't find "ss", and "e" doesn't
  find "é" except where the emoji search does it. The same step.
* **What people type** ("from:", "yes", "9:00 PM", a slash command) stays
  English. The event form's time is filled in so, whatever the language.

### 6. From right to left

Not now, and nothing here is in its way: a phrase is whole, `lang::rtl` says
so, and a name written the other way than its phrase is marked as a run of
its own (Unicode's first-strong isolate) in every language but English, so
"(2)" stays on its side of it. What it would take:

* **Flutter**: `flutter_localizations` and a `Directionality`, and then the
  places that say left and right: `EdgeInsets.only(left:)`, `Alignment`,
  `Positioned`, drawn arrows, swipes. Some 480, mechanical.
* **Kotlin and Swift**: their systems do it; `supportsRtl` is to be set.
* **Desktop**: GPUI shapes right-to-left text and has no mirrored layout.
  Every `pl_`, `left` and `flex` row would need a helper that knows; a
  project by itself, and GPUI may get there first.

### 7. Fonts

One message with fifteen scripts in it, drawn by the desktop on a Mac:
Japanese, Chinese, Korean, Arabic, Hebrew, Thai, Hindi, Bengali, Tamil,
Georgian, Armenian, Amharic, Greek, Cyrillic and Vietnamese all have their
letters, joined and stacked as they should be: the system's fonts step in.
Windows and Linux do the same with what's installed (a bare Linux may have
no Noto for some; the same message there hasn't been looked at). The demo in
a browser has only the fonts it's sent with, which are Latin, Greek and
Cyrillic at best.

What people write in Arabic and Hebrew is in its order, whatever the app's
language: [right-to-left.md](right-to-left.md).

### 8. Longer words

The made-up language is a third longer, as German is. In the slice nothing
was cut: Settings, Appearance, the language's sheet, the theme
names (on two lines) and the phones' rows all had room. One thing beside it
didn't: the bar over a chat ("2 new messages since 4:45 PM", with "Mark As
Read" next to it) lost its end, the time: on a phone, in a small window, and
in English too, with the text made bigger. It's never cut now: it goes on two
lines beside the button, which on a phone with text of the usual size is no
higher than before, or over the button. Each part wants a look in the made-up language when it's done: an
ellipsis is right for a name, and wrong for a sentence whose end says
something.

### A first language

1. `./dev words po de Deutsch`, and its `Plural-Forms` line put right
   (the file says two forms; gettext's manual has each language's).
2. Translated: by hand, in Poedit, or on a Weblate that has the repository.
   A phrase not done yet is English; nothing has to be whole.
3. `./dev words native`, and the tests.
4. What only matters once there is one, left out so nothing changes before:
   Android's list of languages (`androidResources.generateLocaleConfig`), the
   Mac's and iOS's (`CFBundleLocalizations` in `bundle.sh` and Info.plist),
   the Mac's own reasons in `bundle.sh`, `flutter_localizations` for Flutter's
   own words ("Back", the date picker), and the stores' pages.

### The rest

6,845 strings in 605 files aren't through yet (7,307 when the parts were
counted, 5,650 of them different). Of those, some 1,400 have parts. 1,650
start with a small letter: most are errors for us or an `{e}` in somebody's
sentence, and each wants a look: a word nobody reads gets a comment, not a
translation.

Parts that don't meet in a file, each for one agent, in this order where it
says so (0 and 1 are done; the numbers of 2 to 6 are from before 1, which took
some 430 of theirs):

| | What | Strings | Files | How |
|---|---|---|---|---|
| 0 | **What reads words back**: the lists' second table, the two panics first | | 20 | thought; first, alone |
| 1 | **The gluing helpers**: what made a sentence of words handed to it. `says::of`, `typing_line`, `together`, `names_line`, the `{}` that `spoken::words()` and App lock's note filled, the audit log's who, verb and whom. Each is a phrase now, or one of [the ways to put phrases in a row](#in-a-row) (`and_list`, `possessive` and `sentence` went with 0) | 460 | 100 | thought; before the files that call them |
| 2 | `guild-core-base`, **done**. A refused change to a server says it two ways: `Rejection`'s own words are the log's, in English, and `user_text()` is for who asked | 550 | 41 | half mechanical; audit, automod, presence and the manifest's refusals have parts |
| 3a | `guild-core-screens`, what's in a chat: `asks.rs`, `scheduled.rs`, `sticker_maker/`, `views/sticker_pack.rs`, `views/message.rs`, `choices.rs`, `picker.rs`, `chat_words.rs`, `chat_media.rs`, `dm_words.rs`, `inbox_words.rs`, `poll_words.rs`, `story_compose.rs`, `attach_menu.rs`, `planner.rs`, `paste.rs`, `staging.rs` | 470 | 19 | done. How a scheduled message's reminder reaches a phone's own code is left to 10 |
| 3b | `guild-core-screens`, the rest: `notify_profiles/`, `client_error.rs`, `admin_view.rs`, menus, groups, backups, storage, progress, **done**. A `ClientError` says it two ways: its own words are the log's, in English, and `user_text()` is for who asked; what shows the first is for 6 and A to D to change | 410 | 30 | `client_error.rs` is what other parts' errors become: early |
| 4 | `guild-core-signal`, `-files`, `-calls`, `-engine`, **done**. A `BackendError`, too, says it two ways: its own words for the log, `user_text()` for who asked | 1,032 | 67 | `entry.rs` is mechanical; `special.rs` is what Signal's own say, and partly sent |
| 5 | `guild-core-friends`, `guild-map`, **done**. A status and how long is one phrase with the doing bold (`StatusView.full`); the recap's big number is found in the whole counted phrase (`Stat::counted`); our names for places are sent in English and drawn by `places::said` | 580 | 29 | thought: sentences made of where, when and who. The names on the map: [below](#the-maps-own-names) |
| 6 | `guild-core`, `guild-ffi`, `guild-presage` and small ones, **done**. An error people see is `ClientError`'s: `Invalid` holds a `Why` (lang/why.rs), which says it to them and, in English, to the log. guild-presage, which doesn't see `ClientError`, has `lang::Reason` for it. A change to a server that's refused says so in whole sentences, with the permission's name | 1,027 | 122 | sorting more than translating: two of three were errors for us |
| A | **Servers, roles, invites, discovery, moderation**: desktop and Dart, both at once, **done**. `guild_core::server_words` has a file for each page: its words in one `WORDS`, which the desktop reads and the phone asks for by page (`Pure.serverWords`), and its phrases with a name or a number in them (`Pure.serverLine`) | 870 | 36 | `settings.rs` and `admin.dart` are one screen drawn twice: page by page, with core's `server_pages` |
| B | **Chats, messages, the composer, search, threads, events**: desktop and Dart, both at once, **done**. `guild_core::chat_pages` has a file for each page, its words in one `WORDS`, which the desktop reads and the phone asks for by page (`Pure.chat`), and its phrases with a name or a number in them (`Pure.chatLine`); what had a module of its own before (`picker.rs`, `inbox_words.rs`, `forum_words.rs` and the like) keeps it | 653 | 96 | mostly small; stickers, GIFs and a plain group's page have the most |
| C | **Calls, the friend map, stories**: desktop and Dart, both at once, **done**: a page of words each for both (`chat_pages::{calls, map, stories}`), and one for what the phone says before it asks for the location (`chat_pages::location`), whose English Google Play wants as it is. How a trip goes and what's explored come with the map's view, in words | 543 | 65 | what's in `screen_share`, `sound` and `webcam` is mostly for us |
| D | **The way in, Settings, profile, backups, moving, updates**: desktop and Dart, **done**. A page's words are one struct in core (`backup_words`, `move_words`, `profile_words`, `start_words` and the like), which the phone asks for through guild-ffi's `app_pages.rs` | 768 | 68 | half of it for us: `updates/` but the card, whose reasons are a `Why` (`InstallError`), and the demo's own posts |
| 10 | Kotlin and Swift | 238 | 46 | half are for us; channels, calls' buttons and the widgets ask core through `Pure` |
| 11 | Headings in capitals (80), and words kept (the lists) | | 60 | mechanical; last |

#### A to D, by what they show

One agent puts a screen's words in core once, for the computer and the
phones, and compares the two as they go: of the phones' 1,390, core or the
desktop had 311 already, word for word. A file is in one part only; `app.rs`
and `home.dart` are shared, by what's in them. The parts meet in `pure.dart`,
and nowhere else if each area has its own `areas.rs` route. A file that isn't
here has no words left.

**A. Servers, roles, invites, discovery, moderation**

* Desktop (`apps/desktop/src`), 466 in 19 files: `settings` 141, `forms` 90,
  `discovery` 60, `onboarding` 35, `invites` 30, `webhooks` 19, `app.rs` 16,
  `templates` 16, `app/reports` 14, `app/screening` 14, `overrides` 9,
  `app/follows` 7, `app/apps` 5, `app/copy_ids` 4, `app/categories` 2,
  `app/delete_server` 1, `app/moderation` 1, `app/rail_menu` 1,
  `app/server_folders` 1. In `app.rs`: the rail's buttons (Create, Join,
  Discover), a server's menu, the row under its name ("+ Channel" to
  "Settings"), Edit Channel, Follow and Unfollow, the member list's button.
* Dart (`mobile/app/lib`), 404 in 17 files: `admin` 127, `onboarding` 53,
  `invites` 48, `discover` 47, `automod` 32, `webhooks` 21, `reports` 17,
  `templates` 15, `home.dart` 12, `overrides` 11, `follows` 9, `age_gate` 5,
  `delete_server` 2, `members` 2, `mod_reason` 1, `server_sheet` 1,
  `webhook_avatar` 1. In `home.dart`: Follow and Unfollow, Members, Discover
  servers, the sheet behind "+".
* Still glued, of the screens' own words: "Listed in … #…" and "In … · listed
  in …" (`discovery.rs`, `discover.dart`), "· 2 roles, 1 channel" and "Pick
  one · Required" (`settings.rs`; `onboarding.dart` has "Pick as many as you
  like · required"), "3 members · above your highest role" and "Emoji — 12"
  (`admin.dart`), "Skipped …: emoji must be …" (`forms.rs`), "TAGS · 2 OF 5"
  (`discover.dart`). The two say it differently: the button is "Ask to Join"
  on the computer and "Ask" on the phone.

**B. Chats, messages, the composer, search, threads, events**

* Desktop (`apps/desktop/src`), 338 in 51 files: `app/plain_group` 40,
  `app/stickers` 28, `app/gifs` 27, `app/viewer` 25, `app.rs` 22,
  `app/sticker_maker` 12, `app/emoji_use` 10, `app/home_chats` 10, `app/pins`
  10, `app/playback` 10, `app/inbox` 9, `app/events` 8, `app/poll` 8,
  `app/voice_rec` 8, `app/search` 7, `app/video` 7, `app/emoji_search` 6,
  `app/voice_rec/mac` 6, `app/dm` 5, `app/slash` 5, `app/special` 5,
  `app/threads` 5, `player` 5, `app/embed` 4, `app/forum` 4, `app/modal` 4,
  `app/people` 4, `app/burst` 3, `app/scheduled` 3, `app/switcher` 3,
  `app/voice_rec/device` 3, `app/attach_menu` 2, `app/chat_style/page` 2,
  `app/in_common` 2, `app/older` 2, `app/paste` 2, `app/reading` 2,
  `app/stickers/scroll` 2, `app/unread` 2, `app/view_once` 2,
  `app/voice_rec/mic` 2, `app/webhook_face` 2, `media` 2, `app/chat_media` 1,
  `app/marks` 1, `app/mention` 1, `app/reaction_notes` 1, `app/rich` 1,
  `app/sending` 1, `app/share_contact` 1, `twemoji` 1. In `app.rs`: the boxes'
  placeholders, Home's list, the chat, a message, its edit box, files and
  pictures, the emoji picker, the deletion question.
* Dart (`mobile/app/lib`), 315 in 45 files: `plain_group` 39, `gifs` 22,
  `messages` 22, `stickers` 21, `commands` 19, `home.dart` 17, `sticker_panel`
  16, `image_viewer` 13, `voice` 13, `dms` 12, `threads` 10, `attachments` 9,
  `player` 9, `emoji_use` 8, `forms` 7, `sticker_pack` 6, `switcher` 6,
  `inbox` 5, `chat_folders` 4, `emoji` 4, `emoji_info` 4, `forum` 4, `search`
  4, `share_in` 4, `sticker_maker` 4, `chat_media` 3, `expressions` 3, `paste`
  3, `special` 3, `unreachable` 3, `view_once` 3, `rich` 2, `chat_style` 1,
  `composer_notice` 1, `downloads` 1, `in_common` 1, `jump` 1, `mention_field`
  1, `people_sheet` 1, `polls` 1, `scheduled` 1, `section_scroll` 1, `staging`
  1, `sticker_suggest` 1, `trays` 1. In `home.dart`: the bar over a chat (but
  its call and follow buttons), no chat open, Home's list.
* Still glued: "Video …, 1:20" (`player.dart`), "Voice message · 12 KB"
  (`voice.dart`), "You · Admin" (`plain_group.dart`), "#general · archived"
  (`threads.rs`), "Disappearing · 1w" (`home.dart`), "escape to … • enter to
  …" (`app.rs`), a command's option with its name bold (`commands.dart`, for
  `lang::bold`).

**C. Calls, the friend map, stories**

* Desktop (`apps/desktop/src`), 290 in 45 files: `app/call_view` 34,
  `friend_map/panel` 29, `friend_map/mod` 27, `app/stories/viewer` 18,
  `app/stories/composer` 17, `app/stories/list` 17, `app/stories/mod` 16,
  `screen_share/portal` 10, `app/call_ui` 8, `app/group_call` 8,
  `friend_map/location_linux` 8, `screen_share/pipewire` 8,
  `screen_share/stand_in` 7, `app/group_ring` 6, `app.rs` 5, `app/call_links`
  4, `app/call_state` 4, `app/voice` 4, `friend_map/explored` 4,
  `friend_map/player` 4, `friend_map/recap` 4,
  `screen_share/screen_capture_kit` 4, `app/calls` 3, `friend_map/location` 3,
  `screen_share/mac/stand_in` 3, `screen_share/x11/window` 3, `sound/wave_out`
  3, `app/deafen` 2, `app/stage` 2, `app/stories/logic` 2, `friend_map/bursts`
  2, `screen_share/mac` 2, `screen_share/windows_screens` 2,
  `screen_share/x11` 2, `sound` 2, `webcam` 2, `webcam/media_foundation` 2,
  `webcam/v4l2` 2, `app/call_requests` 1, `friend_map/card` 1,
  `friend_map/favourites` 1, `friend_map/stickers` 1, `sound/stream` 1,
  `webcam/avfoundation` 1, `webcam/made_up` 1. In `app.rs`: Friend Map, Call
  links, a voice channel's Open Chat.
* Dart (`mobile/app/lib`), 253 in 20 files: `call_ui` 76, `friend_map` 53,
  `location_disclosure` 26, `stories/story_viewer` 22, `calls` 16,
  `stories/stories_screen` 16, `map_explored` 8, `stories/story_composer` 8,
  `activities` 7, `call_link_keys` 4, `home.dart` 3, `map_draw` 3,
  `stories/story_card` 3, `map_play/incoming` 2, `call_links` 1,
  `call_requests` 1, `lock_call` 1, `map_pins` 1, `map_slot_story_ring` 1,
  `stories/stories_model` 1. In `home.dart`: Friend Map, Call links, Voice
  call.
* Still glued: the trip ("On my way to … · … as the crow flies · …") and a
  place's visits ("Since …", "… · 20 min"), in `friend_map/panel.rs` and
  `friend_map.dart`; "Stories, 2 new" (`stories_screen.dart`); the call's lines ("3 in call · 12:04", "In a call:
  …, …. Tap to return to it.", `call_ui.dart`); "...Read more" on a story.

**D. The way in, Settings, profile, backups, moving, updates**

* Desktop (`apps/desktop/src`), 360 in 41 files: `app/keys` 41,
  `updates/folder` 39, `app/presence` 31, `updates/unzip` 31, `app/my_profile`
  30, `backup` 25, `updates/banner` 20, `app/debug_log` 15, `updates/bundle`
  15, `app/captcha` 13, `main` 11, `updates/pack` 7, `app/safety` 6,
  `installed` 6, `places` 6, `updates/key` 6, `app/notify_profiles` 5,
  `at_rest` 5, `vision_reference` 5, `theme` 4, `updates/listing` 4,
  `updates/settings` 4, `about` 3, `app.rs` 3, `link` 3, `updates/demo` 3,
  `app/data_storage` 2, `app/notify/linux` 2, `popup` 2, `windows_privacy` 2,
  `app/by_keyboard` 1, `app/notify` 1, `app/notify/awake` 1,
  `app/own_username` 1, `backup_import` 1, `dialogs/web` 1, `dock` 1, `memory`
  1, `pictures` 1, `updates/mod` 1, `web` 1. In `app.rs`: Set Status, Privacy
  & Safety.
* Dart (`mobile/app/lib`), 408 in 27 files: `home.dart` 78, `move` 61,
  `backups` 45, `updates` 36, `move_in` 29, `notify_away_demo` 21,
  `move_restore` 18, `my_profile` 17, `debug_log` 16, `main` 16, `bring_over`
  13, `profiles` 12, `background` 8, `store` 8, `captcha` 6, `native` 5,
  `move_offer` 4, `app_lock` 3, `slow_wait` 3, `worker` 2, `at_rest` 1,
  `data_storage` 1, `entry/link_flow` 1, `entry/view` 1, `link_native` 1,
  `notify_profiles` 1, `source_code` 1. In `home.dart`: "You" by our face, and
  the demo's own people and posts (`_openForScreenshot`, `_seedForum`,
  `_seedMedia`, `_failingMediaPost`), 76 that want one comment each function.
* Still glued: nothing seen beyond "… · … MB" lines, which are `facts` now. An
  error of `updates/` that's shown goes through `ClientError`, like any other.

#### The map's own names

What's written on the map itself isn't ours and stays as it came: streets,
towns and spots from OpenFreeMap's tiles, where each name is taken in Latin
letters, then in English, then as it is there. Countries, regions and cities
in Explored come from Natural Earth, in English. To have them in the reader's
language:

* **The tiles** have some of it already: a feature carries `name:de`,
  `name:ja` and so on where OpenStreetMap does (the tile of a city kept for
  tests, `9-292-109`, has over forty languages). Where there's none it's the
  name as now. `labels::names` and `style::name` in `guild-map` would look
  for the chosen language's first. They run as a tile is styled, so `Tiles`
  would forget what it styled when the language changes; what's on disk is
  raw and stays.
* **Explored's** would be a table for each language, packed with its words:
  Natural Earth's fuller files have names in other languages, which `make.py`
  would write by `ne_id`, and `atlas` would look up where a name is drawn.
  What's kept goes by id, so nothing kept changes. How big it gets is to be
  measured first: it's some 12,000 names a language.

#### What could go wrong

* **English changes by accident.** The golden vectors and the widget tests
  go by exact words, and stay in English: that's their use here. A phrase
  that reads odd is left odd, for another day.
* **A word sent or kept turns up translated.** The first list, and
  `words_that_leave.rs`. It sends what there is today: a new kind of thing
  sent wants a line in it. What's made in `mobile/rust` (a contact card's
  labels, the debug log) is outside it.
* **Two phrases with one English** ("Open", "Message", "Order"): a verb here
  and a noun there. Translators find them later than we do; an `in "…"` on
  every single word saves the round.
* **Words in an id or a test's handle** change with the language, and two
  with one translation are one. An id is a key or a number; some `debug_selector`s
  on the desktop have words in them still, for tests, which run in English.
* **Core's `&'static str` fields** stay so; those that were consts become
  `Word`, which says itself in the language there is *when it's asked*. One
  kept in a struct since yesterday's language is right; a `.text()` kept
  isn't.
* **Merges**: every part touches `left.txt`. It's sorted, one file a line, so
  two parts meet only where they shouldn't; `./dev words lower` after a merge
  puts it right.
