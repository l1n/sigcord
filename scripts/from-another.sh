#!/usr/bin/env bash
# Built files that another checkout of this repo (main, a worktree) made from
# the same sources: cloned from there rather than built again. So a merge
# that brings a new RingRTC costs a worktree nothing.
#
#   scripts/from-another.sh RECORD SUM PATH...
#
# RECORD: the file in which a checkout notes the checksum of the sources that
# it built PATHs from; SUM: that of this one's. Paths are relative to the
# checkout. Ends with 1, and nothing changed, when there's none to take.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd -P)"
record="$1" sum="$2"; shift 2
there="$(env -u DEVELOPER_DIR -u SDKROOT git -C "$root" worktree list --porcelain 2>/dev/null | sed -n 's/^worktree //p')" || exit 1
while IFS= read -r from; do
  [ "$from" != "$root" ] && [ "$(cat "$from/$record" 2>/dev/null)" = "$sum" ] || continue
  for p in "$@"; do [ -e "$from/$p" ] || continue 2; done
  # All of them beside their places first: a full disk leaves what was there.
  for p in "$@"; do
    mkdir -p "$(dirname "$root/$p")"
    rm -rf "${root:?}/$p.new"
    # A clone takes no room (APFS).
    /bin/cp -c -R "$from/$p" "$root/$p.new" 2>/dev/null || /bin/cp -R "$from/$p" "$root/$p.new"
  done
  for p in "$@"; do rm -rf "${root:?}/$p"; mv "$root/$p.new" "$root/$p"; done
  mkdir -p "$(dirname "$root/$record")"
  echo "$sum" > "$root/$record"
  echo "✓ $(basename "$1") from $(basename "$from"), which built it from the same sources"
  exit 0
done <<< "$there"
exit 1
