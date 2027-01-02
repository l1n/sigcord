#!/usr/bin/env bash
# ./dev test-all: every suite at once, four groups in parallel, each into its
# own log in build/logs/test-<group>.log:
#
#   core     guild-core and its pieces, guild-tr (no words left bare), guild-admind, guild-signalcli,
#            guild-video-reactions, guild-log, web-std and web-crypto
#   desktop  apps/desktop: guild-desktop (demo and mock), guild-map and guild-keystore, with the
#            `screenshot` feature ./dev ui and shots build, so its own unit tests
#            (real_input.rs) run too, in the same one build
#   mobile   mobile/rust: guild-presage and guild-ffi (offline), with the `presage`
#            feature the phones ship, whose own tests need it
#   flutter  mobile/app: flutter analyze, then flutter test with a host build of
#            guild-ffi (lib/pure.dart's: Dart's tests call core through it)
#
# Rust runs under cargo-nextest (.config/nextest.toml: one retry, which tells
# a flaky test from a failing one, and per-test timeouts), or cargo test when
# nextest isn't on PATH. Prints a line per group, naming its flaky and leaky
# tests (a flaky test's failed try is in the group's log, at its TRY 1 FAIL
# line), then only the failures' output, flaky tests' failed tries included.
# Exits non-zero if any group failed; a flaky test fails its group.
#
#   ./dev test-all [core|desktop|mobile|flutter]...   (default: all four)
#   ./dev test-changed [--since REF] [FILE...]
#       only what this branch's changes since REF (default main) can reach:
#       the groups, and in them the crates, scripts/changed.py finds. For the
#       edit loop; the full suite still runs before a merge.
#   ./dev test-all --mac
#       only what GitHub's Linux runners can't test, for a release whose tree
#       passed there (docs/design/ci.md, What's left for a Mac).
#   ./dev warm [--anyway] [core|desktop|mobile]...
#       builds what test-all and ./dev shots run, and runs none of it: for
#       main after a merge, so that new worktrees clone caches that are up
#       to date (docs/design/build-disk.md, Worktrees). One group after the
#       other, and not on battery (--anyway: there too). Every build that
#       waits at the gate goes before it, and in between two of its steps.
#
# Builds are incremental, and the desktop's take dev-loop.toml's settings as
# ./dev shots and ui do (docs/design/build-disk.md, The edit loop).
#
# On GitHub (docs/design/ci.md) the desktop group is built by one runner and
# run by several: SG_TEST_ARCHIVE=FILE.tar.zst builds its tests into that
# file and runs none, and with SG_TEST_PART=1/3 too runs that third of them
# from it, building nothing. Flutter's with SG_TEST_PART=1/2 runs half its
# test files (scripts/flutter_parts.py); the analyzer is in the first.
#
# Not here: ./dev web test (core as wasm, in node), guild-calls (needs RingRTC's build: PRESAGE=1 apps/desktop/build.sh
# test-calls) and the deep property-test run (PROPTEST_CASES=5000 ./dev test).
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
logs="$root/build/logs"
mkdir -p "$logs"

groups=() filters=() no_run=()
if [ "${1:-}" = --warm ]; then
  shift
  step="" anyway=()
  [ "${1:-}" != --step ] || { step=1; shift; }
  if [ "${1:-}" = --anyway ]; then shift; anyway=(--anyway)
  elif /usr/bin/pmset -g batt 2>/dev/null | grep -q "'Battery Power'"; then
    echo "warm: on battery, so not now (--anyway builds all the same)"; exit 0
  fi
  [ $# -gt 0 ] || set -- core desktop mobile
  if [ -z "$step" ]; then
    for g; do case "$g" in core|desktop|mobile) ;; *) echo "error: no group $g to warm (core, desktop, mobile)" >&2; exit 2 ;; esac; done
    # Each step is a ./dev of its own: the gate takes its place back when it
    # ends, and the next one asks again, behind whoever waits by then.
    bad=0
    for g; do
      steps=("$g")
      # The app too: its tests' build doesn't link it.
      [ "$g" != desktop ] || steps+=(app)
      for s in "${steps[@]}"; do "$root/dev" warm --step ${anyway[@]+"${anyway[@]}"} "$s" || { bad=1; break; }; done
    done
    exit $bad
  fi
  no_run=(--no-run)
  groups=("$@")
elif [ "${1:-}" = --changed ] || [ "${1:-}" = --mac ]; then
  [ "$1" = --mac ] || shift
  picked="$(python3 -I "$root/scripts/changed.py" "$@")" || exit 1
  while IFS=$'\t' read -r g f; do
    [ -n "$g" ] || continue
    groups+=("$g"); filters+=("$f")
  done <<< "$picked"
  if [ ${#groups[@]} -eq 0 ]; then echo "test-changed: no test can tell"; exit 0; fi
else
  groups=("$@")
  [ ${#groups[@]} -gt 0 ] || groups=(core desktop mobile flutter)
fi
# The nextest filter for a group: empty for all of its tests.
filter_of() {
  local i
  for ((i = 0; i < ${#filters[@]}; i++)); do [ "${groups[i]}" != "$1" ] || echo "${filters[i]}"; done
}

# Each group's crates and features. The same for every run, filtered or
# not: cargo resolves features over the crates named, and another set would
# build everything again beside the first.
core_args=(-p guild-tr -p guild-core -p guild-core-base -p guild-core-files -p guild-core-signal -p guild-core-screens -p guild-core-friends -p guild-core-calls -p guild-core-engine -p guild-admind -p guild-signalcli -p guild-video-reactions -p guild-log -p web-std -p web-crypto)
desktop_args=(-p guild-desktop -p guild-map -p guild-keystore --features guild-desktop/screenshot --config dev-loop.toml)
mobile_args=(-p guild-presage -p guild-ffi --features guild-ffi/presage --offline)

if command -v cargo-nextest >/dev/null 2>&1; then
  runner=nextest
else
  runner=cargo
  echo "cargo-nextest not found (scripts/env.sh puts the flake's on PATH): using cargo test"
fi

# rust GROUP DIR CARGO_ARGS...: the tests of those packages, in that
# workspace, all or those the group's filter names.
rust() {
  local filter dir="$2"; filter="$(filter_of "$1")"; shift 2
  # As build.sh names it: crates with C in them are built again when this
  # changes, and with them core and half the app, at every turn from
  # test-all to ./dev shot and back.
  if [ "$dir" = apps/desktop ] && [ -d /Applications/Xcode.app/Contents/Developer ]; then
    local -x DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
  fi
  cd "$root/$dir" || return 1
  if [ -n "${SG_TEST_ARCHIVE:-}" ] && [ "$runner" = nextest ]; then
    if [ -n "${SG_TEST_PART:-}" ]; then
      nice -n 10 cargo nextest run --config-file "$root/.config/nextest.toml" --archive-file "$SG_TEST_ARCHIVE" --partition "slice:$SG_TEST_PART"
    else
      rm -f "$SG_TEST_ARCHIVE"
      nice -n 10 cargo nextest archive --config-file "$root/.config/nextest.toml" "$@" --archive-file "$SG_TEST_ARCHIVE"
    fi
  elif [ "$runner" = nextest ]; then
    nice -n 10 cargo nextest run --config-file "$root/.config/nextest.toml" ${no_run[@]+"${no_run[@]}"} "$@" ${filter:+--no-tests warn -E "$filter"}
  else
    nice -n 10 cargo test --no-fail-fast ${no_run[@]+"${no_run[@]}"} "$@"
  fi
}

# guild-ffi's library for this Mac, from the mobile group's build: its path.
host_lib() {
  local json
  json="$(nice -n 10 cargo test --no-run "${mobile_args[@]}" --test props --message-format json-render-diagnostics)" || return 1
  python3 -I -c 'import json, sys
libs = [f for l in sys.stdin if l.startswith("{") for m in [json.loads(l)]
        if m.get("reason") == "compiler-artifact" and m["target"]["name"] == "guild_ffi" and not m["profile"]["test"]
        for f in m["filenames"] if f.endswith((".dylib", ".so"))]
print(libs[-1])' <<< "$json"
}

group() {
  case "$1" in
    core)
      # The scripts' own tests, meanwhile: the build gate (a fake disk and
      # clock), what picks test-changed's tests, the release (stand-ins),
      # what a store's build mustn't carry (made-up builds), the store
      # page (a stand-in for Play), what mustn't become public (made-up
      # repositories), the runs on GitHub (a stand-in for it) and the steps
      # to the phone's pictures, and what ./dev and the build server's
      # script do before they build (stand-ins).
      local r=0 p=0 t pids=() script_tests=(test_gate test_changed test_release test_store_check test_play_listing test_public test_ci test_phone_shots test_shots_against test_from_another test_dev)
      for t in "${script_tests[@]}"; do
        python3 -I "$root/scripts/$t.py" > "$logs/.$t.log" 2>&1 & pids+=($!)
      done
      [ "$(filter_of core)" = "none()" ] || { rust core . "${core_args[@]}"; r=$?; }
      local i how=()
      for i in "${!pids[@]}"; do if wait "${pids[i]}"; then how+=(""); else how+=(" failed"); p=1; fi; done
      for i in "${!script_tests[@]}"; do echo "== scripts/${script_tests[i]}.py${how[i]}"; cat "$logs/.${script_tests[i]}.log"; done
      [ $r -eq 0 ] && [ $p -eq 0 ] ;;
    desktop) rust desktop apps/desktop "${desktop_args[@]}" ;;
    mobile)  rust mobile mobile/rust "${mobile_args[@]}" ;;
    flutter)
      cd "$root/mobile/app" || return 1
      local files=()
      if [ -n "${SG_TEST_PART:-}" ]; then
        # A runner has nothing else to do: a test process per core.
        files=(-j "$(getconf _NPROCESSORS_ONLN)")
        local f listed; listed="$(python3 -I "$root/scripts/flutter_parts.py" "$SG_TEST_PART")" && [ -n "$listed" ] || return 1
        while IFS= read -r f; do files+=("$f"); done <<< "$listed"
      fi
      # The analyzer runs while cargo builds.
      case "${SG_TEST_PART:-1/}" in 1/*) flutter analyze ;; *) echo "(in part 1)" ;; esac > "$logs/.analyze.log" 2>&1 & local analyze=$!
      # The library as the mobile group builds it for guild-ffi's `props`
      # tests: one build for both groups, when they run together too (cargo
      # makes the second wait for the first).
      local lib; lib="$(cd "$root/mobile/rust" && host_lib 2> "$logs/.host-lib.log")"; local h=$?
      wait "$analyze"; local a=$?
      echo "== flutter analyze"
      cat "$logs/.analyze.log"
      echo "== guild-ffi for the host (docs/design/shared-logic.md)"
      cat "$logs/.host-lib.log"
      [ $h -eq 0 ] && [ -f "$lib" ] || { echo "error: no host build of guild-ffi ($lib)"; return 1; }
      echo "$lib"
      echo "== flutter test"
      SG_FFI_HOST_LIB="$lib" flutter test --reporter expanded ${files[@]+"${files[@]}"}; local t=$?
      [ $a -eq 0 ] && [ $t -eq 0 ] ;;
    *) echo "unknown group $1 (core, desktop, mobile, flutter)"; return 2 ;;
  esac
}

# A line for each test nextest marked with one of WORDS (FLAKY|...) in LOG,
# as KIND: binary test.
named() {
  grep -E "^ *(TRY [0-9]+ )?($2) " "$3" | sed -E "s/^.*\] \([^)]*\) /    $1: /" | sort -u
}

# One line about a finished group, from its log, and its flaky and leaky
# tests by name.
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
    [ -n "$tests" ] || { grep -q '^== flutter test' "$log" && tests="did not finish" || tests="not run, guild-ffi for the host didn't build"; }
    grep -q '^(in part 1)$' "$log" && analyze="in part 1"
    line="analyze: ${analyze:-did not finish}; test: $tests"
  elif [ "$runner" = nextest ]; then
    [ "$(filter_of "$g")" != "none()" ] || { echo "the scripts' own tests only"; return; }
    if [ -n "${SG_TEST_ARCHIVE:-}" ] && [ -z "${SG_TEST_PART:-}" ] && [ -f "$SG_TEST_ARCHIVE" ]; then
      echo "built, not run"; return
    fi
    line="$(grep -E '^ +Summary \[' "$log" | tail -1 | sed -E 's/^ +Summary \[ *([0-9.]+)s\] /(tests \1s) /')"
    [ -n "$line" ] || line="did not run: $(grep -E -m1 '^error' "$log" || echo 'see the log')"
    line+="$(sed -nE 's/^== (scripts\/.*) failed$/; \1 failed/p' "$log" | tr -d '\n')"
    # nextest's FLAKY lines come after its summary, LEAK lines as they
    # happen (.config/nextest.toml's status levels).
    local names
    names="$(named flaky 'FLAKY|FLKY-FL' "$log"; named leaky 'LEAK|LKFAIL' "$log")"
    [ -z "$names" ] || line+=$'\n'"$names"
  else
    line="$(awk '/^test result:/ { p += $4; f += $6 } END { printf "%d passed, %d failed", p, f }' "$log")"
    grep -q '^error' "$log" && line="$line; $(grep -E -m1 '^error' "$log")"
  fi
  echo "$line"
}

# The failed tries of LOG's flaky tests, with their output, as nextest
# printed them while running (its summary has only their names).
flaky_tries() {
  awk '
    NR == FNR { if (/^ *(FLAKY|FLKY-FL) /) { sub(/^.*\] \([^)]*\) /, ""); want[$0] = 1 } next }
    /^ *[A-Z][A-Z0-9 -]* \[[ >0-9.]+s\]/ { name = $0; sub(/^.*\] \([^)]*\) /, "", name); p = /^ *TRY [0-9]+ / && !/ PASS \[/ && (name in want) }
    p' "$1" "$1"
}

# What a failed group printed about its failures.
failures() {
  local g="$1" log="$logs/test-$1.log"
  echo
  echo "━━━ $g: failures (full log: $log)"
  if [ "$g" = flutter ]; then
    # analyze's issues, then what each failed test threw, less the stack,
    # and its error (expanded reporter marks them [E]) up to the next test
    # line.
    sed -n '/^== flutter analyze/,/^== flutter test/p' "$log" | grep -E '^ *(error|warning|info) •' | head -40
    awk '
      /╡ EXCEPTION CAUGHT/ { e = 1; print; next }
      e { if (/^═/) e = 0; if (!/^(#[0-9]|<asynchronous)/) print; next }
      /^[0-9]+:[0-9]+ \+[0-9]+.* \[E\]$/ { p = 1 }
      p && /^[0-9]+:[0-9]+ \+[0-9]+/ && !/\[E\]$/ { p = 0 }
      p' "$log" | head -300
    # guild-ffi didn't build, or the tests never got to a result.
    if ! grep -q '^== flutter test' "$log"; then
      sed -n '/^== guild-ffi for the host/,$p' "$log" | grep -E -A12 '^error' | head -120
    elif ! grep -qE '^[0-9]+:[0-9]+ \+[0-9]+' "$log"; then
      tail -60 "$log"
    fi
  elif grep -qE '^ +Summary \[' "$log"; then
    sed -n '/^ \{1,\}Summary \[/,/^== scripts\//p' "$log" | sed '1d; /^== scripts\//d' | grep -v '^error: test run failed' | head -300
    flaky_tries "$log" | head -200
  else
    # Didn't compile, or cargo test failed: the errors, else the tail.
    if grep -qE '^error' "$log"; then grep -E -A12 '^error' "$log" | head -120; else tail -60 "$log"; fi
  fi
  # Of the scripts' own tests (the core group's) those that failed: why,
  # which unittest says after the names of all that ran.
  awk '
    function show() { for (i = from ? from : 1; i <= n && i < (from ? from : 1) + 200; i++) print l[i] }
    /^== scripts\// { show(); n = from = 0; p = / failed$/; if (p) print; next }
    p { l[++n] = $0; if (!from && /^=====/) from = n }
    END { show() }' "$log"
}

t0=$SECONDS
if [ ${#no_run[@]} -gt 0 ]; then
  bad=0
  for g in "${groups[@]}"; do
    s=$SECONDS log="$logs/warm-$g.log"
    case "$g" in
      core)    rust core . "${core_args[@]}" ;;
      desktop) rust desktop apps/desktop "${desktop_args[@]}" ;;
      app)     nice -n 10 "$root/apps/desktop/build.sh" build --features screenshot ;;
      mobile)  rust mobile mobile/rust "${mobile_args[@]}" ;;
    esac > "$log" 2>&1 && mark="✓" || { mark="✗"; bad=1; }
    printf '%s %-8s %4ss  %s\n' "$mark" "$g" $((SECONDS - s)) "$(grep -cE '^ +Compiling ' "$log") crates compiled$(grep -m1 '^error' "$log" | sed 's/^/; /')"
  done
  exit $bad
fi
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
if [ "${1:-}" = --mac ]; then echo "Only what GitHub's Linux can't test: the rest is ./dev ci push --all's."
elif [ ${#filters[@]} -gt 0 ]; then echo "Only what the change can reach: ./dev test-all runs the rest, before a merge."; fi
[ ${#failed[@]} -eq 0 ]
