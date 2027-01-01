#!/usr/bin/env bash
# ./dev phone [APK]: install an APK on your own phone, through an SSH tunnel
# to Termux on it, where adb talks to the phone itself (wireless debugging).
#
#   ./dev phone                      build/out/sigcord-release.apk
#   ./dev phone path/to/sigcord.apk
#
# Settings come from .dev.local (git-ignored; copy .dev.local.example):
#   SG_PHONE_PORT      local port forwarded to the phone's Termux sshd
#   SG_PHONE_ALIAS     its host key alias in ~/.ssh/known_hosts
#   SG_PHONE_PACKAGE   only this app id (default: either of sigcord's, com.noblejury.sigcord
#                      or the old org.signalguilds.signal_guilds of the bridge build)
#   SG_PHONE_TIMEOUT   seconds before giving up on a stuck install (default 900)
#
# Steps: check the tunnel is up, copy the APK over, start
# `adb install --user 0 -r` there under nohup (so a dropped SSH session
# can't kill it), check every 10 s until it has finished, print its log and
# the app's lastUpdateTime, then put the APK in the phone's Download folder.
# Safe to run in the background: no prompts, a line per check.
#
# What it never does (the phone holds a real Signal account): uninstall,
# clear data or downgrade (only `install -r`, no -d); touch any other app or
# process. The one exception: after the timeout it kills the install it
# started itself, by PID. It won't start while another `adb install` is
# running there.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"

conf="$root/.dev.local"
[ -f "$conf" ] || { echo "no $conf: copy .dev.local.example to it and fill it in" >&2; exit 1; }
# shellcheck source=/dev/null
source "$conf"
port="${SG_PHONE_PORT:?set SG_PHONE_PORT in .dev.local}"
alias_="${SG_PHONE_ALIAS:?set SG_PHONE_ALIAS in .dev.local}"
pkg="${SG_PHONE_PACKAGE:-}"
timeout="${SG_PHONE_TIMEOUT:-900}"
apk="${1:-$root/build/out/sigcord-release.apk}"
[ -f "$apk" ] || { echo "no APK at $apk (./dev apk release)" >&2; exit 1; }

# Only our own app: check the APK's id before it goes anywhere. sigcord is
# com.noblejury.sigcord; the old package is the bridge's, which moves an old install
# there (docs/release/google-play.md, "Moving testers"). The two install
# beside each other. Never uninstall the old one from here (it holds the
# link): once moved, it tells the person to.
aapt="$(ls -d "$ANDROID_HOME"/build-tools/*/aapt 2>/dev/null | sort -V | tail -1 || true)"
[ -n "$aapt" ] || { echo "no aapt in the Android SDK's build-tools: can't check the APK's id" >&2; exit 1; }
got="$("$aapt" dump badging "$apk" 2>/dev/null | sed -n "s/^package: name='\([^']*\)'.*/\1/p" || true)"
case "$got" in com.noblejury.sigcord|org.signalguilds.signal_guilds) ;; *) echo "$apk is '$got', not sigcord: not sending it" >&2; exit 1 ;; esac
[ -z "$pkg" ] || [ "$got" = "$pkg" ] || { echo "$apk is '$got', not $pkg (SG_PHONE_PACKAGE): not sending it" >&2; exit 1; }
pkg="$got"

# Everything on the phone side goes through here. adb on the phone talks to
# the phone itself over wireless debugging.
ph() { ssh -o HostKeyAlias="$alias_" -o ConnectTimeout=20 -o BatchMode=yes -p "$port" 127.0.0.1 "$@"; }
# The same, a few times over, for commands that are safe to repeat: the
# phone's link can drop for a moment (its tunnel reconnecting, mobile data),
# and one drop shouldn't fail the whole install.
ph_retry() { local i; for i in 1 2 3 4 5; do ph "$@" && return 0; sleep 3; done; return 1; }
ADB='adb -s 127.0.0.1:5555'
REMOTE_APK=signal-guilds.apk
INSTALL="$ADB install --user 0 -r $REMOTE_APK"
# Our command line, anchored at the start: the shell that runs pgrep has the
# pattern in its own arguments, but not at their start.
MINE="^$INSTALL"

# 1. The tunnel: ssh listening on the forwarded port.
if ! lsof -nP -iTCP:"$port" -sTCP:LISTEN 2>/dev/null | awk 'NR > 1 { print $1 }' | grep -q '^ssh$'; then
  echo "✗ nothing is forwarding port $port: start the SSH tunnel to the phone first" >&2
  exit 1
fi
echo "✓ tunnel on port $port"

# 2. Another install already running there (ours from an earlier run, or
# anyone's): don't overwrite its APK or race it.
# ([a]db: so the remote shell, whose arguments hold this pattern, can't match.)
others="$(ph_retry "pgrep -fl '[a]db .*install' || true")" || { echo "✗ no answer from the phone over ssh (port $port)" >&2; exit 1; }
if [ -n "$others" ]; then
  echo "✗ an adb install is already running on the phone:" >&2
  echo "$others" | sed 's/^/    /' >&2
  echo "  If it waits for a confirmation, check the phone's screen. Otherwise wait for it to" >&2
  echo "  finish (or stop it yourself), then run ./dev phone again." >&2
  exit 1
fi

# Only over the app that's there. Once the account has moved to
# com.noblejury.sigcord the old package is gone, and installing it again would
# put an empty sigcord beside the real one (2026-12-31).
have="$(ph_retry "$ADB shell pm list packages --user 0" | tr -d '\r' | sed -n 's/^package://p' | grep -xE 'com\.noblejury\.sigcord|org\.signalguilds\.signal_guilds' || true)"
if [ -n "$have" ] && ! grep -qxF "$pkg" <<<"$have"; then
  echo "✗ $pkg isn't on the phone, but $have is: not installing an empty one beside it" >&2
  [ "$have" != com.noblejury.sigcord ] || echo "  That one comes from Google Play: ./dev play upload, then Update there." >&2
  exit 1
fi

# 3. Copy, then install in the background on the phone.
echo "… copying $(basename "$apk") ($(( $(wc -c < "$apk") / 1024 / 1024 )) MB)"
# In one go if the link holds. If it breaks off, in 4 MB pieces, each sent
# again until it arrives whole, then joined there and checked against our
# SHA-256, so a flaky link costs time, never a broken APK.
copy_apk() {
  scp -q -o HostKeyAlias="$alias_" -o ConnectTimeout=20 -o BatchMode=yes -P "$port" "$apk" "127.0.0.1:$REMOTE_APK" 2>/dev/null && return 0
  echo "  the copy broke off; sending it in pieces"
  local dir f n=0 total size i sent want got
  dir="$(mktemp -d)"
  split -b 4m -a 3 "$apk" "$dir/p."
  total=$(ls "$dir" | wc -l | tr -d ' ')
  ph_retry "rm -rf .sg-pieces && mkdir .sg-pieces" || { rm -rf "$dir"; return 1; }
  for f in "$dir"/p.*; do
    n=$((n + 1)); size=$(wc -c < "$f" | tr -d ' '); sent=0
    for i in 1 2 3 4 5 6 7 8; do
      if ph "cat > .sg-pieces/${f##*/} && [ \$(wc -c < .sg-pieces/${f##*/}) = $size ]" < "$f" 2>/dev/null; then sent=1; break; fi
      sleep 3
    done
    [ $sent = 1 ] || { echo "✗ piece $n of $total wouldn't go across" >&2; rm -rf "$dir"; return 1; }
    echo "  piece $n/$total"
  done
  rm -rf "$dir"
  want=$(shasum -a 256 "$apk" | awk '{print $1}')
  got=$(ph_retry "cat .sg-pieces/p.* > $REMOTE_APK && rm -rf .sg-pieces && sha256sum $REMOTE_APK" | awk '{print $1}')
  [ "$got" = "$want" ] || { echo "✗ the APK on the phone doesn't match ours (sha256 $got, not $want)" >&2; return 1; }
}
copy_apk || exit 1
start() { ph "nohup $INSTALL > sg-install.log 2>&1 < /dev/null & echo \$!" 2>/dev/null || true; }
pid="$(start)"
if ! [[ "$pid" =~ ^[0-9]+$ ]]; then
  # The link may have dropped after the install began: look before starting
  # it again (a second `install -r` of the same APK would be harmless anyway).
  sleep 3
  pid="$(ph_retry "pgrep -f '$MINE' | head -1" || true)"
  [[ "$pid" =~ ^[0-9]+$ ]] || pid="$(start)"
fi
[[ "$pid" =~ ^[0-9]+$ ]] || { echo "✗ couldn't start the install (got: $pid)" >&2; exit 1; }
echo "… installing (pid $pid on the phone); checking every 10 s, giving up after ${timeout}s"

# 4. Wait for it to finish.
t0=$SECONDS
while :; do
  # pgrep: 0 still running, 1 finished; anything else is ssh failing.
  rc=0
  ph "pgrep -f '$MINE' >/dev/null" || rc=$?
  [ $rc -eq 1 ] && break
  [ $rc -eq 0 ] || echo "  no answer from the phone (ssh exit $rc); trying again"
  if (( SECONDS - t0 >= timeout )); then
    echo "✗ still installing after ${timeout}s. Install sessions on the phone:" >&2
    ph "$ADB shell dumpsys package | grep -A12 'Active install sessions'" >&2 || true
    # Only our own process: that PID, and only while it is still our command.
    if ph "[ \"\$(tr '\\0' ' ' < /proc/$pid/cmdline 2>/dev/null)\" = '$INSTALL ' ] && kill $pid"; then
      echo "  stopped our install (pid $pid). If the phone showed a prompt, answer it and run ./dev phone again." >&2
    fi
    exit 1
  fi
  echo "  installing… $((SECONDS - t0))s"
  sleep 10
done

# 5. How it went.
log="$(ph_retry "cat sg-install.log" || true)"
echo "$log" | sed 's/^/  /'
ph_retry "$ADB shell dumpsys package $pkg | grep lastUpdateTime" | sed 's/^ */  /' || true
grep -q '^Success' <<<"$log" || { echo "✗ the install didn't succeed" >&2; exit 1; }
echo "✓ installed $pkg ($((SECONDS - t0))s)"

# 6. A copy in Download, to pass on from the phone.
ph_retry "$ADB push $REMOTE_APK /sdcard/Download/sigcord.apk" | tail -1
echo "✓ /sdcard/Download/sigcord.apk"
