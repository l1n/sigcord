# iPhone sign-ups

An Ad Hoc build installs only on iPhones registered at Apple, and a team
gets 100 a membership year, each place spent for good. So a tester
needs their iPhone's UDID registered before they can install, and
collecting UDIDs by hand (docs/release/ios-ad-hoc.md, Devices) means
cables, Finder and a message with a hardware id in it. This lets a
tester send theirs from Safari alone, from one open link, and does the
rest by itself.

Deploying it: docs/release/ios-signup.md.

## The flow (`devbot/signup/`, `iossync/`)

1. A tester opens the sign-up page, `<public_url>/`, in Safari on the
   iPhone. It's one link, the same for everyone. A member of the update
   group can also get it by messaging the bot "iphone".
2. The page offers a Profile Service profile (`profile.rs`). It asks for
   UDID, PRODUCT and VERSION and carries a fresh challenge. Installing it
   makes the iPhone post those back, signed.
3. The bridge's web half, in the same daemon behind nginx, checks the
   challenge and queues the UDID and model (`ios-signup/state.json`).
   Safari lands on that sign-up's own page, which says where it is. The
   developer gets a note.
4. The Mac (`./dev ios-adhoc sync`, every few minutes from launchd) takes
   the queue over SSH. It registers new iPhones through the App Store
   Connect API with the team key, which lives only on the Mac, then
   rebuilds with `./dev ios-adhoc`. Automatic signing puts every
   registered device in the new profile. It checks the build's profile
   really lists them and uploads the install page.
5. Through the same socket, the bot posts the update notice in the group
   and tells the developer the build is out. Each sign-up in it now has
   "Install sigcord" on its page.

## One open link

It used to be a personal link: a member of the update group messaged the
bot "iphone", and the bot sent back a link of their own, good once and
for a day, over Signal. The install link came the same way. That kept
registration closed, at the cost of needing Signal, the group and the bot
before a tester could start.

The user chose one open link instead, which anyone can use with no
Signal bot in between, over both the Signal-gated links and TestFlight.
They know each registered iPhone spends one of the year's 100 places
for good, and that a link that gets out could spend them. So nothing here
gates the link itself. What bounds the cost is on the bridge, in
`ios-signup.json`: a daily cap and a floor (Places are scarce), and a note
to the developer for every new iPhone, so a leak shows up the day it
starts.

The bot still answers "iphone", now with the open link. It answers only
members of the update group, at most three times a day each, so a
stranger or a script can't make it talk. The link is the same either way.

## Each sign-up's page

After the profile's answer, Safari lands on `<public_url>/s/<token>`, the
token 244 random bits made for that sign-up. It says one of:

* **Waiting to be registered**: queued for the Mac (and, if the Mac held
  it back for its cap or stop, that it's held);
* **Building sigcord for your iPhone**: registered, no build with it out
  yet (a failed build waiting to be tried again looks the same);
* **Install sigcord**: the build that's out, its version and a button to
  its install page;
* **Apple refused this iPhone**.

While it waits it refreshes by itself every minute: with scripts it
fetches itself anew and changes in place (`page.js`), so a moment with the
server down leaves the page as it was; without, it reloads. It can also
tell them when it's ready (next section). A URL rather than a cookie: it works straight from the redirect, can be bookmarked or put on
the Home Screen, and needs nothing else. An iPhone that lost its page gets
back to it by signing up again, which costs nothing (Places are scarce,
Dedupe).

The page offers the last build out. Builds take in every registered
iPhone, so the last one has any iPhone a build was out for before. The
Mac says which build that is in each release, and since the open link
also in every pull, so a server that didn't know it (one just deployed
over older sign-ups) learns it at the next sync. An iPhone disabled at
Apple since its build would be offered one that won't install; the
developer hears when a build leaves one out.

## Told when it's ready

The first real sign-up waited four hours, watching the page. So while a
sign-up is waiting or building, its page has a button, "Tell me when it's
ready". That device then gets one notification, with the page closed too,
when the install link is there, or when Apple refuses the iPhone. A tap on
it opens the page. It's optional, and the page says so.

It's Web Push (`push.rs`), signed with a VAPID key (RFC 8292):

* **No payload.** Each push only wakes the page's service worker
  (`worker.js`), which asks the server for the sign-up's state and has the
  words itself. So there's no encryption to get wrong, and the push
  services learn only that something came. Apple's documentation allows an
  empty payload and WebKit's code hands one on as a push without data. If
  the server can't be asked, the worker still shows something ("There's
  news of your sigcord sign-up"): Safari takes the permission away from
  pages that get a push and show nothing.
* **Each page its own.** The worker's scope is that one page, so its
  subscription, its notification and the page it opens are that sign-up's.
  Nothing is kept in the browser's storage.
* **Kept with the sign-up**, in `state.json` (`tell`): only the
  subscription's address, two devices at most, the newest. It's deleted
  once the push service has taken the push, or said the subscription is
  over (404, 410), or after six tries over about two and a half hours. An
  older guild-admind put back passes over `tell` and drops it at its next
  save; the pages work on, and those people just aren't told.
* **What's to send comes from the state**, not from an event: every
  finished sign-up that still has a `tell`. So a restart carries on, and
  the sync never waits for a push service.
* **The key** is `ios-signup/vapid.pk8`, made once (mode 600). Every
  subscription is tied to it, so it's a file of its own: in `state.json`
  an older guild-admind would drop it.

A subscription's address comes from whoever has the page, and our server
posts to it. So only the browsers' own push services are taken (Apple,
Google, Mozilla, Microsoft), by the parsed URL's host, over https on its
usual port, judged again at each send. No redirects are followed, a push
gets ten seconds, and the answer's body isn't read. The addresses and the
page's token are never logged. The push services are told our site's
origin, as VAPID asks for a contact, not the sign-up page's address.

The pages may run one script and one worker, both ours, and reach only
their own sign-up's addresses (their Content-Security-Policy).

### On an iPhone

iOS lets only a page opened from the Home Screen send notifications, since
16.4 ([WebKit](https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/)).
In Safari itself there's no push at all, so there the page gives the steps
instead of the button. In other apps' browsers it shows neither.

* **The page is a small web app**: a manifest with its name ("sigcord
  sign-up", since the app itself will be "sigcord"), icon, and a start
  address that is this sign-up's own page. From iOS 26 any page added opens
  as a web app, manifest or not, unless "Open as Web App" is turned off
  ([WebKit](https://webkit.org/blog/17333/webkit-features-in-safari-26-0/));
  before that the manifest's `display` is what makes it one.
* **The Home Screen app doesn't share Safari's storage.** On the Mac,
  WebKit says cookies are copied when a page is added, and nothing else
  ([WebKit](https://webkit.org/blog/14205/news-from-wwdc23-webkit-features-in-safari-17-beta/));
  for iOS we found only [an old bug report](https://bugs.webkit.org/show_bug.cgi?id=181849)
  that says it's separate. The start address carries the token, so it
  doesn't matter.
* **Installing from there** opens the install page in the web app's own
  browser view, which has an "Open in Safari" button; the page names it, in
  case iOS won't install from that view (to be confirmed on a real iPhone).
* **The iPhone simulator can't subscribe.** It adds the page, opens it and
  asks, but WebKit's push daemon then refuses even a bare test page
  ("does not have correct permissions"). So a push on an iPhone is still
  to be confirmed on a real one; Chrome and Firefox have had real ones,
  through Google's and Mozilla's services.
* **Declarative Web Push** (18.4 on) shows a notification without a worker
  ([WebKit](https://webkit.org/blog/16535/meet-declarative-web-push/)). It
  needs a payload, so an encrypted one, and the other browsers would still
  need the worker.

## The challenge, not the signature

The iPhone's answer is a PKCS#7 SignedData signed by its device
identity. We read the content (`profile.rs`, a small BER walker) but
don't verify the signature.

* Each download of the profile is a visit: until when its challenge
  works (30 minutes on) and 128 random bits. The challenge is an
  HMAC-SHA256 of the visit under a key kept in `state.json`, cut to 128
  bits. So opening the page or downloading the profile stores nothing,
  and a crawler that finds the link fills nothing up.
* An answer must come to its own visit and carry that visit's challenge
  (compared in constant time), in time and once: answered visits are kept
  until they'd have expired anyway. Only such an answer is queued.

With personal links, only a member the bot gave one to could get a
challenge, so a forged answer bought nothing a member couldn't do with
their real iPhone. With the open link anyone can get one, and since the
signature isn't checked, a script could post made-up UDIDs. Each would
spend a place. That is what the caps bound: at most `daily_cap` new ones a
day, never past the floor, each told to the developer, and the Mac's own
cap and stop behind them. Apple refuses a malformed UDID.

Verifying the signature (CMS, and a certificate chain to Apple's device
CA) would limit that to real iPhones. It isn't done: it's a new
dependency we can't test without real iPhones' answers, and a link that
got out would still let real iPhones in. If made-up sign-ups ever show
up, that's the next step.

## Places are scarce

* **Dedupe.** An iPhone signed up before costs nothing: its answer goes
  back to the sign-up it had (and its page), past the caps, and straight
  to "Install sigcord" if a build with it is out. One already at Apple
  costs nothing there either; the Mac finds it and releases it without a
  build if the last one has it.
* **Caps on the server**, in `ios-signup.json`, counted against Apple's
  own count plus the queue, before Apple is asked:
  * `daily_cap`, new iPhones a UTC day (5 by default), so a leaked link
    can't spend the year in a night;
  * `floor`, places kept unused (10 by default): no new iPhone is taken
    that would leave fewer. `year_stop`, its old name as a count (95 meant
    a floor of 5), still reads, so a config from before keeps working.

  No new iPhones are taken until the Mac has reported Apple's count once.
  The open page shows the places left and says when it would turn a new
  iPhone away.
* **Caps on the Mac.** Its own stop (`SG_IOS_DEVICE_STOP`) and daily cap
  (`SG_IOS_DAILY_CAP`), from Apple's live count. So a confused server
  can't spend places. Anything held back waits in the queue, and the
  developer hears once why.
* **The stops say so.** At the floor the developer gets a message with
  what to do: lower it, or wait for the year to renew and remove devices.
  The first iPhone turned away by the daily cap each day brings one note
  that says the link may have got out.

## The key stays on the Mac

The server has no Apple key and calls no Apple API: it only queues. The
Mac pulls over SSH with the same settings and master socket as
`./dev bot`. A run with nothing waiting is one connection, since the
server rate-limits new ones. The token is ES256, made fresh for each
request from the key's file (ring, already in the lockfile). The key
needs the Admin role.

## The Mac's guild-admind

The sync is guild-admind's `ios-sync`. It used to `cargo build`
guild-admind in the checkout's `target/` before every run. Main's Rust
changes with most merges, so most runs rebuilt guild-core there, at
launchd's background priority, holding cargo's lock on `target/` for 18
minutes and more while `./dev test-all` waited. A run during a merge built
the conflict markers.

So the sync never builds there. It runs its own copy,
`build/ios-sync/guild-admind`, and takes `target/debug/guild-admind`
whenever that's newer. The root tests build that binary (guild-admind's
tests run it), so the copy is as new as the last `./dev test-all`. A
copy a merge or two old is fine. It only pulls the queue, asks Apple,
uploads and runs `./dev ios-adhoc`, which builds the app from the tree
as it is. Its requests to the server change rarely, and the server's
guild-admind is deployed by hand anyway. The log says when the copy
predates HEAD's last change to its Rust.

With no copy and nothing in `target/`, or on `sync rebuild`, it builds
HEAD's committed Rust (`git archive`, never a tree mid-merge) in a
target folder of its own at `nice 19`, then deletes the folder. That's
about 0.7 GB while it builds. Keeping such a folder for every sync would
hold the space for good and repeat each guild-core build test-all
already does.

## Through the change to the open link

The Mac's copy and the server's guild-admind are updated at different
times, so each works with the other's old one:

* **The queue** the Mac pulls has the same shape. `requester`, which
  names the device at Apple, is `web<id>` for an open-link sign-up and
  stays 8 of the ACI for one from a personal link.
* **An old Mac, a new server**: its pull, report and release are read as
  before; a release marks the sign-ups' pages and records the build.
* **A new Mac, an old server**: the build it adds to each pull is a
  field the old server never reads.
* **state.json** from before reads: the personal links are dropped, and
  sign-ups keep who asked. One still open then gets its install link over
  Signal at its release, once, as the bot promised it.
* **ios-signup.json** from before reads: `year_stop` as the floor, and
  `per_person` and `link_hours` are ignored (the log says so).
* The personal links' address, `/t/...`, sends Safari to the open page.

## Who hears what

The bot sends to these only, and the Mac can't name anyone else:

* a member who messages it "iphone": the open link;
* the update group: the notice;
* the developer: short notes at each step (an iPhone signed up, again or
  turned away, it's registered, the build is out, a cap held one back,
  Apple refused one).

Testers get nothing else over Signal: their page says what's happening.
Notes a stranger could set off (answers that don't read, an iPhone
signing up again, one turned away) stop after 20 a day, with one note
saying the rest are only in the log; a new iPhone is always told (the
daily cap bounds those).

UDIDs in notes, pages and logs are shortened to their last four. The
developer is the bot's own account by default (Note to Self). That's the
`developer` update.json names, so it's where debug logs go too.

Apple shows device names to everyone on the team. Ours say only
`sigcord t-web<sign-up number> <model>` (`t-<8 of the tester's ACI>` for
ones from the personal links).

## The profile

It asks for nothing else: no serial, IMEI or device name. It's
unsigned, so iOS shows it as "Not Verified", and the page says that's
expected, step by step. It's a one-off: iOS should answer rather than
keep it (to be confirmed on a real iPhone).
