## What we type, and @mentions (`client/prepare_text.rs`, `mention.rs`, guild-ffi `mention.rs`, `lib/mention_field.dart`, `app/mention.rs`)

What other people receive mustn't depend on which of our apps the author
used. Each app once shaped the text itself, and they drifted: the phone
sent an edit's or a caption's `:white_check_mark:` raw while the desktop
sent ✅, and the phone wrote mentions by swapping names for ACIs, so
"@Adam" typed after picking "@Ada" went out as a mention of Ada plus an
"m". Core now does it, once, and the apps hand it what was typed.

* **One way to make text.** A message, an edit and a file's caption all
  go through `prepare_text`: AutoMod, trailing space trimmed (leading
  space kept, as someone may indent on purpose), refused if empty (a
  caption may be), `:shortcodes:` expanded, then Discord's formatting
  and `<@aci>` made Signal's body and ranges. The control-message check
  looks at the body that goes out, so `**🛡sg1** …` can't slip past it.
  The apps don't trim, expand or check; they only decide whether to
  send at all (an emptied edit offers Delete on the desktop, and does
  nothing on the phone).
* **A refused send loses nothing typed.** When core refuses (AutoMod, a
  timeout, no permission to post), what was typed, the staged files and
  the reply come back to the composer, unless something new took their
  place meanwhile, on both apps and in threads; core's words say why.
  The computer gave text and files back only for AutoMod and closed the
  reply for good, and the phone's channel composer gave nothing back.
* **Core refuses what the view says can't be done, before anything
  goes** (`client/send_rules.rs`). Every way of posting (text, files,
  voice notes, view-once media, GIFs, stickers, polls, slash commands,
  threads, a notification's Reply, share-in) asks the rule behind the
  chat's `can_send` and `can_react` (`Engine::send_hold`, `react_hold`):
  not joined, an announcement channel or "Only admins" group we don't
  run, a timeout, rules or onboarding first, the age gate, an archived
  thread, a forum's chat, slowmode. Its words are the composer's
  (`paste::upload_refusal` for files). Only the backend refused an
  announcement channel, so a notification's Reply there showed the mock's
  "not allowed: only admins can send to this group". A refusal Signal
  still gives (our copy of the group was stale) is said in core's words
  too: what now holds us, else "Couldn't send: Signal didn't allow it."
  The age gate holds people, not the admin daemon, which confirms its
  age at start so bots and webhooks still post in bridged NSFW channels.
* **A mention is a range, not a name.** Picking someone from the list
  marks the "@Name" it puts in the box as a range naming their ACI: the
  desktop's input keeps it as a token, the phone's controller
  (`MentionController`) moves it as text is typed or pasted around it.
  Deleting into one takes it whole, as the desktop's pill goes; typing
  inside one leaves its text, no longer a mention. Core's
  `encode_mentions` writes the ranges out as `<@aci>`, so a name typed
  by hand stays text, and two people with one name each get their own.
* **One list.** `Client::mention_candidates` says whom `@query` offers:
  in a server channel, its members who are in the channel's Signal group
  (a private channel doesn't offer people who can't read it), then
  @everyone, @here and the roles we may mention; in a 1:1 chat the other
  person (Discord's DMs offer them; Note to Self, no one); elsewhere the
  group's members. A name matches if it starts with the query, then if a later
  word does ("love" for Ada Lovelace), then anywhere inside it ("ace"),
  each tier by name. Group mentions keep up to a third of the list, so a
  long list of names can't push @everyone out. The apps ask for as many
  as fit (desktop 12, phone 9) and draw them.
* **Left in each app.** Spotting the `@query` at the cursor runs on every
  keystroke, so it stays local; the two rules differ slightly (the
  phone's excludes `<`, `>` and `@` from a query).

## Typed shortcuts and emoji suggestions (`typed_shortcut.rs`, `client/typed_shortcut.rs`, `emoji/complete.rs`, `app/composer_lists.rs`, `lib/composer_lists.dart`)

Two things Discord's message box does with text instead of posting it.
`+:tada:` reacts to the newest message, and `s/old/new` edits your own last
one, its first "old" replaced. `typed_shortcut::runs` says which text goes
to `Client::run_typed` ("/" commands too), which acts, or sends the text as
typed; both apps' channel and thread composers ask it and have no check of
their own.

* **What was on screen.** The app passes the newest row it showed as Send
  was pressed, before anything waits. A message that lands on the way isn't
  touched, and if the one meant was deleted meanwhile nothing is done.
  Deleted lines are passed over. Any other newest row is the target, and if
  it can't take a reaction (a call's line) core says so rather than reach
  past it. In an empty thread or post it's the first message.
* **The reaction** is one picked in the picker: the same emoji (the server's
  own first, animated too; standard ones only outside a server), the same
  permission, and counted in Frequently Used. It only adds, so typing it
  again doesn't take yours back. `+` and the emoji itself does the same, as
  that's what picking a suggestion leaves in the box.
* **The replacement** goes through `edit_message`, so AutoMod and what can
  be edited hold. It looks in the text as typed (formatting markers
  included), case and all, never inside a mention's id. `\/` is a slash in
  "old". Everything after the second slash is new text, a last slash too,
  which people report of Discord. If your last message isn't plain text it's
  refused: an older one isn't edited instead.
* **Anything else is a message**: an unknown name, words after it, `s/foo`,
  several lines, a caption, and either one in a reply (our choice: a
  reply names a message, and it isn't the one the shortcut would act on). To send `s/a/b` as text, put it in backticks.
* **Refused**, the text stays with core's words for why.
* **Slowmode** doesn't hold a reaction or an edit in core, but both
  composers hold Send while it counts down, shortcuts included.
* **Suggestions.** A colon and two letters list the server's emoji and
  standard ones that match, by the picker's search, after a `+` too, but
  with names that start with it first, the shortest first, as Enter takes
  the top one: `:fi` had `:heart_on_fire:` there and no `:fire:`. Picking
  one puts in the emoji, or `:name:` for a server's. Enter and Tab pick,
  arrows move, Esc closes.
* **Threads and posts** have the same three lists, `:`, `@` and `/`, as
  they're the same composer to whoever's typing: one piece of code for both
  in each app. What a "/" command posts there goes in the thread, as a reply
  to its first message, and a bot's answer follows it. Not offered there
  (`commands_at`): /thread and /giphy, which are the channel's, and installed
  apps' commands, as a use in a reply isn't sent to the app. The New Post
  form's fields have no lists.
