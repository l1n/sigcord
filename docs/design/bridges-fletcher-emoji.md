## Fletcher's half of bridged emoji

Fletcher is the bot on Discord's side ([Custom emoji on a
bridge](bridges.md)). The guilds named in its settings (`[sigcord]
emoji`) have their own emoji and stickers sent to sigcord; taken out of the
settings again, they're taken off the server here with one edit.

### What Fletcher sends, and when

* **`emoji_sync`**, one call for the emoji and one for the stickers. It looks
  at both every 30 s, and sends what's the same at two looks and isn't what
  sigcord has: an admin adding twenty emoji is one sync, not twenty. Each has
  the whole list; the list that's left out stays as it is. It waits until no
  post, reaction or copied channel wants to go.
* **After one that made a pack**, the next for that list waits ten minutes,
  and after a failure an hour, then two, up to a day: Signal lets an account
  make 50 packs, and then one more each 72 minutes, and a try that fails may
  have cost one. It's written down before it's sent, so a restart doesn't
  begin anew. The account lacking Manage emoji is said before anything is
  uploaded, and costs only ten minutes.
* **Pictures** come from Discord's CDN, fetched by Fletcher (the sidecar
  never goes to Discord), and are kept in its data folder by the emoji's id:
  a picture never changes, a new one has a new id. Those of emoji that are
  gone are deleted.
* **Drawn stickers** (Lottie) are left out: Signal can't show them.

```
emoji_sync {
  guild: id,
  emoji: [{id, name, animated, fallback, path}],
  stickers: [{id, name, emoji: tags, format, path}]
}
→ {emoji, stickers, packs, uploaded, names: {id: our name},
   need: [ids sent without a picture], failed: [{id, why}], unchanged?}
```

`fallback` is the real emoji that Signal's own apps show in its place: the
one Fletcher would have reacted with if the emoji weren't here. The first sync
of a big guild can take minutes, and other requests are answered meanwhile.
`!sigcord-status` says how many of each are on sigcord, and if they aren't
all, why and when it tries again.

### In posts and reactions

* **Messages, edits and copied history** have Discord's own markup
  (`<:name:id>`), which the sidecar turns into ours.
* **A post's stickers** are in its words as `[sticker: Wave]`, and a live
  post, or its edit, names them too: `stickers: [{id, name}]`. Those the
  sidecar has go as stickers, and lose their line of words ([bridges.md](bridges.md),
  Stickers).
* **Reactions** have the emoji as Discord writes it. One that sigcord has no
  picture of goes as the nearest real one, by the words in its name.
* **What comes back** has the guild's emoji as Discord's markup, which a
  webhook can use. A reaction has `custom: {id, name, animated}` beside it. A
  sticker of the guild's is `content: "[sticker Wave]"` and `sticker: {id,
  name}`; a webhook can't send stickers, so its picture is posted.

## Other servers' emoji (`guest_emoji.rs`, `Bridge::guests`, guild-admind `bridge/guests.rs`)

People with Nitro use emoji and stickers of servers the bridge has nothing
to do with. By themselves such an emoji is `:name:` in a post and the nearest
real emoji as a reaction, and such a sticker is its name in words. Discord
gives out each one's picture to anybody with its id, so they can be had too,
for the guilds named in Fletcher's settings (`[sigcord] guests`). Here
they're called guests.

```
emoji_sync {
  guild: id,
  guests: [{id, name, animated, sticker, fallback, path}]   // the last used first
}
→ {guests, packs, uploaded, need, failed, out: [ids an admin took off]}
react {id, emoji, user, remove, near}        // near: the real one to take meanwhile
post {…, stickers: [{id, name, path?}]}      // path: another guild's, its picture
```

A sidecar that takes these says so when it's ready (`guests`). Without that
Fletcher sends none of them, and goes on as before.

* **Which.** Those used in posts and reactions the bridge carries, in
  channels that everybody in the server can read: what's in the server's
  records, all its members' apps have. One use is enough. At most 200: when
  there are more, those not used for longest go. Fletcher notices them,
  keeps when each was last used, and takes the pictures, as it does for the
  guild's own. When it's turned on, it reads the last 100 messages of each
  bridged channel once, so what's on people's screens gets its pictures too.
* **When.** Signal lets an account send 50 packs, and one more each 72
  minutes, and a pack can't change. So guests are collected, and go as a
  small pack of only the new ones: the first five minutes after it's
  noticed, and then at most one each 80 minutes for all bridged servers
  together. That's less than what comes back, so the 50 stay for the
  guilds' own, which go first. The eleventh small pack is instead one with
  all the guests, for apps to fetch again once, not each time. Live posts,
  files and history go before any of it.
* **Names.** The guild's own choose first, and a guest never takes the name
  of a standard emoji: a guest called `fire` is `fire_2`, or it would be in
  place of every 🔥 that somebody types as `:fire:`.
* **In the picker: no.** They're only drawn. On Discord the bot can't use an
  emoji of a server it isn't in, so one picked on sigcord would arrive as
  something else. Pressing a guest that's already under a message is fine:
  Discord lets a bot add to a reaction that's there. Anywhere else (an older
  app's picker has them) it goes as its stand-in.
* **In our apps.** The guests are in the manifest as all the emoji are, or
  no app would draw them, and the bridge names their packs in its own entry
  (`Bridge::guests`). The emoji picker, Frequently Used, the suggestions
  after `:` and the sticker shelf leave out what's in those packs, and the
  audit log doesn't say when the bridge changes them. The server's settings
  list them apart, where an admin can take one out; then it stays out. (If the
  whole pack is unknown there, the server went back to records from before it,
  which is nobody's wish: they're put back.) Two
  hundred are about 4,000 characters of records, in three messages, each
  time the list changes.
* **Older apps** have them in the picker, after the server's own. They don't
  know the field, so it's outside a change's id and a snapshot's, as
  `Bridge::channels` is ([Bridges](bridges.md), Older apps). A change made
  with one has only what it changed, so the list stays; it goes only if that
  app changes the bridges themselves, or hands on a whole snapshot. The
  bridge looks at every start and sync, and says it again.
* **Reactions from before the picture.** Fletcher sends the stand-in along
  (`near`) and the sidecar chooses: the picture if it's there, else the
  stand-in, and it keeps which emoji that stood for (the guild's own too,
  until they're here). When the picture comes, it puts that in the stand-in's
  place: on messages of the last three days, at most 100 at a time, one each
  two seconds. On Signal nothing is sent for it (`swap_reaction`), as what
  Signal shows from the bridge stands for the one or the other either way, so
  Signal's apps show no change and notify nobody. Nor do ours: a custom emoji from somebody
  who had its stand-in there is no news (`reaction_notes.rs`). One from
  before that does, to who asked for reactions in servers, on their own
  messages. It waits for live posts, as everything here does.
* **Posts from before the picture.** Nothing is sent. Our apps draw
  `:name:` from the server's emoji when they show a message, so old posts
  get their pictures by themselves, if the name in them is the one we give:
  from now on an unknown emoji's name is written as ours would be. An edit
  for the others isn't worth it, as Signal's apps would write "Edited" on it.
* **Stickers.** The same, in the same packs, but for Lottie ones, which have
  no picture and stay words. A post can't get its sticker later, so the
  first time its picture goes as a file, and from the next time on it's a
  sticker. With no room for a file just then, it's the name in words.
* **Off.** A switch of its own, apart from the guild's emoji. Off, the
  guests go out of the server's records with one edit and no pack. Posts
  have `:name:` again, and so have reactions in our apps; Signal's own show
  the stand-in as ever. Taking a reaction back on Discord still takes it
  away here: the sidecar keeps the name it gave it under.
