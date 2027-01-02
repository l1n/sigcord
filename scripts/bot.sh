#!/usr/bin/env bash
# ./dev bot <command>: the developer bot, from this Mac.
#
# The bot is a Signal account of its own (the bridge bot's number), not any
# person's. Its phone is the primary device, and one linked device (signal-
# cli) does the rest: the Discord bridge, and from here, posting builds to
# the update group that testers' apps watch, taking in the debug logs
# testers choose to send it, and posting announcements.
#
# That device lives on the server, with the bridge: set SG_BOT_REMOTE (and
# SG_BOT_REMOTE_DIR) in .dev.local, and every command below reaches it over
# ssh, through guild-admind when it holds the account (scripts/bot-remote.sh
# says how). Never copy its data: one device's keys in two places fork it.
# Without SG_BOT_REMOTE, it's signal-cli here, as before.
#
#   pair [--name NAME]     link this Mac to the bot's account. Run it yourself:
#                          it shows a QR code to scan with the bot's phone
#   status                 the linked account (masked), the update group, what
#                          was last published, and the account's devices
#                          (listDevices, which asks Signal's server)
#   receive [--timeout S | --follow] [--dry-run]
#                          fetch what's waiting, until S seconds (default 10)
#                          pass with nothing new; --follow keeps going. Keeps
#                          the debug logs testers send; a line per message
#   create-group [--write] the "sigcord updates" group: its link on, with admin
#                          approval; only admins post or edit; disappearing
#                          messages off. --write puts its link and the bot's
#                          ACI in mobile/app/assets/update.json (rerun it any
#                          time: it uses the saved group)
#   approve [N... | all] [--refuse]
#                          list who asked to join the update group; approve
#                          (or refuse) the numbered ones
#   publish [APK] [--mac [APP | ZIP]]   (also ./dev publish)
#                          post builds to the update group: the APK (default
#                          build/out/sigcord-release.apk) and with --mac the
#                          Mac app, zipped and signed by
#                          apps/desktop/publish-update.sh (it builds one when
#                          given no APP)
#   announce TEXT          post TEXT to the update group
#   test                   scripts/bot-test.sh: all of this, offline, against a
#                          stand-in signal-cli
#
# Nothing is sent to Signal without --yes. Without it, or with --dry-run,
# create-group, approve, publish and announce print the signal-cli command
# lines they would run (number and ids masked) and stop. receive and status
# need no --yes; receive --dry-run prints its command line too.
#
# publish refuses an APK whose versionCode isn't above the last one
# published from here, or that is signed with another certificate (phones
# refuse those; the one change allowed is the move from the old package to
# com.noblejury.sigcord, signed with the key in app-signing-cert.sha256, and never
# back), or whose update config doesn't name the bot as a publisher
# (whoever installs it would ignore the bot's next post); a Mac build
# likewise needs a higher build and the same update key. What was published
# is kept in build/published.json.
#
# Where things live, all private (mode 700 folders, 600 files), outside the
# repo: ~/.config/sigcord/devbot/ (SG_BOT_HOME)
#   signal-cli/          signal-cli's data: the bot's keys for this device
#                        (only without SG_BOT_REMOTE; with it, on the server)
#   ssh/                 the ssh master's socket, with SG_BOT_REMOTE
#   update-group.json    the group create-group made: id and invite link
#   logs/                the debug logs testers sent
#   signal-cli.log       signal-cli's own messages (--scrub-log: no numbers)
# Only one signal-cli can use that data at a time: while `receive --follow`
# runs, other commands wait for it.
#
# signal-cli, qrencode and jq come from the flake (.#bot-tools). For the
# tests: SG_BOT_SIGNAL_CLI (a stand-in signal-cli), SG_BOT_UPDATE_JSON,
# SG_BOT_PUBLISHED, SG_BOT_MAC_PUBLISH, SG_BOT_NO_OPEN, SG_BOT_CONF (in
# place of .dev.local), SG_BOT_SSH and SG_BOT_SCP.
set -euo pipefail
umask 077
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"

die() { echo "$*" >&2; exit 1; }

tools="$(sg_nix_out bot-tools)" || die "no signal-cli: nix build .#bot-tools failed (above)"
PATH="$tools/bin:$PATH"
SC="${SG_BOT_SIGNAL_CLI:-$tools/bin/signal-cli}"

home="${SG_BOT_HOME:-$HOME/.config/sigcord/devbot}"
cfg="$home/signal-cli"
logs="$home/logs"
state="$home/update-group.json"
sclog="$home/signal-cli.log"
update_json="${SG_BOT_UPDATE_JSON:-$root/mobile/app/assets/update.json}"
published="${SG_BOT_PUBLISHED:-$root/build/published.json}"
android_publish="$root/mobile/publish-update.sh"
mac_publish="${SG_BOT_MAC_PUBLISH:-$root/apps/desktop/publish-update.sh}"
mac_signer="$root/apps/desktop/target-signal/debug/sigcord-update-sign"
GROUP_NAME="sigcord updates"
# Where the account lives: here, or on the server (bot-remote.sh).
conf="${SG_BOT_CONF:-$root/.dev.local}"
# shellcheck source=/dev/null
[ ! -f "$conf" ] || source "$conf"
remote="${SG_BOT_REMOTE:-}"
GROUP_ABOUT="Test builds of sigcord. The app reads this group to offer updates; you can mute it."
MAC_ID=org.signalguilds.desktop

private_home() {
  if [ -n "$remote" ]; then
    mkdir -p "$home" "$logs"
    chmod 700 "$home" "$logs"
  else
    mkdir -p "$home" "$cfg" "$logs"
    chmod 700 "$home" "$cfg" "$logs"
  fi
}

# --- showing things -----------------------------------------------------------
# What may be shown of an account: a number's last 2 digits, an id's first 8
# characters. Run with `!`, everything printed lands in a transcript.
mask_num() {
  local n="$1"
  [ ${#n} -gt 2 ] || { echo "$n"; return 0; }
  local body="${n:0:${#n}-2}"
  printf '%s%s\n' "${body//[0-9]/*}" "${n: -2}"
}
mask_id() { if [ -n "$1" ]; then printf '%s…\n' "${1:0:8}"; else echo "?"; fi; }
tilde() { case "$1" in "$HOME"/*) echo "~${1#"$HOME"}" ;; *) echo "$1" ;; esac; }
# signal-cli's own messages, with numbers and ids cut down.
scrub() {
  sed -E 's/\+[0-9]{5,}/+…/g; s/([0-9a-fA-F]{8})-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/\1…/g'
}

# --- the account and the group ----------------------------------------------------
number="" aci="" group_id="" invite_link=""
# shellcheck source=bot-remote.sh
source "$root/scripts/bot-remote.sh"

# The linked account, from signal-cli's accounts.json (a read, here or on
# the server). False when nothing is linked.
load_account() {
  local f="$cfg/data/accounts.json" n json
  if [ -n "$remote" ]; then
    remote_connect
    json="$raccounts"
    f="$rcfg/data/accounts.json on the server"
  else
    [ -f "$f" ] || return 1
    json="$(cat "$f")"
    f="$(tilde "$f")"
  fi
  [ -n "$json" ] || return 1
  n="$(jq '[.accounts[]? | select(.number)] | length' <<<"$json")"
  [ "$n" -gt 0 ] || return 1
  [ "$n" -eq 1 ] || die "$f lists $n accounts; this expects only the bot's."
  number="$(jq -r '[.accounts[] | select(.number)][0].number' <<<"$json")"
  aci="$(jq -r '[.accounts[] | select(.number)][0].uuid // empty' <<<"$json")"
}
# The account, or for a dry run, stand-ins.
need_account() {
  load_account && return 0
  [ "$send" = 1 ] && [ -n "$remote" ] && die "No bot account in $rcfg on the server: pair it there."
  [ "$send" = 1 ] && die "No bot account is linked here yet: run ./dev bot pair yourself first."
  number="<bot-number>"
  echo "(not linked yet: <bot-number> stands in for the bot's number)"
}
load_group() {
  [ -f "$state" ] || return 1
  group_id="$(jq -r '.group_id // empty' "$state")"
  invite_link="$(jq -r '.invite_link // empty' "$state")"
  [ -n "$group_id" ]
}
need_group() {
  load_group && return 0
  [ "$send" = 1 ] && die "No update group yet: ./dev bot create-group."
  group_id="<update-group-id>"
  echo "(no update group yet: <update-group-id> stands in for it)"
}

# --- running signal-cli --------------------------------------------------------------
# sc ARGS...: signal-cli on the bot's account, JSON out: here, on the
# server, or through guild-admind there (bot-remote.sh). Its own messages
# go to signal-cli.log (--scrub-log keeps numbers out of them); a failure
# shows the last few here.
sc() {
  local rc=0 by=signal-cli
  [ -z "$remote" ] || remote_connect
  case "$place" in
    local) "$SC" --config "$cfg" --scrub-log -a "$number" -o json "$@" 2>>"$sclog" || rc=$? ;;
    direct) rsc "$@" 2>>"$sclog" || rc=$? ;;
    admind) by=guild-admind; actl "$@" 2>>"$sclog" || rc=$? ;;
    *) busy_die ;;
  esac
  [ $rc -ne 0 ] || return 0
  echo "✗ $by $1 failed (exit $rc). The end of $(tilde "$sclog"):" >&2
  tail -5 "$sclog" 2>/dev/null | scrub | sed 's/^/    /' >&2
  return $rc
}
# sq TEXT: TEXT in single quotes, for a shell.
sq() { local q="'"; printf "'%s'" "${1//$q/$q\\$q$q}"; }
# show ARGS...: the command line sc would run, number and ids masked.
show() {
  local line a safe='^[A-Za-z0-9_./~:=+@<>-]+$'
  case "$place" in
    direct | busy) line="(on the server) signal-cli --config $rcfg --scrub-log -a $(mask_num "$number") -o json" ;;
    admind) line="(through guild-admind on the server) signal-cli -a $(mask_num "$number")" ;;
    *) line="signal-cli --config $(tilde "$cfg") --scrub-log -a $(mask_num "$number") -o json" ;;
  esac
  for a in "$@"; do
    [ -e "$a" ] && a="$(tilde "$a")"
    if [ "$a" = "$group_id" ] && [ "${a:0:1}" != "<" ]; then
      line+=" $(mask_id "$a")"
    elif [[ "$a" =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}- ]]; then
      line+=" $(mask_id "$a")"
    elif [[ "$a" =~ $safe ]]; then
      line+=" $a"
    else
      line+=" $(sq "$a")"
    fi
  done
  echo "  \$ $line"
}

# --- flags ---------------------------------------------------------------------------
dry=0 yes=0 send=0
flag() { case "$1" in --dry-run) dry=1 ;; --yes) yes=1 ;; *) return 1 ;; esac; }
decide() { if [ "$yes" = 1 ] && [ "$dry" = 0 ]; then send=1; else send=0; fi; }
dry_note() {
  [ "$send" = 1 ] && return 0
  if [ "$dry" = 1 ]; then echo "Dry run: nothing was sent."; else echo "Nothing was sent: add --yes to send it."; fi
}

# post TEXT [FILE]: TEXT, with FILE attached, to the update group. The
# text goes in on stdin, so nothing in it can pass for an option.
post() {
  local text="$1" file="${2:-}" out args rc=0
  args=(send -g "$group_id" --message-from-stdin)
  # On the server, the file goes up first.
  if [ -n "$file" ] && [ -n "$remote" ]; then
    if [ "$send" = 1 ]; then
      up "$file"
      file="$up_path"
    else
      echo "  copied to the server first, its SHA-256 checked there:"
      file="<server-tmp>/$(basename "$file")"
    fi
  fi
  [ -z "$file" ] || args+=(--attachment "$file")
  if [ "$send" != 1 ]; then
    show "${args[@]}"
    local l
    while IFS= read -r l; do echo "      | $l"; done <<<"$text"
    return 0
  fi
  out="$(printf '%s' "$text" | sc "${args[@]}")" || rc=$?
  [ -z "$remote" ] || up_clean
  [ $rc = 0 ] || return 1
  jq -r '"✓ sent (timestamp \(.timestamp)): \([.results[]? | select(.type == "SUCCESS")] | length) of \(.results // [] | length) recipients took it" +
         (if any(.results[]?; .type != "SUCCESS") then "; failures: " + ([.results[] | select(.type != "SUCCESS") | .type] | group_by(.) | map("\(length) \(.[0])") | join(", ")) else "" end)' <<<"$out"
}

# --- pair ------------------------------------------------------------------------------
pair() {
  local name="sigcord dev (Mac)"
  while [ $# -gt 0 ]; do
    case "$1" in
      --name) name="${2:?--name needs a name}"; shift 2 ;;
      *) die "usage: ./dev bot pair [--name NAME]" ;;
    esac
  done
  [ -z "$remote" ] ||
    die "The bot's device lives on the server ($rcfg, SG_BOT_REMOTE in .dev.local): pair it there (its pair.sh), never here. A device's data in two places forks it."
  if load_account; then
    die "Already linked: $(mask_num "$number") (ACI $(mask_id "$aci")). To link again, remove this Mac under Linked devices on the bot's phone, then move $(tilde "$cfg") away."
  fi
  private_home
  local out="$home/link.out" png="$home/link-qr.png" pid="" uri rc=0 i try
  # The link code is good for one pairing; don't leave it lying around.
  trap 'kill "$pid" 2>/dev/null || true; rm -f "$out" "$png"' EXIT
  trap 'exit 130' INT TERM
  # Signal closes a link code's connection if no phone uses it within a
  # minute or two ("Link request error: Connection closed!"). Then show a
  # fresh code rather than fail, a few times over.
  for try in 1 2 3 4 5; do
  rc=0
  : >"$out"
  # Same steps as the server's pairing script: signal-cli waits for the
  # phone in the background while we draw its link code.
  "$SC" --config "$cfg" link -n "$name" >"$out" 2>&1 &
  pid=$!
  for i in $(seq 120); do
    grep -q '^sgnl://' "$out" && break
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.5
  done
  uri="$(grep -m1 '^sgnl://' "$out" || true)"
  if [ -z "$uri" ]; then
    echo "✗ signal-cli gave no link code. What it said (numbers masked):" >&2
    scrub <"$out" | grep -v '^sgnl://' | tail -5 | sed 's/^/    /' >&2
    exit 1
  fi
  if [ -t 1 ]; then
    printf '%s' "$uri" | qrencode -t ansiutf8
  else
    # Not a terminal (as under `! ./dev bot pair`, whose output may only
    # show once it's over): show the code in a window instead.
    printf '%s' "$uri" | qrencode -t PNG -s 10 -o "$png"
    echo "The link code is in a window ($(tilde "$png"))."
    [ "${SG_BOT_NO_OPEN:-0}" = 1 ] || open "$png"
  fi
  echo "On the bot's phone: Signal › Settings › Linked devices › Link new device,"
  echo "then scan this code. It links this Mac as \"$name\". Waiting for the phone..."
  wait "$pid" || rc=$?
  if [ $rc -ne 0 ] && [ $try -lt 5 ] && grep -q 'Connection closed' "$out" && ! load_account; then
    echo "That code expired before the phone used it. Here's a fresh one ($((try + 1)) of 5)."
    continue
  fi
  break
  done
  trap - EXIT INT TERM
  if [ $rc -ne 0 ] || ! load_account; then
    echo "✗ linking failed (exit $rc). What signal-cli said (numbers masked):" >&2
    scrub <"$out" | grep -v '^sgnl://' | tail -5 | sed 's/^/    /' >&2
    rm -f "$out" "$png"
    exit 1
  fi
  rm -f "$out" "$png"
  echo "✓ linked: $(mask_num "$number"), ACI $(mask_id "$aci"), data in $(tilde "$cfg")"
  echo "Next: ./dev bot receive (the first sync from the phone), then ./dev bot status."
}

# --- status ----------------------------------------------------------------------------
status() {
  [ $# -eq 0 ] || die "usage: ./dev bot status"
  if ! load_account; then
    if [ -n "$remote" ]; then
      echo "Not linked: no account in $rcfg on the server. Pair it there."
    else
      echo "Not linked: no account in $(tilde "$cfg"). Run ./dev bot pair yourself (or, if it lives on the server, set SG_BOT_REMOTE in .dev.local)."
    fi
    return 0
  fi
  echo "Account:      $(mask_num "$number"), ACI $(mask_id "$aci")"
  case "$place" in
    local) echo "Lives:        here, $(tilde "$cfg") (mode $(/usr/bin/stat -f %Lp "$cfg"))" ;;
    direct) echo "Lives:        on the server, $rcfg; nothing holds it now, so signal-cli runs there over ssh" ;;
    admind) echo "Lives:        on the server, $rcfg; guild-admind holds it, and does the bot's part through its socket" ;;
    busy) echo "Lives:        on the server, $rcfg; in use by pid ${busy_pids% } (guild-admind without --devbot, or another ./dev bot)" ;;
  esac
  if load_group; then
    echo "Update group: $(mask_id "$group_id")$([ -n "$invite_link" ] && echo ", invite link saved in $(tilde "$state")")"
  else
    echo "Update group: none yet (./dev bot create-group)"
  fi
  if [ -f "$published" ]; then
    jq -r '"Published:    " + ([(.android | select(.) | "Android \(.name) (\(.code)) \(.at // "")"),
                               (.mac | select(.) | "Mac \(.name) (\(.build)) \(.at // "")")] | join("; "))' "$published"
  fi
  local n
  n="$({ find "$logs" -type f 2>/dev/null || true; } | wc -l | tr -d ' ')"
  echo "Debug logs:   $n in $(tilde "$logs")"
  [ "$place" != busy ] || busy_die
  echo "Devices (listDevices, from Signal's server):"
  local devs
  devs="$(sc listDevices)" || return 1
  jq -r '.[] | "  \(.id)  \(.name // "(no name: the phone)")  linked \(.createdTimestamp / 1000 | floor | strflocaltime("%Y-%m-%d"))  last seen \(.lastSeenTimestamp / 1000 | floor | strflocaltime("%Y-%m-%d"))"' <<<"$devs"
}

# --- receive ---------------------------------------------------------------------------
# What arrives is never shown: a line per message says when, from whom (the
# sender's ACI, masked) and what kind it was. Kept are only the attachments
# of 1:1 messages whose text starts with "sigcord debug log", the logs
# testers send with "Send log to developer"; for those the line also shows
# that first line of text (printable ASCII only, cut to 100 characters).
#
# Log contents are untrusted data: anyone can send this account a message
# that looks like a log. They are kept as inert files (mode 600, never
# executable, names rebuilt from safe characters), never run, sourced or
# shown here. Read them as text, knowing they may hold anything.
#
# signal-cli downloads every message's attachments into its own folder
# before it prints the message, including the copies of the bridge's posts
# that reach this device. What we don't keep, we delete from there, so
# nothing piles up on this Mac.
# shellcheck disable=SC2016 # jq's own $variables
JQ_MESSAGE='
def clean: if . == null then "" else tostring | gsub("[^ -~]"; "?") end;
def nz: if . == null or . == "" then "-" else . end;
.envelope as $e
| ($e.dataMessage // null) as $d
| (if .exception != null then "undecryptable"
   elif $e == null then "other"
   elif $d != null then
     (if $d.groupInfo != null then "group message"
      elif (($d.message // "") | startswith("sigcord debug log")) and (($d.attachments // []) | length) > 0 then "debug log"
      else "1:1 message" end)
   elif $e.editMessage != null then "edit"
   elif $e.syncMessage != null then "sync"
   elif $e.receiptMessage != null then "receipt"
   elif $e.typingMessage != null then "typing"
   elif $e.callMessage != null then "call"
   elif $e.storyMessage != null then "story"
   else "other" end) as $kind
| ((($e // {}).timestamp // 0) / 1000 | floor) as $t
| ([$kind, ($t | strflocaltime("%Y-%m-%d %H:%M:%S")), ($t | strflocaltime("%Y%m%d-%H%M%S")),
    (($e // {}).sourceUuid | clean | nz),
    (if $kind == "debug log" then ($d.message | split("\n")[0] | clean | .[0:100]) else "-" end)] | @tsv),
  (if $kind == "debug log" then
     $d.attachments[] | ["keep", (.id | clean | nz), (.filename | clean | nz)] | @tsv
   else empty end),
  ([.. | objects | select(has("contentType") and (.id | type) == "string")] | .[]
   | ["drop", (.id | clean | nz), "-"] | @tsv)
'

safe_id() { [[ "$1" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; }

# keep_log ID NAME: move a debug log out of signal-cli's folder into
# logs/, as <date>-<sender>-<name>.txt. Uses stamp, short and saved from
# the caller.
keep_log() {
  local src="$cfg/attachments/$1" base="$2" ext="" dest i=1
  if ! safe_id "$1" || { [ "$place" = local ] && { [ ! -f "$src" ] || [ -L "$src" ]; }; }; then
    saved+=" (an attachment that wasn't downloaded)"
    return 0
  fi
  [ "$base" != "-" ] || base=log
  case "$base" in *.*) ext="${base##*.}"; base="${base%.*}" ;; esac
  # Always .txt, so nothing opens it as anything but text; another
  # extension it claimed stays in the name.
  case "$(tr '[:upper:]' '[:lower:]' <<<"$ext")" in txt | log | "") ;; *) base="${base}_$ext" ;; esac
  base="$(printf '%s' "$base" | tr -c 'A-Za-z0-9._-' '_' | sed -E 's/_+/_/g; s/^[._-]+//' | cut -c1-40)"
  [ -n "$base" ] || base=log
  dest="$logs/$stamp-$short-$base.txt"
  while [ -e "$dest" ]; do i=$((i + 1)); dest="$logs/$stamp-$short-$base-$i.txt"; done
  if [ "$place" = local ]; then
    mv "$src" "$dest"
  elif ! r_keep "$1" "$dest"; then
    saved+=" (an attachment that didn't copy from the server)"
    return 0
  fi
  chmod 600 "$dest"
  saved+=" → $(tilde "$dest") ($(( ($(wc -c <"$dest") + 1023) / 1024 )) KB)"
  kept=$((kept + 1))
}
# drop_file ID: delete an attachment we don't keep from signal-cli's folder.
drop_file() {
  local f="$cfg/attachments/$1"
  safe_id "$1" || return 0
  if [ "$place" != local ]; then
    if r_drop "$1"; then dropped=$((dropped + 1)); fi
  elif [ -f "$f" ] && [ ! -L "$f" ]; then
    rm -f "$f"
    dropped=$((dropped + 1))
  fi
  return 0
}

# handle LINE: one line of `signal-cli -o json receive`.
handle() {
  local recs kind when stamp sender header short saved="" tag id fname _rest
  if ! recs="$(jq -r "$JQ_MESSAGE" <<<"$1" 2>/dev/null)" || [ -z "$recs" ]; then
    echo "?                    a line from signal-cli that isn't a message (skipped)"
    return 0
  fi
  IFS=$'\t' read -r kind when stamp sender header <<<"$(head -1 <<<"$recs")"
  short="$(printf '%s' "${sender:0:8}" | tr -cd '0-9A-Za-z')"
  [ -n "$short" ] && [ "$sender" != "-" ] || short=unknown
  while IFS=$'\t' read -r tag id fname _rest; do
    case "$tag" in
      keep) keep_log "$id" "$fname" ;;
      drop) drop_file "$id" ;;
    esac
  done < <(tail -n +2 <<<"$recs")
  if [ "$sender" = "-" ]; then sender="?"; else sender="$(mask_id "$sender")"; fi
  if [ "$kind" = "debug log" ]; then
    echo "$when  $sender  debug log \"$header\"$saved"
  else
    echo "$when  $sender  $kind"
  fi
}
handle_stream() {
  local line n=0 kept=0 dropped=0
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    n=$((n + 1))
    handle "$line"
  done
  echo "$n message(s); $kept debug log(s) kept in $(tilde "$logs")$([ "$dropped" -eq 0 ] || echo "; $dropped other attachment(s) deleted from signal-cli's folder$([ "$place" = local ] || echo " on the server")")"
}

# receive_now SECONDS: fetch and handle what's waiting (-1: keep going).
receive_now() {
  local args=(receive -t "$1" --ignore-stories --ignore-avatars --ignore-stickers)
  if [ "$place" = admind ]; then
    echo "  (guild-admind on the server receives as messages come; nothing to fetch)"
    return 0
  fi
  [ "$place" != busy ] || busy_die
  if [ "$send" != 1 ]; then show "${args[@]}"; return 0; fi
  private_home
  sc "${args[@]}" | handle_stream
}

receive() {
  local timeout=10
  while [ $# -gt 0 ]; do
    case "$1" in
      --dry-run) dry=1 ;;
      --follow) timeout=-1 ;;
      --timeout) timeout="${2:?--timeout needs seconds}"; shift ;;
      *) die "usage: ./dev bot receive [--timeout S | --follow] [--dry-run]" ;;
    esac
    shift
  done
  [[ "$timeout" =~ ^-?[0-9]+$ ]] || die "--timeout takes whole seconds"
  # Fetching posts nothing (signal-cli sends only the usual delivery
  # receipts), so it needs no --yes.
  if [ "$dry" = 1 ]; then send=0; else send=1; fi
  need_account
  if [ "$place" = admind ]; then
    # It has received all along; what's left is to copy the logs it kept.
    if [ "$send" != 1 ]; then
      echo "Would copy the debug logs not here yet from guild-admind's $rdata/debug-logs on the server."
    else
      private_home
      admind_receive "$([ "$timeout" = -1 ] && echo 1 || echo 0)"
    fi
  else
    receive_now "$timeout"
  fi
  [ "$send" = 1 ] || echo "Dry run: nothing was fetched."
}

# --- create-group ------------------------------------------------------------------------
# write_config LINK: the update group's link, and the bot as publisher and
# developer, into update.json (every build bakes it in). The rest of the
# file stays as it is, and so do its other publishers.
write_config() {
  local link="$1" tmp
  [[ "$link" =~ ^https://signal\.group/#[^[:space:]]+$ ]] || die "That's not a signal.group invite link; update.json is unchanged."
  [[ "$aci" =~ ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$ ]] || die "No ACI for the bot in $(tilde "$cfg/data/accounts.json"); update.json is unchanged."
  if [ "$send" != 1 ]; then
    echo "Would write $(tilde "$update_json"): invite_link, publishers += the bot's ACI $(mask_id "$aci"), developer = the same."
    return 0
  fi
  tmp="$(mktemp "${TMPDIR:-/tmp}/update-json.XXXXXX")"
  jq --arg l "$link" --arg a "$aci" \
    '.invite_link = $l | .publishers = (((.publishers // []) + [$a]) | unique) | .developer = $a' \
    "$update_json" >"$tmp"
  # Over the old file, which keeps its mode.
  cat "$tmp" >"$update_json"
  rm -f "$tmp"
  echo "✓ wrote $(tilde "$update_json"): the invite link, the bot as publisher and developer."
  echo "  Builds made from now on carry it. It's a tracked file: keep this change out of"
  echo "  commits (git update-index --skip-worktree mobile/app/assets/update.json)."
}

save_group() {
  jq -n --arg g "$group_id" --arg l "$invite_link" --arg n "$GROUP_NAME" \
    '{group_id: $g, invite_link: $l, name: $n, saved: (now | todate)}' >"$state"
  chmod 600 "$state"
}

create_group() {
  local write=0
  while [ $# -gt 0 ]; do
    flag "$1" || case "$1" in
      --write) write=1 ;;
      *) die "usage: ./dev bot create-group [--write] [--dry-run | --yes]" ;;
    esac
    shift
  done
  decide
  need_account
  if load_group; then
    echo "The update group already exists: $(mask_id "$group_id") (saved in $(tilde "$state")); not making another."
    [ "$write" = 0 ] || write_config "$invite_link"
    dry_note
    return 0
  fi
  local args=(updateGroup -n "$GROUP_NAME" -d "$GROUP_ABOUT" --link enabled-with-approval
              --set-permission-add-member only-admins --set-permission-edit-details only-admins
              --set-permission-send-messages only-admins)
  if [ "$send" != 1 ]; then
    echo "Would make the update group \"$GROUP_NAME\":"
    show "${args[@]}"
    group_id="<new-group-id>"
    show listGroups -d -g "$group_id"
    echo "  and, if the group came with a disappearing-messages timer:"
    show updateGroup -g "$group_id" -e 0
    [ "$write" = 0 ] || [ -z "$aci" ] || write_config "https://signal.group/#<new-link>"
    [ "$write" = 0 ] || [ -n "$aci" ] || echo "Would write $(tilde "$update_json") with the new link and the bot's ACI."
    dry_note
    return 0
  fi
  private_home
  local out info expire
  out="$(sc "${args[@]}")" || die "✗ the group wasn't made."
  group_id="$(jq -r '.groupId // empty' <<<"$out")"
  [ -n "$group_id" ] || die "✗ signal-cli made no group id."
  # Saved at once, so a failure below can't lose it.
  save_group
  info="$(sc listGroups -d -g "$group_id")" || die "✗ made group $group_id (saved), but couldn't read it back."
  invite_link="$(jq -r '.[0].groupInviteLink // empty' <<<"$info")"
  expire="$(jq -r '.[0].messageExpirationTime // 0' <<<"$info")"
  save_group
  if [ "$expire" != 0 ]; then
    sc updateGroup -g "$group_id" -e 0 >/dev/null || echo "✗ couldn't turn off its disappearing messages (${expire}s): do it from the bot's phone." >&2
  fi
  echo "✓ made \"$GROUP_NAME\": only admins post; joining by link needs an admin's approval."
  echo "Group id:    $group_id"
  if [ -n "$invite_link" ]; then echo "Invite link: $invite_link"; else echo "Invite link: none (turn it on from the bot's phone)"; fi
  [ -n "$invite_link" ] || die "✗ no invite link, so update.json can't be filled in."
  [ "$write" = 0 ] || write_config "$invite_link"
  [ "$write" = 1 ] || echo "Next: ./dev bot create-group --write --yes puts it in update.json."
}

# --- approve ----------------------------------------------------------------------------
approve() {
  local refuse=0 picks=()
  while [ $# -gt 0 ]; do
    flag "$1" || case "$1" in
      --refuse) refuse=1 ;;
      all | [0-9]*) picks+=("$1") ;;
      *) die "usage: ./dev bot approve [N... | all] [--refuse] [--dry-run | --yes]" ;;
    esac
    shift
  done
  decide
  need_account
  need_group
  # Join requests arrive as group changes; take in what's waiting first.
  echo "Catching up:"
  receive_now 5
  if ! load_account || ! load_group; then
    echo "Then: signal-cli listGroups -d -g <group>, and updateGroup -g <group> $([ $refuse = 1 ] && echo -r || echo -m) <their ACIs>."
    dry_note
    return 0
  fi
  local info
  info="$(sc listGroups -d -g "$group_id")" || die "✗ couldn't read the update group."
  local -a who=()
  local w
  while IFS= read -r w; do who+=("$w"); done < <(jq -r '.[0].requestingMembers // [] | .[] | select(.uuid) | "\(.uuid)\t\(.number // "")"' <<<"$info")
  if [ ${#who[@]} -eq 0 ]; then
    echo "Nobody is waiting to join $(mask_id "$group_id")."
    return 0
  fi
  echo "Waiting to join the update group:"
  local i u n
  for i in "${!who[@]}"; do
    IFS=$'\t' read -r u n <<<"${who[i]}"
    echo "  $((i + 1))  $(mask_id "$u")${n:+  $(mask_num "$n")}"
  done
  if [ ${#picks[@]} -eq 0 ]; then
    echo "./dev bot approve N... (or all) --yes lets them in; --refuse turns them down."
    return 0
  fi
  local chosen=() p
  for p in "${picks[@]}"; do
    if [ "$p" = all ]; then
      for i in "${!who[@]}"; do chosen+=("${who[i]%%$'\t'*}"); done
      continue
    fi
    [[ "$p" =~ ^[0-9]+$ ]] && [ "$p" -ge 1 ] && [ "$p" -le ${#who[@]} ] || die "No request number $p (1 to ${#who[@]})."
    chosen+=("${who[p - 1]%%$'\t'*}")
  done
  local -a args=(updateGroup -g "$group_id")
  if [ $refuse = 1 ]; then args+=(-r); else args+=(-m); fi
  # Each once, in order.
  local c
  while IFS= read -r c; do args+=("$c"); done < <(printf '%s\n' "${chosen[@]}" | awk 'NF && !seen[$0]++')
  if [ "$send" != 1 ]; then
    show "${args[@]}"
    dry_note
    return 0
  fi
  sc "${args[@]}" >/dev/null || die "✗ not done."
  echo "✓ $([ $refuse = 1 ] && echo refused || echo approved) $((${#args[@]} - 4))."
}

# --- publish -----------------------------------------------------------------------------
last="{}"
q_text=() q_file=() q_kind=() q_rec=()
queue() { q_text+=("$1"); q_file+=("$2"); q_kind+=("$3"); q_rec+=("$4"); }

# newer A B: whether the dotted number A (up to three parts) is above B.
newer() {
  local -a a b
  local i x y
  IFS=. read -ra a <<<"$1"
  IFS=. read -ra b <<<"$2"
  for i in 0 1 2; do
    x=$((10#${a[i]:-0})) y=$((10#${b[i]:-0}))
    if [ "$x" -gt "$y" ]; then return 0; fi
    if [ "$x" -lt "$y" ]; then return 1; fi
  done
  return 1
}

plan_android() {
  local apk="$1" out line name code signer pkg last_code last_signer last_pkg pubs sha
  [ -f "$apk" ] || die "No APK at $(tilde "$apk"): ./dev apk release"
  echo "Android: $(tilde "$apk")"
  # Its checks (our package, under Signal's 100 MiB, an update config
  # baked in) and its reading of the version and signer, reused.
  out="$(bash "$android_publish" "$apk")" || die "✗ mobile/publish-update.sh refused it (above)."
  line="$(grep -m1 -E '^sigcord update [0-9A-Za-z][0-9A-Za-z._+-]* \([0-9]+\)$' <<<"$out" || true)"
  [ -n "$line" ] || die "✗ no update line from mobile/publish-update.sh."
  grep -q '^Version: .*read from the APK' <<<"$out" || die "✗ the version wasn't read from the APK itself (no aapt in the Android SDK's build-tools?)."
  name="$(sed -E 's/^sigcord update (.*) \(([0-9]+)\)$/\1/' <<<"$line")"
  code="$(sed -E 's/^sigcord update (.*) \(([0-9]+)\)$/\2/' <<<"$line")"
  signer="$(sed -n 's/^Signed: *SHA-256 //p' <<<"$out")"
  [ -n "$signer" ] || die "✗ couldn't read its signing certificate (apksigner needs Java: set JAVA_HOME)."
  pkg="$(sed -n 's/^Package: *//p' <<<"$out")"
  [ -n "$pkg" ] || die "✗ no package from mobile/publish-update.sh."
  last_code="$(jq -r '.android.code // 0' <<<"$last")"
  last_signer="$(jq -r '.android.signer // empty' <<<"$last")"
  # Records from before the move have no package: they were all the old one.
  last_pkg="$(jq -r '.android.package // "org.signalguilds.signal_guilds"' <<<"$last")"
  echo "  $pkg $name, versionCode $code, signed by SHA-256 ${signer:0:16}…"
  [ "$code" -gt "$last_code" ] ||
    die "✗ versionCode $code isn't above the last one published, $last_code ($(tilde "$published")). Phones would ignore it: build a new one (./dev apk release)."
  # The one change of package and key: the old package (debug key) to
  # com.noblejury.sigcord, signed with sigcord's own key, which the bridge knows and
  # moves testers to (docs/release/google-play.md, "Moving testers").
  local new_key
  new_key="$(grep -v '^#' "$root/mobile/app/android/app-signing-cert.sha256" 2>/dev/null | tr -d '[:space:]' || true)"
  if [ -z "$last_signer" ]; then
    :
  elif [ "$pkg" = "$last_pkg" ]; then
    [ "$signer" = "$last_signer" ] ||
      die "✗ it's signed with another certificate than the last one published (${last_signer:0:16}…). Phones would refuse it as an update."
  elif [ "$last_pkg" = org.signalguilds.signal_guilds ] && [ "$pkg" = com.noblejury.sigcord ]; then
    [ -n "$new_key" ] && [ "$signer" = "$new_key" ] ||
      die "✗ the move to com.noblejury.sigcord must be signed with the key in app-signing-cert.sha256 (${new_key:0:16}…), not another certificate: the bridge refuses anything else."
    echo "  ! the move: testers on the bridge are offered com.noblejury.sigcord (the new key, ${new_key:0:16}…), installed beside the old app"
  else
    die "✗ $pkg after $last_pkg: com.noblejury.sigcord is published already, and the old package only ever got the bridge, before the move."
  fi
  [ -n "$last_signer" ] || echo "  the first Android build published from here: later ones must have this signer"
  if [ -n "$aci" ]; then
    pubs="$(unzip -p "$apk" assets/flutter_assets/assets/update.json 2>/dev/null | jq -r '.publishers // [] | .[]' 2>/dev/null || true)"
    if ! grep -qx "$aci" <<<"$pubs"; then
      echo "✗ its update config doesn't name the bot ($(mask_id "$aci")) as a publisher: whoever installs it would ignore the bot's next post." >&2
      [ "${ALLOW_EMPTY_CONFIG:-}" = 1 ] || die "  (./dev bot create-group --write --yes, rebuild; or ALLOW_EMPTY_CONFIG=1 to post it anyway.)"
    fi
  fi
  sha="$(shasum -a 256 "$apk" | cut -d' ' -f1)"
  queue "$line" "$apk" android "$(jq -nc --arg n "$name" --argjson c "$code" --arg s "$signer" --arg h "$sha" --arg p "$pkg" \
    '{name: $n, code: $c, signer: $s, sha256: $h, package: $p}')"
}

# The Mac build: from apps/desktop/publish-update.sh (an app, or a fresh
# build), or a zip it made, signed again with the same tool.
plan_mac() {
  local src="$1" out zip text key line name build last_build last_key sha tmp
  if [[ "$src" == *.zip ]]; then
    zip="$src"
    [ -f "$zip" ] || die "No zip at $(tilde "$zip")."
    [ -x "$mac_signer" ] || die "No $(tilde "$mac_signer"): give --mac the app instead (or nothing, to build one)."
    out="$("$mac_signer" "$zip")" || die "✗ couldn't sign $(tilde "$zip")."
    grep -qx 'trusted=yes' <<<"$out" || die "✗ the update key isn't the one apps/desktop/update-key.pub names: apps would refuse it."
    key="$(sed -n 's/^public=//p' <<<"$out")"
    tmp="$(mktemp "${TMPDIR:-/tmp}/sigcord-plist.XXXXXX")"
    unzip -p "$zip" sigcord.app/Contents/Info.plist >"$tmp" 2>/dev/null || true
    [ "$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$tmp" 2>/dev/null)" = "$MAC_ID" ] || { rm -f "$tmp"; die "✗ $(tilde "$zip") doesn't hold sigcord.app ($MAC_ID)."; }
    name="$(/usr/bin/plutil -extract CFBundleShortVersionString raw -o - "$tmp")"
    build="$(/usr/bin/plutil -extract CFBundleVersion raw -o - "$tmp")"
    rm -f "$tmp"
    text="sigcord update mac $name ($build)"$'\n'"sig=$(sed -n 's/^sig=//p' <<<"$out")"
  else
    local -a margs=()
    [ -z "$src" ] || margs=("$src")
    out="$(bash "$mac_publish" ${margs[@]+"${margs[@]}"})" || die "✗ apps/desktop/publish-update.sh refused it (above)."
    zip="$(sed -nE 's/^Zip: +(.*) \([0-9]+ MiB\)$/\1/p' <<<"$out")"
    key="$(sed -nE 's/^ +public key //p' <<<"$out")"
    text="$(grep -E '^(sigcord update mac |sig=)' <<<"$out" || true)"
  fi
  line="$(grep -m1 -E '^sigcord update mac [0-9A-Za-z][0-9A-Za-z._+-]* \([0-9.]+\)$' <<<"$text" || true)"
  if [ -z "$line" ] || ! grep -q '^sig=..' <<<"$text"; then die "✗ no update line and signature for the Mac build."; fi
  [ -f "$zip" ] || die "✗ no zip for the Mac build."
  name="$(sed -E 's/^sigcord update mac (.*) \(([0-9.]+)\)$/\1/' <<<"$line")"
  build="$(sed -E 's/^sigcord update mac (.*) \(([0-9.]+)\)$/\2/' <<<"$line")"
  echo "Mac: $(tilde "$zip")"
  echo "  $name, build $build, update key ${key:0:16}…"
  last_build="$(jq -r '.mac.build // "0"' <<<"$last")"
  last_key="$(jq -r '.mac.key // empty' <<<"$last")"
  newer "$build" "$last_build" ||
    die "✗ build $build isn't above the last Mac build published, $last_build ($(tilde "$published"))."
  [ -z "$last_key" ] || [ "$key" = "$last_key" ] ||
    die "✗ signed with another update key than the last Mac build published (${last_key:0:16}…). Macs would refuse it."
  sha="$(shasum -a 256 "$zip" | cut -d' ' -f1)"
  queue "$text" "$zip" mac "$(jq -nc --arg n "$name" --arg b "$build" --arg k "$key" --arg h "$sha" \
    '{name: $n, build: $b, key: $k, sha256: $h}')"
}

# record KIND JSON: what was just published, in build/published.json.
record() {
  local tmp
  mkdir -p "$(dirname "$published")"
  tmp="$(mktemp "$published.XXXXXX")"
  jq --arg k "$1" --argjson r "$2" '.[$k] = ($r + {at: (now | todate)})' <<<"$last" >"$tmp"
  mv "$tmp" "$published"
  last="$(cat "$published")"
}

publish() {
  local apk="" mac="" want_mac=0
  while [ $# -gt 0 ]; do
    if flag "$1"; then shift; continue; fi
    case "$1" in
      --mac)
        want_mac=1
        if [ $# -gt 1 ] && [[ "$2" != -* ]] && [[ "$2" != *.apk ]]; then mac="$2"; shift; fi ;;
      -*) die "usage: ./dev publish [APK] [--mac [APP | ZIP]] [--dry-run | --yes]" ;;
      *.apk) apk="$1" ;;
      *.zip | *.app | *.app/) want_mac=1; mac="${1%/}" ;;
      *) die "publish: $1 isn't an .apk, an .app or a .zip" ;;
    esac
    shift
  done
  [ -n "$apk" ] || [ $want_mac = 1 ] || apk="$root/build/out/sigcord-release.apk"
  decide
  need_account
  need_group
  if [ -f "$published" ]; then
    last="$(jq -c . "$published")" || die "$(tilde "$published") isn't JSON; fix or remove it."
  fi
  [ -z "$apk" ] || plan_android "$apk"
  [ $want_mac = 0 ] || plan_mac "$mac"
  echo
  if [ "${group_id:0:1}" = "<" ]; then echo "To the update group $group_id:"; else echo "To the update group $(mask_id "$group_id"):"; fi
  local i
  for i in "${!q_text[@]}"; do
    post "${q_text[i]}" "${q_file[i]}" || die "✗ the ${q_kind[i]} post failed; nothing recorded for it."
    if [ "$send" = 1 ]; then
      record "${q_kind[i]}" "${q_rec[i]}"
      [ "${q_kind[i]}" != mac ] || bash "$mac_publish" --published "${q_file[i]}" || echo "  (its older zips are still there)"
    fi
  done
  [ "$send" != 1 ] || echo "Recorded in $(tilde "$published")."
  dry_note
}

# --- announce ----------------------------------------------------------------------------
announce() {
  local text=""
  while [ $# -gt 0 ]; do
    if flag "$1"; then shift; continue; fi
    [ -z "$text" ] || die "usage: ./dev bot announce \"TEXT\" [--dry-run | --yes] (one quoted TEXT)"
    text="$1"
    shift
  done
  [ -n "${text//[[:space:]]/}" ] || die "usage: ./dev bot announce \"TEXT\" [--dry-run | --yes]"
  # Except an iOS notice (./dev ios-adhoc prints it): it's text only, a
  # version and its install page, with nothing for publish to check.
  if grep -E '^[[:space:]]*sigcord update ' <<<"$text" | grep -qvE '^[[:space:]]*sigcord update ios '; then
    die "An announcement can't hold a \"sigcord update\" line: apps would take it for an update post. Use publish."
  fi
  decide
  need_account
  need_group
  echo "To the update group:"
  post "$text"
  dry_note
}

cmd="${1:-help}"
shift || true
case "$cmd" in
  pair) pair "$@" ;;
  status) status "$@" ;;
  receive) receive "$@" ;;
  create-group) create_group "$@" ;;
  approve) approve "$@" ;;
  publish) publish "$@" ;;
  announce) announce "$@" ;;
  test) exec "$root/scripts/bot-test.sh" "$@" ;;
  help | -h | --help) awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0" ;;
  *) echo "unknown: ./dev bot $cmd (./dev bot help)" >&2; exit 2 ;;
esac
