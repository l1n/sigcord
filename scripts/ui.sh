#!/usr/bin/env bash
# Read and drive an Android screen through uiautomator (emulators only).
#
#   scripts/ui.sh SERIAL dump               labels on screen, with their centres
#   scripts/ui.sh SERIAL tap REGEX          tap the first label matching REGEX
#   scripts/ui.sh SERIAL wait REGEX [SECS]  wait (default 60 s) until a label matches
#   scripts/ui.sh SERIAL start ARGS...      am start -W ARGS, or what's in front after 90 s:
#                                           an activity that something came over as it started is
#                                           never drawn, and am waits for that for good
#
# A label is a node's content-desc, else its text (Flutter puts its
# semantics labels in content-desc). An empty text field is "(text field)":
# what it says while it's empty isn't in what uiautomator gives. SERIAL is
# adb's, e.g. emulator-5554.
set -euo pipefail
serial="${1:?usage: scripts/ui.sh SERIAL dump|tap REGEX|wait REGEX [SECS]|start ARGS...}"
cmd="${2:-dump}"
adb="${SG_ADB:-${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb}"
[[ "$serial" == emulator-* ]] || { echo "ui.sh drives emulators only, not $serial" >&2; exit 2; }
xml="$(mktemp "${TMPDIR:-/tmp}/sg-ui.XXXXXX")"
trap 'rm -f "$xml"' EXIT

# Prints "x,y<TAB>label" per labelled node, then taps or matches as asked.
labels() {
  "$adb" -s "$serial" shell uiautomator dump /data/local/tmp/sg-ui.xml >/dev/null 2>&1 || return 1
  "$adb" -s "$serial" exec-out cat /data/local/tmp/sg-ui.xml > "$xml" 2>/dev/null || return 1
  python3 -I - "$xml" <<'PY'
import re, sys, xml.etree.ElementTree as ET
try:
    root = ET.parse(sys.argv[1]).getroot()
except ET.ParseError:
    sys.exit(1)
for n in root.iter('node'):
    lab = (n.get('content-desc') or n.get('text') or '').replace('\n', ' ').strip()
    if not lab and n.get('class', '').endswith('EditText'):
        lab = '(text field)'
    b = [int(v) for v in re.findall(r'\d+', n.get('bounds', ''))]
    if lab and len(b) == 4:
        print(f'{(b[0] + b[2]) // 2},{(b[1] + b[3]) // 2}\t{lab}')
PY
}

case "$cmd" in
  dump) labels | cut -c1-100 ;;
  tap)
    re="${3:?tap needs a REGEX}"
    hit="$(labels | grep -E -m1 $'\t'".*($re)" || true)"
    [ -n "$hit" ] || { echo "NOT FOUND: $re" >&2; exit 1; }
    xy="${hit%%$'\t'*}"
    "$adb" -s "$serial" shell input tap "${xy%,*}" "${xy#*,}"
    echo "tapped ${hit#*$'\t'} at $xy" | cut -c1-100 ;;
  wait)
    re="${3:?wait needs a REGEX}"; secs="${4:-60}"; t0=$SECONDS
    until labels 2>/dev/null | grep -E -q $'\t'".*($re)"; do
      (( SECONDS - t0 < secs )) || { echo "timed out after ${secs}s waiting for: $re" >&2; exit 1; }
      sleep 2
    done
    echo "found $re after $((SECONDS - t0))s" ;;
  start)
    shift 2; rc=0
    said="$("$adb" -s "$serial" shell timeout 90 am start -W "$@" 2>&1)" || rc=$?
    [ "$rc" != 0 ] || exit 0
    front="$("$adb" -s "$serial" shell dumpsys window | tr -d '\r' | sed -n 's/.*mCurrentFocus=Window{[^ ]* [^ ]* \([^ }]*\)}.*/\1/p')"
    [ "$rc" != 124 ] || said="not up after 90 s. $said"
    echo "am start $*: $said ${front%%$'\n'*} is in front" >&2
    exit 1 ;;
  *) sed -n '2,14p' "$0"; exit 2 ;;
esac
