# Calls on Windows

`scripts/windows-msvc.sh`, `apps/desktop/src/screen_share/windows_screens.rs`,
`crates/guild-log/src/frames.rs`. Calls need Signal's WebRTC, and Signal's
Windows one is a static library made by Microsoft's toolchain. Our Windows
build was MinGW's, cross-built on Linux, and couldn't link it.

## Three ways, tried

**The whole app for Microsoft's target, still from Linux: chosen.** clang-cl
and lld-link, with Microsoft's C runtime and Windows SDK as `xwin` fetches
them. The demo app linked the first time: GPUI's vendored Windows platform,
the toasts, the `windows` crates and the cryptography crates needed nothing.
Four things broke, all in how libraries are built:

- OpenSSL (SQLCipher's cryptography) builds for this target only with
  Microsoft's `nmake`. Its own source builds with clang through its GNU
  makefile.
- cubeb (WebRTC's sound, through CMake) looked for Visual Studio, and then
  found the server's own speexdsp. A toolchain file settles both.
- RingRTC's `build.rs` asked which system it runs on, not which it builds
  for, and wanted the debug C runtime in debug builds
  (`third_party/ringrtc/SIGCORD-PATCH.md`).
- **BoringSSL and OpenSSL in one program.** WebRTC has the first inside,
  SQLCipher uses the second, and hundreds of names are in both. lld-link
  stops at that. (Being let through would be worse: SQLCipher calling
  the other one's functions with its own structs.) Every name in our
  OpenSSL is therefore changed to `sqlcipher_…`, in the library and in its
  headers, and each build checks that SQLCipher asks for no other.

**The MinGW app, with calls in a DLL or a helper process: not taken.** The
DLL has to come from the same toolchain, so none of the above is saved.
`CallControl` is 22 methods, some async, with a sink of video frames and a
stream of events, and the calls ask core's `Client` for eight things in turn
(group tokens, relays, a call's keys, what to send): all of it would cross a
C interface by hand, both ways, and each new call feature again. It would
carry a second Rust runtime, tokio and zkgroup. A helper process adds frames
through shared memory and what to show when it dies. Its gain, that a crash
in WebRTC leaves the app up, is one the Mac and Linux don't have either.

**WebRTC for MinGW, from source: no.** Its tree has no MinGW in it. Of 112
Windows files from Signal's 8127b that we gave MinGW's compiler with only
Abseil beside them, 53 passed. Most of the others only lacked headers we
hadn't fetched, but some can't pass: `#error` for any compiler but Visual
C++, `__try`/`__except` (which GCC doesn't have), and Direct3D and resolver
declarations MinGW's headers lack. A full checkout is 143 dependencies and
tens of GB, and the port would be ours to redo at each of Signal's updates.

## What it needs

All on the build server in `~/sigcord`, made by the first `./dev windows …`:
Rust's `x86_64-pc-windows-msvc`, the C runtime and SDK (82 MiB fetched,
632 MB kept in `msvc/`; versions pinned in the script), Signal's WebRTC
(checksummed by RingRTC's script, 193 MB) and the renamed OpenSSL (38 MB).
clang, lld, cmake and ninja are the server's own.

The C runtime is linked in, so there's no Visual C++ package to install.

## Tests

`./dev windows test --calls` runs guild-calls' loopback calls under Wine:
RingRTC and WebRTC at both ends, 1:1 and group, voice and video. The last one
has sound: a sound server of its own, whose microphone beeps, and what
the call's speaker plays is listened to: beeps while the call is up, and
nothing before or after (`tests/call-sound.sh`). Run alone, that test found
that WebRTC sees no network until something in the program has started
Windows' sockets, so `Calls::start` does. Wine's
sound isn't Windows' own, so real microphones and speakers are still to try, as
is a call with someone on Signal.

## Size, and crash logs

The package with calls in it is 78.5 MiB zipped, where MinGW's without them
was 97.7 (Signal's limit is 100): the program 48, Remove background's model
26, Twemoji 4. MinGW's carried its function names inside the program. For
Microsoft's target they're in a file of their own, the PDB, half a gigabyte
(123 MiB zipped), which can't go along, and lld can't yet make the small
kind (`/pdbstripped`).

Without it Rust's backtrace says `<unknown>` on each line. So on Windows a
panic also logs where in the program each caller is (`sigcord+0x1a2b3c`),
`./dev windows package` keeps that build's program and PDB in
`build/out/windows-symbols/<build>/`, and `./dev windows names BUILD LOG`
prints the log's places as functions, files and lines, which is more than
MinGW's logs had. **Whoever publishes a build keeps that folder**: without
it that build's crashes can't be read. A folder can go once nobody runs its
build.

## Updating from a MinGW build

The updater looks at the package, not at what built the program, so an
installed MinGW build takes this one like any other. Tried under Wine in
December 2026: `update-e2e.sh` with the last MinGW build as build 1.

## Licences

- Microsoft's C runtime and SDK come under Visual Studio's licence, which
  `xwin --accept-license` accepts. Visual Studio Community's lets one person
  build their own apps, and anyone open-source ones; the SDK's list names
  its static libraries as ours to ship inside a program. The Visual Studio
  list names the runtime's DLLs and not its static library, which every
  `/MT` program holds all the same.
- **Not settled:** Microsoft has never said whether its files may be used on
  Linux. The licence speaks of machines you own or have to yourself. Other
  projects build this way, which isn't permission.
- To the AGPL a compiler's runtime is a System Library, so it asks nothing
  of us.
- xwin (MIT or Apache-2.0) is only run. WebRTC (BSD), cubeb (ISC) and
  OpenSSL (Apache-2.0) are what the other desktops ship.
