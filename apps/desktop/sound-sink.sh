#!/usr/bin/env bash
# sound-sink.sh OUT CMD...: CMD with a sound server of its own, a private
# PulseAudio whose only output is a null sink, recording what reaches that
# sink to OUT.wav, and saying in OUT.txt when it wasn't silence and how
# loud. So the Linux and Windows (Wine's winepulse) shots can tell sound
# really came out, on a server with no sound card (shots 94 and 96; run by
# scripts/desktop-port.sh and ci_shots.py inside a private HOME and
# XDG_RUNTIME_DIR).
# Without pulseaudio, parec and python3, CMD just runs.
set -u
out="$1"; shift
# Never the last run's recording.
rm -f "$out.wav" "$out.txt" "$out.pa.log"
for tool in pulseaudio parec pactl python3; do
  command -v "$tool" >/dev/null || { echo "sound-sink: no $tool, so no recording" >&2; exec "$@"; }
done
: "${XDG_RUNTIME_DIR:?sound-sink needs a private XDG_RUNTIME_DIR}"

pulseaudio -n --daemonize=no --exit-idle-time=-1 --use-pid-file=no --log-target=stderr \
  -L module-native-protocol-unix -L "module-null-sink sink_name=sink rate=48000 channels=2" \
  2> "$out.pa.log" &
pa=$!
for _ in $(seq 50); do pactl info >/dev/null 2>&1 && break; sleep 0.1; done
pactl set-default-sink sink >/dev/null 2>&1 || { echo "sound-sink: the sound server didn't start ($out.pa.log)" >&2; kill $pa 2>/dev/null; exec "$@"; }
# A video's sound goes to ALSA's default device (sound/stream.rs), which a
# desktop's sound server serves through ALSA's plugin; so does this one
# (the server's alsa-plugins package). HOME is the run's own.
if ls /usr/lib/{,*-linux-gnu/}alsa-lib/libasound_module_pcm_pulse.so 2>/dev/null | grep -q . && [ ! -e "$HOME/.asoundrc" ]; then
  echo 'pcm.!default { type pulse }' > "$HOME/.asoundrc"
fi
# A short latency: by default the server hands parec seconds at a time, and
# what it holds when stopped is lost, which skews the times below.
parec -d sink.monitor --latency-msec=50 --file-format=wav --rate=16000 --channels=1 --format=s16le "$out.wav" &
rec=$!

"$@"; rc=$?

sleep 0.5
# When it stopped, in the app's clock: the recording's start is that less
# its length (parec connects a moment after it starts).
ended=$(date +%s%3N)
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
kill $pa 2>/dev/null; wait $pa 2>/dev/null

# The loud stretches, by 50 ms, as times since the recording started and
# as wall-clock milliseconds (the app logs its SGSOUND lines in those).
python3 -I - "$out.wav" "$ended" > "$out.txt" <<'PY'
import array, math, sys, wave
path, ended = sys.argv[1], int(sys.argv[2])
try:
    w = wave.open(path, "rb")
except Exception as e:
    print(f"no recording: {e}")
    sys.exit()
rate, ch = w.getframerate(), w.getnchannels()
pcm = array.array("h", w.readframes(w.getnframes()))
step = rate // 20 * ch
def db(x):
    return 20 * math.log10(x / 32768) if x > 0 else float("-inf")
windows = []
for i in range(0, len(pcm), step):
    chunk = pcm[i:i + step]
    rms = math.sqrt(sum(s * s for s in chunk) / max(len(chunk), 1))
    windows.append((i // ch / rate, rms, max((abs(s) for s in chunk), default=0)))
secs = len(pcm) / ch / rate
started = ended - int(secs * 1000)
print(f"recorded {secs:.1f} s at {rate} Hz from the null sink, from {started} to {ended} ms")
loud, spans = 32768 * 10 ** (-60 / 20), []
for t, rms, peak in windows:
    if rms >= loud:
        if spans and t - spans[-1][1] <= 0.25:
            s = spans[-1]
            spans[-1] = (s[0], t + 0.05, s[2] + [rms], max(s[3], peak))
        else:
            spans.append((t, t + 0.05, [rms], peak))
for a, b, rmses, peak in spans:
    rms = math.sqrt(sum(r * r for r in rmses) / len(rmses))
    print(f"sound {a:6.2f}-{b:6.2f} s ({b - a:.2f} s; {started + int(a * 1000)}-{started + int(b * 1000)} ms): RMS {db(rms):.1f} dBFS, peak {db(peak):.1f} dBFS")
print("silent throughout" if not spans else f"{len(spans)} stretch(es) of sound, silent between")
PY
exit $rc
