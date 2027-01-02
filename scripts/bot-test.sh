#!/usr/bin/env bash
# ./dev bot test: scripts/bot.sh, offline. A stand-in signal-cli records
# each call and answers from canned JSON with made-up ids and numbers, so
# nothing reaches Signal. Everything it writes is in a temp folder,
# removed at the end: the bot's home, update.json, published.json and the
# build-number record. The server is a folder here too: stand-in ssh and
# scp run its commands on this Mac (and know no other host), and a
# stand-in guild-admind answers `ctl`. .dev.local is never read.
#
#   SG_BOT_TEST_APK=PATH  a real APK for the publish checks (default
#                         build/out/sigcord-release.apk; skipped without one).
#                         Built with an empty update.json, it needs
#                         ALLOW_EMPTY_CONFIG=1, which these tests set.
# The checks are strings for eval, so shellcheck can't see what they use:
# shellcheck disable=SC2016,SC2034
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
tools="$(sg_nix_out bot-tools)" || { echo "no .#bot-tools" >&2; exit 1; }
PATH="$tools/bin:$PATH"

t="$(mktemp -d "${TMPDIR:-/tmp}/sg-bot-test.XXXXXX")"
# update.json as committed: the working copy may hold a real group's link
# (kept out of commits with skip-worktree), which the tests mustn't see.
base="$t/update.json"
git -C "$root" show HEAD:mobile/app/assets/update.json >"$base" 2>/dev/null || cp "$root/mobile/app/assets/update.json" "$base"
trap 'rm -rf "$t"' EXIT
pass=0 fail=0 out="" rc=0
ok() { pass=$((pass + 1)); echo "  ✓ $1"; }
bad() {
  local l
  fail=$((fail + 1))
  echo "  ✗ $1"
  tail -25 <<<"$out" | while IFS= read -r l; do echo "      | $l"; done
}
# check WHAT CMD...: CMD succeeds.
check() { local what="$1"; shift; if "$@"; then ok "$what"; else bad "$what"; fi; }
has() { grep -qF -- "$1" <<<"$out"; }
hasnt() { ! grep -qF -- "$1" <<<"$out"; }
called() { grep -qF -- "$1" "$h/calls.log" 2>/dev/null; }
mode() { /usr/bin/stat -f %Lp "$1"; }
all_600() { local f; for f in "$@"; do [ "$(mode "$f")" = 600 ] || return 1; done; }

# Made-up account, people and group.
export FAKE_NUMBER="+15550000042" FAKE_ACI="0b0b0b0b-0000-4000-8000-000000000042"
export FAKE_GROUP="RkFLRS1VUERBVEUtR1JPVVAtSUQtRk9SLVRFU1RTMDA="
A="aaaaaaaa-1111-4111-8111-111111111111" B="bbbbbbbb-2222-4222-8222-222222222222"
R1="cccccccc-3333-4333-8333-333333333333" R2="dddddddd-4444-4444-8444-444444444444"
LINK="https://signal.group/#CjQKIFAKEFAKEFAKEFAKE"

# The stand-in signal-cli.
fake="$t/fake-signal-cli"
cat >"$fake" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
cfg=""
while [ $# -gt 0 ]; do
  case "$1" in
    --config) cfg="$2"; shift 2 ;;
    -a | -o) shift 2 ;;
    --scrub-log) shift ;;
    *) break ;;
  esac
done
cmd="$1"; shift
{ printf '%s' "$cmd"; printf ' %s' "$@"; echo; } >>"$FAKE_LOG"
case "$cmd" in
  link)
    echo "sgnl://linkdevice?uuid=NOT-A-REAL-LINK-CODE&pub_key=FAKE"
    sleep 1
    # FAKE_LINK_EXPIRE=N: the first N codes expire unused, as Signal's do.
    n="$(cat "$FAKE_LOG.expired" 2>/dev/null || echo 0)"
    if [ "$n" -lt "${FAKE_LINK_EXPIRE:-0}" ]; then
      echo $((n + 1)) >"$FAKE_LOG.expired"
      echo "Link request error: Connection closed!" >&2
      exit 3
    fi
    mkdir -p "$cfg/data"
    printf '{"accounts":[{"path":"1","environment":"LIVE","number":"%s","uuid":"%s"}],"version":2}\n' "$FAKE_NUMBER" "$FAKE_ACI" >"$cfg/data/accounts.json"
    echo "Associated with: $FAKE_NUMBER" ;;
  receive) cat "$FAKE_RECEIVE" ;;
  listGroups) cat "$FAKE_GROUPS" ;;
  listDevices) cat "$FAKE_DEVICES" ;;
  updateGroup)
    case " $* " in
      *" -g "*) echo '{"timestamp":2}' ;;
      *) printf '{"groupId":"%s","timestamp":1}\n' "$FAKE_GROUP" ;;
    esac ;;
  send)
    { printf 'stdin: '; cat; echo; } >>"$FAKE_LOG"
    echo '{"timestamp":3,"results":[{"type":"SUCCESS"},{"type":"SUCCESS"},{"type":"NETWORK_FAILURE"}]}' ;;
  *) echo "fake signal-cli: no $cmd" >&2; exit 1 ;;
esac
EOF
chmod +x "$fake"
export SG_BOT_SIGNAL_CLI="$fake" SG_BOT_NO_OPEN=1
# Never this checkout's .dev.local or the shell's settings, never a real ssh.
unset SG_BOT_REMOTE SG_BOT_REMOTE_DIR SG_BOT_REMOTE_ADMIND SG_BOT_REMOTE_ADMIND_DATA conf ssh_ scp_
: >"$t/local.conf"
printf '#!/bin/sh\necho "a test reached for ssh/scp" >&2\nexit 99\n' >"$t/no-ssh"
chmod +x "$t/no-ssh"

# Canned answers.
export FAKE_GROUPS="$t/groups.json" FAKE_DEVICES="$t/devices.json" FAKE_RECEIVE="$t/receive.jsonl"
groups() { # groups EXPIRE: listGroups for the update group, two people asking to join
  jq -n --arg g "$FAKE_GROUP" --arg l "$LINK" --arg me "$FAKE_ACI" --arg r1 "$R1" --arg r2 "$R2" --argjson e "$1" \
    '[{id: $g, name: "sigcord updates", isMember: true, messageExpirationTime: $e,
       members: [{number: "+15550000042", uuid: $me, isAdmin: true}],
       requestingMembers: [{number: null, uuid: $r1}, {number: "+15550000077", uuid: $r2}],
       pendingMembers: [], admins: [{number: "+15550000042", uuid: $me}], banned: [],
       permissionAddMember: "ONLY_ADMINS", permissionEditDetails: "ONLY_ADMINS",
       permissionSendMessage: "ONLY_ADMINS", groupInviteLink: $l}]' >"$FAKE_GROUPS"
}
groups 0
cat >"$FAKE_DEVICES" <<'EOF'
[{"id":1,"name":null,"createdTimestamp":1765000000000,"lastSeenTimestamp":1765800000000},
 {"id":2,"name":"bridge","createdTimestamp":1765100000000,"lastSeenTimestamp":1765800000000},
 {"id":3,"name":"sigcord dev (Mac)","createdTimestamp":1765800000000,"lastSeenTimestamp":1765800000000}]
EOF

# bot HOME ARGS...: scripts/bot.sh with its own home, update.json and
# published.json; output in $out, exit code in $rc.
bot() {
  h="$1"; shift
  mkdir -p "$h"
  [ -f "$h/update.json" ] || cp "$base" "$h/update.json"
  rc=0
  out="$(SG_BOT_HOME="$h" SG_BOT_UPDATE_JSON="$h/update.json" SG_BOT_PUBLISHED="$h/published.json" \
         SG_BOT_CONF="${conf:-$t/local.conf}" SG_BOT_SSH="${ssh_:-$t/no-ssh}" SG_BOT_SCP="${scp_:-$t/no-ssh}" \
         FAKE_LOG="$h/calls.log" FAKE_SSH_LOG="$h/ssh.log" FAKE_ADMIND_LOG="$h/admind.log" \
         "$root/scripts/bot.sh" "$@" 2>&1)" || rc=$?
}
linked() { # linked HOME: as if paired
  mkdir -p "$1/signal-cli/data"
  printf '{"accounts":[{"path":"1","environment":"LIVE","number":"%s","uuid":"%s"}],"version":2}\n' "$FAKE_NUMBER" "$FAKE_ACI" >"$1/signal-cli/data/accounts.json"
}
with_group() { # with_group HOME: as if create-group had run
  jq -n --arg g "$FAKE_GROUP" --arg l "$LINK" '{group_id: $g, invite_link: $l}' >"$1/update-group.json"
}
# Nothing secret in what was printed: no whole number, no whole ACI, no body.
masked() {
  hasnt "+1555" && hasnt "$FAKE_ACI" && hasnt "$A" && hasnt "$B" && hasnt "$R1" && hasnt "$R2" && hasnt "SECRET" && hasnt "Tester"
}

echo "scripts"
for f in scripts/bot.sh scripts/bot-remote.sh scripts/bot-test.sh scripts/mobile.sh dev; do
  check "bash -n $f" bash -n "$root/$f"
done
# mobile.sh's SC2012 and SC2064 were there before the build-number lines.
for f in scripts/bot.sh scripts/bot-test.sh dev "scripts/mobile.sh -e SC2012,SC2064"; do
  # shellcheck disable=SC2086 # the exclusions ride along
  if out="$(cd "$root" && shellcheck -x -P SCRIPTDIR $f 2>&1)"; then ok "shellcheck ${f%% *}"; else bad "shellcheck ${f%% *}"; fi
done

echo "pair, status"
bot "$t/p" status
check "status says when nothing is linked" has "Not linked"
bot "$t/p" pair
check "pair waits for the phone, then shows the account masked" \
  eval '[ $rc = 0 ] && has "Linked devices › Link new device" && has "✓ linked: +*********42" && has "0b0b0b0b…" && masked'
check "pair leaves no link code behind" eval '[ ! -e "$h/link.out" ] && [ ! -e "$h/link-qr.png" ]'
check "the data folder is private" eval '[ "$(mode "$h")" = 700 ] && [ "$(mode "$h/signal-cli")" = 700 ]'
check "pair names the device" called 'link -n sigcord dev (Mac)'
bot "$t/p" pair
check "pair won't link twice" eval '[ $rc != 0 ] && has "Already linked"'
export FAKE_LINK_EXPIRE=2
bot "$t/p2" pair
check "an expired link code is replaced by a fresh one" \
  eval '[ $rc = 0 ] && [ "$(grep -c "expired before the phone" <<<"$out")" = 2 ] && has "✓ linked"'
export FAKE_LINK_EXPIRE=9
bot "$t/p3" pair
check "pair gives up after five codes" \
  eval '[ $rc != 0 ] && [ "$(grep -c "expired before the phone" <<<"$out")" = 4 ] && has "linking failed"'
unset FAKE_LINK_EXPIRE
bot "$t/p" status
check "status: masked account, devices" eval 'has "+*********42" && has "sigcord dev (Mac)" && has "none yet" && masked'

echo "receive"
h="$t/r"
linked "$h"
att="$h/signal-cli/attachments"
mkdir -p "$att"
for f in AAAlog1.txt BBBpic.jpg CCCgroup.txt DDDbridge.bin EEEthumb.jpg FFFlog2.txt GGGlog3.zip; do echo "contents of $f" >"$att/$f"; done
echo "outside" >"$h/signal-cli/outside.txt"
ts=1765800000000
{
  jq -nc --arg a "$A" --argjson ts $ts '{account: "+15550000042", envelope: {source: $a, sourceNumber: "+15550000011", sourceUuid: $a, sourceName: "Tester A", sourceDevice: 1, timestamp: $ts,
    dataMessage: {timestamp: $ts, message: "sigcord debug log android 1.0.0 (612160327)\nSECRET-BODY-1",
      attachments: [{contentType: "text/plain", filename: "../../sigcord log\u001b[31m.txt", id: "AAAlog1.txt", size: 16}]}}}'
  jq -nc --arg b "$B" --argjson ts $ts '{envelope: {sourceUuid: $b, sourceNumber: "+15550000022", timestamp: ($ts + 1000),
    dataMessage: {message: "SECRET-BODY-2", attachments: [{contentType: "image/jpeg", filename: "cat.jpg", id: "BBBpic.jpg"}]}}}'
  jq -nc --arg a "$A" --argjson ts $ts '{envelope: {sourceUuid: $a, timestamp: ($ts + 2000),
    dataMessage: {message: "sigcord debug log SECRET-BODY-3", groupInfo: {groupId: "R1JPVVA=", type: "DELIVER"},
      attachments: [{contentType: "text/plain", filename: "group.txt", id: "CCCgroup.txt"}]}}}'
  jq -nc --arg me "$FAKE_ACI" --argjson ts $ts '{envelope: {sourceUuid: $me, timestamp: ($ts + 3000),
    syncMessage: {sentMessage: {timestamp: ($ts + 3000), message: "SECRET-BODY-4", groupInfo: {groupId: "R1JPVVAy"},
      attachments: [{contentType: "application/octet-stream", filename: "bridge.bin", id: "DDDbridge.bin"}]}}}}'
  jq -nc --arg a "$A" --argjson ts $ts '{envelope: {sourceUuid: $a, timestamp: ($ts + 4000), receiptMessage: {when: $ts, isDelivery: true, timestamps: [1]}}}'
  jq -nc --arg a "$A" --argjson ts $ts '{envelope: {sourceUuid: $a, timestamp: ($ts + 5000), typingMessage: {action: "STARTED", timestamp: $ts}}}'
  jq -nc --arg b "$B" --argjson ts $ts '{envelope: {sourceUuid: $b, timestamp: ($ts + 6000)}, exception: {message: "SECRET-ERR", type: "ProtocolInvalidMessageException"}}'
  echo 'not json SECRET-BODY-8'
  jq -nc --arg b "$B" --argjson ts $ts '{envelope: {sourceUuid: $b, timestamp: ($ts + 8000), dataMessage: {message: "sigcord debug log, nothing attached SECRET-BODY-9"}}}'
  jq -nc --arg b "$B" --arg a "$A" --argjson ts $ts '{envelope: {sourceUuid: $b, timestamp: ($ts + 9000),
    dataMessage: {message: "sigcord debug log ios\u001b]0;evil-title\u0007",
      quote: {id: 1, authorUuid: $a, text: "SECRET-BODY-10",
        attachments: [{contentType: "image/jpeg", filename: "q.jpg", thumbnail: {contentType: "image/jpeg", filename: "q.jpg", id: "EEEthumb.jpg"}}]},
      attachments: [{contentType: "text/plain", id: "FFFlog2.txt"},
                    {contentType: "application/zip", filename: "more.logs.command", id: "GGGlog3.zip"},
                    {contentType: "text/plain", filename: "x", id: "../outside.txt"}]}}}'
} >"$FAKE_RECEIVE"
bot "$h" receive --dry-run
check "receive --dry-run only shows the command" eval 'has "receive -t 10 --ignore-stories" && ! called receive'
bot "$h" receive
check "receive ran signal-cli receive" called "receive -t 10 --ignore-stories --ignore-avatars --ignore-stickers"
check "a line per message, by kind" eval 'has "group message" && has "  sync" && has "receipt" && has "typing" && has "undecryptable" && has "1:1 message" && has "isn'"'"'t a message"'
check "a debug log's line shows its first line only, printable" eval 'has "debug log \"sigcord debug log android 1.0.0 (612160327)\"" && has "debug log \"sigcord debug log ios?]0;"'
check "no bodies, numbers or whole ACIs printed" masked
kept="$(find "$h/logs" -type f -exec basename {} \; | LC_ALL=C sort)"
check "kept only the 1:1 debug logs' attachments, named safely" eval '[ "$(wc -l <<<"$kept" | tr -d " ")" = 3 ] &&
  grep -qE "^[0-9]{8}-[0-9]{6}-aaaaaaaa-sigcord_log_31m\.txt$" <<<"$kept" &&
  grep -qE "^[0-9]{8}-[0-9]{6}-bbbbbbbb-log\.txt$" <<<"$kept" &&
  grep -qE "^[0-9]{8}-[0-9]{6}-bbbbbbbb-more\.logs_command\.txt$" <<<"$kept"'
check "logs are mode 600 in a 700 folder" eval '[ "$(mode "$h/logs")" = 700 ] && all_600 "$h"/logs/*'
check "the rest is deleted from signal-cli's folder" eval '[ -z "$(ls "$att")" ] && has "3 debug log(s) kept" && has "4 other attachment(s) deleted"'
check "an id that isn't a plain name is left alone" eval '[ -f "$h/signal-cli/outside.txt" ]'
cp "$FAKE_RECEIVE" "$t/receive.keep"
: >"$FAKE_RECEIVE"
bot "$h" receive --follow
check "--follow waits forever (-t -1)" called "receive -t -1"
cp "$t/receive.keep" "$FAKE_RECEIVE"

echo "create-group"
bot "$t/c0" create-group --dry-run --write
check "dry run, nothing linked: stand-ins, no calls" eval '[ $rc = 0 ] && has "<bot-number>" && has "updateGroup -n '"'"'sigcord updates'"'"'" && has "--link enabled-with-approval" && [ ! -e "$h/calls.log" ]'
h="$t/c"; linked "$h"
bot "$h" create-group --write
check "without --yes it only shows the plan" eval '[ $rc = 0 ] && has "add --yes" && has "--set-permission-send-messages only-admins" && has "+*********42" && ! called updateGroup && masked'
check "and leaves update.json alone" cmp -s "$h/update.json" "$base"
bot "$h" create-group --write --yes
check "--yes makes the group and reads its link" eval '[ $rc = 0 ] && called "updateGroup -n sigcord updates" && called "listGroups -d -g $FAKE_GROUP" && has "Invite link: $LINK" && has "Group id:    $FAKE_GROUP"'
check "with no timer, no second update" eval '! called " -e 0"'
check "the group is saved, privately" eval '[ "$(jq -r .group_id "$h/update-group.json")" = "$FAKE_GROUP" ] && [ "$(mode "$h/update-group.json")" = 600 ]'
check "--write fills update.json and keeps the rest" eval '[ "$(jq -r .invite_link "$h/update.json")" = "$LINK" ] &&
  [ "$(jq -c .publishers "$h/update.json")" = "[\"$FAKE_ACI\"]" ] && [ "$(jq -r .developer "$h/update.json")" = "$FAKE_ACI" ] &&
  [ "$(jq -r .about "$h/update.json")" = "$(jq -r .about "$base")" ]'
bot "$h" create-group --yes
check "never a second group" eval 'has "already exists" && [ "$(grep -c "^updateGroup -n" "$h/calls.log")" = 1 ]'
h="$t/c2"; linked "$h"; groups 86400
bot "$h" create-group --yes
check "a group born with a timer gets it turned off" called "updateGroup -g $FAKE_GROUP -e 0"
groups 0

echo "approve"
bot "$t/a0" approve --dry-run 1
check "dry run, nothing linked: no calls" eval '[ $rc = 0 ] && [ ! -e "$h/calls.log" ] && has "Then: signal-cli listGroups"'
h="$t/a"; linked "$h"; with_group "$h"
bot "$h" approve --dry-run
check "lists who's waiting, masked" eval 'has "1  cccccccc…" && has "2  dddddddd…  +*********77" && ! called receive && masked'
bot "$h" approve 2
check "shows the approval it would make" eval 'has "updateGroup -g RkFLRS1V… -m dddddddd…" && ! called updateGroup && has "add --yes"'
bot "$h" approve 3
check "refuses a number that isn't listed" eval '[ $rc != 0 ] && has "No request number 3"'
bot "$h" approve 2 1 2 --yes
check "--yes catches up, then approves each once" eval 'called "receive -t 5" && called "updateGroup -g $FAKE_GROUP -m $R2 $R1" && has "approved 2"'
bot "$h" approve all --refuse --yes
check "--refuse turns them down" called "updateGroup -g $FAKE_GROUP -r $R1 $R2"

echo "announce"
h="$t/n"; linked "$h"; with_group "$h"
bot "$h" announce "-n New build tonight: it's the one with calls."
check "--dry-run by default: shows the text, sends nothing" eval 'has "send -g RkFLRS1V… --message-from-stdin" && has "| -n New build tonight" && ! called send'
bot "$h" announce "-n New build tonight: it's the one with calls." --yes
check "--yes sends it on stdin, so it can't pass for an option" eval 'called "send -g $FAKE_GROUP --message-from-stdin" && called "stdin: -n New build tonight: it'"'"'s the one with calls." && has "2 of 3 recipients took it; failures: 1 NETWORK_FAILURE"'
bot "$h" announce $'hi\nsigcord update 9.9 (99999)' --yes
check "won't post something that reads as an update" eval '[ $rc != 0 ] && [ "$(grep -c "^send" "$h/calls.log")" = 1 ]'
bot "$h" announce $'sigcord update ios 1.0.0 (612200353)\nsigcord update 9.9 (99999)' --yes
check "nor an iOS notice with an Android line in it" eval '[ $rc != 0 ] && [ "$(grep -c "^send" "$h/calls.log")" = 1 ]'
bot "$h" announce $'sigcord update ios 1.0.0 (612200353)\nhttps://example.org/sigcord/index.html' --yes
check "posts an iOS notice (./dev ios-adhoc): text only" eval '[ $rc = 0 ] && [ "$(grep -c "^send" "$h/calls.log")" = 2 ]'

echo "publish"
h="$t/m"; linked "$h"; with_group "$h"
export FAKE_MAC_DIR="$t/macout" FAKE_MAC_KEY="FAKEPUBLICKEY0123456789" FAKE_MAC_BUILD="20261216.0900"
mkdir -p "$FAKE_MAC_DIR"
cat >"$t/fake-mac-publish.sh" <<'EOF'
#!/usr/bin/env bash
# Stands in for apps/desktop/publish-update.sh: its output, for a zip it made.
[ "${1:-}" != --published ] || { echo "$2" >>"$FAKE_MAC_DIR/posted"; exit 0; }
zip="$FAKE_MAC_DIR/sigcord-mac-0.1.1-$FAKE_MAC_BUILD.zip"
echo "not really a zip" >"$zip"
cat <<OUT

App:      /fake/sigcord.app
Zip:      $zip (0 MiB)
Version:  0.1.1 ($FAKE_MAC_BUILD)
Key:      /fake/update-ed25519
          public key $FAKE_MAC_KEY

In the update group, from your own Signal app: attach the zip above and send it with this text:

sigcord update mac 0.1.1 ($FAKE_MAC_BUILD)
sig=FAKESIGNATURE0123456789==

Nothing has been sent. Macs running sigcord.app with a build below $FAKE_MAC_BUILD will offer it.
OUT
EOF
chmod +x "$t/fake-mac-publish.sh"
export SG_BOT_MAC_PUBLISH="$t/fake-mac-publish.sh"
bot "$h" publish --mac --dry-run
check "Mac: shows the post (update line, signature, zip)" eval '[ $rc = 0 ] && has "| sigcord update mac 0.1.1 (20261216.0900)" && has "| sig=FAKESIGNATURE" && has "--attachment" && ! called send'
bot "$h" publish --mac --yes
check "Mac: --yes sends and records it" eval 'called "--attachment $FAKE_MAC_DIR/sigcord-mac-0.1.1-20261216.0900.zip" && [ "$(jq -r .mac.build "$h/published.json")" = 20261216.0900 ] && [ "$(jq -r .mac.key "$h/published.json")" = "$FAKE_MAC_KEY" ]'
bot "$h" publish --mac --yes
check "Mac: the same build again is refused" eval '[ $rc != 0 ] && has "isn'"'"'t above the last Mac build" && [ "$(grep -c "^send" "$h/calls.log")" = 1 ]'
FAKE_MAC_BUILD=20261216.1000 FAKE_MAC_KEY=ANOTHERKEY bot "$h" publish --mac --yes
check "Mac: another update key is refused" eval '[ $rc != 0 ] && has "another update key"'
FAKE_MAC_BUILD=20261216.1000 bot "$h" publish --mac --yes
check "Mac: a newer build with the same key goes" eval '[ $rc = 0 ] && [ "$(jq -r .mac.build "$h/published.json")" = 20261216.1000 ]'
check "Mac: only what was posted makes its older zips go" eval '[ "$(cat "$FAKE_MAC_DIR/posted")" = "$FAKE_MAC_DIR/sigcord-mac-0.1.1-20261216.0900.zip"$'"'\n'"'"$FAKE_MAC_DIR/sigcord-mac-0.1.1-20261216.1000.zip" ]'

# Which zips go once one is posted: the real script, which needs no signer
# for that.
z="$t/zips"
mkdir -p "$z/sigcord.app/Contents" "$t/elsewhere"
for n in 0.1.0-20261214.0900 0.2.0-20261215.0900 0.1.0-20261215.1000 0.1.9-20261216.0900 0.1.1-20261217.0900; do echo zip >"$z/sigcord-mac-$n.zip"; done
touch -t 202001010000 "$z/sigcord-mac-0.1.9-20261216.0900.zip"
echo app >"$z/sigcord.app/Contents/Info.plist"
echo mine >"$z/sigcord-mac-notes.zip"; echo mine >"$z/holiday.zip"; echo apk >"$z/sigcord-mac-0.1.0-20261201.0900.apk"
echo far >"$t/elsewhere/sigcord-mac-0.1.0-20261201.0900.zip"
ln -s "$t/elsewhere/sigcord-mac-0.1.0-20261201.0900.zip" "$z/sigcord-mac-0.1.0-20261201.0900.zip"
before="$(ls "$z")"
tidy() { SIGCORD_UPDATE_OUT="$z" bash "$root/apps/desktop/publish-update.sh" --published "$1" >/dev/null 2>&1; }
tidy "$t/elsewhere/sigcord-mac-0.1.0-20261201.0900.zip"
check "zips: one posted from another folder takes none" eval '[ "$(ls "$z")" = "$before" ]'
tidy "$z/sigcord-mac-0.1.0-20261214.0900.zip"
check "zips: nor does the oldest, though four are newer" eval '[ "$(ls "$z")" = "$before" ]'
tidy "$z/sigcord-mac-0.1.1-20261217.0900.zip"
check "zips: the newest three by build stay, with the app and everything else" eval '[ "$(ls "$z")" = "$(grep -v -e 20261214 -e 20261215.0900 <<<"$before")" ] && [ -f "$z/sigcord.app/Contents/Info.plist" ] && [ -f "$t/elsewhere/sigcord-mac-0.1.0-20261201.0900.zip" ]'

# The real apps/desktop/publish-update.sh, as ./dev publish --mac --yes runs
# it after a merge: unattended (no terminal), on a stand-in sigcord.app,
# signed with a throwaway key (never ~/.config/sigcord/update-ed25519). It
# needs a sigcord-update-sign already built (./dev shots, ui and install
# build one); the throwaway key isn't update-key.pub's, so
# ALLOW_EMPTY_CONFIG=1.
signer="${SG_BOT_TEST_SIGNER:-}"
for s in "$root/apps/desktop/target-signal/debug/sigcord-update-sign" "$root/apps/desktop/target/debug/sigcord-update-sign"; do
  [ -n "$signer" ] || [ ! -x "$s" ] || signer="$s"
done
if [ -z "$signer" ]; then
  echo "  - no sigcord-update-sign built: the real publish-update.sh checks skipped (SG_BOT_TEST_SIGNER=...)"
else
  app="$t/macapp/sigcord.app"
  mkdir -p "$app/Contents/MacOS"
  cat >"$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>guild-desktop</string>
  <key>CFBundleIdentifier</key><string>org.signalguilds.desktop</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.2</string>
  <key>CFBundleVersion</key><string>20261217.0900</string>
</dict>
</plist>
PLIST
  cp /usr/bin/true "$app/Contents/MacOS/guild-desktop"
  /usr/bin/codesign --force --sign - --identifier org.signalguilds.desktop "$app" 2>/dev/null
  h="$t/mr"; linked "$h"; with_group "$h"
  zip="$t/macreal/sigcord-mac-0.1.2-20261217.0900.zip"
  SG_BOT_MAC_PUBLISH="" SIGCORD_UPDATE_SIGNER="$signer" SIGCORD_UPDATE_KEY="$t/throwaway-ed25519" SIGCORD_UPDATE_OUT="$t/macreal" ALLOW_EMPTY_CONFIG=1 \
    bot "$h" publish --mac "$app" --yes </dev/null
  sig="$(sed -n 's/^sig=//p' "$h/calls.log" 2>/dev/null)"
  again="$(SIGCORD_UPDATE_KEY="$t/throwaway-ed25519" "$signer" "$zip" 2>/dev/null | sed -n 's/^sig=//p')"
  check "Mac: the real publish-update.sh, unattended: zipped, signed, sent and recorded" eval '[ $rc = 0 ] && [ -f "$zip" ] && called "--attachment $zip" &&
    called "stdin: sigcord update mac 0.1.2 (20261217.0900)" && [ ${#sig} = 88 ] && [ "$sig" = "$again" ] &&
    [ "$(unzip -p "$zip" sigcord.app/Contents/Info.plist | /usr/bin/plutil -extract CFBundleVersion raw -o - -)" = 20261217.0900 ] &&
    [ "$(jq -r .mac.build "$h/published.json")" = 20261217.0900 ] && [ "$(mode "$t/throwaway-ed25519")" = 600 ]'
  SG_BOT_MAC_PUBLISH="" SIGCORD_UPDATE_SIGNER="$signer" SIGCORD_UPDATE_KEY="$t/throwaway-ed25519" SIGCORD_UPDATE_OUT="$t/macreal" \
    bot "$h" publish --mac "$app" --yes </dev/null
  check "Mac: without ALLOW_EMPTY_CONFIG, a key that isn't update-key.pub's is refused, nothing sent" eval '[ $rc != 0 ] && has "update-key.pub" && [ "$(grep -c "^send" "$h/calls.log")" = 1 ]'
fi

apk="${SG_BOT_TEST_APK:-$root/build/out/sigcord-release.apk}"
if [ ! -f "$apk" ]; then
  echo "  - no APK at $apk: Android publish checks skipped (SG_BOT_TEST_APK=...)"
else
  export ALLOW_EMPTY_CONFIG=1
  h="$t/pa"; linked "$h"; with_group "$h"
  bot "$h" publish "$apk"
  code="$(sed -nE 's/.*versionCode ([0-9]+),.*/\1/p' <<<"$out" | head -1)"
  # Its package: the old one before the move, com.noblejury.sigcord after.
  pkg="$(sed -nE 's/^  ([a-z0-9_.]+) [^ ]+, versionCode .*/\1/p' <<<"$out" | head -1)"
  check "Android: shows the post, read from the APK" eval '[ $rc = 0 ] && [ -n "$code" ] && grep -qE "\| sigcord update [^ ]+ \($code\)$" <<<"$out" && has "add --yes" && ! called send'
  check "Android: warns when the APK doesn't trust the bot" has "doesn't name the bot"
  echo "{\"android\":{\"name\":\"1.0.0\",\"code\":$code,\"signer\":\"x\"}}" >"$h/published.json"
  bot "$h" publish "$apk" --dry-run
  check "Android: refuses a versionCode that isn't higher" eval '[ $rc != 0 ] && has "isn'"'"'t above the last one published, $code"'
  echo "{\"android\":{\"name\":\"1.0.0\",\"code\":1,\"signer\":\"0000\",\"package\":\"$pkg\"}}" >"$h/published.json"
  bot "$h" publish "$apk" --dry-run
  check "Android: refuses another signing certificate" eval '[ $rc != 0 ] && has "another certificate"'
  if [ "$pkg" = com.noblejury.sigcord ]; then
    # Last published before the move (no package: the old one): com.noblejury.sigcord
    # goes only with the pinned key, which this test's APK isn't signed with.
    echo "{\"android\":{\"name\":\"1.0.0\",\"code\":1,\"signer\":\"0000\"}}" >"$h/published.json"
    bot "$h" publish "$apk" --dry-run
    check "Android: the move to com.noblejury.sigcord only with the pinned key" eval '[ $rc != 0 ] && has "must be signed with the key in app-signing-cert.sha256"'
  else
    # An old-package APK after com.noblejury.sigcord: never back.
    echo "{\"android\":{\"name\":\"1.0.0\",\"code\":1,\"signer\":\"0000\",\"package\":\"com.noblejury.sigcord\"}}" >"$h/published.json"
    bot "$h" publish "$apk" --dry-run
    check "Android: never back to the old package after com.noblejury.sigcord" eval '[ $rc != 0 ] && has "only ever got the bridge"'
  fi
  rm -f "$h/published.json"
  bot "$h" publish "$apk" --yes
  check "Android: --yes sends the APK with its line and records it" eval '[ $rc = 0 ] && called "--attachment $apk" && called "stdin: sigcord update" &&
    [ "$(jq -r .android.code "$h/published.json")" = "$code" ] && [ -n "$(jq -r .android.signer "$h/published.json")" ] &&
    [ -n "$pkg" ] && [ "$(jq -r .android.package "$h/published.json")" = "$pkg" ]'
  bot "$h" publish "$apk" --yes
  check "Android: the same APK twice is refused" eval '[ $rc != 0 ] && [ "$(grep -c "^send" "$h/calls.log")" = 1 ]'
  h="$t/pc"; linked "$h"; with_group "$h"
  bot "$h" publish "$apk" --mac --dry-run
  check "Android and Mac in one go (dry run)" eval '[ $rc = 0 ] && [ "$(grep -c "send -g" <<<"$out")" = 2 ] && has "| sigcord update mac" && ! called send'
  unset ALLOW_EMPTY_CONFIG
  h="$t/pb"; linked "$h"; with_group "$h"
  bot "$h" publish "$apk" --dry-run
  check "Android: an APK without an update config is refused" eval '[ $rc != 0 ] && ! called send'
fi

echo "remote: the account on the server"
# The server: a home folder here, reached by stand-in ssh and scp.
srv="$t/server" HOST="bot@sg-test.invalid"
export FAKE_SERVER="$srv" FAKE_HOST="$HOST" FAKE_SERVER_PATH="$t/server-bin"
mkdir -p "$t/server-bin"
printf '#!/bin/sh\n[ "$1" != -- ] || shift\nexec shasum -a 256 "$@"\n' >"$t/server-bin/sha256sum"
# pgrep, for this test's own processes only: the rest of this Mac (other
# agents' tests among them) isn't on "the server".
cat >"$t/server-bin/pgrep" <<'EOF'
#!/bin/sh
for p in $(/usr/bin/pgrep "$@"); do
  case "$(ps -o args= -p "$p" 2>/dev/null)" in *"$FAKE_SERVER"*) echo "$p" ;; esac
done
EOF
chmod +x "$t/server-bin/sha256sum" "$t/server-bin/pgrep"
cat >"$t/fake-ssh" <<'EOF'
#!/usr/bin/env bash
# Stands in for ssh: notes the options, runs the command here as if on
# the server (its home is $FAKE_SERVER), for the test host only.
set -uo pipefail
opts=()
while [ $# -gt 0 ]; do
  case "$1" in
    -o) opts+=("$2"); shift 2 ;;
    --) shift; break ;;
    -*) shift ;;
    *) break ;;
  esac
done
[ "${1:-}" = "$FAKE_HOST" ] || { echo "fake ssh: not the test host" >&2; exit 255; }
shift
printf 'ssh %s :: %s\n' "${opts[*]}" "$*" >>"$FAKE_SSH_LOG"
cd "$FAKE_SERVER" && HOME="$FAKE_SERVER" PATH="$FAKE_SERVER_PATH:$PATH" exec sh -c "$*"
EOF
cat >"$t/fake-scp" <<'EOF'
#!/usr/bin/env bash
# Stands in for scp: HOST:PATH is $FAKE_SERVER's. FAKE_SCP_CORRUPT=1 spoils
# what arrives.
set -uo pipefail
args=()
while [ $# -gt 0 ]; do
  case "$1" in
    -o) shift 2 ;;
    -*) shift ;;
    *) args+=("$1"); shift ;;
  esac
done
p() {
  case "$1" in
    "$FAKE_HOST":/*) echo "${1#"$FAKE_HOST":}" ;;
    "$FAKE_HOST":*) echo "$FAKE_SERVER/${1#"$FAKE_HOST":}" ;;
    *:*) echo "fake scp: not the test host" >&2; return 1 ;;
    *) echo "$1" ;;
  esac
}
src="$(p "${args[0]}")" && dst="$(p "${args[1]}")" || exit 1
echo "scp ${args[0]} ${args[1]}" >>"$FAKE_SSH_LOG"
cp "$src" "$dst" || exit 1
[ "${FAKE_SCP_CORRUPT:-0}" != 1 ] || echo spoiled >>"$dst"
EOF
cat >"$t/fake-admind" <<'EOF'
#!/usr/bin/env bash
# Stands in for guild-admind ctl: answers from the canned JSON while
# "running" (its socket there and a running file beside it).
set -euo pipefail
[ "$1" = ctl ] && [ "$2" = --data ] || { echo "fake guild-admind: only ctl here" >&2; exit 2; }
data="$3" req="${4:-$(cat)}"
[ -S "$data/devbot.sock" ] && [ -e "$data/running" ] || { echo "no guild-admind --devbot" >&2; exit 2; }
jq -c . <<<"$req" >>"$FAKE_ADMIND_LOG"
case "$(jq -r .op <<<"$req")" in
  ping) echo '{"devbot":true}' ;;
  devices) jq -c . "$FAKE_DEVICES" ;;
  group) jq -c . "$FAKE_GROUPS" ;;
  send)
    f="$(jq -r '.attachment // empty' <<<"$req")"
    if [ -n "$f" ]; then
      [ -f "$f" ] || { echo "attachment: not a file here" >&2; exit 1; }
      shasum -a 256 "$f" | cut -d' ' -f1 >>"$FAKE_ADMIND_LOG.files"
    fi
    echo '{"timestamp":3,"results":[{"type":"SUCCESS"},{"type":"SUCCESS"},{"type":"NETWORK_FAILURE"}]}' ;;
  approve | refuse | expire-off) echo '{"timestamp":2}' ;;
  create-group) printf '{"groupId":"%s","timestamp":1}\n' "$FAKE_GROUP" ;;
  *) echo "not an op here" >&2; exit 1 ;;
esac
EOF
chmod +x "$t/fake-ssh" "$t/fake-scp" "$t/fake-admind"
sdata="$srv/sigcord/signal-cli-data" adata="$srv/sigcord/data"
server() { # server: a fresh one, the bot's account in its signal-cli data
  rm -rf "$srv"
  mkdir -p "$srv/sigcord/bin" "$sdata/data" "$sdata/attachments" "$adata"
  cp "$fake" "$srv/sigcord/bin/signal-cli"
  cp "$t/fake-admind" "$srv/sigcord/bin/guild-admind"
  printf '{"accounts":[{"path":"1","environment":"LIVE","number":"%s","uuid":"%s"}],"version":2}\n' "$FAKE_NUMBER" "$FAKE_ACI" >"$sdata/data/accounts.json"
}
admind_up() { # guild-admind --devbot running: its socket (bound relative: paths here are long)
  python3 -I -c 'import os, socket, sys; os.chdir(sys.argv[1]); socket.socket(socket.AF_UNIX).bind("devbot.sock")' "$adata"
  touch "$adata/running"
}
printf 'SG_BOT_REMOTE=%s\nSG_BOT_REMOTE_DIR=~/sigcord\n' "$HOST" >"$t/remote.conf"
rbot() { conf="$t/remote.conf" ssh_="$t/fake-ssh" scp_="$t/fake-scp" bot "$@"; }
sent() { jq -c "select(.op == \"$1\")" "$h/admind.log" 2>/dev/null; }

h="$t/x"; linked "$h"
rbot "$h" status
check "refuses while this Mac still has the account" eval '[ $rc != 0 ] && has "one place only" && [ ! -e "$h/ssh.log" ]'
rbot "$t/xp" pair
check "pair refuses: the device is paired on the server" eval '[ $rc != 0 ] && has "pair it there" && [ ! -e "$t/xp/ssh.log" ]'

echo "remote, direct (nothing on the server holds the account)"
server
h="$t/rd"
rbot "$h" status
check "status: on the server, signal-cli there; its devices" eval '[ $rc = 0 ] && has "signal-cli runs there over ssh" && has "+*********42" && has "sigcord dev (Mac)" && masked'
check "one ssh master per command, its socket folder private" eval 'grep -qF "ControlMaster=auto ControlPath=$h/ssh/%C ControlPersist=60" "$h/ssh.log" && [ "$(mode "$h/ssh")" = 700 ]'
check "signal-cli ran on the server, on its data there" eval 'called listDevices && grep -qF "'"'"'sigcord/signal-cli-data'"'"' --scrub-log" "$h/ssh.log"'
check "what it checks on the server isn't in any command line" eval '! grep -q pgrep "$h/ssh.log" && [ ! -e "$h/signal-cli" ]'
with_group "$h"
rbot "$h" announce "-n hello testers" --yes
check "announce: signal-cli on the server, the text on stdin" eval '[ $rc = 0 ] && called "send -g $FAKE_GROUP --message-from-stdin" && called "stdin: -n hello testers"'
rbot "$h" publish --mac --dry-run
check "a dry run says the file goes up first, sends nothing" eval '[ $rc = 0 ] && has "copied to the server first" && has "--attachment <server-tmp>/sigcord-mac-0.1.1-" && [ "$(grep -c "^send" "$h/calls.log")" = 1 ] && ! grep -q "^scp" "$h/ssh.log"'
rbot "$h" publish --mac --yes
zip="$FAKE_MAC_DIR/sigcord-mac-0.1.1-20261216.0900.zip"
check "publish copies the zip up, checks its hash, sends that copy" eval '[ $rc = 0 ] && has "at both ends" &&
  grep -qE "^scp $zip $HOST:$srv/sigcord/tmp/bot\.[^/]+/sigcord-mac-0\.1\.1-20261216\.0900\.zip$" "$h/ssh.log" &&
  called "--attachment $srv/sigcord/tmp/bot." && [ "$(jq -r .mac.build "$h/published.json")" = 20261216.0900 ]'
check "and removes it from the server after" eval '[ -z "$(ls "$srv/sigcord/tmp")" ] && [ "$(mode "$srv/sigcord/tmp")" = 700 ]'
FAKE_MAC_BUILD=20261216.1100 FAKE_SCP_CORRUPT=1 rbot "$h" publish --mac --yes
check "a copy whose hash differs is never sent, and is removed" eval '[ $rc != 0 ] && has "isn'"'"'t the same" && [ "$(grep -c "^send" "$h/calls.log")" = 2 ] && [ -z "$(ls "$srv/sigcord/tmp")" ]'
for f in AAAlog1.txt BBBpic.jpg CCCgroup.txt DDDbridge.bin EEEthumb.jpg FFFlog2.txt GGGlog3.zip; do echo "contents of $f" >"$sdata/attachments/$f"; done
echo "outside" >"$sdata/outside.txt"
rbot "$h" receive
check "receive: signal-cli's receive on the server" called "receive -t 10 --ignore-stories --ignore-avatars --ignore-stickers"
check "the debug logs come here whole, private, named as before" eval '[ "$(find "$h/logs" -type f | wc -l | tr -d " ")" = 3 ] && all_600 "$h"/logs/* &&
  grep -qx "contents of AAAlog1.txt" "$h"/logs/*-aaaaaaaa-sigcord_log_31m.txt && grep -qx "contents of GGGlog3.zip" "$h"/logs/*-bbbbbbbb-more.logs_command.txt'
check "the rest is deleted there; nothing outside its folder" eval '[ -z "$(ls "$sdata/attachments")" ] && [ -f "$sdata/outside.txt" ] &&
  has "3 debug log(s) kept" && has "4 other attachment(s) deleted from signal-cli'"'"'s folder on the server" && masked'
rbot "$h" approve 2 1 --yes
check "approve catches up there, then approves" eval '[ $rc = 0 ] && called "receive -t 5" && called "updateGroup -g $FAKE_GROUP -m $R2 $R1"'
rbot "$t/rdc" create-group --write --yes
check "create-group, on the server" eval '[ $rc = 0 ] && called "updateGroup -n sigcord updates" && has "Invite link: $LINK" && [ "$(jq -r .developer "$t/rdc/update.json")" = "$FAKE_ACI" ]'
h="$t/rd"
bash -c 'sleep 60; :' fake-signal-cli --config "$sdata" jsonRpc &
busy=$!
rbot "$h" announce "busy?" --yes
check "busy: refuses while something else uses the account there" eval '[ $rc != 0 ] && has "using the bot'"'"'s account now" && [ "$(grep -c "^send" "$h/calls.log")" = 2 ]'
kill "$busy" 2>/dev/null; wait "$busy" 2>/dev/null

echo "remote, signal-cli's data apart from the programs (SG_BOT_REMOTE_CONFIG)"
server; mv "$sdata" "$srv/secret-cfg"
printf 'SG_BOT_REMOTE=%s\nSG_BOT_REMOTE_DIR=~/sigcord\nSG_BOT_REMOTE_CONFIG=~/secret-cfg\n' "$HOST" >"$t/remote-cfg.conf"
h="$t/rcfg"
conf="$t/remote-cfg.conf" ssh_="$t/fake-ssh" scp_="$t/fake-scp" bot "$h" status
check "status: signal-cli runs on the data SG_BOT_REMOTE_CONFIG names, the programs stay in DIR" eval '[ $rc = 0 ] && called listDevices && grep -qF "'"'"'secret-cfg'"'"' --scrub-log" "$h/ssh.log" && grep -qF "'"'"'sigcord/bin/signal-cli'"'"'" "$h/ssh.log"'

echo "remote, through guild-admind (it holds the account)"
server; admind_up
h="$t/ra"; mkdir -p "$h"; with_group "$h"
rbot "$h" status
check "status: held by guild-admind; devices through it" eval '[ $rc = 0 ] && has "guild-admind holds it" && has "sigcord dev (Mac)" && [ -n "$(sent devices)" ] && masked'
check "signal-cli never runs beside it" eval '[ ! -e "$h/calls.log" ]'
rbot "$h" announce "-n hello testers" --yes
check "announce: a send request, the text whole" eval '[ $rc = 0 ] && [ "$(sent send | jq -r .message)" = "-n hello testers" ] && [ "$(sent send | jq -r .group)" = "$FAKE_GROUP" ] && has "2 of 3 recipients took it"'
rbot "$h" publish --mac --yes
check "publish: copied up, checked, sent by path there, removed" eval '[ $rc = 0 ] && has "at both ends" &&
  [[ "$(sent send | tail -1 | jq -r .attachment)" == "$srv/sigcord/tmp/bot."*"/sigcord-mac-0.1.1-20261216.0900.zip" ]] &&
  [ "$(cat "$h/admind.log.files")" = "$(shasum -a 256 "$zip" | cut -d" " -f1)" ] && [ -z "$(ls "$srv/sigcord/tmp")" ]'
rbot "$h" approve 2 1 2 --yes
check "approve: no fetching (it receives all along), one request" eval '[ $rc = 0 ] && has "nothing to fetch" && [ "$(sent approve | jq -c .members)" = "[\"$R2\",\"$R1\"]" ] && has "approved 2"'
rbot "$h" approve all --refuse --yes
check "refuse: one request" eval '[ "$(sent refuse | jq -c .members)" = "[\"$R1\",\"$R2\"]" ]'
groups 86400
rbot "$t/rac" create-group --write --yes
h="$t/rac"
check "create-group through it, the timer turned off" eval '[ $rc = 0 ] && [ "$(sent create-group | jq -r .name)" = "sigcord updates" ] && [ -n "$(sent expire-off)" ] && has "Invite link: $LINK" && [ "$(jq -r .developer "$h/update.json")" = "$FAKE_ACI" ]'
groups 0
h="$t/ra"
mkdir -p "$adata/debug-logs"
printf 'sigcord debug log\none\n' >"$adata/debug-logs/20261216-101010-aaaaaaaa-sigcord-debug.txt"
printf 'sigcord debug log\ntwo\n' >"$adata/debug-logs/20261216-101011-bbbbbbbb-log.txt"
echo half >"$adata/debug-logs/.part-123"
echo odd >"$adata/debug-logs/evil name.txt"
echo odd >"$adata/debug-logs/run.sh"
rbot "$h" receive --dry-run
check "receive --dry-run copies nothing" eval '[ $rc = 0 ] && has "Would copy" && [ -z "$(ls "$h/logs" 2>/dev/null)" ]'
rbot "$h" receive
check "receive copies the logs it kept here, whole and private" eval '[ $rc = 0 ] && [ "$(ls "$h/logs" | wc -l | tr -d " ")" = 2 ] && all_600 "$h"/logs/* &&
  cmp -s "$h/logs/20261216-101010-aaaaaaaa-sigcord-debug.txt" "$adata/debug-logs/20261216-101010-aaaaaaaa-sigcord-debug.txt" &&
  has "2 new debug log(s)" && has "skipped a file with an odd name" && [ ! -e "$h/calls.log" ]'
rbot "$h" receive
check "and only once" eval 'has "0 new debug log(s)" && has "(2 already here)"'
rm -f "$adata/running"
rbot "$h" status
check "a socket nobody answers: signal-cli there again" eval '[ $rc = 0 ] && has "signal-cli runs there over ssh" && called listDevices'

echo "build numbers"
bn="$t/build-number"
n1="$(SG_BUILD_NUMBER_FILE="$bn" "$root/scripts/mobile.sh" build-number)"
n2="$(SG_BUILD_NUMBER_FILE="$bn" "$root/scripts/mobile.sh" build-number)"
out="$n1 $n2"
check "two builds in a row: increasing ($((2000 + n1)) then $((2000 + n2)))" eval '[ "$n2" -gt "$n1" ] && [ $((2000 + n1)) -gt 2001 ] && [ $((4000 + n2)) -le 2100000000 ]'
echo 1999999990 >"$bn"
n3="$(SG_BUILD_NUMBER_FILE="$bn" "$root/scripts/mobile.sh" build-number)"
out="$n3"
check "never below the last one, whatever the clock says" eval '[ "$n3" = 1999999991 ]'

echo
echo "$pass passed, $fail failed"
[ "$fail" = 0 ]
