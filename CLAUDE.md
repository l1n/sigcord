# sigcord: read this first

sigcord (formerly signal-guilds) is a Discord-style client whose only backend
is ordinary Signal groups, end to end encrypted, with people on official
Signal still able to take part. The goal is feature parity across desktop,
Android and iOS. Next read `DESIGN.md` (an index of the design notes) and
`docs/feature-matrix.md` (what works where).

## Layout

- `crates/guild-core`: protocol, manifest and permissions, engine,
  reconciliation, the `Client` API, the mock Signal network and the demo.
  Most logic belongs here, where every app shares it.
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
  `third_party/ringrtc-android` builds Android's RingRTC from that copy.
- Each Cargo workspace has its own `Cargo.lock`: the root (core, signalcli,
  admind, video-reactions), `apps/desktop` (desktop, calls, map),
  `mobile/rust` (presage, ffi) and `fuzz`.

The rename to sigcord is only what people see. Folders, crates, the Kotlin
package and Gradle namespace, data folders, the control marker, the backup
format, key-derivation labels and the desktop bundle id keep the old name on
purpose: changing them would cut off linked devices, servers and backups.
The one exception, by decision: the Android package and the iOS bundle id
are `app.sigcord`, and the old Android package moves people there
(docs/design/updates.md, The move).

## Workflow

- One task, one worktree: `./dev worktree add <name> [core|desktop|signal|mobile|all]`
  makes `../sg-wt/<name>` on branch `wt/<name>`, with cloned build caches for
  the sets you name. Work and build only there.
- Commit on `wt/<name>` with `env -u DEVELOPER_DIR -u SDKROOT git`. Never
  push, merge, or touch `main`: the integrator merges, runs the full suite
  and removes the worktree.
- Other agents work at once: keep the diff to your task (no drive-by
  refactors or reformatting) and put new logic in new modules or files. Merges
  collide in `guild-presage/src/lib.rs`, `guild-ffi/src/lib.rs`,
  `apps/desktop/src/app.rs` and the Flutter store and home.
- Shared files (`Cargo.toml`s, lockfiles, `pubspec.yaml`, Gradle files,
  `dev`, `scripts/`): re-read them just before editing, change only the lines
  you need, and list them in your report. Add a dependency only if it's
  already in that workspace's lockfile; otherwise ask, and say why.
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
- Builds are large and other agents build at once. `./dev` handles it: a
  build that finds the disk low deletes old build copies (`./dev prune`),
  then waits for space, and at most two big builds (test-all, apk, ios-sim,
  release) run at once; the rest wait their turn (scripts/gate.py). So
  build through `./dev`, let it wait, and don't loop on rebuilds. Stop and
  report only if `./dev` itself gives up.

## Hard rules

People use this on real Signal accounts, so mistakes reach real people. These
are limits, not preferences: if a task seems to need one, stop and say so.

- Never use a real Signal account: don't register, link a device, show or
  scan a QR code, or send real messages. Make no live requests (Signal's
  servers, GIPHY): use the demo and the mock network.
- Never start real calls or open a microphone, camera, screen capture or
  speaker, in tests or otherwise. The mock and demo make up their media.
- Never install on a real phone; only the integrator does, with
  `./dev phone`. Point adb at nothing but the emulator.
- Never launch, kill or reinstall the installed Mac app or a running
  `guild-desktop`; only the integrator does, with `./dev install` and a
  graceful quit and reopen after each merge that changes the desktop app.
- Don't read the app's or Signal's data and logs (under `~/Library`), and
  never print message or contact contents.
- Never modify `~/.cargo` (its presage and libsignal checkouts are
  read-only: work around them in our code), the Android SDK, AVDs, Flutter
  or Xcode, and never accept a licence.
- Don't delete anything outside your worktree.
- Keep personal details out of the repo and your commits: no names, emails,
  phone numbers, hostnames or server addresses.

## Testing

- New logic gets tests: unit tests beside it, mock-network scenarios in
  `crates/guild-core/tests/stages.rs`, property tests for invariants
  (`props.rs`), Flutter widget tests in `mobile/app/test`, and offline tests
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
