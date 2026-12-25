# Deploying iPhone sign-ups

How the pieces fit and why: docs/design/ios-signup.md. Here's what to set
up, in order. The server takes sign-ups and the Mac does the rest; the
server never gets an Apple key.

What you need first:

* the update group and the bot on the server (`./dev bot`,
  docs/design/updates.md, The developer bot);
* Ad Hoc builds working on this Mac (docs/release/ios-ad-hoc.md, with
  `SG_IOS_TEAM` and `SG_IOS_OTA_URL` set);
* an App Store Connect **team** key with the **Admin** role, in
  `.dev.local` as `SG_IOS_ASC_KEY`, `SG_IOS_ASC_KEY_ID` and
  `SG_IOS_ASC_ISSUER`. Individual keys can't use the Provisioning
  endpoints that register devices.

Nothing here needs a real iPhone until the last step. Already running
the sign-ups with personal links? See Moving to the open link, at the end.

## On the server

1. **The new guild-admind.** Deploy the bridge's guild-admind built from
   this change, the way it's deployed now. Without the config below it
   behaves exactly as before.

2. **Two random paths.** One for the sign-up pages and one for the
   install page (if `SG_IOS_OTA_URL` doesn't already have one). Make them
   long and unguessable, e.g. `openssl rand -hex 12` each, so the pages
   aren't found by chance. Keep them out of the repo. The sign-up page is
   open to anyone who has its address: that address is the link you hand
   out.

3. **The config.** Copy `deploy/ios-signup/ios-signup.example.json` to
   `ios-signup.json` in the bridge's data folder (the `--data` folder
   guild-admind runs with, which also holds `devbot.sock`). Set its mode
   to 600, owned by the user the bridge runs as. Fill in:
   * `public_url`: `https://<host>/<signup path>`;
   * `update_group`: the `group_id` in the Mac's
     `~/.config/sigcord/devbot/update-group.json`;
   * leave `developer` out to get the notes as the bot's Note to Self
     (the `developer` that update.json names). Or set it to your own
     ACI or number to get them 1:1 from the bot.

   The defaults are on loopback port 8795 (free on the server when this
   was written), 5 new iPhones a UTC day (`daily_cap`), and a floor of
   10 places kept unused (`floor`: no new iPhone once 90 of the year's 100
   are used). Lower `daily_cap` if you'd rather a leaked link cost less a
   day.

4. **The install page's folder**, e.g. `mkdir -p <ota folder>`, owned by
   the SSH user the Mac logs in as and readable by nginx.

5. **nginx.** The server keeps one file per site in
   `/etc/nginx/conf.d/`, with http-level limits in files whose names
   start with `_`.
   * Copy `deploy/ios-signup/nginx-limits.conf` there as
     `_sigcord-ios-limits.conf`.
   * Paste the two locations from `deploy/ios-signup/nginx-locations.conf`
     into the site's `server { … }` block, with `<signup path>`,
     `<ota path>` and `<ota folder>` filled in.
   * Run `sudo nginx -t && sudo systemctl reload nginx`.

6. **Restart the bridge** so that guild-admind reads the config. Its log
   should say `signup: on, listening on 127.0.0.1:8795`. A line
   `signup: off: …` says what's wrong with the config, and the bot runs
   on without sign-ups.

   To restart it, stop guild-admind with SIGTERM, e.g.
   `pkill -TERM -f 'guild-admind --bridge'`. Fletcher starts it again
   10 s after it exits. **Use SIGTERM, not SIGINT, until the deployed
   guild-admind has the stop fix.** Without it, SIGINT stops the bridge's
   work but the process never exits, so Fletcher never starts a new one
   and the bridge stays down until something kills it. You can tell a
   build with the fix because it logs `up; SIGINT or SIGTERM stops it`
   as it starts. With the fix, either signal makes it save, stop
   signal-cli and exit, in at most a few seconds.

7. **Check from anywhere:**
   * `https://<host>/<signup path>/` shows "Get sigcord on your iPhone"
     (saying sign-ups aren't open yet, until the Mac's first sync);
   * `https://<host>/<signup path>/s/<64 zeros>` gives 404;
   * the install page's address gives 404 until the first upload.

## On the Mac

8. **Settings**, in `.dev.local`:

   ```sh
   SG_IOS_OTA_URL='https://<host>/<ota path>'
   SG_IOS_OTA_REMOTE='<ota folder>'     # the same folder, on the server
   #SG_IOS_DEVICE_STOP=95               # register no more at this count
   #SG_IOS_DAILY_CAP=5                  # new iPhones a day, from this Mac
   #SG_IOS_SYNC_MINUTES=5               # how often launchd runs it
   ```

   It reaches the server with `./dev bot`'s settings (`SG_BOT_REMOTE`,
   `SG_BOT_REMOTE_ADMIND`, `SG_BOT_REMOTE_ADMIND_DATA`). The last one
   must be the bridge's data folder from step 3.

   The Mac's stop and cap stand behind the server's. With the server's
   floor of 10 (new ones stop at 90), the Mac's stop of 95 only matters if
   the server goes wrong.

9. **Check the key:** `./dev ios-adhoc sync check`. This is read-only and
   lists how many devices the team has.

10. **The first sync opens sign-ups:** `./dev ios-adhoc sync`. It tells
    the bridge Apple's count; until then, the page turns new iPhones away.
    `--dry-run` shows what a run would do and changes nothing, the count
    included.

11. **Every few minutes while the Mac is awake:**
    `./dev ios-adhoc sync agent install`. It writes
    `~/Library/LaunchAgents/app.sigcord.ios-sync.plist`, which runs this
    checkout's `./dev ios-adhoc sync` with your current PATH. Check it
    with `sync agent status`; its log is `build/logs/ios-sync.log`, and
    builds log to `build/logs/ios-sync-build.log`. Turn it off with
    `sync agent remove`.

12. **Try it with your own iPhone.** Open `https://<host>/<signup path>/`
    in Safari on it (or message the bot "iphone" from an account in the
    update group for the link), and follow the page. Safari ends on your
    sign-up's own page, which should go from "Waiting to be registered"
    to "Building" to "Install sigcord" within a sync or two. You should
    get notes that it signed up, that it's registered, and that the build
    is out, and the group the notice.

## Day to day

* Hand out `https://<host>/<signup path>/` however you like. Anyone who
  has it can sign up an iPhone, and each new one spends a place for good.
* Each new iPhone triggers one build. An iPhone already in the last
  build just gets "Install sigcord" on its page.
* Each release (`./dev release-all --yes`) ends with a new build for the
  iPhones that have one: `./dev ios-adhoc sync --release` by hand.
* A tester who lost their page signs up again from the open link: it
  costs nothing and lands on the same page.
* A failed build is retried after an hour, and you're told once. Run
  `./dev ios-adhoc sync --force` to retry now.
* If a build's profile leaves out a signed-up iPhone (disabled at Apple,
  say), you're told once and there are no more builds for it: each build
  posts a notice to the whole group. Fix it under Devices at Apple, then
  run `sync --force`.
* When today's cap turns an iPhone away you get one note that day. If
  you didn't expect that many, the link may have got out: lower
  `daily_cap`, or turn sign-ups off (below), and restart the bridge.
* At the floor, the page turns new iPhones away and tells you. Lower
  `floor` (server) and raise `SG_IOS_DEVICE_STOP` (Mac) only knowing each
  place is gone until the membership year renews. Then remove devices
  at Apple (docs/release/ios-ad-hoc.md, Every year).
* To turn sign-ups off: on the server, move `ios-signup.json` away and
  restart the bridge (the pages go with it). `sync agent remove` on the
  Mac stops the syncs.
* `ios-signup/state.json` in the bridge's data folder holds the UDIDs
  signed up and the key the challenges are made with (mode 600). Don't
  copy it anywhere.
* `ios-signup/vapid.pk8`, beside it, is the key that names the server to
  the browsers' push services ("Tell me when it's ready" on the pages).
  It's made at the first start. Keep it with the rest: without it a new one
  is made, and those waiting to be told aren't. If it can't be read, the
  log says `signup: the pages can't offer notifications: …` and the pages
  have no button; the rest works.
* The log says when someone asks to be told and whether they were
  (`signup: sign-up 12: told through Apple`). A push that keeps failing is
  given up after six tries; the page still has the install link.

## Moving to the open link

From the personal links (a member messaged the bot "iphone" and got a
link of their own):

* **Deploy only the server's guild-admind**, as in step 1, and restart
  the bridge (step 6). No nginx change: the same location serves the new
  pages. The repo's `nginx-limits.conf` changed only in its comment.
* **Leave `ios-signup.json` as it is.** `year_stop` reads as the floor
  (95 means 5 kept unused), and `per_person` and `link_hours` are ignored;
  the log says `signup: ios-signup.json: per_person, link_hours no longer
  used`. To take the new defaults, replace `year_stop` with `"floor": 10`
  (both at once are refused) and drop the two.
* **`state.json` moves by itself** the first time the new guild-admind
  saves it: the personal links are dropped, the sign-ups kept. Any still
  waiting get their install link over Signal when their build is out, as
  they were promised, and have no page until that iPhone signs up again.
  A link handed out before now leads to the open page.
* **The Mac needs nothing.** The launchd sync keeps working with either
  server; it picks up the new guild-admind after the next `./dev
  test-all` on main (or `./dev ios-adhoc sync rebuild`), and from then on
  tells the server which build is out at each sync, so pages of iPhones
  told before the deploy offer it too.

## Adding "Tell me when it's ready"

To a server that already has the open link:

* **Deploy only the server's guild-admind**, as in step 1, and restart the
  bridge (step 6). `ios-signup.json`, nginx and the Mac need nothing.
* **The server must reach the push services** over https:
  `*.push.apple.com`, `fcm.googleapis.com`, `*.push.services.mozilla.com`
  and `*.notify.windows.com`. Only a firewall that limits outgoing
  connections would need changing.
* **Check a sign-up's page** with `curl -sI`: there should be one
  `Content-Security-Policy`, with `script-src` in it. A second one, added
  by the site's nginx, would block the button.
* **Someone with their page open** gets the button when it next reloads by
  itself, within a minute. If that falls in the few seconds the bridge is
  down, they see nginx's error page and have to reload it themselves.
* **Going back**: the old guild-admind reads the new `state.json`. Those
  who asked to be told aren't, and their pages work as before.
