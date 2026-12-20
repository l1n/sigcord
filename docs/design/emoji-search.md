## Emoji picker search (`emoji/search.rs`, guild-ffi `emoji_search.rs`, `app/emoji_search.rs`, `lib/emoji.dart`)

The phone's picker had a search the desktop's lacked, ranked by Dart code
of its own. Two rankings drift apart, so the search is guild-core's and
both apps call it: the desktop directly, the phone through `emoji.search`.

* **Ranking, Discord's.** The server's own emoji first, then the standard
  ones. Within each: an exact name or shortcode, then a match at the start
  of a word, then a match anywhere, keeping picker order within each tier.
  At most 400.
* **Forgiving input.** Colons and case don't matter (`:Fire:` is `fire`). A
  space and an underscore are the same, so `heart on fire` finds
  `:heart_on_fire:` and `party parrot` finds `:party_parrot:`. A word can
  start after a hyphen (`rex` finds the T-Rex). Standard emoji also match
  gemoji's other shortcodes (`+1`, `satisfied`), as Discord's do.
* **Only usable server emoji.** Outside a server the picker shows none of a
  server's emoji, so a search finds none either.
* **The desktop's keys**, as Discord's: the box has the keyboard as soon as
  a picker opens; while it holds a query the results take the tabs' place,
  the arrows move a highlight through the grid, Enter picks it, and Esc
  clears the query, then closes the picker. Pointing at an emoji highlights
  it, and the footer names the highlighted one.
