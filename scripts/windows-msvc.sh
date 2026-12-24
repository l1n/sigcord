# The Windows cross-build's setting on the Linux build server: sourced there
# by desktop-port.sh's `./dev windows …` commands, after its preamble (not a
# command of its own). The target is Microsoft's (x86_64-pc-windows-msvc),
# because Signal's WebRTC for Windows is; clang-cl compiles and lld-link
# links, against Microsoft's C runtime and Windows SDK, which xwin fetches
# from Microsoft (docs/design/windows-calls.md, What it needs).
t=x86_64-pc-windows-msvc
msvc="$HOME/sigcord/msvc"
crt_ver=14.44.17.14 sdk_ver=10.0.26100 xwin_ver=0.10.0

# Once per server and version: 82 MiB fetched, 630 MB kept, all in ~/sigcord.
# --accept-license is Microsoft's (same note, Licences).
msvc_sdk() {
  local want="$crt_ver $sdk_ver"
  [ -d "$RUSTUP_HOME/toolchains/$RUSTUP_TOOLCHAIN-x86_64-unknown-linux-gnu/lib/rustlib/$t" ] || rustup -q target add $t
  [ "$(cat "$msvc/version" 2>/dev/null)" != "$want" ] || return 0
  echo "  Microsoft's C runtime $crt_ver and Windows SDK $sdk_ver, by xwin $xwin_ver"
  rm -rf "$msvc"; mkdir -p "$msvc"
  CARGO_TARGET_DIR="$msvc/build" nice -n 10 cargo install -q --locked -j $jobs --root "$msvc/xwin" "xwin@$xwin_ver"
  nice -n 10 "$msvc/xwin/bin/xwin" --accept-license --arch x86_64 --crt-version $crt_ver --sdk-version $sdk_ver \
    --cache-dir "$msvc/cache" splat --output "$msvc/sdk"
  rm -rf "$msvc/build" "$msvc/cache" "$msvc/xwin"
  # cubeb-sys asks for Microsoft's debug runtime in debug builds. Ours all
  # have the release one, as Signal's WebRTC does: an empty one stands in.
  mkdir "$msvc/empty"; llvm-lib /llvmlibempty "/out:$msvc/empty/msvcrtd.lib"
  echo "$want" > "$msvc/version"
}
msvc_sdk

libs=("$msvc/sdk/crt/lib/x86_64" "$msvc/sdk/sdk/lib/um/x86_64" "$msvc/sdk/sdk/lib/ucrt/x86_64")
inc=""; for d in crt/include sdk/include/ucrt sdk/include/um sdk/include/shared sdk/include/winrt; do inc="$inc /imsvc$msvc/sdk/$d"; done
export CC_x86_64_pc_windows_msvc=clang-cl CXX_x86_64_pc_windows_msvc=clang-cl AR_x86_64_pc_windows_msvc=llvm-lib RC_x86_64_pc_windows_msvc=llvm-rc
export CFLAGS_x86_64_pc_windows_msvc="--target=$t -Wno-unused-command-line-argument -fuse-ld=lld-link$inc"
export CXXFLAGS_x86_64_pc_windows_msvc="$CFLAGS_x86_64_pc_windows_msvc /EHsc"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link
# +crt-static: the C runtime inside the program, so there's no
# "VCRUNTIME140.dll was not found" and no installer to add it (Signal's
# WebRTC is built that way too). 4099: Microsoft's libraries name debug
# files that aren't in the SDK. msdmo.dll, looked for only when used: WebRTC
# names it for an echo canceller of Windows' that we never ask for, and
# Windows' N editions come without media libraries: were this one among
# them (not looked up on one), the app wouldn't start there.
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-Ctarget-feature=+crt-static -Clink-arg=/ignore:4099 -Clink-arg=/delayload:msdmo.dll -Clink-arg=delayimp.lib -Lnative=$msvc/empty"
for d in "${libs[@]}"; do CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS+=" -Lnative=$d"; done
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS

# Without it a release's PDB has no name for a function that isn't public,
# so a crash log would miss most of ours. None of it is in the program.
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only

# CMake's (cubeb): the target, and none of the server's own libraries (its
# pkg-config knows speexdsp; cubeb brings one).
cat > "$msvc/toolchain.cmake" <<CMAKE
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR AMD64)
set(CMAKE_C_COMPILER clang-cl)
set(CMAKE_CXX_COMPILER clang-cl)
set(CMAKE_C_COMPILER_TARGET $t)
set(CMAKE_CXX_COMPILER_TARGET $t)
set(CMAKE_LINKER lld-link)
set(CMAKE_AR llvm-lib)
set(CMAKE_RC_COMPILER llvm-rc)
set(CMAKE_MT llvm-mt)
set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreaded)
set(CMAKE_C_FLAGS_INIT "$inc")
set(CMAKE_CXX_FLAGS_INIT "$inc")
set(CMAKE_EXE_LINKER_FLAGS_INIT "/manifest:no$(printf ' /libpath:%s' "${libs[@]}")")
set(ENV{PKG_CONFIG_LIBDIR} "$msvc/none")
set(ENV{PKG_CONFIG_PATH} "")
CMAKE
export CMAKE_GENERATOR_x86_64_pc_windows_msvc=Ninja CMAKE_TOOLCHAIN_FILE_x86_64_pc_windows_msvc="$msvc/toolchain.cmake"
# aws-lc-sys (libsignal's and rustls' cryptography): the assembled objects it
# ships for Windows, or it would want NASM.
export AWS_LC_SYS_PREBUILT_NASM=1
# RingRTC fetches Signal's prebuilt WebRTC here, checksummed.
export OUTPUT_DIR="$base/webrtc-windows"

# SQLCipher's cryptography. openssl-src builds OpenSSL for this target only
# with Microsoft's nmake, so its own source, the version Cargo.lock pins, is
# built here with clang through OpenSSL's GNU makefile, once per version.
# WebRTC has BoringSSL inside, with most of the same names and other
# insides, and one program holds each name once: so everything in this one is
# renamed (sqlcipher_…), in the libraries and, by its headers, in what's
# compiled against it. `one_crypto` checks that SQLCipher asks for no other.
openssl_msvc() {
  local ver src out d gcc_inc=""
  ver=$(grep -A1 -x 'name = "openssl-src"' "$base/src/mobile/rust/Cargo.lock" | sed -n 's/^version = "\(.*\)"/\1/p')
  out="$base/openssl-msvc/$ver-renamed"
  if [ ! -f "$out/done" ]; then
    src=$(ls -d "$CARGO_HOME"/registry/src/*/openssl-src-"$ver"/openssl 2>/dev/null | head -1)
    [ -n "$src" ] || { nice -n 10 cargo fetch -q --target $t; src=$(ls -d "$CARGO_HOME"/registry/src/*/openssl-src-"$ver"/openssl | head -1); }
    echo "  OpenSSL $ver, by clang"
    rm -rf "$base/openssl-msvc"; mkdir -p "$out/lib"; cp -r "$src" "$out/src"
    for d in crt/include sdk/include/ucrt sdk/include/um sdk/include/shared; do gcc_inc="$gcc_inc -isystem $msvc/sdk/$d"; done
    (cd "$out/src" && CC=clang AR=llvm-ar RANLIB=llvm-ranlib RC=llvm-rc ./Configure mingw64 --libdir=lib \
       no-shared no-module no-tests no-comp no-zlib no-dso no-legacy no-ssl3 no-md2 no-rc5 no-weak-ssl-ciphers \
       no-apps no-docs no-engine no-capieng no-winstore \
       --target=$t -D_CRT_SECURE_NO_WARNINGS -Wno-everything -fms-compatibility $gcc_inc &&
     nice -n 10 make -j$jobs build_libs) > "$out/build.log" 2>&1 || { tail -20 "$out/build.log"; return 1; }
    llvm-nm --defined-only --extern-only --format=just-symbols "$out"/src/lib{crypto,ssl}.a | grep -v '^$\|:$' | sort -u > "$out/names"
    sed 's/.*/& sqlcipher_&/' "$out/names" > "$out/renames"
    # Both names: openssl-sys asks for libcrypto, libsqlite3-sys for crypto.
    for d in ssl crypto; do
      llvm-objcopy --redefine-syms="$out/renames" "$out/src/lib$d.a" "$out/lib/lib$d.lib"; cp "$out/lib/lib$d.lib" "$out/lib/$d.lib"
    done
    cp -r "$out/src/include" "$out/include"
    # Every header takes in macros.h before it names a function.
    grep -xE '[A-Za-z_][A-Za-z0-9_]*' "$out/names" | sed 's/.*/#define & sqlcipher_&/' > "$out/include/openssl/sqlcipher_names.h"
    sed -i '1i #include <openssl/sqlcipher_names.h>' "$out/include/openssl/macros.h"
    rm -rf "$out/src"; touch "$out/done"
  fi
  export OPENSSL_NO_VENDOR=1 OPENSSL_STATIC=1 OPENSSL_LIB_DIR="$out/lib" OPENSSL_INCLUDE_DIR="$out/include"
}
openssl_msvc

# one_crypto PROFILE: the SQLCipher just built asks for our OpenSSL's names,
# not for some that WebRTC's BoringSSL would answer.
one_crypto() {
  local lib wants
  lib=$(find "$CARGO_TARGET_DIR/$t/$1/build" -path '*libsqlite3-sys*' -name 'sqlcipher.lib' -printf '%T@ %p\n' | sort -n | tail -1 | cut -d' ' -f2-)
  [ -n "$lib" ] || { echo "✗ no SQLCipher library to check"; return 1; }
  wants=$(llvm-nm --undefined-only --format=just-symbols "$lib")
  grep -q '^sqlcipher_EVP_' <<<"$wants" || { echo "✗ SQLCipher doesn't use our OpenSSL ($lib)"; return 1; }
  if grep -E '^(EVP|HMAC|RAND|OBJ|ERR|PKCS5|OPENSSL|CRYPTO)_' <<<"$wants"; then echo "✗ SQLCipher would get these from WebRTC's BoringSSL"; return 1; fi
  echo "  SQLCipher: its own OpenSSL, apart from WebRTC's BoringSSL"
}
