## Fletcher on Signal (a proposal)

Fletcher has some 260 commands on Discord (`!roll`, `!wiki`). People on
sigcord see others use them through the [bridge](bridges.md), but what they
type themselves goes to Discord as a webhook's post, and Fletcher leaves
webhooks alone. This is how they could use the commands too, and what it
takes for Fletcher to be at home on Signal: in a 1:1 chat with it, or as an
app in a server.

Only the first step is built, in Fletcher's `sigcordcommands.py`, and it's
off until its owner has read this (`commands = yes` in `.fletcherrc`'s
`[sigcord]`).

### How a command works there

A message that starts with a command's trigger reaches a handler,
`function(message, client, args)`. What it returns is posted, or it posts by
itself (`sendWrappedMessage(text, message.channel)`). Before that,
`allowCommand` asks for the rights the command names (`admin`: channel,
server or owner) in that Discord server. What's set for a server or a person
is looked up by Discord's ids.

Counted from the code of Fletcher at 88c2a34e: every `add_command`, and for
each what its handler, and the functions it hands the message to, take from
`message` and `client`. Of 259:

* **119** take only what a Signal message has too: its words, its author's
  name, where it is, what it answers, its files. They'd work as they are if
  given something in the shape of a Discord message. That's an upper bound:
  16 of them also look up settings or the database, and reading code finds
  what a handler names, not what it does with it.
* **46** ask for rights in a Discord server, and **78** more take its
  members, roles, channels or settings. 16 take something else Discord alone
  has.
* 44 answer with files, 14 with embeds, 3 with buttons.

25 have been run with such a stand-in, in tests: the first step's. The
Matrix bridge has nothing to borrow. It copies messages too, and never runs
a command.

### Three places

**A bridged channel.** Someone on sigcord types `!roll 2d6`. It's posted on
Discord as ever, and then Fletcher runs it, answering in the Discord channel
as to anybody there. The bridge takes that answer to sigcord like any other
message of Fletcher's. So everyone sees question and answer on both sides,
once, and there's no new way to answer. It's in the sidecar's line behind
other posts, and costs Signal one message.

**A 1:1 chat with Fletcher**, from any Signal app. The bridge's account is
Fletcher's own and is there already, but it reads 1:1 messages for codes only.
The sidecar would pass on those that start with `!` and nothing else
(`command {chat, text, who}`), and take the answer (`say {chat, text,
files?}`). `chat` and `who` are made up by the sidecar for one run, so that
Fletcher still learns nobody's Signal account. A plain Signal group is the
same, but anyone can add the account to one, and then everybody there has it
answer. So groups come after 1:1 chats, and only where somebody has asked it
to (`!here`).

**As an app in sigcord.** Everything needed is in our apps and in
`guild-core` (`Client::register_command_list`, `interactions`,
`reply_to`, `reply_privately`, `reply_with_components`), and is used by
guild-admind's `--command`, which runs a program for each use. The sidecar
can do the same with Fletcher in the program's place: `/roll` is in the list
as one types, with its options, and a wrong use is answered privately. What
it gives beyond `!roll`: people find it, an answer only they see, and buttons
for the three commands that have them. A server holds 100 commands of all its
apps together, and every member's app keeps the list, so Fletcher offers the
25, not 259. The app directory is of use only once Fletcher should be in
servers that aren't bridged.

### Who may do what

To Fletcher, a person on sigcord is nobody until they've linked their
accounts (`!sigcord-link`, on its way). By file, counting registrations:

| File | All | Anybody, now | Anybody, later | Once linked | Discord only |
|---|---|---|---|---|---|
| swag | 101 | 13 | 63 | 9 | 16 |
| janissary | 45 | 0 | 1 | 1 | 43 |
| text_manipulators | 26 | 12 | 6 | 2 | 6 |
| messagefuncs | 22 | 0 | 1 | 2 | 19 |
| commandhandler | 12 | 0 | 3 | 2 | 7 |
| schedule | 7 | 0 | 0 | 5 | 2 |
| sheetsjournal | 6 | 0 | 0 | 0 | 6 |
| findmy, sentinel, github | 10 | 0 | 0 | 10 | 0 |
| pinterest, mathemagical, derpibooru, danbooru, chronos, daughter | 9 | 0 | 9 | 0 | 0 |
| googlephotos, versionutils | 7 | 0 | 3 | 1 | 3 |
| matrixbridge, minedcraft, chatter, greeting, main, retrothread, sigcordbridge | 14 | 0 | 0 | 0 | 14 |
| together | 259 | 25 | 86 | 32 | 116 |

* **Anybody, now:** they need the words after them alone, and answer in a few
  words. `!roll !2stats !amulet !bail !fight !fling !kao !nextfullmoon
  !nextnewmoon !nice !smbc !wiki !xkcd`, and `!endertext !fraktur
  !galactictext !md5 !morse !smallcaps !smoltext !unendertext !unfraktur
  !ungalactictext !unmorse !unzalgo`.
* **Anybody, later:** harmless too, but they ask another site (some on the
  owner's paid key), send a picture or a lot of words, or need a small
  change. Each is looked at before it's added. This sorting is by what they
  say they do; only the 25 were read line by line.
* **Once linked:** somebody's own things, such as reminders, notes and
  accounts elsewhere.
* **Discord only:** they read or change the Discord server, its members or
  its messages, or ask for rights. A link proves who somebody was when they
  made it. A stolen code would give that person's roles here, and it
  shouldn't give their say on Discord too. So these stay where they are, at
  first also for who's linked.

**How that's kept.** By a list of what's allowed (`FOR_ANYBODY`, by file and
name). A command that isn't on it doesn't run, so a new one doesn't either,
nor one of the same name from another file, or one that has come to want
rights. Besides, a command gets a stand-in with nothing in it: no server, no
client, no history, and for an author a name and an id nobody has (-1, as 0
can stand for "no owner set"). That stops most that would be listed by
mistake, but not all: a handler can still reach what its own file holds, such
as the settings, the database and the keys to other sites. So the list is the
wall, and a handler is read before it goes on it.

**Who's linked** is the sidecar's to know (`bridge.redb`), and it says only
"Discord user so-and-so" (`GuildLinks::user_of`, to be written). Then the
author is that member of the Discord server, as if they had typed it there.
Commands that answer by DM do so on Discord.

### What could go wrong

* **Loops.** Fletcher runs nothing that it wrote itself, and the sidecar
  passes on nothing its own account sent. So an answer is copied once and
  read by nobody as a command. Another bot on Signal could still go back and
  forth with it: each person has 5 uses a minute, each channel 10, and then
  it's silent.
* **An answer twice** in a bridged channel would need two ways there. There's
  one: on Discord, and across. That's also why `/roll` in a bridged channel
  has to answer that way, and only answers that one person sees go over
  Signal.
* **Signal's uploads.** A file costs about 7.5 s of an allowance shared with
  the bridge's photos and history, and so do words over 2,000 bytes. The
  first step sends words alone, at most two messages, and takes 300
  characters, of which none of the 25 makes a message over 2,000 bytes.
  Pictures later: one at a time, behind live posts, and a link when there's
  no room.
* **Fletcher's good name.** It repeats what people type. From sigcord its
  answer notifies nobody, and a link can't hide under other words.
* **Secrets in answers.** Errors aren't repeated, only that it didn't work.
  Whatever is somebody's own is answered privately or not at all, and never
  in a channel because a DM failed. What `sigcordcommands.py` logs is the
  command's name, not who used it or what they wrote.
* **A handler that hangs** is ended after 10 s. One that computes without a
  pause isn't, there as little as on Discord: none of the 25 does.

### What comes first

1. **`!` commands in bridged channels, for anybody: the 25.** Built and off.
   `!help` lists them, and for any other command Fletcher says that it works
   on Discord only.
2. **More for anybody**, from the second column: links and lookups first, then
   pictures, within the allowance. A day or so each time.
3. **`/` commands in bridged servers**: the same ones, in the list as one
   types. Two ops in the sidecar. No change to our apps.
4. **1:1 chats**, with the same list.
5. **Once linking is live**, one's own things: reminders first. They need to
   decide where a reminder set on Signal goes.
6. Groups, buttons, the app directory, and Fletcher in servers that aren't
   bridged, if anyone asks.

### For its owner to say

* Is it on for every bridged server, or server by server?
* Should Fletcher say that a command works on Discord only, or nothing at
  all? (Built: it says so.)
* In 1:1 chats, does it answer anyone on Signal, or only members of a server
  it's in? Members only would be the careful start.
* May people on sigcord use what costs money per use (translation, speech to
  text, pictures made by a model)? If so, with a limit a day.
