#!/usr/bin/env bash
# ./dev test-all: every suite at once, four groups in parallel, each into its
# own log in build/logs/test-<group>.log:
#
#   core     guild-core, guild-admind, guild-signalcli, guild-video-reactions, guild-log
#   desktop  apps/desktop: guild-desktop (demo and mock) and guild-map
#   mobile   mobile/rust: guild-presage and guild-ffi (offline)
#   flutter  mobile/app: flutter analyze, then flutter test with a host build of
#            guild-ffi (lib/pure.dart's: Dart's tests call core through it)
#
# Rust runs under cargo-nextest (.config/nextest.toml: one retry for flaky
# tests, per-test timeouts), or cargo test when nextest isn't on PATH. Prints
# a line per group, then only the failures' output. Exits non-zero if any
# group failed.
#
#   ./dev test-all [core|desktop|mobile|flutter]...   (default: all four)
#
# Not here: guild-calls (needs RingRTC's build: PRESAGE=1 apps/desktop/build.sh
# test-calls) and the deep property-test run (PROPTEST_CASES=5000 ./dev test).
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
logs="$root/build/logs"
mkdir -p "$logs"
export CARGO_INCREMENTAL=0   # smaller target dirs; disk matters more than relinks here

groups=("$@")
[ ${#groups[@]} -gt 0 ] || groups=(core desktop mobile flutter)

if command -v cargo-nextest >/dev/null 2>&1; then
  runner=nextest
else
  runner=cargo
  echo "cargo-nextest not found (scripts/env.sh puts the flake's on PATH): using cargo test"
fi

# rust DIR CARGO_ARGS...: the tests of those packages, in that workspace.
rust() {
  local dir="$1"; shift
  cd "$root/$dir" || return 1
  if [ "$runner" = nextest ]; then
    nice -n 10 cargo nextest run --config-file "$root/.config/nextest.toml" "$@"
  else
    nice -n 10 cargo test --no-fail-fast "$@"
  fi
}

group() {
  case "$1" in
    core)    rust . -p guild-core -p guild-admind -p guild-signalcli -p guild-video-reactions -p guild-log ;;
    desktop) rust apps/desktop -p guild-desktop -p guild-map ;;
    mobile)  rust mobile/rust -p guild-presage -p guild-ffi --offline ;;
    flutter)
      cd "$root/mobile/app" || return 1
      echo "== flutter analyze"
      flutter analyze; local a=$?
      echo "== guild-ffi for the host (docs/design/shared-logic.md)"
      (cd "$root/mobile/rust" && nice -n 10 cargo build -p guild-ffi --lib --offline) || return 1
      echo "== flutter test"
      SG_FFI_HOST_LIB="$root/mobile/rust/target/debug/libguild_ffi.dylib" flutter test --reporter expanded; local t=$?
      [ $a -eq 0 ] && [ $t -eq 0 ] ;;
    *) echo "unknown group $1 (core, desktop, mobile, flutter)"; return 2 ;;
  esac
}

# One line about a finished group, from its log.
summary() {
  local g="$1" log="$logs/test-$1.log" line
  if [ "$g" = flutter ]; then
    local analyze tests="" last
    analyze="$(grep -E -m1 '(No issues found|[0-9]+ issues? found)' "$log" | sed -E 's/^ *//; s/ \(ran in.*//; s/!//')"
    # The reporter's last progress line: "MM:SS +passed ~skipped -failed: ..."
    last="$(grep -E '^[0-9]+:[0-9]+ \+[0-9]+' "$log" | tail -1)"
    if [[ "$last" =~ \+([0-9]+)( ~([0-9]+))?( -([0-9]+))?: ]]; then
      tests="${BASH_REMATCH[1]} passed"
      [ -n "${BASH_REMATCH[3]}" ] && tests+=", ${BASH_REMATCH[3]} skipped"
      [ -n "${BASH_REMATCH[5]}" ] && tests+=", ${BASH_REMATCH[5]} failed"
    fi
    line="analyze: ${analyze:-did not finish}; test: ${tests:-did not finish}"
  elif [ "$runner" = nextest ]; then
    line="$(grep -E '^ +Summary \[' "$log" | tail -1 | sed -E 's/^ +Summary \[ *([0-9.]+)s\] /(tests \1s) /')"
    [ -n "$line" ] || line="did not run: $(grep -E -m1 '^error' "$log" || echo 'see the log')"
  else
    line="$(awk '/^test result:/ { p += $4; f += $6 } END { printf "%d passed, %d failed", p, f }' "$log")"
    grep -q '^error' "$log" && line="$line; $(grep -E -m1 '^error' "$log")"
  fi
  echo "$line"
}

# What a failed group printed about its failures.
failures() {
  local g="$1" log="$logs/test-$1.log"
  echo
  echo "━━━ $g: failures (full log: $log)"
  if [ "$g" = flutter ]; then
    # analyze's issues, then each failed test's error (expanded reporter
    # marks them [E]) up to the next test line.
    sed -n '/^== flutter analyze/,/^== flutter test/p' "$log" | grep -E '^ *(error|warning|info) •' | head -40
    awk '/^[0-9]+:[0-9]+ \+[0-9]+.* \[E\]$/ { p = 1 } p && /^[0-9]+:[0-9]+ \+[0-9]+/ && !/\[E\]$/ { p = 0 } p' "$log" | head -200
  elif grep -qE '^ +Summary \[' "$log"; then
    sed -n '/^ \{1,\}Summary \[/,$p' "$log" | sed '1d' | grep -v '^error: test run failed' | head -300
  else
    # Didn't compile, or cargo test failed: the errors, else the tail.
    if grep -qE '^error' "$log"; then grep -E -A12 '^error' "$log" | head -120; else tail -60 "$log"; fi
  fi
}

t0=$SECONDS
pids=()
for g in "${groups[@]}"; do
  ( s=$SECONDS; group "$g" > "$logs/test-$g.log" 2>&1; rc=$?; echo "$rc $((SECONDS - s))" > "$logs/test-$g.rc" ) &
  pids+=($!)
done
echo "test-all: ${groups[*]} in parallel ($runner); logs in $logs/"
wait "${pids[@]}"

failed=()
for g in "${groups[@]}"; do
  read -r rc secs < "$logs/test-$g.rc"
  if [ "$rc" -eq 0 ]; then mark="✓"; else mark="✗"; failed+=("$g"); fi
  printf '%s %-8s %4ss  %s\n' "$mark" "$g" "$secs" "$(summary "$g")"
done
for g in ${failed[@]+"${failed[@]}"}; do failures "$g"; done
echo "test-all: $((SECONDS - t0))s"
[ ${#failed[@]} -eq 0 ]
