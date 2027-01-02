#!/usr/bin/env python3
"""flutter_parts.py N/M: the Flutter test files the Nth of M runners runs, a
line each (docs/design/ci.md, The jobs). Shared out by how long each takes,
so that all are done at about the same time.

SLOW is what the slowest took on a runner on 2026-12-31, in seconds; the
others take about USUAL. Nothing breaks when it's out of date, one runner
only waits longer for the other: put a file in when it takes over 4 s."""

import sys
from pathlib import Path

TESTS = Path(__file__).resolve().parents[1] / "mobile/app/test"
USUAL = 2.1
SLOW = {
    "screen_reader": 51, "held_messages": 33, "notify": 25, "chat_style": 20, "app_lock": 18, "entry_view": 17, "map_screen": 15, "sheets_fit": 14,
    "read_stays_shown": 13, "updates": 12, "failed_reply": 11, "steady_rows": 11, "scheduled": 9, "link_flow": 9, "map_play_screen": 9, "friend_map": 8,
    "notify_profiles": 8, "typed_shortcut": 7, "jump": 7, "stickers": 6, "thread_files": 6, "server_folders": 6, "map_play": 6, "waiting_view": 6,
    "enter_key": 6, "navigation": 6, "in_common": 5, "map_corner": 5, "thread_picks": 5, "chat_media": 5,
}


def takes(name):
    return SLOW.get(name.split("/")[-1].removesuffix("_test.dart"), USUAL)


def parts(files, m):
    """The files in m parts: the longest first, each to whoever has least."""
    out = [[] for _ in range(m)]
    for f in sorted(files, key=lambda f: (-takes(f), f)):
        min(out, key=lambda p: sum(map(takes, p))).append(f)
    return [sorted(p) for p in out]


def main():
    n, m = map(int, sys.argv[1].split("/"))
    files = [str(f.relative_to(TESTS.parent)) for f in TESTS.rglob("*_test.dart")]
    print("\n".join(parts(files, m)[n - 1]))


if __name__ == "__main__":
    main()
