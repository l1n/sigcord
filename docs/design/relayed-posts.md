## Relayed posts: follows and webhooks (`webhook.rs`, `engine.rs`)

Discord's server does both of these. Here, a member's app does, posting
as itself with a header line our apps recognise:

* **Following an announcement channel** (`ChannelFollow` in the target
  server's manifest): only someone who manages channels there can add a
  follow, and only with themselves as `by`. Their app, when it receives a
  new post in the source channel from a Signal admin of it, sends
  `📢 Server #channel · Author` and the post (with attachments) into the
  target. A message shows as passed on only when its author is the
  follow's `by`, in the follow's target, and its header names the follow's
  source. Headed posts are never passed on again, so follows can't loop.
  Every device of `by` with our app hears each post, so the follow names
  one of them (`device`, a random id each install keeps in its data
  folder). That device passes a fresh post on at once. The others wait
  20 s, and step in only if no copy has reached them by then (our own
  messages reach our other devices). A device catching up on posts from
  while it was offline waits 5 s and checks the same way. "A copy" means
  the same header, text and attachment sizes, from us, sent after the
  post. Follows made before `device` existed have every device wait a
  random 0–4 s, then check. Edits and deletes of the post follow it the
  same way (`Command::CrosspostChange`): the app finds its copy (as above,
  with the post's text before the change) and edits or deletes it. The
  same device goes first, and the others skip a copy that already has the
  new text or is gone. Copies with files keep their text, since our apps
  edit only messages without files. A relay reads the post again just
  before sending, so a post changed while it waited goes out as it is by
  then. It also reads the post right after sending, so a change that
  arrived during the upload, when there was no copy to change yet, is
  made then.
* **Incoming webhooks** (`Webhook`): the manifest holds the token's SHA-256
  and the member whose app hosts the webhook. guild-admind takes Discord's
  payload over HTTP, compares the token's hash in constant time, limits
  posts to 30 a minute, and posts `🪝 Name` and the text. It announces its
  URL with a `WebhookHost` control event, which nobody acts on beyond
  showing it.
* **A webhook post's picture** (`avatar_url`, guild-admind's `avatar.rs`):
  the host fetches it itself and sends it as the post's name's persona
  before the post (see bridges.md, Pictures), so members' apps never see
  the link and it can't track them. The URL is the token holder's to
  choose, so the fetch is wary: only for a post whose token is right and
  that's under the webhook's rate limit (so pictures are held to it too);
  https only; the host's addresses must all be public (no loopback,
  private, link-local, CGNAT, unspecified, multicast or reserved ones,
  IPv4 or IPv6, nor IPv6 forms that reach them) and the one vetted is the
  one connected to, so a second DNS answer can't swap in a private one;
  no redirects; 5 s for everything; PNG, JPEG, GIF or WebP by both
  content type and magic bytes; at most 1 MB, read no further. A failure
  costs the post only its picture, and the URL isn't tried again for 10
  minutes. A name keeps its picture until a post names another URL, so
  the same URL isn't fetched or sent again. Webhooks have no default
  picture of their own; a post without `avatar_url` keeps its name's last.

* **Slash commands** (`SlashCommand`): the manifest maps each name to a
  member's bot account, and only that bot's app acts on `/name args`. The
  use is an ordinary message, so official Signal users can use commands.
  guild-admind passes it to the operator's program as JSON on stdin and
  replies quoting it. A command's `kind` puts it in an Apps menu instead
  of the autocomplete. A message command is sent as `/name` replying to
  the message, and a user command as `/name @them`. Both are still
  ordinary messages, so official Signal users can use them by typing. The
  bot's app reads the target from the reply (`target_*`: the message as
  it is now) or from the first mention (`target_user`). Older apps ignore
  `kind` and list them as typed commands, which still work. A command can
  be limited to some roles and channels (`roles`, `channels`: Discord's
  per-command permissions; whoever can manage commands passes the role
  limit). Our apps offer only what you may use there. The bot's app
  ignores other uses, since a typed `/name` from Signal's apps can't be
  stopped. Registering again keeps the limits.
* **Typed options** (`options.rs`, Discord's command options): a command
  lists what it takes: text, whole numbers, numbers, true/false, members,
  channels or roles, which may be needed, or limited to fixed choices. A
  use is still one message, `/weather city: Paris units: celsius`, or the
  values in order (one word each, and the last free-text option takes the
  rest). Members are @mentions or names, channels `#name`, roles `@Role`.
  Our apps show the options while the command is typed and won't send a
  use that's missing one. The bot's app reads the values (ids for members,
  channels and roles) and marks a use that doesn't fit, which Signal's
  apps can send. guild-admind then answers privately with what to type.
  For Discord's autocomplete, an option carries up to 200 suggestions,
  and our apps filter them as it's typed. Unlike choices, other values
  are fine. Discord sends each keystroke to the bot. Here, that would be a
  Signal message per keystroke, and it would show the bot what you're
  typing before you send it. So the bot keeps its list current instead,
  by registering again (guild-admind `--suggest NAME.OPT=FILE`, re-read
  every interval).
* **App directory** (Discord's App Directory and "Add App"): a bot lists
  itself in the directory channels it can see. The listing is a message,
  "🤖 Name", what it does and "Commands: /a, /b", and its author is the
  bot's account, so no one can list someone else's. Our apps show the
  listings in Discover → Apps, the newest per bot. Someone with
  manage_server and manage_roles adds the bot to one of their servers. Their
  app sends the bot's account the invite link 1:1 ("🤖 Add to Server:
  link"), lets it in if the link needs approval, and gives it the Apps
  role (manage_webhooks only, made if need be), so it can register its
  commands. Discord checks the adder's permissions before the bot joins.
  Here the bot can't check them, so guild-admind joins only with
  `--accept-apps`, at most one server every 30 seconds and 200 in all. It
  keeps its listing current with `--listing TEXT`.
* **Activities** (Discord's apps that run inside a call;
  `guild-core/src/activity.rs`). An app's listing carries lines such as
  "Activity: Sketch Together · https://sketch.example/play" (guild-admind
  `--activity NAME=URL`, up to 10). `Client::activities_here` offers those
  of apps in the chat's server, and of apps we installed. `start_activity`
  posts "🎮 Started Sketch Together (an activity by Ada): <url>?instance=<16
  hex>" and returns that link to open. Official Signal users see a tappable
  link (and its preview); our apps parse the line (`MessageView::activity`)
  and show a card with Join instead of the text and the preview. `running_activities` lists the last six
  hours' starts in a chat, newest first, one per session. The call view
  (desktop) and call screen (phone) have an Activities button for both
  kinds of call: what's running, and what to start. Links must be https,
  with a host and no login part (so "bank.example@evil.example" never
  passes), no fragment, and at most 300 characters. Names are at most 40
  characters, with no brackets or " · ", so the lines parse back. The
  session page gets the instance id and nothing about who joined;
  Discord's embedded SDK hands over your identity, but we don't.
* **User-installed apps** (Discord's apps installed to your account): a bot
  run with guild-admind `--anywhere` answers its chat commands in 1:1 chats,
  and its listing adds "Works anywhere". Discover → Apps then offers "Add to
  My Apps". The installed list is kept on this device (`apps.json` in the
  data folder). The app's commands show in every chat's slash menu, marked
  APP, with "Goes to Ada privately. Its answer is posted here under your
  name." In a chat the app isn't in (a 1:1, a plain group, a server it's
  not in), sending a use sends just that use to the app 1:1. The app's
  answer quotes the use; our app then posts it where you typed it, under
  your name, headed "🤖 Ada · /weather Paris". A private answer shows there
  to you alone. Server commands of the same name win, and in the 1:1 with
  the app itself the use goes as is. The 1:1 keeps the use and the answer,
  so you can see exactly what the app was sent. Its copy of the answer
  isn't counted unread and doesn't notify. Uses count toward your 5
  commands a minute. Buttons and forms need a server, so answers there are
  text. Discord shows such answers as the app's own message; Signal can't
  post as an account that isn't in the chat, so here it's yours, and the
  head says which app wrote it.
* **Bot buttons** (`ControlEvent::Buttons`, `ButtonPress`): only a bot with
  a registered command may put buttons under its own message. A press goes
  to the control group, and only the bot's app acts on it, as an
  interaction with `button` set. Official Signal users see only the text.
  A select menu is a button with `options` (up to 25), `min` and `max`.
  `label` is its placeholder, and the press carries `values`. The bot's
  app re-checks a pick against the menu, so a modified app can't send a
  choice that isn't there. Apps that predate menus show a plain button
  whose press carries no values, and the bot decides what that means.
* **Answers only you can see** (`reply_privately`, Discord's ephemeral
  replies): the bot sends its answer 1:1, headed "🔒 Only you can see this
  · Server #channel". Our apps show it in that channel, marked and with
  Dismiss, and don't keep it. They do this only when the sender answers
  commands in that server and is in that channel with us. Anything else
  stays an ordinary 1:1 message, which is also what official Signal users
  see.
* **Bot forms** (`modal.rs`): a bot opens a form for one person with a
  fresh X25519 key. Their answers go to the control group sealed to it, so
  only the bot's app can read them. Forms not answered within 15 minutes are
  dropped.
* **AutoMod's spam rule** (`spam.rs`): every app keeps a short, unsaved
  memory of what each author sent in each server, and flags the same
  messages: flooding, duplicates across channels, and brand-new members'
  links. Our apps refuse to send what it flags. For messages from Signal's
  apps, the responder alerts and times out, as for words.
* **AutoMod's responder** (`AutoMod::responder`, default the owner): our
  apps won't send what AutoMod blocks, but Signal's apps will. When one
  arrives, only the responder's app posts the alert and applies the
  timeout, so it happens once. If the responder is offline, it happens
  when their app catches up.
