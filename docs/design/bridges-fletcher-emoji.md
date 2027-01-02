## Fletcher's half of bridged emoji (a proposal)

Not built: Fletcher runs on a server and its commits deploy, so this waits
for the owner's go-ahead. Our half is in (DESIGN.md, Custom emoji on a
bridge). Until Fletcher sends `emoji_sync`, the guild's emoji reach
sigcord as `:name:` text and custom reactions from Discord are skipped,
as one Signal can't carry always was.

### What Fletcher sends, and when

* **`emoji_sync`**, with an id (it's answered), for each mirrored guild:
  * once `mirror` has answered for it (at start and after a reconnect),
    and before any `history` copy of it, so copied messages get our names;
  * after `on_guild_emojis_update` and `on_guild_stickers_update` (the
    `emojis_and_stickers` intent), at most one per guild per 10 s of quiet:
    an admin adding twenty emoji fires twenty events, and a sync may
    upload a pack. Every sync carries the whole list; one list left out
    (`emoji` or `stickers`) is left as it is, so each event can send only
    its own.
* **Pictures** come from Discord's CDN, fetched by Fletcher (the bridge
  never goes to Discord). Keep them in a folder of Fletcher's, one file
  per id (`emoji/<id>.png|.gif`, `stickers/<id>.png|.gif`), fetching only
  ids not there yet (`await emoji.read()`, `await sticker.read()`;
  Discord never changes a picture, a new one is a new id), and deleting
  files of ids that are gone. Send every item's `path`; the bridge reads
  only those it hasn't placed. GIFs are fine (they're made APNG); so is
  `image` (base64) instead of `path`, but a whole guild's in one JSON line
  is many MB.
* Leave out stickers whose format is Lottie, or send them: the bridge
  lists them under `failed`.

```
emoji_sync {
  guild: id,
  emoji: [{id, name, animated, available, path}],        // every emoji
  stickers: [{id, name, emoji: tags, format, available, path}]
}
→ {emoji, stickers, packs, uploaded, names: {id: our name},
   need: [ids sent without a picture], failed: [{id, why}], unchanged?}
```

Fletcher only needs to log the answer. `need` means a file was missing:
fetch those and sync again. `names` says what sigcord calls each emoji.

The answer can take minutes for a first sync of a big guild (hundreds of
stickers uploaded); other requests are answered meanwhile, so give it a
long timeout rather than holding anything else on it.

### What changes in what Fletcher already sends

* **Messages, edits and copied history:** send Discord's `content` raw,
  with `<:name:id>` and `<a:name:id>` as they are (if Fletcher turns them
  into `:name:` today, stop). The bridge maps them.
* **Reactions** (`on_raw_reaction_add` / `_remove`): send custom ones too,
  as `str(payload.emoji)` (`<:name:id>`); the bridge takes the guild's and
  skips others. Unicode as today.

### What Fletcher gets back

* **`message` and `edit` events:** `content` already has the guild's emoji
  as `<:name:id>`: post it as it is through the webhook (a webhook may use
  its own guild's emoji). A sticker of the guild's comes as `content:
  "[sticker Wave]"` and `sticker: {id, name}`. A webhook can't send a
  sticker, so post its picture (`https://media.discordapp.net/stickers/<id>.png`)
  as an embed, or just the text.
* **`reaction` events:** `emoji` is `<:name:id>` for one of the guild's,
  with `custom: {id, name, animated}`; make a `PartialEmoji` from `custom`
  and add or remove the bot's reaction. Others are unicode, as today. A
  sigcord member can now have several reactions on a message, as on
  Discord; each comes as its own add or remove.

### Sketch (discord.py)

```python
EMOJI_DIR = DATA / "emoji"; STICKER_DIR = DATA / "stickers"

async def picture(item, folder):
    moves = item.animated if isinstance(item, Emoji) else item.format == StickerFormatType.gif
    path = folder / f"{item.id}.{'gif' if moves else 'png'}"
    if not path.exists():
        path.write_bytes(await item.read())   # Discord's CDN, Fletcher's side
    return str(path)

async def sync_emoji(guild, emoji=True, stickers=True):
    data = {"guild": str(guild.id)}
    if emoji:
        data["emoji"] = [{"id": str(e.id), "name": e.name, "animated": e.animated,
                          "available": e.available, "path": await picture(e, EMOJI_DIR)}
                         for e in guild.emojis]
    if stickers:
        data["stickers"] = [{"id": str(s.id), "name": s.name, "emoji": s.emoji,
                             "format": s.format.name, "available": s.available,
                             "path": await picture(s, STICKER_DIR)}
                            for s in guild.stickers if s.format != StickerFormatType.lottie]
    answer = await bridge.ask("emoji_sync", data, timeout=600)
    if answer.get("need"):
        log.warning("emoji pictures missing: %s", answer["need"])
    prune(EMOJI_DIR, {e.id for e in guild.emojis}); prune(STICKER_DIR, {s.id for s in guild.stickers})

on_mirrored(guild):          await sync_emoji(guild); then start history copies
on_guild_emojis_update:      debounce(guild.id, 10s, sync_emoji(guild, stickers=False))
on_guild_stickers_update:    debounce(guild.id, 10s, sync_emoji(guild, emoji=False))

on_raw_reaction_add(p):      bridge.send("react", {"id": p.message_id, "emoji": str(p.emoji), "user": p.user_id})

on bridge "reaction" ev:
    emoji = PartialEmoji(name=ev["custom"]["name"], id=int(ev["custom"]["id"]),
                         animated=ev["custom"]["animated"]) if "custom" in ev else ev["emoji"]
    msg = await channel.fetch_message(int(ev["id"]))
    await (msg.remove_reaction(emoji, bot.user) if ev["remove"] else msg.add_reaction(emoji))
```

## Other servers' emoji (`guest_emoji.rs`, `Bridge::guests`)

Our apps' part is built. The sidecar's and Fletcher's aren't.

People with Nitro use emoji and stickers of servers the bridge has nothing
to do with. Today such an emoji is `:name:` in a post and the nearest real
emoji as a reaction, and such a sticker is its name in words. Discord gives
out each one's picture to anybody with its id, so they can be had too. Here
they're called guests.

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
  Discord lets a bot add to a reaction that's there.
* **In our apps.** The guests are in the manifest as all the emoji are, or
  no app would draw them, and the bridge names their packs in its own entry
  (`Bridge::guests`). The emoji picker, Frequently Used, the suggestions
  after `:` and the sticker shelf leave out what's in those packs, and the
  audit log doesn't say when the bridge changes them. The server's settings
  list them apart, where an admin can take one out; then it stays out. Two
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
  stand-in, and it keeps which emoji that stood for. When the picture comes,
  it puts that in the stand-in's place: on messages of the last three days,
  at most 100, one each two seconds. On Signal nothing is sent for it, as
  Signal's own reaction is the same emoji either way, so Signal's apps show
  no change and notify nobody. Nor do ours: a custom emoji from somebody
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
  away here.
