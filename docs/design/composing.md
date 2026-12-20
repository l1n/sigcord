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
