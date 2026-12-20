## History for new members (`history.rs`)

Signal gives a new group member nothing from before they joined. Our app
asks for it instead:

* **Asking:** our app sends a `HistoryRequest` to the control group when
  it joins a channel's group, or when it first learns a server. A newly
  linked device first learns every server it's in, so it asks for all its
  channels at once. The request holds the channels, a request id and a
  fresh X25519 public key. It's rate-limited to once per channel every ten
  minutes. It asks for the latest messages, whatever the asker's clock says.
  Ones it already got through Signal are skipped.
* **Older pages:** scrolling up past the oldest message sends the same
  request with `before` set to that message. The same page is asked for at
  most every ten minutes, and any page at most every ten seconds. No answer
  means nobody holds anything older.
* **Who answers:** a Signal admin of a channel, or another device of the
  asker's own, and only if the asker is in the channel's group and may see
  it. The owner answers at once. Everyone else waits
  `admin_reconcile_delay`, then skips the channels someone has already
  answered for that request.
* **The answer:** a `HistoryRef` in the control group that names the
  channels it covers. Its attachment holds up to 200 messages per channel,
  and at most 4,000 in all. They're deflated and encrypted with
  ChaCha20-Poly1305 under an HKDF-SHA256 key from X25519 between a fresh
  answerer key and the request's key, bound to the request id. Each answer
  uses a fresh key pair, so the fixed nonce is safe. Other members see that
  the request was answered but can't read it, which matters for role-gated
  channels.
* **Trust:** the history is only as honest as its answerer, so the
  messages are stored with `imported` (who shared them) and shown that
  way. Disappearing, view-once, deleted and imported messages are never
  passed on. Imported messages don't count as unread or notify.
