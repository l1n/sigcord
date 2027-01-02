## Discord's markdown in bridged posts (`discord.rs`, `engine/discord.rs`, `app/text_blocks.rs`, `lib/text_blocks.dart`)

A bridge hands over what was typed on Discord, markers and all: live posts
as Signal messages, a channel's past as copied history. Our apps keep that
and read it each time it's shown, so what was copied or posted before this
looks right too, and a fix to the reader needs nothing copied again.

* **Only for a bridge called Discord** (`Bridge::is_discord`): a message by
  the account a server's manifest lists as one, headed `🪝 Name`. What
  anyone else writes, here or in Signal's app, isn't read for quotes,
  headings or lists: `# 1` from them is `# 1`. What people type in our box
  has the styles it had (`rich.rs`).
* **The reader** (`discord/parse.rs`) follows Discord's app, which matches
  each marker with a pattern (simple-markdown), rather than CommonMark.
  Styles, in each other; `code` and blocks of it, in which nothing is read;
  `>`, `>>>`; `#` to `###`; `-#`; lists, in each other and numbered, in
  which each number follows the first; `[words](address)`, `<address>`,
  addresses; backslashes. Compared with discord-markdown-parser 1.3.1 on
  37,044 texts, 36,876 came out the same. What's left are choices: a list
  deeper than 10 stands under the tenth, markers more than 12 deep are
  text, a `:name:` keeps its underscores, and a link goes to http and https
  only. A custom emoji is a `:name:` by then, made by the sidecar.
* **Hostile posts.** The time it takes grows with the post's length and no
  faster: what has no end is looked for once (`Dead`). 4,000 characters of
  any one marker take at most 0.16 s in an unoptimized build
  (`nothing_takes_long`), and 6,000 posts of markers thrown together are
  tried in each run of the tests.
* **Nothing read is kept.** A page of 50 is built from the text each time.
  In an optimized core that takes 0.4 to 0.7 ms with one post in ten
  marked and 3 to 5 ms with all of them (0.5 and 3 without the reader). A
  search of 15,000 such posts takes 23 ms rather than 12, as one without a
  marker isn't read at all.
* **What the apps get** (`discord/view.rs`): `MessageView::body` is the
  words, with what stands before a list's items; `spans` are the body, as
  for any message; `blocks` say which spans are drawn together and how
  (`Shape`, a quote's bar, how deep in a list, its marker, which lines read
  from the right). A post that's words alone has none and is drawn as any
  message. So notifications, screen readers, pins, the mentions inbox, a
  reply's quote and a thread's preview have words without a marker, and no
  app reads markdown.
* **Links under words** say where they go: over them on the computer, on a
  sheet first on a phone (Open link, Copy link), and to a screen reader.
  Words that name another site than the link's (`[signal.org](https://evil.example/x)`)
  are followed by the real one in brackets, in the body itself, so also in
  a notification (`discord/address.rs`). Invisible characters and dots that
  only look like one don't get round it, nor do letters turned round.
  Letters that look like others (а for a) aren't compared.
* **Copy Text** takes the markdown, as on Discord. Selected words are
  copied as they're shown.
* **Search** looks through the words as shown, and where a link under words
  goes. Not the markers: `**` finds nothing in a post.
* **What goes out** (`discord/signal.rs`): a reply's quote, a forward, a
  report and a followed channel's copy have no marker, as they may be read
  in Signal's app or where nothing says they're from Discord. They're in
  Signal's styles: a heading is bold, a quote has ▎ before each line, a
  list • or its number, and a link is followed by its address. Signal has
  nothing for underlined or small text, a heading's size or a block of
  code, so those are words. `read` takes such a text as it is, by its
  styles: a quote of a post we don't hold is drawn so.
* **What members write goes to Discord in its markdown**
  (`discord::written`, `discord/write.rs`). It went as plain words, so a
  spoiler from here could be read there. Now Discord shows the same words in
  the same styles, and what was typed plainly (`2 * 3`, `1.`, `<@5>`)
  doesn't turn into anything.
  * What's written is read back with our own reader, and only goes if it
    says the same: first as it stands, as most texts need nothing, then with
    backslashes, then with an invisible space beside each marker. Rules for
    which markers may touch which would be long, and wrong somewhere.
  * Code can't have `||` in it while it's hidden: then it's words. A hidden
    link is hidden whole. A space's style isn't kept.
  * A text that doesn't fit in one post (1,990 characters, markers too) is
    cut between lines or words, and each post has all its markers.
  * Fletcher gets it as `markdown`, a list of posts, beside `content`, the
    plain words: commands are read from those, and a Fletcher from before
    this posts them. So `content` has "■■■■" for what's hidden. Without
    styles there's only `content`, and Fletcher escapes it as before.
  * An edit is of one post. With no room for its markers it goes as
    `content`. Of a message in several posts Discord's edit changes only the
    last, as before: we keep one id of it.
* **Not done:**
  * In Signal's own app a live post still shows its markers. The bridge
    could send Signal's styles, but then ours would lose the headings, small
    text and links; what would bring those back is being worked out.
  * A date (`<t:1767225600:R>`) is shown as it was typed. So is a mention,
    unless Fletcher sends its name.
  * A file's or a thread's name with markers in it (`📎 _a_.txt`) is read
    as markdown: the sidecar writes them in the post's text.
  * After a `>>>`, the sidecar's `📎` lines are in the quote, as
    everything after one is.
  * Quotes, headings and lists for what people type in our apps. The apps
    could draw them, but not `rich.rs` send them: it makes Signal's styles
    from what's typed, and those have no blocks. They'd have to travel
    beside the message, and the box, edits and Signal's users' view of it
    would each need an answer.

The pictures: `./dev shot '15md*'`, and on a phone
`integration_test/markdown_shots_test.dart`. Both have the demo's
`DISCORD_POSTS`.
