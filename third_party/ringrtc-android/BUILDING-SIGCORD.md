# RingRTC for Android, built from source

sigcord's Android app gets RingRTC (calls) from here instead of Signal's
prebuilt `org.signal:ringrtc-android` AAR, so we can patch it: it has real
Deafen, from the same patch as the desktop's (`third_party/ringrtc`, see its
`SIGCORD-PATCH.md`).

- `src/` is Signal's RingRTC **v2.78.2** as released: tag `v2.78.2`, commit
  `ad6559b730e8ddea2a4efd46e825c332a4e056e3` from
  https://github.com/signalapp/ringrtc, copied without `.git` and never
  edited. AGPL-3.0-only (`src/LICENSE`, `src/acknowledgments/`).
- `build.sh` builds the AAR (arm64-v8a only) and publishes it as
  `org.signal:ringrtc-android:2.78.2-sigcord` into `out/maven`, a local Maven
  repo the app reads.
- `out/` is all build output and downloads (git-ignored). Deleting it is safe;
  `build.sh` redoes everything.

Only RingRTC's Rust (`libringrtc.so`) and the AAR (Java API, Gradle) are
built. WebRTC itself (`libringrtc_rffi.so`, `libwebrtc.jar`) is Signal's
prebuilt archive for the same WebRTC version, as Signal's own CI does with
`make android USE_PREBUILD=1`.

## Build

```sh
# once: RingRTC's pinned Rust, with the Android target
rustup toolchain install 1.97.1 --profile minimal --target aarch64-linux-android

# the AAR (RINGRTC_USE_PATCHED=0 for RingRTC exactly as released)
third_party/ringrtc-android/build.sh

# then the app as usual, e.g.
cd mobile/app && env -u DEVELOPER_DIR -u SDKROOT \
  flutter build apk --profile --split-per-abi --target-platform android-arm64
```

(`mobile/build.sh android` first if the Rust FFI changed.)

What `build.sh` does:

1. Copies `src/` to `out/tree/`. If `third_party/ringrtc/src/rust` exists (our
   patched RingRTC, which the desktop builds), it takes `src/rust`, `mrp`,
   `protobuf` and `src/android` (the Java API) from there instead. So a patch
   made there reaches Android on the next `build.sh`. `RINGRTC_USE_PATCHED=0`
   builds RingRTC as released; `=1` fails if the patched copy is missing.
2. Runs RingRTC's `bin/fetch-artifact.py -p android --release` (downloads
   once to `out/`, checks the SHA-256 against
   `config/webrtc_artifact_checksums.json`, unpacks to `out/build/`).
3. Runs RingRTC's `bin/build-aar.py --ringrtc-only --release --install-local`
   with its `ARCHS` list narrowed to arm64 (the script has no flag for it, so
   a few lines of Python load it and set the list). That is `cargo rustc
   --crate-type cdylib --target aarch64-linux-android --release`, then
   `./gradlew assembleRelease publishToMavenLocal`, where "Maven Local" is
   `out/maven` (`maven.repo.local`).

The environment is clean (`env -i`, Apple's `/usr/bin` first, like
`apps/desktop/build.sh`), and everything downloaded stays in `out/`:
Cargo uses its own `CARGO_HOME` (`out/cargo-home`; `~/.cargo` is never
written), and Gradle its own `GRADLE_USER_HOME` (`out/gradle-home`) with no
daemon, `android.builder.sdkDownload=false` (it never installs SDK packages)
and no Gradle Plugin Portal.

### Toolchain

| What | Version | Where from |
|---|---|---|
| Rust | 1.97.1 (RingRTC's `rust-toolchain`) + `aarch64-linux-android` | rustup (`rustup toolchain install 1.97.1 --profile minimal --target aarch64-linux-android`) |
| Android NDK | 28.0.13004108 (r28), the one RingRTC's `build-aar.py` names; else 27.2.12479018 (r27c, `mobile/build.sh`'s) | installed |
| Android SDK | platform android-34, build-tools 36.0.0 (else the newest installed, shown to Gradle as 36.0.0, see below) | installed |
| JDK | Zulu 25.0.3 | the repo flake's pinned nixpkgs `jdk25` (already in the store: signal-cli uses it) |
| Gradle | 9.3.1 (RingRTC's wrapper) | services.gradle.org, into `out/gradle-home` |
| Android Gradle Plugin | 9.1.1 | Google's Maven |
| protoc | 34.1 | the repo flake (`nix develop`) |
| Python | 3 (any) | for RingRTC's build scripts |

Notes:

- **NDK.** `build.sh` uses the NDK RingRTC's `build-aar.py` names
  (`NDK_REVISION`, 28.0.13004108) when it's installed, as Signal does for its
  releases: our `libringrtc.so` is then linked by NDK 28's LLD 19, like
  Signal's 2.78.0. Without it, it falls back to NDK 27.2.12479018
  (`mobile/build.sh`'s), which links RingRTC fine too (API 21 floor, as
  upstream; LLD 18); `build-aar.py` only insists on 28 when publishing to
  Signal's bucket. `ANDROID_NDK_HOME` overrides both. Changing the NDK
  rebuilds every crate (about 35 s). The first lines of the build say which
  NDK and SDK it uses.
- A JDK of at least 21 is needed because `libwebrtc.jar` is Java 21 bytecode;
  Android Studio's bundled JBR here is 17. Override with `RINGRTC_JAVA_HOME`.
- **build-tools.** RingRTC's Android Gradle Plugin (9.1.1) refuses
  build-tools older than 36.0.0 ("below the minimum supported version") and
  would otherwise download 36.0.0 into the SDK. With build-tools 36
  installed (it is here, since 2026-12-15), Gradle uses the real SDK.
  Without it, as a fallback for machines that lack it, `build.sh` gives
  Gradle its own SDK view, `out/android-sdk`: a link to the installed
  `platforms/`, and `build-tools/36.0.0` made of links to the newest
  installed build-tools with its `package.xml` and `source.properties` saying
  36.0.0. Nothing in the real SDK changes. An AAR build uses build-tools only
  for `core-lambda-stubs.jar` on javac's boot classpath (RingRTC has no AIDL
  or RenderScript); the first AARs, built that way from 35.0.0, matched
  Signal's (see below). A leftover `out/android-sdk` is unused once 36 is
  installed, and safe to delete.

### Prebuilt WebRTC

- `webrtc-8127b-android-release.tar.bz2` from
  `https://build-artifacts.signal.org/libraries/`
- SHA-256 `9b673cd2748ffe32214e7f68da4d15aea7de96b9db986b17f990b654ebb5b3e8`
  (verified by `fetch-artifact.py`), 109 MB; all four ABIs, of which arm64 is
  used.

### Network

`build.sh` fetches only on the first run (or after `out/` is deleted):

- the WebRTC archive above (build-artifacts.signal.org);
- Rust crates for RingRTC's own `Cargo.lock` (index.crates.io,
  static.crates.io) and libsignal `v0.99.1` for `zkgroup` (github.com);
- Gradle 9.3.1 (services.gradle.org), and AGP and the AAR's Java dependencies
  (Google's Maven, Maven Central). No SDK packages.

No Signal server is contacted.

### Time and disk (M-series Mac, 2026-12-15)

- First run, everything downloaded: about 3 minutes (WebRTC archive 18 s;
  crates and the Rust build about 1 minute; Gradle's download and first
  build about 1 minute), plus 18 s for the one-time `rustup toolchain
  install`.
- Rebuild after a Rust change: about 22 s (the `ringrtc` crate 10 to 15 s,
  Gradle 6 s). With nothing changed: about 13 s. After switching NDK: about
  35 s (every crate is rebuilt).
- `out/` is 2.3 GB: `build/` 840 MB (the unpacked WebRTC for all four ABIs
  and Cargo's target dir), `gradle-home/` 1.1 GB (Gradle 9.3.1 and AGP),
  `cargo-home/` 219 MB, the WebRTC archive 113 MB, `maven/` 25 MB.
  Rust 1.97.1 in `~/.rustup` is another 694 MB.
- The AAR is 25 MB (arm64 only; Signal's has four ABIs, 100 MB). Both ship
  unstripped libraries; the app's build strips them, so the APK carries
  about 12.5 MB of RingRTC either way.

## How the app uses it

`mobile/app/android/gradle.properties`:

```properties
sigcord.ringrtc.local=true
```

- `true`: the app depends on `org.signal:ringrtc-android:2.78.2-sigcord` from
  `third_party/ringrtc-android/out/maven` (and doesn't list Signal's Maven at
  all). If it isn't built yet, Gradle stops and says to run `build.sh`.
- `false`: back to `org.signal:ringrtc-android:2.78.0` from Signal's Maven.
  That has no `setDeafened`, so the app's `RtcEngine.kt` doesn't compile
  with it any more.

The AAR's POM brings the same dependencies as Signal's (`androidx.annotation`
1.10.0, `kotlin-stdlib` 2.2.x); the app still excludes both, as before (see
`mobile/app/android/app/build.gradle`).

From 2.78.0 on, 2.78.1 changed only CI ("install unzip for windows") and
2.78.2 only a ProGuard rule (one more `-dontwarn`, for `org.jni_zero`); all
three use WebRTC 8127b. Compared with Signal's published 2.78.0 AAR, ours has:

- the same public Java API (`javap -public` on all 57 classes) but for the
  patch's two methods, `CallManager.setDeafened(boolean)` and
  `GroupCall.setDeafened(boolean)`. Built as released
  (`RINGRTC_USE_PATCHED=0`), it was identical; the only bytecode difference
  was one private lambda's name, from a newer javac;
- the same `libwebrtc.jar`, `libringrtc_rffi.so`, `proguard.txt` (less
  2.78.2's line), `AndroidManifest.xml`, `aar-metadata.properties`, assets and POM
  dependencies;
- the same 68 JNI exports in `libringrtc.so`, plus the patch's two
  (`Java_org_signal_ringrtc_CallManager_ringrtcSetDeafened`,
  `Java_org_signal_ringrtc_GroupCall_ringrtcSetDeafened`), the same
  `NEEDED` libraries, 16 KB page alignment, and (with NDK 28) the same
  linker, LLD 19.

## Changing the patch

1. Make the change in `third_party/ringrtc` (that copy is the desktop's too),
   and regenerate its `sigcord.patch` (see `SIGCORD-PATCH.md`). For Android,
   the Rust side of a new call is in `src/rust/src/android/` (JNI) and the
   Java side in `src/android/api/org/signal/ringrtc/`; Deafen's
   `setDeafened` methods are the example to follow.
2. `third_party/ringrtc-android/build.sh` (it prints `== Rust from
   .../third_party/ringrtc (patched: src/rust src/android mrp protobuf)`).
   The rebuild takes about 20 s; the WebRTC archive, crates and Gradle are
   already in `out/`.
3. Build the app. The version stays `2.78.2-sigcord`: Gradle doesn't cache
   artifacts from a local file repository, so it reads the new AAR. If a
   build ever seems to keep the old one, publish under a new version
   (`RINGRTC_VERSION=2.78.2-sigcord.2 build.sh`) and use it in
   `mobile/app/android/app/build.gradle`.

`build.sh` copies sources by content, so files that changed get new times and
Cargo rebuilds.

If the patch adds Rust dependencies, Cargo updates `out/tree/Cargo.lock`
(build.sh says so); upstream's lock in `src/` is kept as is.
