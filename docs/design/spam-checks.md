## Spam checks (`challenge.rs`, `client/challenge.rs`, `Backend::answer_challenge`, `lib/captcha.dart`, `app/captcha.rs`)

Signal limits how fast an account sends, most of all in the open (without
sealed sender) to people it hasn't talked with. Past the limit, it answers a
send with a challenge (HTTP 428, "proof required") rather than taking it: a
token, and what it will take as proof ("captcha", "pushChallenge"). Signal's
apps show a captcha, send the token and the answer back (`PUT /v1/challenge`,
`{"type":"captcha","token":…,"captcha":…}`), and send what was held up again.
Before this, a sigcord send that met the check failed with words and nothing
to do about them; a newly linked device, whose group sends go mostly in the
open, meets it soonest.

* **The error carries the challenge.** libsignal-service hands presage's
  sends back `ProofRequired { token, options }`; `guild-presage`
  `challenge.rs` turns it into `BackendError::Challenge`, not text. Its
  message is "Signal wants to check you're human", or, with no captcha
  among the options (a push challenge needs a phone's push token, which a
  linked device hasn't), that Signal is limiting this device for a while.
  The token stays out of logs and error text.
* **The outbox keeps it.** A message that fails on it fails as any other
  does, with `verify` set, and the apps offer Verify before Retry and
  Delete. Retry stays: it sends it again under the same timestamp and may
  just meet a new check, but it means a message is never stuck if Signal
  keeps turning answers down. The newest challenge is kept to be
  answered (`Client::challenge`), and the store keeps it with each message
  it held up, so after a restart they still offer Verify, as Signal's apps
  keep theirs. Ones carried from the demo's last world come back with
  Retry: that world's check went with it.
* **Answering resends.** `Client::answer_challenge(token, captcha)` takes
  the `signalcaptcha://` link the captcha page opens at the end (or its
  answer alone), sends it through `Backend::answer_challenge`, and once
  Signal has taken it retries every message the check held up, oldest
  first, under its own timestamp, so nobody who got one before gets it
  twice. One Signal turns down stays held up, to verify again.
* **presage already has the call.** `Manager::submit_recaptcha_challenge`
  is public and sends that request over HTTP with this device's
  credentials. The websocket it asks for is the one already open, as for a
  send, so it disconnects nothing; nothing in `~/.cargo` needed changing.
* **Phones: a web view of our own**, as Signal's Android
  (`RecaptchaProofActivity`) and iOS (`CaptchaView`) apps use, catching the
  `signalcaptcha://` navigation instead of following it (`Captcha.kt`,
  `Captcha.swift`). A link handed to the system would go to whichever app
  claims the scheme, maybe Signal itself; in our view no other app sees the
  answer. Flutter has no web view of its own, and adding a plugin would be a
  new dependency, so it's the platforms' own, over a method channel.
* **Desktop: the browser, and a paste box.** Verify opens Signal's page in
  the default browser, as Signal Desktop does; once it's solved, the
  "Open Signal" link on the page is copied (right-click, Copy Link) and
  pasted into the dialog. We don't compete with Signal Desktop for the
  `signalcaptcha` scheme: while sigcord held it, a captcha solved for
  Signal Desktop would come to us instead, and with two apps declaring it
  macOS may pick either. So sigcord.app declares no URL scheme.
* **The demo never opens Signal's page.** The mock can demand a check
  (`MockNetwork::demand_challenge`, FFI `demo_demand_challenge`), and its
  challenge comes with a page of our own in place of Signal's URL; on the
  desktop the check is a box in the dialog, since a link from the browser
  could reach Signal Desktop, which mustn't get a made-up answer.
