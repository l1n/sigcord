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
  A refused sticker, GIF or slash command leaves the reply too (the phone
  closed it first).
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

## Enter and new lines (`engine/enter_key.rs`, `rich/source.rs`, `lib/enter_key.dart`, `app/message_box.rs`)

* **On-screen keyboards.** Enter starts a new line, in a new message, an
  edit and a story's reply, in chats and threads, and on the friend map (a
  friend's card and a map story's reply); the Send (Save edit) button sends. As Signal's and Discord's phone apps. The composers asked
  the keyboard for a Send key, so no second line could be typed. Settings
  has Signal's "Enter key sends", off at first, kept with this device's
  other settings (never synced); its words are core's. The boxes ask for a
  capital at the start of a sentence, as those apps' do.
* **Hardware keyboards**, and the desktop app: Enter sends, Shift+Enter
  starts a line, whatever the setting. Android's on-screen keyboards may
  type Enter as a key press too; it has no scan code, so it isn't taken for
  a real one (nor is `adb shell input keyevent 66`). The Enter that ends an
  input method's composition does neither: Android's never reaches the app,
  and iOS's and the desktop's are left alone while text is composed.
* **The desktop's boxes** were one-line inputs. Shift+Enter did nothing, a
  paste lost its line breaks and an edit of several lines was drawn as one.
  Now they're text areas that grow to twelve lines, then scroll. Shift+Enter
  in an open list starts a line rather than picking.
* **What an edit opens on** is `rich::source`: the text that, sent as it
  is, makes the same message. Formatting comes back as markers; what only
  looks like a marker (`*sic*`, the shrug's arms, from Signal's own app or
  typed escaped) comes back with a backslash. Two things can't be written
  as markers and are dropped by an edit: a style over nothing but spaces or
  a line break, and code around a mention. A code block (three backticks,
  `rich::fenced`) goes as Signal's one style for code: its fences, the line
  breaks beside them and a language's name aren't in the message, so an
  edit has fences where there are lines of code or a backtick in it, and no
  language. Before, two backticks showed at each end. Lists,
  quotes, blank lines and indentation are plain text and stay as they are.
* **Backslashes.** `\*`, `\_`, `\~`, `\|`, a backtick and `<` after a
  backslash are themselves, as on Discord. Before anything else a backslash
  is a backslash.
* **Whether anything changed** ignores only what trails the text, which
  isn't sent; the first line's indentation counts.
* **Signal's own app** shows the same lines: a newline is a newline there.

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
  arrows move, Esc closes, on a phone's hardware keyboard too: there Enter
  sent `:fi` with its list open. A phone's row is highlighted once a key is
  pressed on one; its on-screen Enter still does as "Enter key sends" says,
  as rows there are tapped.
* **Threads and posts** have the same three lists, `:`, `@` and `/`, as
  they're the same composer to whoever's typing: one piece of code for both
  in each app. What a "/" command posts there goes in the thread, as a reply
  to its first message, and a bot's answer follows it. Not offered there
  (`commands_at`): /thread and /giphy, which are the channel's, and installed
  apps' commands, as a use in a reply isn't sent to the app.
  New Post's message has the first two, and whom it mentions goes out as a
  mention; "/" isn't offered, as a post starts with a message. The box a
  scheduled message is edited in has them too, from the chat it's for:
  it's opened from Home as well, with another chat behind it.

## The attach menu (`attach_menu.rs`, `app/attach_menu.rs`, `lib/attachments.dart`)

* **One menu**, the computer's ⊕ and the phones' +, a chat's and a
  thread's: its rows, the button's name and why a row is off are core's.
  The computer's thread had none, and the phones' button named only files.
* **In a thread.** It takes files, a contact and a voice message, all
  as replies to its first message, which is what puts them in it. Not a
  poll: Signal's carry no reply (its Android app drops one that a poll
  has), so it would land in the channel; the row is there, off, saying so.
  Slowmode leaves only the files, which wait for Send.
* **What can't be a reply says so.** A poll or view-once media sent while
  the composer says "Replying to" goes without it, as from Signal's apps,
  and the reply stays for the next message. Create Poll says that under its
  title, and view-once in place of "Replying to" (`no_reply`). A contact can
  be one, and is ([contact cards](contact-cards.md)).

## Drafts (`lib/drafts.dart`, `app/drafts.rs`)

* **Each chat its own.** What's typed and not sent (the text with its
  mentions, the files waiting, the view-once switch) stays in the chat it
  was typed in, and is there when that's opened again. One box serves every chat, and it carried its words along to the
  next one opened: a tap on a notification put them in front of other
  people.
* **A refused send** goes back to its own chat, if that was left meanwhile.
* **Not saved.** Drafts last as long as the app runs, on this device. The
  computer's updates wait for them (Updates). Saving them would mean unsent
  words on disk; Signal keeps its own that way, so it could come.
* **A reply that waited behind App lock** ([App lock](app-lock.md)) goes
  into its own chat's draft at the unlock, after what's there. Unlike a
  draft it's saved until then.
* **A thread's box is its own**, and is kept the same way, with its files,
  when the thread is closed: a notification closes it over a reply half
  typed.
