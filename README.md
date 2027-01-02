# sigcord

Discord-style servers on ordinary Signal groups: channels and categories,
roles that decide which channels you're in, threads, custom emoji and
stickers, events, voice and stage channels.

sigcord links to your Signal account as another device, as Signal Desktop
does. A server is a set of Signal groups, so everything travels end-to-end
encrypted through Signal's own service, and people on the official Signal
app can still take part: to them, a channel is a group. sigcord's
developers run no servers of their own.

> **Not affiliated with Signal.** sigcord is an independent project. It is
> not made, endorsed or supported by Signal Messenger LLC or the Signal
> Technology Foundation; "Signal" is their trademark. Please don't ask
> Signal's support about sigcord.

## What it looks like

These show the demo: a mock Signal network with made-up people, the same one
`./dev ui` opens.

**Channels.** Locked ones are for a role: only its people are in that Signal
group.

![Clicking through a server's channels, then opening a member's panel with their roles](docs/media/channels.gif)

**Roles and permissions.** Giving Ada the Night Shift role lets her into
#night-shift; each channel has its own permissions.

![Giving a member a role, her first message in the role's channel, and the channel's permissions](docs/media/roles.gif)

**Reactions from the keyboard.** `+:ow` finds the server's owl and reacts to
the last message; `:gol` finds an emoji for the one you're writing.

![Typing +:ow, picking from the suggestions and the reaction landing on the message above](docs/media/reactions.gif)

**Super reactions**, with a glow and a few sparks.

![Turning on Super in the emoji picker and reacting with a comet](docs/media/super-reaction.gif)

**Animated stickers.**

![Picking a bouncing owl from a sticker pack and sending it](docs/media/stickers.gif)

**Threads.**

![Opening a thread beside the channel and replying in it](docs/media/threads.gif)

**Polls.**

![Writing a poll, posting it and votes coming in](docs/media/polls.gif)

**Forum and media channels**, with tags to filter by.

![Filtering forum posts by tag, reading one, then a grid of pictures in a media channel](docs/media/forum.gif)

**Voice channels**, with cameras and reactions.

![Joining a voice channel, turning the camera on, and reactions floating up](docs/media/voice.gif)

**Themes.**

![Switching between dark, light and the app's own Nested themes in settings](docs/media/themes.gif)

On a phone:

| Channels | Reactions | Voice |
| :---: | :---: | :---: |
| ![The channel drawer on a phone, opening two channels](docs/media/phone-channels.gif) | ![Long-pressing a message to react, then a super reaction](docs/media/phone-reactions.gif) | ![A voice channel on a phone and a reaction sent from its panel](docs/media/phone-voice.gif) |

## Status

Early, and moving fast. One Rust core drives a desktop app (built and used
on macOS) and a Flutter app for Android and iOS.
[docs/feature-matrix.md](docs/feature-matrix.md) says what works where,
checked against the code, including what hasn't been tried on real Signal
yet. Expect rough edges, and keep the official Signal app for anything
that matters.

## Building

Everything goes through `./dev`: `./dev help` lists every command. It needs
[Nix](https://nixos.org) (with flakes) for its tools, the Rust toolchain in
`rust-toolchain.toml`, and Flutter, Xcode or the Android SDK for the apps.

* `./dev ui`: the desktop app on the demo, a mock Signal network with
  made-up people. No account needed: the quickest way to look around.
* `./dev test-all`: every test suite.
* `./dev mobile-run`, `./dev apk`, `./dev ios-sim`: the mobile app on an
  emulator or simulator, an Android APK, an iOS simulator build.

[DESIGN.md](DESIGN.md) explains how it works; the rest of this file is for
working on the code.

## Privacy, security and licence

* Privacy policy: [docs/privacy.md](docs/privacy.md).
* Reporting a vulnerability: [SECURITY.md](SECURITY.md).
* sigcord is free software under the GNU Affero General Public License,
  version 3 only ([LICENSE](LICENSE)). `third_party/` holds Signal's
  RingRTC (AGPL-3.0) with our patch. Twemoji's graphics (CC-BY 4.0) are
  fetched at build time, not kept here. Discord's logo
  (`assets/icons/discord.svg`, its trademark) is from
  [Simple Icons](https://simpleicons.org) (CC0).

## Developing

(sigcord was called signal-guilds: folders, crates, package and bundle ids
keep that name, so installs and data carry over.)
Before working on the code, read [CLAUDE.md](CLAUDE.md).

```
crates/guild-core       protocol, permissions, reactions, reconciliation, client, mock network, demo
crates/guild-core-*     the seven crates it's built on (docs/design/core-crates.md)
crates/guild-signalcli  backend that drives signal-cli over JSON-RPC (fallback, used by guild-admind)
crates/guild-admind     headless admin that keeps servers' groups in line, for an always-on box
apps/desktop            GPUI desktop app
mobile/rust             presage backend (guild-presage) and the C ABI for Flutter (guild-ffi)
mobile/app              Flutter app for Android and iOS
```

## Everyday commands

Everything goes through `./dev` (`./dev help` lists it all). No `nix develop`
needed: each command runs in `scripts/env.sh`, which clears what a nix shell
leaves behind (`DEVELOPER_DIR`/`SDKROOT` pointing at a deleted Nix SDK, `CC`,
`LD=ld`, `NIX_LDFLAGS`..., which break git, xcrun and Xcode's link) and puts
the flake's cmake, protoc, cargo-nextest and watchexec on PATH, built once and
cached in `.tools/`. For your own commands in the same environment:
`source scripts/env.sh`.

```sh
./dev watch          # on every save: core tests (~2 s), then the desktop build (~5 s)
./dev ui             # desktop app on the demo network (mock Signal, chatty bots)
./dev test           # guild-core + guild-signalcli tests, including property tests
PROPTEST_CASES=5000 ./dev test   # deeper property-test run
./dev test-all       # every suite in parallel: core, desktop, mobile Rust, Flutter
./dev shots          # render every UI state to apps/desktop/screenshots/ (~5 min)
./dev shots --only '83*' --out build/out/shots   # only the friend map's states
./dev gifs           # record this page's GIFs again, from docs/media/reels/ (`./dev gifs polls` for one)
./dev gifs phone     # the phones' ones, on emulator 2 (`--apk` takes a debug or profile APK)
./dev mobile-run     # the Flutter app on an emulator, with hot reload
./dev apk profile    # Android: Rust library if changed, then build/out/sigcord-profile.apk
./dev ios-sim --run  # iOS simulator build, autodemo, screenshot in build/out/ios-sim.png
./dev emu 2 start    # a second headless emulator next to the first (emulator-5556)
./dev release        # Rust, release and profile APKs, iOS libraries, then the Mac app
./dev fuzz 300       # every cargo-fuzz target for 5 minutes each
```

* **Dart-only changes: `./dev mobile-run`**, then `r` (hot reload) or `R`
  (restart) in its terminal. That's seconds; an APK build is minutes. Build
  APKs for Rust, Kotlin or Gradle changes and for what goes on a phone.
* `./dev test-all` prints one line per group with its counts, then only the
  failures' output; full logs are in `build/logs/test-<group>.log`. Rust runs
  under cargo-nextest (`.config/nextest.toml`): a test that fails and then
  passes on its one retry shows as flaky, and a test that hangs is killed
  after 3 minutes.
* `./dev apk` and `./dev ios-sim` rebuild the Rust library only when its
  sources changed since the last build (`SG_FORCE_RUST=1` to rebuild anyway).
* Every APK gets a new build number, so phones take it as an update: the
  UTC build time as YMMDDhhmm, Y counted from 2020, never below the last one
  (`build/stamps/build-number`). The arm64 split's versionCode is 2000 plus
  that (612162330 → 612164330); it fits Android's limit until 2040.
* `./dev emu 1|2 start|stop|install|demo|shot` drives two headless emulators
  (`sg_pixel` on 5554, `sg_pixel2` on 5556) for side-by-side tests;
  `scripts/ui.sh SERIAL dump|tap REGEX` reads and taps their screens.
* Outputs (APKs, screenshots) land in `build/out/` and logs in `build/logs/`,
  both git-ignored.
* `./dev phone` installs an APK on your own phone through an SSH tunnel to
  Termux on it, only ever with `install -r`. Its settings (port, host key
  alias) go in `.dev.local`: copy `.dev.local.example`. It's git-ignored and
  not copied into worktrees.

Keeping the loop fast:

* The dev build of the desktop app always has the `screenshot` feature on, so
  `ui` and `shots` share one binary. Switching features was the cause of the
  30 s+ rebuilds.
* libsignal (presage) is **not** in the dev build. `./dev signal` builds it
  into `apps/desktop/target-signal/`, so the demo build's cache is never
  touched. The first build of it takes a few minutes; later ones are
  incremental.
* Screenshots run on a still demo world (no bots), so they take seconds and
  come out the same each time.

## Parallel work

Several people or agents can work at once, each in a git worktree on its own
branch, with warm build caches:

```sh
./dev worktree add my-fix mobile   # ../sg-wt/my-fix on branch wt/my-fix
cd ../sg-wt/my-fix && ./dev test-all
./dev worktree ls
./dev worktree rm my-fix           # after merging (keeps an unmerged branch)
```

The sets after the name (`core`, `desktop`, `signal`, `mobile`, `all`) pick
which build caches come along. They're APFS clones (`cp -c`), which take no
space until a file changes, and files that match the checkout the caches
came from keep its timestamps, so a worktree rebuilds only what differs; a
cache main lacks comes from the
worktree that built it last. `./dev disk` shows what they really take (`du`
counts shared blocks once per copy), and builds keep the disk in budget
themselves: docs/design/build-disk.md. The git-ignored inputs a build needs come
along always: Twemoji, the mobile Rust libraries and the records of what they
were built from, RingRTC's Android build, the iOS frameworks, the flake tools
in `.tools/`. Every `./dev` command works the same inside a worktree and
writes to that worktree's `build/`. Run git there as
`env -u DEVELOPER_DIR -u SDKROOT git` (or after `source scripts/env.sh`).

## Use it with real Signal

```sh
./dev signal                     # desktop app on presage; first run shows a QR code to link
./dev signal --name "Work Mac"   # the name your phone lists under Linked devices
```

On your phone: Signal → Settings → Linked devices → Link new device, then scan.
This computer becomes a linked device like Signal Desktop: it gets new
messages from then on, not your history. The store lives in
`~/Library/Application Support/signal-guilds/presage/`.

Mobile (Flutter, presage through a C ABI): see `mobile/app/README.md`.

### The developer bot

The bot's own Signal account (not a person's) has signal-cli on this Mac as a
linked device. It runs the update group testers' apps watch, posts builds and
announcements, and keeps the debug logs testers send it. `./dev bot help` has
the details; nothing is sent without `--yes`.

```sh
./dev bot pair                         # you, once: scan the code with the bot's phone
./dev bot create-group --write --yes   # the update group; its link and the bot's ACI into update.json
./dev bot approve                      # who asked to join; approve 1 2 --yes lets them in
./dev publish --yes                    # build/out/sigcord-release.apk; --mac for the Mac app too
./dev bot announce "text" --yes
./dev bot receive                      # debug logs land in ~/.config/sigcord/devbot/logs
```

### signal-cli fallback

```sh
nix develop --command cargo run -p guild-signalcli --example link
qrencode -t ansiutf8 'sgnl://linkdevice?...'   # scan this with your phone
apps/desktop/target/debug/guild-desktop --signal-cli
```

## Emoji

Standard emoji are drawn with [Twemoji](https://github.com/jdecked/twemoji)
(the set Discord uses), not the system font. `./dev twemoji` fetches the
images (v17.0.3, checksum pinned) into `assets/twemoji/`; `./dev` does it on
first run. Graphics © Twitter, Inc and other contributors, CC-BY 4.0.

## Testing

* `crates/guild-core/tests/stages.rs`: end-to-end scenarios for each
  feature stage on the mock network.
* `crates/guild-core/tests/it/props.rs`: property tests (proptest). They cover:
  * manifest updates never let anyone escalate
  * control messages survive chunking and reordering
  * emoji segmentation is lossless
  * reactions match a model
  * reconciliation reaches a fixpoint
  * conflicting edits settle the same way in any order
* `fuzz/`: cargo-fuzz targets for control-message decoding, emoji
  segmentation, manifest validation and signal-cli JSON. Crash inputs land in
  `fuzz/artifacts/`.
* `mobile/rust/guild-presage`: property tests for presage event mapping and
  group-change round trips.

## Run the headless admin

```sh
nix develop --command cargo run -p guild-admind -- --account +15551234567
```

Leave it running on a server. Role changes, invites and kicks made from
phones are then carried out within seconds, even when no other admin is
online.
