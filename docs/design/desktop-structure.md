## One update at a time (`apps/desktop/src/app.rs`, `app/clicks_ui_tests.rs`)

GPUI lends an entity out while it is being updated, and the desktop's
`GuildApp` is updated a lot: a click's listener made with `cx.listener`,
the app's own `render`, a subscription's or observer's callback,
`cx.defer_in`, and the closure of `this.update` in a task all run while GPUI
holds it. Reading or updating the app again through its handle in there
(`app.read(cx)`, `app.update(…)`) is GPUI's double lease, which panics. On
macOS a click arrives inside a native event handler that can't unwind, so
that panic aborts the whole app, and a call in progress with it. That is how
the rail's Friend Map button crashed the app: `friend_map::open` read the
handle it was given.

* **A function handed `app: Entity<GuildApp>` doesn't read or update it
  before returning.** It takes what it needs as values (`this: &mut
  GuildApp`, as `settings::open` and `forms::open_channel_settings` do, or
  the fields themselves) and keeps the handle for what runs later:
  listeners, tasks, observers, a dialog's builder (gpui-kit's root calls it
  as it draws, outside our update).
* **A form's or panel's constructor counts.** `cx.new(|cx| Form::new(app,
  …))` in one of our listeners is still inside our update.
* **What must read it goes after the click.** `window.defer(cx, …)` runs
  once the update has ended. `cx.defer_in` doesn't help: it runs with the
  app leased again.

Two tests hold the rule:

* `app/clicks_ui_tests.rs` clicks every spot of the rail, the sidebar's
  header and server menu, the channel header, the user panel and status
  menu, the member list and a member's panel, the messages (hovering first,
  for their action bars), a voice channel's call and a 1:1 call, and the
  settings dialogs. It runs on the demo in a headless window and fails on
  any panic. GPUI's test platform doesn't list a window's controls, so it
  clicks on a grid and starts afresh after any click that changed
  something: a new button is covered without being named.
* `app/clicks_ui_tests/reentry_lint.rs` reads the source for functions
  that take the handle and read it before returning. Each one it allows
  says why its callers are outside the app's update.
