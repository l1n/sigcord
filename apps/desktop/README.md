# guild-desktop

The signal-guilds desktop client, written with [GPUI](https://gpui.rs) through
[gpui-kit](https://github.com/longbridge/gpui-kit) 0.13 (GPUI `gpui-pre`
0.3.16 + gpui-component 0.13). It is a Discord-style front end over
`guild_core::Client`.

## Build and run

```sh
cd apps/desktop
./build.sh build                      # debug build (Apple toolchain, see below)
./target/debug/guild-desktop --demo   # mock Signal network with chatty bots
```

`build.sh` runs cargo with a clean environment (Apple clang, real `xcrun`,
`DEVELOPER_DIR` pointing at Xcode), because GPUI compiles Metal shaders and
links Apple frameworks, which nix-shell compiler wrappers break.
`rust-toolchain.toml` pins Rust 1.100 here: gpui-pre 0.3.16 needs a newer
compiler than the workspace default.

Off-screen screenshots of several UI states (works while the window is hidden):

```sh
./build.sh build --features screenshot
./target/debug/guild-desktop --demo --screenshot screenshots/
```

## Publishing a Mac update

Installed copies (sigcord.app, linked to a real account) update themselves
from the same Signal update group as Android: see DESIGN.md, "Mac updates
through the same group". To publish one:

```sh
apps/desktop/publish-update.sh            # builds as ./dev install does, into target-signal/update/
apps/desktop/publish-update.sh path/to/sigcord.app   # or a bundle you already have
```

It zips the app, signs the zip with the Ed25519 key at
`~/.config/sigcord/update-ed25519` (made, mode 600, the first time; back it
up, never commit it), and prints the zip's path and the two lines to send
with it. Post them yourself, from your own Signal app; the script never
sends anything. The key's public half lives in `update-key.pub` here, baked
into every build; the script refuses an app built without it or without the
update config (`mobile/app/assets/update.json`), whose installs would never
hear of the next update.

## What's there

* Server rail: "Signal" home (plain groups) plus servers with emoji icons,
  unread badges and a selection pill; `+` creates a server when the backend
  can create Signal groups.
* Channel sidebar: categories, `#` text channels, 📢 announcement channels,
  🔒 role-gated channels, bold + count for unread, dimmed when we're not (yet)
  in the channel's Signal group. Admin bar (`+ Channel`, `+ Category`,
  `+ Role`, `Invite`, `Emoji`) when the user can manage the server.
* Chat: header with topic, author names in role colour, grouped consecutive
  messages, reply quotes, custom emoji drawn inline from the server's Signal
  sticker pack (large when a message is only emoji), stickers, attachments,
  edited/deleted markers, reaction chips (custom emoji images, counts,
  highlighted when you reacted, tooltip shows who and the fallback emoji
  official Signal clients see; click toggles), hover actions (react picker
  with server emoji + common Unicode, reply), composer with Enter-to-send,
  reply state, typing indicator, and a notice when you can't post.
* Member list: sections for hoisted roles, role colours and labels, a dot for
  members running signal-guilds; click a member for a panel to toggle roles,
  kick or ban.
* Dialogs: create server, channel (category, text/announcement, private to
  roles), category, role (colour, badge emoji, permissions, hoist), invite
  contacts (with the "uses signal-guilds" sync flag), upload emoji from PNG
  files (name + fallback emoji per image; uploaded as one sticker pack).

## Backends

`--demo` uses `guild_core::demo`. Real backends plug in through
`client_for_backend(rt, Arc<dyn Backend>, data_dir)` in `src/main.rs`; the
`--signal-cli` branch there is the marked hook.
