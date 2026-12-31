## Name and look: sigcord

- The app is called sigcord (it was signal-guilds). People see the new name
  in the apps, on the Mac (`/Applications/sigcord.app`), in Signal's linked
  devices list (for links made from now on), in backups' file names and in
  update posts (`sigcord update 1.2.3 (2045)`). What other software keys on
  keeps the old name: the folders and crates, Android's package and the
  bundle ids (so the phone updates in place and keeps its linked account),
  data and log folders, the control marker `[signal-guilds control]`, the
  backup format's magic and the key-derivation labels (old backups and
  servers keep working). Channel and control group descriptions say
  sigcord; existing groups take the new sentence at their next
  reconciliation, which official Signal shows as a description change.
- Icons come from the logo kit in `assets/brand` (`scripts/app-icon.py`
  makes every size): coral `#E8503A`, ink `#17181C`, yellow `#FFC53D`,
  nested speech bubbles. Small sizes (the status bar) use the kit's
  two-bubble version, which stays legible at 24 dp. Home's button has one
  picture for both apps (`mobile/app/assets/brand/home.png`).

## Themes (`apps/desktop/src/theme.rs`, `mobile/app/lib/theme.dart`)

* **One token set, two apps.** Both apps name the same 31 colours (rail,
  sidebar, chat, text, muted, accent, …) with the same values; a desktop
  test reads `theme.dart` and fails if they drift. Discord's Light, Ash,
  Dark and Onyx use the values of its 2024 refresh, nudged only where text
  fell below WCAG AA. Ash is the default because it is the look the apps
  had before themes. The choice is per device, in `appearance.json` beside
  the app's data; "Sync" follows the system to Light or Dark, as Discord's
  does.
* **Nested** is ours, from the logo's speech bubbles inside each other:
  panes are rounded frames inset on an ink window, each with a 2 px
  outline, coral where Discord has blurple, and yellow for what wants your
  eye (unread pills, mention bars, the open channel's outline, selected
  text). Yellow on white fails contrast, so Nested Light swaps the roles as
  the logo kit's light variant does: ink outlines and coral, yellow only
  as a tint. Frames are padding and borders only, with no blur or shadow,
  so they cost nothing to draw. GPUI clips to rectangles, so the desktop
  pads 3 px inside each frame to keep square children off its corners.
* **Titles start on the left**, on both phones, as the desktop's headers
  and Discord's chat headers do (`centerTitle: false` in the theme).
  Flutter centres a title on iOS when its bar has one action or none, so
  the same screen differed between the phones. Discord's own pushed
  screens couldn't be checked on Android; its iOS app centres some
  ("New Message"), so this follows the desktop.
