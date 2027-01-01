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

An error is written small and without a full stop ("no such channel"), as it
also goes into a log or after a colon. Where it stands alone it's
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

7,307 strings in 615 files aren't through yet, some 5,650 different. Of
those, 1,400 have parts; some 120 places choose between one and many. 1,650
start with a small letter: most are errors for us or an `{e}` in somebody's
sentence, and each wants a look: a word nobody reads gets a comment, not a
translation.

Parts that don't meet in a file, each for one agent, in this order where it
says so (0 is done):

| | What | Strings | Files | How |
|---|---|---|---|---|
| 0 | **What reads words back**: the lists' second table, the two panics first | | 20 | thought; first, alone |
| 1 | **The gluing helpers**: `says::of`, `spoken_line`, `typing_line`, `together`, `names_line`, and the `{}` that `spoken::words()` and App lock's note fill themselves (`and_list`, `possessive` and `sentence` went with 0) | | 30 | thought: each caller's phrase whole. Before the files that call them |
| 2 | `guild-core-base` | 550 | 41 | half mechanical; audit, automod, presence and the manifest's refusals have parts |
| 3 | `guild-core-screens` | 1,086 | 50 | `asks.rs`, `scheduled.rs`, `notify_profiles`, `spoken.rs`: many parts and counts. Two agents, by file |
| 4 | `guild-core-signal`, `-files`, `-calls`, `-engine` | 1,032 | 67 | `entry.rs` is mechanical; `special.rs` is what Signal's own say, and partly sent |
| 5 | `guild-core-friends`, `guild-map` | 580 | 29 | thought: sentences made of where, when and who |
| 6 | `guild-core`, `guild-ffi`, `guild-presage` and small ones | 1,027 | 122 | sorting more than translating: two of three are errors for us. Errors people see become `ClientError`'s |
| 7 | Desktop: `app/` | 663 | 87 | mechanical where core has the words, and first ask whether the phone says the same (see 9) |
| 8 | Desktop: the rest (settings, forms, updates, discovery, the map) | 810 | 67 | the same |
| 9 | Dart | 1,390 | 107 | every one moves to core. 311 of them core or the desktop says already, word for word: those go first, with 7 and 8. Four agents, by screen: servers and admin; chats and messages; calls, map and stories; the way in, moving and updates. They meet in `pure.dart`, and nowhere else if each area has its own `areas.rs` route |
| 10 | Kotlin and Swift | 238 | 46 | half are for us; channels, calls' buttons and the widgets ask core through `Pure` |
| 11 | Headings in capitals (80), and words kept (the lists) | | 60 | mechanical; last |

What could go wrong:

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
