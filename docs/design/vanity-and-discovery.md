## Vanity names and discovery (`Manifest::vanity`, `listing`, `directories`)

Signal has no public directory and its group links are random, so both are
built from what it does have:

* **Vanity name**: a Signal username (`nightowls.01`) of a member account,
  usually the server's guild-admind. The manifest names the username and its
  account (`set_vanity` checks they match by looking the username up). That
  account's engine answers a 1:1 "join" with each hosted server's invite
  link, or "isn't taking new members" when the link is off, expired, used up,
  or the asker is banned. It answers each person at most once a minute, and
  30 a minute in all. `resolve_vanity` sends "join" and waits up to 20 s for
  the link.
* **Open servers' previews**: a server's Signal link always asks for
  approval (our apps let people in), so an open server's control description
  carries `OPEN_LINE`, and `server_preview` turns that into `approval: false`
  and `server: true` for every app.
* **Discovery**: `listing` is how a server describes itself; `directories`
  are channels whose posts list servers. `post_listing` posts
  "🧭 Name / description / Tags: / Join: / Join by name:" into a directory
  channel (replacing our earlier post of it), and `discover` parses every
  invite link posted in our servers' directory channels, newest first, one
  per link.
