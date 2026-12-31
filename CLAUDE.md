# sigcord: read this first

sigcord (formerly signal-guilds) is a Discord-style client whose only backend
is ordinary Signal groups, end to end encrypted, with people on official
Signal still able to take part. The goal is feature parity across desktop,
Android and iOS. Next read `DESIGN.md` (an index of the design notes) and
`docs/feature-matrix.md` (what works where).

## Layout

- `crates/guild-core`: the `Client` API, the mock Signal network and the demo,
  on seven smaller crates it gives whole, so everything else names only
  `guild_core`: `guild-core-base` (ids, manifest and permissions, words),
  `-files` (encryption at rest, media, voice and video), `-signal` (the
  `Backend` trait, the outbox), `-screens` (what the apps draw), `-friends`
  (the friend map), `-calls` and `-engine` (the engine, store and search).
  Most logic belongs in these, where every app shares it;
  docs/design/core-crates.md says where a new module goes.
- `crates/guild-calls` (calls on RingRTC), `crates/guild-admind` (headless
  admin daemon and Discord bridge), `crates/guild-map` (friend map tiles),
  `crates/guild-video-reactions` (reactions drawn into our video),
  `crates/guild-signalcli` (signal-cli backend, used by guild-admind).
- `apps/desktop`: the GPUI desktop app. `mobile/app`: the Flutter app, one UI
  for Android and iOS.
- `mobile/rust`: `guild-presage`, the real-Signal backend on presage, and
  `guild-ffi`, the C ABI (JSON in, JSON out) that Flutter calls.
- `third_party/ringrtc`: Signal's RingRTC, vendored with our patch. Read its
  `SIGCORD-PATCH.md` before changing anything there.
  `third_party/ringrtc-android` and `third_party/ringrtc-ios` build the
  phones' RingRTC from that copy.
- `third_party/presage`: presage (and its SQLite store), vendored with our
  patch. Read its `SIGCORD-PATCH.md` before changing anything there. In it,
  `libsignal-service/`, vendored with a patch (and a `SIGCORD-PATCH.md`) of
  its own.
- `third_party/libsqlite3-sys`: SQLCipher for presage's store, vendored with
  our patch: it frees nothing at exit, which crashed databases still
  closing.
- `third_party/gpui-pre-windows`: GPUI's Windows platform, vendored with our
  patch so the Windows build draws under Wine. Read its `SIGCORD-PATCH.md`
  before changing anything there.
- Each Cargo workspace has its own `Cargo.lock`: the root (core, signalcli,
  admind, video-reactions), `apps/desktop` (desktop, calls, map),
  `mobile/rust` (presage, ffi) and `fuzz`.

The rename to sigcord is only what people see. Folders, crates, the Kotlin
package and Gradle namespace, data folders, the control marker, the backup
format, key-derivation labels and the desktop bundle id keep the old name on
purpose: changing them would cut off linked devices, servers and backups.
The exceptions, by decision: the iOS bundle id is `app.sigcord`, and the
Android package is `com.noblejury.sigcord`, where the old one moves people
(docs/design/updates.md, The move).

## Workflow

- One task, one worktree: `./dev worktree add <name> [core|desktop|signal|mobile|all]`
  makes `../sg-wt/<name>` on branch `wt/<name>`, with cloned build caches for
  the sets you name (name only those you'll build). Work and build only there.
- Commit on `wt/<name>` with `env -u DEVELOPER_DIR -u SDKROOT git`. Never
  push, merge, or touch `main`: the integrator merges, runs the full suite
  and removes the worktree.
- Other agents work at once: keep the diff to your task (no drive-by
  refactors or reformatting) and put new logic in new modules or files. Merges
  collide in `guild-presage/src/lib.rs`, `guild-ffi/src/lib.rs`,
  `apps/desktop/src/app.rs` and the Flutter store and home.
- Shared files (`Cargo.toml`s, lockfiles, `pubspec.yaml`, Gradle files,
  `dev`, `scripts/`): re-read them just before editing, change only the lines
  you need, and list them in your report. New dependencies are fine:
  name them in your report and say why.
- Don't edit `docs/feature-matrix.md`: only the integrator does. Put the row
  text you propose in your report.

## Commands

`./dev help` lists every command with its arguments. Build and test through
`./dev`, not raw cargo, flutter or Gradle: it sets up the environment and
uses the target folders your worktree's caches were cloned into.

- `./dev test` (core and signal-cli) for the loop; `./dev test-all` for the
  whole suite, every workspace and Flutter, as the integrator runs it.
- `./dev shots --only <states>`: render just those desktop UI states on the
  demo. A full `./dev shots` takes minutes and takes over the screen.
- `./dev apk`, `./dev ios-sim`, `./dev emu`, `./dev mobile-run`: build the
  Android APK, build for the iOS simulator, boot the emulator, run the app
  on the demo.
- `./dev release` and `./dev phone` are the integrator's. Never run
  `./dev signal` or `./dev install`: they link and launch a real account.

## Environment

Run everything through `./dev`, or `source scripts/env.sh` before running
anything by hand. Why: the nix shell's `DEVELOPER_DIR` and `SDKROOT` break the
xcrun stubs (Metal shaders, Apple linking, Flutter's tooling), and its
`LD`/`CC` and `NIX_*` flags break Xcode builds.

- Don't grep recursively into `target*` or `build` folders; it hangs.
- Builds are large and other agents build at once. `./dev` handles it
  (docs/design/build-disk.md): every build waits until the disk has room
  for what that command grew before, on top of what running builds may
  still grow and 10 GB kept free, and at most two big builds (test-all,
  apk, ios-sim, itest, release) run at once. A build that has to wait
  first deletes old build copies (`./dev prune`); each build sweeps its own
  checkout after, and worktrees idle for a day lose their caches (never
  their sources). A build that waits with nothing else running or ahead
  of it sweeps harder (copies superseded an hour ago, worktrees idle an
  hour), and gives up at once if that's still not enough. So build
  through `./dev`, let it wait, and don't loop on rebuilds or delete
  caches by hand. Stop and report only if `./dev` itself gives up.
- `./dev disk` shows what holds the space. Don't go by `du`: it counts the
  blocks a worktree's caches share with main's once per copy, several
  times what they take.

## Before you act

The user's own Signal account is linked on this Mac, and testers use the
apps on theirs. These limits come from that, or from how agents share this
machine; they're not taste.

- Anything other people see or receive waits for the integrator, who asks
  the user: sending real messages, ringing real calls, creating or changing
  real groups or profiles, deploying the Fletcher bridge, pushing to GitHub.
  Use the demo and the mock network; they're faster anyway.
- The integrator alone installs on the user's phone (`./dev phone`),
  installs or restarts the Mac app (`./dev install`), links an account
  (`./dev signal`, link QR codes) and uses emulator 1. Agents use
  emulator 2. Two of us doing these at once collide.
- Contacting Signal's servers to diagnose something is fine, and so is
  reading the Mac app's log (`~/Library/Logs/sigcord`). Keep message and
  contact contents out of what you write down.
- Updating toolchains (Flutter, Android SDK, Rust, Xcode's tools) is fine,
  including the licences an update needs. Do it when no other build is
  using them, and say so in your report.
- `~/.cargo`'s git checkouts (presage, libsignal) are rewritten by cargo, so
  edits there vanish: patch through a vendored copy, as `third_party/` does.
- Don't delete anything outside your worktree: other agents' work is there.
- Keep personal details out of the repo (names, numbers, addresses, the
  update group's link): it's pushed to GitHub.

## Testing

- New logic gets tests: unit tests beside it, mock-network scenarios in
  `crates/guild-core/tests/stages.rs` or a file of their own in `tests/it`,
  property tests for invariants (`tests/it/props.rs`), Flutter widget tests in `mobile/app/test`, and offline tests
  in `guild-presage` for what it sends Signal.
- UI changes get a demo smoke test on the Android emulator or iOS simulator
  (`--dart-define=SG_AUTODEMO=true` opens the demo), and `./dev shots --only`
  for the desktop. If you can't run one, say exactly what to check.
- Say plainly what's untested: anything needing a real account, a real call
  or a phone. Don't call something working unless you ran it.

## Docs and style

- Design notes go in `docs/design/<topic>.md`, in the existing voice: short
  and saying why. A new topic gets its own file and a line in `DESIGN.md`.
- Comments cite sections by title ("see DESIGN.md, Our own profile"), so
  don't rename a heading without updating them (`git grep DESIGN.md`).
- Match the code around you. Comments say why, briefly, in plain words.
- New Dart files importing `package:flutter/material.dart` copy the existing
  `// ignore: deprecated_member_use` line (DESIGN.md, Mobile toolchain).
- Don't change toolchain versions or pins (`rust-toolchain.toml`, Flutter,
  AGP, Kotlin, `targetSdk`) as a side effect of a task.

## Your report

The integrator treats it as unverified and checks it. Give what changed and
why (for a bug, its root cause at file:line), the exact commands you ran and
their results, what you couldn't verify, any proposed feature-matrix rows,
open questions, and `git log --oneline main..wt/<name>`.
