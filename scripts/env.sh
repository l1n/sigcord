# The one environment every build, test and emulator step runs in.
#
#   source scripts/env.sh      (bash or zsh; ./dev and the build scripts do it)
#
# 1. Scrubs what a nix shell leaves behind. DEVELOPER_DIR and SDKROOT can
#    point at a Nix Apple SDK that garbage collection has since deleted, and
#    then every /usr/bin xcrun stub fails (git, python3, nm, strings,
#    codesign, xcrun). Compiler variables (CC, CXX, LD=ld, AR, NIX_LDFLAGS,
#    NIX_CFLAGS_COMPILE, ...) reach cargo's C builds, and Xcode takes any
#    environment variable as a build setting: LD=ld broke the iOS link with
#    "-objc_abi_version '-Xlinker' not supported". Also drops PATH entries
#    for a nix compiler wrapper or xcrun, and ones that no longer exist.
# 2. Puts the flake's host tools first on PATH: cmake, protoc,
#    cargo-nextest, watchexec, grealpath (flake.nix, `dev-tools`). Built
#    once and kept in .tools/nix-dev-tools, a GC root, so nix's garbage
#    collection can't take them; rebuilt when flake.nix or flake.lock
#    changes. Sets PROTOC and CMAKE_POLICY_VERSION_MINIMUM=3.5 (libsignal's
#    BoringSSL build under cmake 4).
# 3. Android SDK defaults: ANDROID_HOME, SG_ADB (the SDK's adb: one adb
#    version for everyone, so no client restarts another's server).
#
# Exports SG_ROOT (the checkout or worktree this file is in) and SG_TOOLS.
# SG_NO_NIX=1 skips step 2. Sourcing it again is cheap (a checksum of two
# small files).

if [ -n "${BASH_VERSION:-}" ]; then
  _sg_here="${BASH_SOURCE[0]}"
else
  _sg_here="${(%):-%x}"   # zsh: this file's path
fi
SG_ROOT="$(cd "$(dirname "$_sg_here")/.." && pwd)"
export SG_ROOT
unset _sg_here

# --- 1. scrub ---------------------------------------------------------------
unset DEVELOPER_DIR SDKROOT NIX_APPLE_SDK_VERSION MACOSX_DEPLOYMENT_TARGET \
  CC CXX CPP LD AR AS NM RANLIB STRIP STRINGS SIZE OBJCOPY OBJDUMP READELF LD_DYLD_PATH \
  NIX_CC NIX_BINTOOLS NIX_CFLAGS_COMPILE NIX_CFLAGS_COMPILE_BEFORE NIX_CFLAGS_LINK \
  NIX_LDFLAGS NIX_LDFLAGS_BEFORE NIX_LDFLAGS_AFTER NIX_HARDENING_ENABLE NIX_ENFORCE_NO_NATIVE \
  NIX_ENFORCE_PURITY NIX_DONT_SET_RPATH NIX_DONT_SET_RPATH_FOR_BUILD NIX_NO_SELF_RPATH \
  NIX_IGNORE_LD_THROUGH_GCC NIX_COREFOUNDATION_RPATH ZERO_AR_DATE SOURCE_DATE_EPOCH
# The per-target wrapper switches (NIX_CC_WRAPPER_TARGET_HOST_arm64_apple_darwin, ...).
for _sg_v in $(env | sed -n 's/^\(NIX_[A-Za-z0-9_]*WRAPPER_TARGET[A-Za-z0-9_]*\)=.*/\1/p'); do
  unset "$_sg_v"
done
# A nix shell's private TMPDIR outlives the shell in a terminal's env.
if [ -n "${TMPDIR:-}" ] && [ ! -d "$TMPDIR" ]; then unset TMPDIR; fi

_sg_path=""
_sg_rest="$PATH:"
while [ -n "$_sg_rest" ]; do
  _sg_p="${_sg_rest%%:*}"
  _sg_rest="${_sg_rest#*:}"
  case "$_sg_p" in
    "") continue ;;
    /nix/store/*-clang-wrapper-*|/nix/store/*-gcc-wrapper-*|/nix/store/*-binutils-wrapper-*|\
    /nix/store/*-cctools-*|/nix/store/*-xcbuild-*|/nix/store/*-apple-sdk-*|/nix/store/*-clang-[0-9]*) continue ;;
  esac
  [ -d "$_sg_p" ] || continue
  case ":$_sg_path:" in *":$_sg_p:"*) continue ;; esac
  _sg_path="${_sg_path:+$_sg_path:}$_sg_p"
done
PATH="$_sg_path"
unset _sg_path _sg_rest _sg_p _sg_v

# --- 2. tools from the flake ------------------------------------------------
# sg_nix_out ATTR: the store path of the flake's packages.ATTR, built on the
# first call after flake.nix or flake.lock changes and linked (a GC root) at
# .tools/nix-ATTR. Progress goes to stderr; the path to stdout.
sg_nix_out() {
  local attr="$1" link="$SG_ROOT/.tools/nix-$1" key
  key="$(cat "$SG_ROOT/flake.nix" "$SG_ROOT/flake.lock" | cksum | tr -s ' ' '-')"
  # -e follows the link, so a path garbage-collected some other way rebuilds.
  if [ -e "$link" ] && [ "$(cat "$link.key" 2>/dev/null)" = "$key" ]; then
    readlink "$link"
    return 0
  fi
  if ! command -v nix >/dev/null 2>&1; then
    echo "env.sh: nix isn't installed, so no .#$attr (cmake, protoc, cargo-nextest)" >&2
    return 1
  fi
  echo "env.sh: building the flake's $attr (once per flake change)..." >&2
  mkdir -p "$SG_ROOT/.tools"
  if ! nix build --out-link "$link" "$SG_ROOT#$attr" 2>"$link.log"; then
    grep -v "Git tree .* is dirty" "$link.log" >&2
    echo "env.sh: nix build $SG_ROOT#$attr failed (log: $link.log)" >&2
    return 1
  fi
  echo "$key" > "$link.key"
  readlink "$link"
}

if [ "${SG_NO_NIX:-0}" != 1 ] && SG_TOOLS="$(sg_nix_out dev-tools)"; then
  export SG_TOOLS
  case ":$PATH:" in *":$SG_TOOLS/bin:"*) ;; *) PATH="$SG_TOOLS/bin:$PATH" ;; esac
  # The protobuf package's own path, not the tools link: build scripts rerun
  # (and libsignal rebuilds) whenever PROTOC's value changes.
  PROTOC="$(readlink "$SG_TOOLS/bin/protoc" || echo "$SG_TOOLS/bin/protoc")"
  export PROTOC
  export CMAKE_POLICY_VERSION_MINIMUM=3.5
else
  unset SG_TOOLS
fi
# cargo-fuzz and other `cargo install --root .tools` tools.
case ":$PATH:" in *":$SG_ROOT/.tools/bin:"*) ;; *) PATH="$PATH:$SG_ROOT/.tools/bin" ;; esac
export PATH

# --- 3. Android -------------------------------------------------------------
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
export SG_ADB="$ANDROID_HOME/platform-tools/adb"
