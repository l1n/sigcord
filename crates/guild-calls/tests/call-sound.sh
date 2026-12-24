#!/usr/bin/env bash
# call-sound.sh OUT CMD...: a call's sound, heard. CMD (guild-calls' test
# `a_call_carries_sound`) runs on a private sound server
# (apps/desktop/sound-sink.sh) whose microphone gives beeps, half a second
# in each second; then what its speaker played must have some of them, one
# by one, and only while the call is up. Needs a private HOME and XDG_RUNTIME_DIR, as sound-sink.sh does.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ "$1" = --inside ]; then
  shift
  pactl load-module module-null-sink sink_name=mic rate=48000 channels=1 >/dev/null
  # For CMD alone, not the server's default: that would move sound-sink.sh's
  # recorder to the microphone too, and it would hear beeps with no call.
  export PULSE_SOURCE=mic.monitor
  # Rising from 400 to 900 Hz in each beep: WebRTC takes a steady tone for
  # noise and quietens it.
  python3 -I -c '
import array, math, sys
rate, phase = 48000, 0.0
second = array.array("h")
for i in range(rate):
    on = i < rate // 2
    phase += 2 * math.pi * (400 + 1000 * i / rate) / rate
    second.append(int(12000 * math.sin(phase)) if on else 0)
try:
    while True:
        sys.stdout.buffer.write(second.tobytes())
except BrokenPipeError:
    pass' 2>/dev/null | pacat --device=mic --rate=48000 --channels=1 --format=s16le --latency-msec=100 &
  trap 'kill %1 2>/dev/null || true' EXIT
  sleep 0.5
  "$@"
  exit
fi
out="$1"; shift
command -v pulseaudio >/dev/null || { echo "✗ no pulseaudio to hear the call with"; exit 1; }
"$here/../../../apps/desktop/sound-sink.sh" "$out" "$0" --inside "$@"
sed 's/^/  heard: /' "$out.txt"
# Quiet in the two seconds CMD waits before calling and after hanging up.
awk '
  /^recorded / { secs = $2 }
  /^sound / { sub(/^sound +/, ""); split($0, t, /[- s]+/); if (!n++) first = t[1]; last = t[2] }
  END {
    printf "  %d beep(s), from %.2f to %.2f s of %.1f\n", n, first, last, secs
    exit !(n >= 3 && first > 1.5 && last < secs - 1)
  }' "$out.txt" || { echo "✗ the call's speaker didn't play its microphone's beeps while the call was up"; exit 1; }
echo "✓ the call's speaker played its microphone's beeps, and only while the call was up"
