# shellcheck shell=bash
# Sourced by scripts/bot.sh: the bot's account on the server.
#
# The bot is one linked device, and its data must only ever be in one
# place: two copies of a device's keys fork its Signal state, and both
# break. Since the Discord bridge (guild-admind on the server) uses the
# same account, the device lives there, and this Mac reaches it over ssh
# (SG_BOT_REMOTE in .dev.local). In one of two ways, found at each run:
#
#   direct   nothing on the server holds the account: signal-cli runs
#            there, one command at a time, as it would here
#   admind   guild-admind --devbot holds it: its control socket does the
#            few things the bot does (guild-admind ctl, see
#            crates/guild-admind/src/devbot/mod.rs), and it keeps the
#            debug logs testers send, for `receive` to copy here
#   busy     something else holds it (guild-admind without --devbot,
#            another ./dev bot): nothing to do but wait
#
# Files go up with scp into a private folder on the server, checked by
# SHA-256 at both ends, and the folder goes once they're sent. Every
# connection shares one ssh master (ControlMaster, its socket in
# $home/ssh, mode 700), so a command opens at most one: the server limits
# new ones (6 in 30 s).
#
# Settings (.dev.local): SG_BOT_REMOTE=user@host, SG_BOT_REMOTE_DIR (on
# the server, default ~/sigcord: bin/signal-cli, signal-cli-data/),
# SG_BOT_REMOTE_CONFIG (signal-cli's data, default DIR/signal-cli-data: keep
# it apart from the programs when a sandboxed service may write it),
# SG_BOT_REMOTE_ADMIND (default DIR/bin/guild-admind) and
# SG_BOT_REMOTE_ADMIND_DATA (guild-admind's --data, default DIR/data).
# For the tests: SG_BOT_SSH, SG_BOT_SCP.

rdir="${SG_BOT_REMOTE_DIR:-~/sigcord}"
# A ~ that .dev.local let this Mac's shell expand was meant as the server's.
case "$rdir" in "$HOME" | "$HOME"/*) rdir="~${rdir#"$HOME"}" ;; esac
rcfg="${SG_BOT_REMOTE_CONFIG:-$rdir/signal-cli-data}"
case "$rcfg" in "$HOME" | "$HOME"/*) rcfg="~${rcfg#"$HOME"}" ;; esac
rsc_bin="$rdir/bin/signal-cli"
radmind="${SG_BOT_REMOTE_ADMIND:-$rdir/bin/guild-admind}"
rdata="${SG_BOT_REMOTE_ADMIND_DATA:-$rdir/data}"
SSH="${SG_BOT_SSH:-ssh}"
SCP="${SG_BOT_SCP:-scp}"
sshdir="$home/ssh"
ssh_opts=(-o ControlMaster=auto -o "ControlPath=$sshdir/%C" -o ControlPersist=60 -o ServerAliveInterval=30)
# local (no SG_BOT_REMOTE), or once connected: direct, admind or busy.
if [ -n "$remote" ]; then place=""; else place=local; fi
raccounts="" busy_pids="" up_dir="" up_path=""

# rq PATH: PATH quoted for the server's shell, a leading ~ its home.
rq() {
  case "$1" in
    "~") printf '"$HOME"' ;;
    "~/"*) printf '"$HOME"/%s' "$(sq "${1#\~/}")" ;;
    *) sq "$1" ;;
  esac
}
# rsh CMD: CMD on the server, stdin closed (so it never eats a pipe it's
# called inside). rsh_in CMD: with stdin. rsh_script: a script on stdin,
# so nothing of it shows in the server's process list.
rsh() { "$SSH" "${ssh_opts[@]}" -- "$remote" "$1" </dev/null; }
rsh_in() { "$SSH" "${ssh_opts[@]}" -- "$remote" "$1"; }
rsh_script() { "$SSH" "${ssh_opts[@]}" -- "$remote" sh; }

# remote_connect: which way the account is reached, and its accounts.json
# (a read). Once per run.
remote_connect() {
  [ -z "$place" ] || return 0
  [ ! -e "$cfg/data/accounts.json" ] ||
    die "This Mac still has the bot's signal-cli data ($(tilde "$cfg")), and SG_BOT_REMOTE says it lives on the server. It must be in one place only: once the server has it, move the Mac's copy out of the way (never run it), then try again."
  mkdir -p "$home" "$sshdir"
  chmod 700 "$home" "$sshdir"
  local out
  # Held: by a process naming its data (the pattern bracketed so it
  # doesn't match this script's own shell), or any signal-cli or
  # guild-admind of this user's (one might name it by a relative path).
  out="$(rsh_script <<EOF
cfg=$(rq "$rcfg"); data=$(rq "$rdata"); adm=$(rq "$radmind")
if [ -S "\$data/devbot.sock" ] && "\$adm" ctl --data "\$data" '{"op":"ping"}' >/dev/null 2>&1; then
  echo admind
else
  me=\$(id -u)
  pids=\$( { pgrep -u "\$me" -f "\${cfg%/*}/[s]ignal-cli-data"; pgrep -u "\$me" -x signal-cli; pgrep -u "\$me" -x guild-admind; } 2>/dev/null | sort -u | tr '\n' ' ')
  if [ -n "\$pids" ]; then echo "busy \$pids"; else echo direct; fi
fi
cat "\$cfg/data/accounts.json" 2>/dev/null || true
EOF
  )" || die "✗ couldn't reach the server over ssh (SG_BOT_REMOTE in .dev.local)."
  place="$(head -1 <<<"$out")"
  raccounts="$(tail -n +2 <<<"$out")"
  case "$place" in
    admind | direct) ;;
    busy*) busy_pids="${place#busy }"; place=busy ;;
    *) die "✗ the server's answer made no sense: is SG_BOT_REMOTE_DIR right?" ;;
  esac
}

busy_die() {
  die "✗ Something on the server is using the bot's account now (pid ${busy_pids% }): guild-admind without --devbot, or another ./dev bot. Run guild-admind with --devbot (then this goes through it), or wait for the other to finish."
}

# rsc ARGS...: signal-cli on the server, as sc runs it here.
rsc() {
  local cmd a
  cmd="exec $(rq "$rsc_bin") --config $(rq "$rcfg") --scrub-log -a $(sq "$number") -o json"
  for a in "$@"; do cmd+=" $(sq "$a")"; done
  # Only send reads stdin (its text).
  if [ "$1" = send ]; then rsh_in "$cmd"; else rsh "$cmd"; fi
}

# actl ARGS...: the signal-cli calls bot.sh makes, as requests to
# guild-admind's control socket, which answers with signal-cli's own JSON.
actl() {
  local cmd="$1" g="" f="" m="" name="" about="" op="" req
  local -a who=()
  shift
  while [ $# -gt 0 ]; do
    case "$cmd $1" in
      *" -g") g="$2"; shift ;;
      "listGroups -d") ;;
      "updateGroup -n") name="$2"; shift ;;
      "updateGroup -d") about="$2"; shift ;;
      "updateGroup -e") [ "$2" = 0 ] || return 3; op=expire-off; shift ;;
      "updateGroup -m") op=approve ;;
      "updateGroup -r") op=refuse ;;
      # guild-admind makes the update group in this one shape.
      "updateGroup --link") [ "$2" = enabled-with-approval ] || return 3; shift ;;
      "updateGroup --set-permission-"*) [ "$2" = only-admins ] || return 3; shift ;;
      "send --attachment") f="$2"; shift ;;
      "send --message-from-stdin") m="$(cat)" ;;
      *)
        if [ "$op" = approve ] || [ "$op" = refuse ]; then who+=("$1"); else
          echo "guild-admind's socket doesn't do: $cmd ... $1" >&2
          return 3
        fi ;;
    esac
    shift
  done
  case "$cmd" in
    send) req="$(jq -nc --arg g "$g" --arg m "$m" --arg f "$f" '{op: "send", group: $g, message: $m} + (if $f == "" then {} else {attachment: $f} end)')" ;;
    listGroups) req="$(jq -nc --arg g "$g" '{op: "group", group: $g}')" ;;
    listDevices) req='{"op":"devices"}' ;;
    updateGroup)
      if [ -z "$g" ]; then
        req="$(jq -nc --arg n "$name" --arg d "$about" '{op: "create-group", name: $n, description: $d}')"
      elif [ "$op" = expire-off ]; then
        req="$(jq -nc --arg g "$g" '{op: "expire-off", group: $g}')"
      elif [ -n "$op" ]; then
        req="$(jq -nc --arg o "$op" --arg g "$g" '{op: $o, group: $g, members: $ARGS.positional}' --args ${who[@]+"${who[@]}"})"
      else
        return 3
      fi ;;
    *) echo "guild-admind's socket doesn't do: $cmd" >&2; return 3 ;;
  esac
  printf '%s\n' "$req" | rsh_in "exec $(rq "$radmind") ctl --data $(rq "$rdata")"
}

# up FILE: FILE into a fresh private folder on the server (up_dir), as
# up_path, its SHA-256 the same at both ends. up_clean removes the folder.
up() {
  local f="$1" name sum rsum
  name="$(basename "$f" | tr -c 'A-Za-z0-9._\n-' '_')"
  sum="$(shasum -a 256 "$f" | cut -d' ' -f1)"
  trap up_clean EXIT
  up_dir="$(rsh "umask 077 && mkdir -p $(rq "$rdir/tmp") && mktemp -d $(rq "$rdir/tmp")/bot.XXXXXX")" || die "✗ couldn't make a folder on the server for $(tilde "$f")."
  [[ "$up_dir" == /* ]] || die "✗ odd folder from the server's mktemp: $up_dir"
  up_path="$up_dir/$name"
  echo "  copying $(tilde "$f") to the server ($(( ($(wc -c <"$f") + 1048575) / 1048576 )) MB)..."
  "$SCP" -q "${ssh_opts[@]}" "$f" "$remote:$up_path" </dev/null || die "✗ copying $(tilde "$f") to the server failed; nothing was sent."
  rsum="$(rsh "sha256sum $(sq "$up_path")" | cut -d' ' -f1)" || true
  [ "$rsum" = "$sum" ] ||
    die "✗ the server's copy of $(tilde "$f") isn't the same (SHA-256 ${rsum:0:16}… there, ${sum:0:16}… here); nothing was sent."
  echo "  ✓ on the server, SHA-256 ${sum:0:16}… at both ends"
}
up_clean() {
  [ -n "$up_dir" ] || return 0
  rsh "rm -rf $(sq "$up_dir")" || echo "✗ couldn't remove $up_dir on the server" >&2
  up_dir=""
}

# fetch PATH DEST: the server's file PATH (checked by the caller) as DEST
# here, mode 600, if its SHA-256 (SUM) comes through the same.
fetch() {
  local path="$1" dest="$2" sum="$3"
  "$SCP" -q "${ssh_opts[@]}" "$remote:$path" "$dest.part" </dev/null || { rm -f "$dest.part"; return 1; }
  chmod 600 "$dest.part"
  if [ "$(shasum -a 256 "$dest.part" | cut -d' ' -f1)" != "$sum" ]; then
    rm -f "$dest.part"
    return 1
  fi
  mv "$dest.part" "$dest"
}

# r_keep ID DEST: a debug log from signal-cli's folder on the server, moved
# here (direct mode's receive, as keep_log does locally).
r_keep() {
  local line sum path
  line="$(rsh "f=$(rq "$rcfg")/attachments/$(sq "$1"); [ -f \"\$f\" ] && [ ! -L \"\$f\" ] && sha256sum \"\$f\"")" || return 1
  sum="${line%% *}"
  path="${line#*  }"
  [[ "$sum" =~ ^[0-9a-f]{64}$ ]] && [[ "$path" == /* ]] || return 1
  fetch "$path" "$2" "$sum" || return 1
  rsh "rm -f $(sq "$path")" || true
}
# r_drop ID: an attachment we don't keep, deleted from signal-cli's folder
# on the server. True if it was there.
r_drop() {
  [ "$(rsh "f=$(rq "$rcfg")/attachments/$(sq "$1"); [ -f \"\$f\" ] && [ ! -L \"\$f\" ] && rm -f \"\$f\" && echo gone")" = gone ]
}

# admind_receive FOLLOW: copies here the debug logs guild-admind kept that
# aren't here yet (by name); FOLLOW=1 looks again every 30 s.
admind_receive() {
  local follow="$1" list dir sum name new have
  while :; do
    list="$(rsh "d=$(rq "$rdata")/debug-logs; [ -d \"\$d\" ] || exit 0; cd \"\$d\" && pwd && for f in *.txt; do [ -f \"\$f\" ] && [ ! -L \"\$f\" ] && sha256sum \"\$f\"; done; true")" ||
      die "✗ couldn't list guild-admind's debug logs on the server."
    dir="$(head -1 <<<"$list")"
    new=0 have=0
    while read -r sum name; do
      [ -n "$name" ] || continue
      if ! [[ "$name" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*\.txt$ ]] || ! [[ "$sum" =~ ^[0-9a-f]{64}$ ]]; then
        echo "  skipped a file with an odd name"
        continue
      fi
      if [ -e "$logs/$name" ]; then have=$((have + 1)); continue; fi
      if fetch "$dir/$name" "$logs/$name" "$sum"; then
        echo "  → $(tilde "$logs/$name") ($(( ($(wc -c <"$logs/$name") + 1023) / 1024 )) KB)"
        new=$((new + 1))
      else
        echo "  ✗ $name didn't copy whole; it stays on the server"
      fi
    done < <(tail -n +2 <<<"$list")
    echo "$new new debug log(s) from guild-admind in $(tilde "$logs")$([ "$have" = 0 ] || echo " ($have already here)")"
    [ "$follow" = 1 ] || break
    sleep 30
  done
}
