#!/usr/bin/env python3
"""Cuts crates/guild-core into several crates, on any tree of this repo.

  scripts/split-core.py split [--dry]   cut the tree this script is run in
  scripts/split-core.py tests           core's test programs into one
  scripts/split-core.py carry BRANCH    a branch from before, onto the split
  scripts/split-core.py carry --continue BRANCH    after you solved a clash

Kept only until every branch from before the split has been carried over
(docs/design/core-crates.md).

`split` moves files with `git mv` and changes as little in them as it can:
every new crate's lib.rs gives everything below it (`pub use lower::*`), so
`crate::ids::Aci` means the same in a file wherever it now sits, and
guild-core gives everything, so no app, test or other crate changes a line.
What it does change:

- `pub(crate)` on what a crate above now uses becomes `pub`.
- A module with a part that needs the crates above (UP: `switcher/items.rs`
  reads the engine) keeps that part in the crate above, under a module of
  the same name there that gives the rest.
- Paths to files that stay (`include_bytes!`), Cargo.toml, lib.rs.

Where a module goes is HOME below. One it doesn't name goes to the lowest
crate that has what it uses, and that's said; so is a use of something above
(STUCK), which is for you to solve: move the small thing down, or the part
that needs it up. It reads the text, not the compiler, so code that doesn't
build yet can be cut too.

`carry wt/NAME`, run in any tree that has the split, leaves the branch and
its worktree as they are and makes split/NAME: a merge of the split and the
branch, whose own files are cut as main's were. Then, in the branch's
worktree, `git merge --ff-only split/NAME`, and go on there. It merges what
is committed, so commit first.

When it names clashes:

- "with main itself": main changed the same lines after the branch began,
  which the split has nothing to do with. Best solved in the branch's own
  worktree, before the split comes into it: don't merge main, but the last
  commit before the move,
      git merge "$(git log -1 --format=%H --grep='^Split-core: moved$' main)^"
  solve, build and commit as with any merge, remove the scratch worktree
  that `carry` named (git worktree remove --force), and run `carry wt/NAME`
  again. Or solve them in that scratch worktree, commit, and `--continue`.
- the others: solve them where it says, on split/NAME, and commit there.

After it, for what the program can't see: a use that's STUCK; lock files
(`cargo metadata` in each workspace); and tests in guild-presage that take
Client, engine or store, which come from `guild_core_all` there.
"""

import collections
import os
import re
import subprocess
import sys

CORE = "crates/guild-core"

# Low to high; each with the crates it's built on.
CRATES = collections.OrderedDict(
    base=[],
    files=["base"],
    signal=["files"],
    screens=["signal"],
    friends=["signal"],
    calls=["screens"],
    engine=["calls"],
    core=["engine", "friends"],
)
ABOUT = {
    "base": "What needs no Signal and no files: ids, the server document and its rules, texts, words.",
    "files": "What we keep on disk and play: encryption at rest, media without its metadata, voice and video.",
    "signal": "What a Signal connection needs: the backend's trait, what it sends and gets, the outbox.",
    "screens": "What the apps draw: views, words, menus, pages, drafts.",
    "friends": "The friend map.",
    "calls": "Calls: links, the stage, what each side shows.",
    "engine": "The state machine, the store and search.",
}

HOME = {}
for _crate, _modules in {
    "base": """ids fmt when local_clock control manifest rich emoji delta options mention audit presence event_rules
        soundboard slash_builtin thread_words reactions invite_code template webhook channel_editor desktop_os
        challenge modal automod activity spam typed_shortcut gifsearch mod_reason invite_words gif_words mark_unread
        rules_words automod_mentions feed bridge place stage_words forum_words copied flavour sticker_art
        composer_note app_words independence automod_notice channel_icon emoji_use app_lock png confirm
        days matching app_invite""",
    "files": "at_rest clean_media files voice_m4a voice_play voice_note video_play capture",
    "signal": """backend special stories my_profile forward report chats media history share_contact send_offers
        group_retry limits linking link_code outbox backup_import file_types photo_quality cdn stored own_username chat_style
        server_folders notify_profiles""",
    "screens": """client_error views asks admin_view attach_menu auto_download chat_media chat_words choices
        data_settings delete_server dm_words keep_messages new_group new_message notify_fold notify_buttons
        notify_menu paste staging planner removals scheduled unfinished person_menu picker plain_group backup
        bridge_emoji history_progress share sticker_maker storage_use switcher poll_words spoken debug_log_words
        join_words inbox_words story_compose present menu_words report_words server_pages""",
    "friends": "friend_map map_stage",
    "calls": "calls",
    "engine": "engine store search",
    "core": "client mock demo updates",
}.items():
    for _m in _modules.split():
        HOME[_m] = _crate

# Parts of a module that need a crate above the rest of it.
UP = {
    "calls::demo": "core",
    "calls::logged": "core",
    "chats::home": "screens",
    "clean_media::pack": "signal",
    "friend_map::demo": "core",
    "friend_map::extras_demo": "core",
    "notify_profiles::page": "screens",
    "server_folders::rail": "screens",
    "switcher::items": "engine",
    "updates::watcher": "core",
    "voice_note::composer": "screens",
}


def package(crate):
    return "guild-core" if crate == "core" else f"guild-core-{crate}"


def ident(crate):
    return package(crate).replace("-", "_")


def folder(crate):
    return f"crates/{package(crate)}"


def sees(crate):
    """The crate and all it's built on."""
    out = {crate}
    for c in CRATES[crate]:
        out |= sees(c)
    return out


ORDER = list(CRATES)
SEES = {c: sees(c) for c in CRATES}


def through(crate, below):
    """The one of those a crate is built on that gives it `below`."""
    return next(c for c in CRATES[crate] if below in SEES[c])


def lowest(needs):
    return next(c for c in ORDER if needs <= SEES[c])


def say(text):
    print(text, file=sys.stderr)


# ------------------------------------------------------------- reading Rust


def blank(text):
    """The code alone: comments and what's in quotes become spaces, every
    character keeping its place."""
    out = list(text)

    def wipe(a, b):
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c == "/" and text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            wipe(i, j)
            i = j
        elif c == "/" and text.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            wipe(i, j)
            i = j
        elif c in "rbc" and (m := re.compile(r'(?:b|c)?r(#*)"').match(text, i)) and not (i and (text[i - 1].isalnum() or text[i - 1] == "_")):
            end = '"' + m.group(1)
            j = text.find(end, m.end())
            j = n if j < 0 else j
            wipe(m.end(), j)
            i = min(n, j + len(end))
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            wipe(i + 1, min(j, n))
            i = j + 1
        elif c == "'" and (m := re.compile(r"'(?:\\(?:x..|u\{[^}]*\}|.)|[^\\'])'", re.S).match(text, i)):
            wipe(i + 1, m.end() - 1)
            i = m.end()
        else:
            i += 1
    return "".join(out)


def split_group(s):
    """`a::{b, c::{d}}` as its paths: a::b, a::c::d."""
    s = s.strip()
    i = s.find("{")
    if i < 0:
        return [s] if s else []
    head, depth, j = s[:i], 0, i
    parts, last = [], i + 1
    for j in range(i, len(s)):
        if s[j] == "{":
            depth += 1
        elif s[j] == "}":
            depth -= 1
            if depth == 0:
                parts.append(s[last:j])
                break
        elif s[j] == "," and depth == 1:
            parts.append(s[last:j])
            last = j + 1
    return [head + p for part in parts for p in split_group(part)]


def segments(path):
    path = re.sub(r"\s+as\s+\w+", "", path)
    return [p for p in re.split(r"\s*::\s*", path.strip()) if p and p != "self"]


USE = re.compile(r"(?m)^(?P<at>[ \t]*)(?P<vis>pub(?:\([^)]*\))?\s+)?use\s+(?P<path>[^;]+);")


def bound(path):
    """The name a use's path gives its module."""
    if m := re.search(r"\s+as\s+(\w+)$", path.strip()):
        return m.group(1)
    s = [p for p in re.split(r"\s*::\s*", path.strip()) if p]
    if s[-1] == "self":
        s.pop()
    return s[-1]


def close(code, i):
    """The place after the brace that closes the one at i."""
    depth = 0
    for m in re.compile(r"[{}]").finditer(code, i):
        depth += 1 if m.group() == "{" else -1
        if depth == 0:
            return m.end()
    return len(code)


def lines_above(text, i):
    """Where the attributes and doc comments of what's at i begin."""
    i = text.rfind("\n", 0, i) + 1
    while i:
        j = text.rfind("\n", 0, i - 1) + 1
        line = text[j:i].strip()
        if not line.startswith(("#[", "///")):
            break
        i = j
    return i


TESTS = re.compile(r"#\[cfg\((?:test|all\(test[^\]]*)\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(mod\s+\w+\s*\{|\w)")


class Module:
    """A file: a module of its own."""

    def __init__(self, name, path, parent, test):
        self.name, self.path, self.parent, self.test = name, path, parent, test
        self.children = []
        self.text = open(path).read()
        self.code = blank(self.text)
        self.crate = None
        # Code under #[cfg(test)] within the file.
        self.test_spans = []
        for m in TESTS.finditer(self.code):
            i = self.code.find("{", m.end(1) - 1)
            semi = self.code.find(";", m.end())
            if i < 0 or (0 <= semi < i):
                self.test_spans.append((m.start(), semi + 1))
            else:
                self.test_spans.append((m.start(), close(self.code, i)))

    @property
    def top(self):
        return self.name.split("::")[0]

    def in_tests(self, i):
        return self.test or any(a <= i < b for a, b in self.test_spans)

    def add_child(self, m, spot):
        self.children.append(m)
        m.spot = spot


class Tree:
    """guild-core's modules, as its lib.rs names them."""

    def __init__(self, root):
        self.root = root
        self.src = os.path.join(root, CORE, "src")
        self.lib = Module("", os.path.join(self.src, "lib.rs"), None, False)
        self.modules = {}
        self.missing = []
        self.walk(self.lib, self.src)
        self.names_at_root()

    def walk(self, m, where):
        for d in re.finditer(r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;", m.code):
            head = lines_above(m.text, d.start())
            attrs = m.text[head : d.start()]
            name = d.group(1)
            if p := re.search(r'#\[path\s*=\s*"([^"]+)"\]', attrs):
                found = [os.path.normpath(os.path.join(os.path.dirname(m.path), p.group(1)))]
            else:
                found = [os.path.join(where, name + ".rs"), os.path.join(where, name, "mod.rs")]
            file = next((f for f in found if os.path.exists(f)), None)
            if not file:
                self.missing.append(f"{m.name or 'lib'}::{name}")
                continue
            test = m.test or m.in_tests(d.start()) or bool(re.search(r"#\[cfg\((test|all\(test)", attrs))
            c = Module(f"{m.name}::{name}" if m.name else name, file, m, test)
            c.pathed = bool(p)
            m.add_child(c, (head, d.end()))
            self.modules[c.name] = c
            stem = os.path.basename(file)
            inner = os.path.dirname(file) if stem == "mod.rs" or p else file[:-3]
            self.walk(c, inner)

    def names_at_root(self):
        """What `crate::Name` is, by the lib.rs's own `pub use`."""
        self.at_root = {}
        for u in USE.finditer(self.lib.code):
            for path in split_group(u.group("path")):
                segs = segments(path)
                if segs[0] == "crate":
                    segs = segs[1:]
                if segs[-1] == "*":
                    m = self.modules.get("::".join(segs[:-1]))
                    for name in items(m.code) if m else ():
                        self.at_root.setdefault(name, segs[0])
                else:
                    self.at_root[bound(path)] = segs[0]

    def find(self, segs):
        """The module a path under the crate's root leads to: as deep as a
        file of its own goes, and through a parent's `pub use child::Name`."""
        if segs and segs[0] not in self.modules:
            segs = [self.at_root[segs[0]]] + segs if segs[0] in self.at_root else []
        if not segs:
            return None
        m = self.modules[segs[0]]
        for s in segs[1:]:
            c = self.modules.get(f"{m.name}::{s}") or self.given(m).get(s)
            if not c:
                break
            m = c
        return m

    def given(self, m):
        """Names a module gives from its own files."""
        if not hasattr(m, "gives"):
            m.gives = {}
            for u in USE.finditer(m.code):
                if not u.group("vis"):
                    continue
                for path in split_group(u.group("path")):
                    segs = segments(path)
                    c = self.modules.get(f"{m.name}::{segs[0]}")
                    if c and segs[-1] == "*":
                        for name in items(c.code):
                            m.gives.setdefault(name, c)
                    elif c:
                        m.gives[bound(path)] = c
        return m.gives

    def uses(self, m):
        """(module used, by a test, the line) for each use of another one."""
        if hasattr(m, "used"):
            return m.used
        m.used = []

        def add(segs, i):
            t = self.find(segs)
            if t and t is not m:
                m.used.append((t, m.in_tests(i), m.code.count("\n", 0, i) + 1))

        for r in re.finditer(r"(?<![\w:$])crate\s*::\s*", m.code):
            if m.code.startswith("{", r.end()):
                group = m.code[r.end() : close(m.code, r.end())]
                for path in split_group(group):
                    add(segments(path), r.start())
            else:
                p = re.compile(r"\w+(?:\s*::\s*\w+)*(\s*::\s*(?=\{))?").match(m.code, r.end())
                if not p:
                    continue
                if p.group(1):
                    i = m.code.index("{", p.end())
                    for path in split_group(p.group() + m.code[i : close(m.code, i)]):
                        add(segments(path), r.start())
                else:
                    add(segments(p.group()), r.start())
        # A child of its own by name, and super:: paths.
        kids = {c.name.rsplit("::", 1)[1]: c for c in m.children}
        for r in re.finditer(r"(?<![\w:.])(?:self\s*::\s*)?(\w+)\s*::\s*(?=[\w*{])", m.code):
            if r.group(1) in kids and not re.search(r"\buse\s+(?:self::)?$", m.code[max(0, r.start() - 12) : r.start()]):
                m.used.append((kids[r.group(1)], m.in_tests(r.start()), m.code.count("\n", 0, r.start()) + 1))
        for r in re.finditer(r"(?<![\w:])((?:super\s*::\s*)+)(\w+)", m.code):
            up = m
            for _ in range(r.group(1).count("super")):
                up = up.parent if up else None
            if up and up is not m and up.name:
                t = self.modules.get(f"{up.name}::{r.group(2)}") or self.given(up).get(r.group(2))
                if t and t is not m:
                    m.used.append((t, m.in_tests(r.start()), m.code.count("\n", 0, r.start()) + 1))
        return m.used


ITEM = re.compile(
    r"(?m)^[ \t]*(?P<vis>pub(?:\([^)]*\))?\s+)?(?:default\s+|const\s+|async\s+|unsafe\s+|extern\s+\"[^\"]*\"\s+)*"
    r"(?P<kind>fn|struct|enum|union|type|trait|mod|static|const)\s+(?:mut\s+)?(?P<name>[A-Za-z_]\w*)"
)


def items(code):
    """The names of a file's own public items."""
    return {m.group("name") for m in ITEM.finditer(code) if (m.group("vis") or "").strip() == "pub"}


# ---------------------------------------------------------------- the split


def place(tree):
    """Each module's crate."""
    notes = []
    for m in tree.modules.values():
        m.up = UP.get(m.name)
        if m.name == m.top:
            m.crate = HOME.get(m.top)
            m.new = m.crate is None
            if m.new:
                m.crate = "base"
    whole = lambda m: tree.modules[m.top]

    def crate(m):
        while m:
            if m.up:
                return m.up
            if m.name == m.top:
                return m.crate
            m = m.parent

    while True:
        moved = False
        for m in tree.modules.values():
            mine = crate(m)
            for used, in_test, line in tree.uses(m):
                theirs = crate(used)
                if theirs in SEES[mine]:
                    continue
                at = f"{os.path.relpath(m.path, tree.root)}:{line}"
                if m.test:
                    # A test's own file moves up alone.
                    m.up = lowest({mine, theirs} | ({m.up} if m.up else set()))
                    notes.append(f"test {m.name} goes to {package(m.up)}: it uses {used.name}")
                elif not whole(m).new or in_test:
                    note = f"STUCK: {'a test in ' if in_test else ''}{at} uses {used.name}, which is above it in {package(theirs)}"
                    if note not in notes:
                        notes.append(note)
                    continue
                else:
                    whole(m).crate = lowest({mine, theirs})
                mine = crate(m)
                moved = True
        if not moved:
            break
    for m in tree.modules.values():
        if m.name == m.top and m.new:
            notes.append(f"{m.name} is new to this program: it goes to {package(m.crate)}, the lowest that has what it uses")
    for m in tree.modules.values():
        m.home = crate(m)
    return notes


def fronts(tree):
    """The modules that a crate above gives again, for the parts of them
    that are its own: {crate: {module name: [children it names]}}."""
    out = {c: {} for c in CRATES}
    for m in tree.modules.values():
        p, c = m.parent, m
        if not p.name or p.home == m.home:
            continue
        while p.name and p.home != m.home:
            kids = out[m.home].setdefault(p.name, [])
            if c not in kids:
                kids.append(c)
            p, c = p.parent, p
    return out


def widen(tree, front):
    """`pub` for what a crate above now uses: {module: {place: length of the
    `pub(…)` there, 0 for a private item}}."""
    words = {}
    for m in tree.modules.values():
        words.setdefault(m.home, set()).update(re.findall(r"[A-Za-z_]\w*", m.code))
    above = {c: set().union(*[words.get(d, set()) for d in ORDER if c in SEES[d] and d != c], set()) for c in ORDER}
    # A child reads its parent's private things too.
    private = {}
    for c, fs in front.items():
        for name, kids in fs.items():
            p = tree.modules[name]
            if p.home != c:
                seen = private.setdefault(name, set())
                for k in tree.modules.values():
                    if k.home == c and k.name.startswith(name + "::"):
                        seen.update(re.findall(r"[A-Za-z_]\w*", k.code))

    limited = re.compile(
        r"pub\((?:crate|super|in [^)]*)\)\s+(?:(?:const\s+|async\s+|unsafe\s+)*(?:fn|struct|enum|union|type|trait|mod|static|const)\s+(?:mut\s+)?(?P<item>\w+)"
        r"|use\s+(?P<use>[^;]+);|(?P<field>\w+)\s*:(?!:)|(?P<tuple>[^\s]))"
    )
    edits = {}  # module name -> {place of `pub(…)` or of a private item: its length}
    grown = {}  # types those name: {crate or module name: names}

    def widen_all(m, names, private_too):
        done = edits.setdefault(m.name, {})
        new = []
        for r in limited.finditer(m.code):
            if r.start() in done or m.in_tests(r.start()):
                continue
            if r.group("use"):
                hit = any(bound(p) == "*" or bound(p) in names for p in split_group(r.group("use")))
            elif r.group("tuple"):
                hit = True
            else:
                hit = (r.group("item") or r.group("field")) in names
            if hit:
                done[r.start()] = r.group().index(")") + 1
                new.append(r)
        if private_too:
            found = bare(m.code)
            closed = {n for i, n, of in found if n not in names and re.match(r"(struct|enum)\b", m.code[i:])}
            for i, name, of in found:
                if name in names and of not in closed and i not in done and not m.in_tests(i):
                    done[i] = 0
                    new.append(ITEM.match(m.code, m.code.rfind("\n", 0, i) + 1) or re.compile(r"\w+").match(m.code, i))
        return new

    for m in tree.modules.values():
        if m.test:
            continue
        queue = widen_all(m, above[m.home], False)
        if m.name in private:
            queue += widen_all(m, private[m.name], True)
        # What a widened item's own line names must be as wide.
        for r in queue:
            head = re.compile(r"[{;]").search(m.code, r.end())
            if head:
                types = re.findall(r"\b[A-Z]\w*", m.code[r.start() : head.start()])
                grown.setdefault(m.home, set()).update(types)
                up = m
                while up and up.name:
                    grown.setdefault("in " + up.name, set()).update(types)
                    up = up.parent
    for m in tree.modules.values():
        if not m.test and m.home != "core":
            widen_all(m, {n for n in grown.get(m.home, ()) if re.search(rf"pub\([^)]*\)\s+(?:struct|enum|type|trait)\s+{n}\b", m.code)}, False)
            for i, name, of in bare(m.code):
                if name in grown.get("in " + m.name, ()) and re.match(r"(struct|enum|type|trait)\b", m.code[i:]) and not m.in_tests(i):
                    edits[m.name].setdefault(i, 0)

    return edits


def bare(code):
    """(place, name, the type it's in or None) of private items, methods and
    struct fields that may be `pub`."""
    out, stack, last, types = [], ["mod"], 0, [None]
    for t in re.finditer(r"[{};]", code):
        i = t.start()
        if t.group() == "{":
            head = code[last:i]
            word = re.search(r"\b(impl|trait|struct|mod|enum|fn|union|extern|match|macro_rules)\b", head)
            kind = word.group(1) if word else "other"
            if kind == "impl" and re.search(r"\bfor\b", re.sub(r"for\s*<", "", head)):
                kind = "other"
            open_to_all = all(k in ("mod", "impl") for k in stack)
            of = None
            if kind == "impl":
                of = re.sub(r"<[^{]*", "", re.sub(r"^\s*(?:unsafe\s+)?impl\s*(<(?:[^<>]|<[^<>]*>)*>)?", "", head[word.start() :])).strip().rsplit("::", 1)[-1]
            if open_to_all and kind != "impl":
                one_item(code, last, i, types[-1], out)
            if kind == "struct" and open_to_all:
                name = re.search(r"\bstruct\s+(\w+)", head).group(1)
                end = close(code, i)
                depth = 0
                for f in re.finditer(r"[{}()\[\]]|(?m:^[ \t]*(\w+)\s*:(?!:))", code[i + 1 : end - 1]):
                    if f.group(1):
                        if depth == 0:
                            out.append((i + 1 + f.start(1), f.group(1), name))
                    else:
                        depth += 1 if f.group() in "{([" else -1
            stack.append(kind)
            types.append(of)
        elif t.group() == "}":
            if len(stack) > 1:
                stack.pop()
                types.pop()
        elif all(k in ("mod", "impl") for k in stack):
            one_item(code, last, i, types[-1], out)
        last = i + 1
    return out


def one_item(code, a, b, of, out):
    r = re.compile(r"(?m)^[ \t]*(?!pub\b)((?:const\s+|async\s+|unsafe\s+)*(?:fn|struct|enum|union|type|trait|mod|static|const)\s+(?:mut\s+)?([A-Za-z]\w*))")
    if m := r.search(code, a, b):
        out.append((m.start(1), m.group(2), of))


# ----------------------------------------------------------- Cargo.toml files


class Manifest:
    """guild-core's Cargo.toml, each dependency with the comment over it."""

    def __init__(self, text):
        self.tables = collections.OrderedDict()
        here, note = None, []
        for line in text.splitlines():
            if re.match(r"\s*\[", line):
                here = line.strip()[1:-1]
                self.tables[here] = {"note": note, "keys": collections.OrderedDict()}
                note = []
            elif line.strip().startswith("#") or not line.strip():
                note.append(line)
                if not line.strip():
                    note = []
            else:
                key = re.match(r"\s*\"?([\w-]+)", line).group(1)
                if here is None:
                    continue
                self.tables[here]["keys"][key] = (note, line)
                note = []


def uses_dep(dep, code):
    return re.search(rf"(?<![\w:]){dep.replace('-', '_')}\s*(?:::|;)", code) is not None


def manifest(crate, whole, code, test_code, all_code):
    out = ["[package]", f'name = "{package(crate)}"']
    if crate != "core":
        out.append(f'description = "{ABOUT[crate]}"')
    out += [line for key, (_, line) in whole.tables["package"]["keys"].items() if key not in ("name", "description")]
    features = {f: re.findall(r'"([^"]+)"', line) for f, (_, line) in whole.tables.get("features", {"keys": {}})["keys"].items()}
    mine = {}
    for f, wants in features.items():
        deps = [w for w in wants if uses_dep(w.replace("dep:", "").split("/")[0], code + test_code) or not w.startswith("dep:")]
        if deps or re.search(rf'feature\s*=\s*"{f}"', all_code):
            mine[f] = deps
    pieces = list(CRATES[crate])
    if crate == "core":
        # A feature is turned on in the piece that has it.
        pieces += [c for c in ORDER if FEATURES.get(c) and c not in pieces and c != "core"]
    dev = []
    for table, held in whole.tables.items():
        if "dependencies" not in table:
            continue
        lines, in_browser = [], "wasm32" in table and "not(" not in table
        for key, (note, line) in held["keys"].items():
            optional = "optional = true" in line
            if table == "dev-dependencies":
                # One that a feature brings too is in code the tests build.
                again = "optional = true" in whole.tables["dependencies"]["keys"].get(key, ("", ""))[1]
                has = uses_dep(key, test_code + (code if again else ""))
            elif in_browser and key.startswith("web-"):
                has = key == "web-std" or uses_dep({"web-tokio": "tokio", "web-crypto": "verified_garbage"}[key], code + test_code)
            elif optional:
                has = any(f"dep:{key}" in w for w in mine.values())
            else:
                has = uses_dep(key, code)
                if not has and not in_browser and uses_dep(key, test_code):
                    dev.append((key, note + [line]))
            if has:
                lines += note + [line]
        if table == "dependencies":
            lines = [f'{package(c)} = {{ path = "../{package(c)}" }}' for c in pieces] + lines
        if table == "dev-dependencies":
            for key, extra in dev:
                if key not in held["keys"] or not uses_dep(key, test_code):
                    lines += extra
            dev = []
        if lines:
            out += [""] + held["note"] + [f"[{table}]"] + lines
        if dev and table.startswith("target"):
            out += ["", f"[{table.replace('dependencies', 'dev-dependencies')}]"] + [x for _, extra in dev for x in extra]
            dev = []
    if crate == "core":
        for f in features:
            mine[f] = mine.get(f, []) + [f"{package(c)}/{f}" for c in ORDER if c != "core" and f in FEATURES.get(c, ())]
    FEATURES[crate] = set(mine)
    if mine:
        out += ["", "[features]"] + [f"{f} = [{', '.join(repr(w).replace(chr(39), chr(34)) for w in wants)}]" for f, wants in mine.items()]
    return "\n".join(out) + "\n"


FEATURES = {}


# ------------------------------------------------------------ writing it all


def git(root, *args, **kw):
    env = {k: v for k, v in os.environ.items() if k not in ("DEVELOPER_DIR", "SDKROOT")}
    r = subprocess.run(["git", "-C", root, *args], env=env, text=True, capture_output=True, **kw)
    if r.returncode:
        raise SystemExit(f"git {' '.join(args[:3])}: {r.stderr.strip() or r.stdout.strip()}")
    return r.stdout.strip()


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


def paths_in(tree, m, text, to):
    """Files a moved file names by path stay where they are."""
    was, now = os.path.dirname(m.path), os.path.dirname(to)

    def fix(r):
        old = os.path.normpath(os.path.join(was, r.group(2)))
        if old.startswith(tree.src):
            return r.group()
        return r.group(1) + os.path.relpath(old, now) + r.group(3)

    text = re.sub(r'(include_(?:str|bytes)!\(")([^"]+)(")', fix, text)
    return re.sub(r'(concat!\(env!\("CARGO_MANIFEST_DIR"\), ")/', rf"\1/../{package('core')}/", text)


def front_text(tree, crate, name, kids, front):
    """The module `name` in a crate above its own."""
    m = tree.modules[name]
    below = [c for c in ORDER if c in SEES[crate] and c != crate and (m.home == c or name in front[c])]
    out = [f"//! The part of `{ident(m.home)}::{name}` that needs the crates above it,", "//! and the rest of it.", "", f"pub use {ident(through(crate, below[-1]))}::{name}::*;"]
    # What the parts take from their parent by `use super::*`.
    mine = [k.name.rsplit("::", 1)[1] for k in kids]
    parts = [k for k in tree.modules.values() if k.home == crate and k.name.startswith(name + "::") and re.search(r"super\s*::\s*\*", k.code)]
    given, wanted = {}, {False: set(), True: set()}
    for u in USE.finditer(m.code):
        if u.group("at") or m.in_tests(u.start()) or (u.group("vis") or "").strip() == "pub":
            continue
        for p in split_group(u.group("path")):
            if segments(p) and segments(p)[0] not in mine:
                given[bound(p)] = re.sub(r"\s+", " ", p.strip())
    for k in parts:
        own = {bound(p) for u in USE.finditer(k.code) for p in split_group(u.group("path"))}
        for w in re.finditer(r"(?<![\w.])[A-Za-z_]\w*", k.code):
            if w.group() in given and w.group() not in own:
                wanted[k.in_tests(w.start())].add(w.group())
    for tests in (False, True):
        take = [p for n, p in given.items() if n in wanted[tests] and not (tests and n in wanted[False])]
        if take:
            out += ["", "// Taken by the parts with `use super::*`."] if not tests or not wanted[False] else []
            of = {}
            for p in take:
                of.setdefault(p.rpartition("::")[0], []).append(p.rpartition("::")[2])
            for where, names in of.items():
                out += ["#[cfg(test)]"] * tests + [f"use {where}::{names[0] if len(names) == 1 else '{' + ', '.join(names) + '}'};"]
    out.append("")
    for k in kids:
        a, b = k.spot
        out.append(m.text[a:b].strip("\n"))
    for a, b in named_uses(m, mine):
        out.append(m.text[a:b].strip("\n"))
    return "\n".join(out) + "\n"


def named_uses(m, children):
    """The `pub use child::…;` lines of these children."""
    for u in USE.finditer(m.code):
        paths = [segments(p) for p in split_group(u.group("path"))]
        heads = {(p[1] if p[0] == "self" and len(p) > 1 else p[0]) for p in paths if p}
        if heads and heads <= set(children) and not u.group("at"):
            yield (lines_above(m.text, u.start()), u.end())


def split(root, dry=False):
    lib = os.path.join(root, CORE, "src/lib.rs")
    if os.path.exists(os.path.join(root, folder("base"))):
        raise SystemExit("this tree is split already")
    tree = Tree(root)
    for m in tree.missing:
        say(f"no file for the module {m}")
    notes = place(tree)
    for n in notes:
        say(n)
    front = fronts(tree)
    if dry:
        size = collections.Counter()
        for m in tree.modules.values():
            size[m.home] += m.text.count("\n")
        for c in ORDER:
            print(f"{package(c):20} {size[c]:7} lines, {sum(m.home == c for m in tree.modules.values()):4} files; again: {', '.join(front[c]) or 'none'}")
        return notes
    wide = widen(tree, front)

    texts = {}
    for m in tree.modules.values():
        # The parts that moved up leave their parent.
        gone = [k for k in m.children if k.home != m.home]
        cuts = [k.spot for k in gone] + list(named_uses(m, [k.name.rsplit("::", 1)[1] for k in gone]))
        edits = [(a, b + (m.text[b : b + 1] == "\n"), "") for a, b in cuts]
        if m.home != "core":
            for i, n in wide.get(m.name, {}).items():
                if not any(a <= i < b for a, b in cuts):
                    edits.append((i, i + n, "pub" if n else "pub "))
        text = m.text
        for a, b, new in sorted(edits, reverse=True):
            text = text[:a] + new + text[b:]
        texts[m.name] = text

    whole = Manifest(open(os.path.join(root, CORE, "Cargo.toml")).read())
    owned = {os.path.realpath(m.path) for m in tree.modules.values()}
    for m in tree.modules.values():
        rel = os.path.relpath(m.path, tree.src)
        to = os.path.join(root, folder(m.home), "src", rel)
        text = texts[m.name]
        if m.home != "core":
            text = paths_in(tree, m, text, to)
            os.makedirs(os.path.dirname(to), exist_ok=True)
            git(root, "mv", m.path, to)
            seeds = os.path.join(root, CORE, "proptest-regressions", rel[:-3] + ".txt")
            if os.path.exists(seeds):
                moved = os.path.join(root, folder(m.home), "proptest-regressions", rel[:-3] + ".txt")
                os.makedirs(os.path.dirname(moved), exist_ok=True)
                git(root, "mv", seeds, moved)
        if text != m.text:
            write(to, text)
        m.to = to

    # Files beside the modules that none of them names (words a module includes).
    for base, _, files in os.walk(tree.src):
        for f in files:
            p = os.path.join(base, f)
            if f == "lib.rs" and base == tree.src or os.path.realpath(p) in owned and any(m.to == p for m in tree.modules.values()):
                continue
            by = [m for m in tree.modules.values() if re.search(rf'include_(?:str|bytes)!\("[^"]*{re.escape(f)}"', m.text)]
            if by and by[0].home != "core":
                to = os.path.join(root, folder(by[0].home), "src", os.path.relpath(p, tree.src))
                os.makedirs(os.path.dirname(to), exist_ok=True)
                git(root, "mv", p, to)
            elif not by:
                say(f"nothing names {os.path.relpath(p, root)}: left where it is")

    for c in ORDER:
        for name, kids in front[c].items():
            m = tree.modules[name]
            write(os.path.join(root, folder(c), "src", os.path.relpath(m.path, tree.src)), front_text(tree, c, name, kids, front))
    for c in ORDER:
        write_lib(tree, c, front)
    outside = ""
    for part in ("tests", "examples"):
        for base, _, files in os.walk(os.path.join(root, CORE, part)):
            outside += "".join(blank(open(os.path.join(base, f)).read()) for f in files if f.endswith(".rs"))
    for c in ORDER:
        code, tests, raw = "", outside if c == "core" else "", ""
        for m in tree.modules.values():
            if m.home == c:
                raw += m.text
                last = 0
                for a, b in sorted(m.test_spans) if not m.test else [(0, len(m.code))]:
                    code += m.code[last:a]
                    tests += m.code[a:b]
                    last = max(last, b)
                code += m.code[last:]
        if c == "base":
            code += tree.lib.code
        write(os.path.join(root, folder(c), "Cargo.toml"), manifest(c, whole, code, tests, raw))
    p = os.path.join(root, "Cargo.toml")
    s = open(p).read()
    s = s.replace('"crates/guild-core", ', "".join(f'"{folder(c)}", ' for c in ORDER), 1)
    write(p, s)
    git(root, "add", "-A", "crates", "Cargo.toml")
    return notes


def write_lib(tree, crate, front):
    """A crate's lib.rs: what's below it, its modules, and its names at the
    root."""
    lib = tree.lib
    docs = re.match(r"(?://!.*\n)+", lib.text).group()
    wasm = "".join(m.group() for m in re.finditer(r'(?m)^#\[cfg\(target_arch = "wasm32"\)\]\nextern crate \w+ as \w+;\n', lib.text))
    mine = "".join(m.code for m in tree.modules.values() if m.home == crate)
    if crate != "core":
        docs = f"//! {ABOUT[crate]}\n//! A piece of guild-core, which gives all of it: see\n//! docs/design/core-crates.md.\n"
        for name in ("tokio", "verified_garbage"):
            if not uses_dep(name, mine):
                wasm = re.sub(rf"#\[cfg[^\n]*\n[^\n]* as {name};\n", "", wasm)
        out = [docs.rstrip("\n"), "", wasm.rstrip("\n")]
    else:
        out = [lib.text[: lib.code.index("pub mod")].rstrip("\n")]
    out.append("")
    for c in CRATES[crate]:
        out.append(f"pub use {ident(c)}::*;")
    # A module that two of them give, each its own: the one with more.
    if len(CRATES[crate]) > 1:
        for name in tree.modules:
            tops = [c for c in ORDER if name in front[c] and c != crate and c in SEES[crate]]
            if "::" not in name and tops and name not in front[crate]:
                out.append(f"pub use {ident(through(crate, tops[-1]))}::{name};")
    if CRATES[crate]:
        out.append("")
    for m in lib.children:
        if m.home == crate or m.name in front[crate]:
            a, b = m.spot
            out.append(lib.text[a:b].strip("\n"))
    out.append("")
    first = min(k.spot[0] for k in lib.children)
    for u in USE.finditer(lib.code):
        if u.start() < first:
            continue
        heads = {segments(p)[0] for p in split_group(u.group("path"))}
        homes = {tree.modules[h].home for h in heads if h in tree.modules}
        if lowest(homes) == crate:
            out.append(lib.text[lines_above(lib.text, u.start()) : u.end()])
    if crate == "base":
        last = max([k.spot[1] for k in lib.children] + [u.end() for u in USE.finditer(lib.code)])
        rest = lib.text[last:].strip("\n")
        if rest:
            out += ["", rest]
    write(os.path.join(tree.root, folder(crate), "src/lib.rs"), re.sub(r"\n{3,}", "\n\n", "\n".join(out)).rstrip("\n") + "\n")


# ------------------------------------------------------- core's test programs


def one_program(root):
    """tests/NAME.rs, each a program that links all of core, as modules of
    one (tests/it/main.rs), and those a branch adds later with them."""
    tests = os.path.join(root, CORE, "tests")
    main = os.path.join(tests, "it/main.rs")
    for f in sorted(os.listdir(tests)):
        # stages.rs is a third of them all: a program of its own.
        if not f.endswith(".rs") or f == "stages.rs":
            continue
        to = os.path.join(tests, "it", f)
        os.makedirs(os.path.dirname(to), exist_ok=True)
        git(root, "mv", os.path.join(tests, f), to)
        text = open(to).read()
        text = re.sub(r"(?m)^mod support;\n", "", text)
        text = re.sub(r"(?m)^use support::", "use crate::support::", text)
        text = re.sub(r'(include_(?:str|bytes)!\(")(?!\.\.)', r"\1../", text)
        write(to, text)
        seeds = os.path.join(tests, f[:-3] + ".proptest-regressions")
        if os.path.exists(seeds):
            os.makedirs(os.path.join(tests, "proptest-regressions"), exist_ok=True)
            git(root, "mv", seeds, os.path.join(tests, "proptest-regressions", f[:-3] + ".txt"))
    mods = sorted(f[:-3] for f in os.listdir(os.path.dirname(main)) if f.endswith(".rs") and f != "main.rs")
    write(main, ONE.format(mods="".join(f"mod {m};\n" for m in mods)))
    git(root, "add", "-A", tests)


ONE = """//! Core's tests on the mock network, but for stages.rs, as one program: each
//! file was one of its own that linked all of core, and sixty of them took
//! most of the time after an edit (docs/design/core-crates.md).
//! `./dev test --test NAME` runs one file's.

#[path = "../support/mod.rs"]
mod support;

{mods}"""

# --------------------------------------------------------------- one branch

MOVED = "Split-core: moved"


def tried(root, *args):
    env = {k: v for k, v in os.environ.items() if k not in ("DEVELOPER_DIR", "SDKROOT")}
    return subprocess.run(["git", "-C", root, *args], env=env, text=True, capture_output=True)


def cut_tree(root, commit, name):
    """`commit` cut, as a tree."""
    work = scratch(root, name)
    git(root, "worktree", "add", "--quiet", "--detach", work, commit)
    try:
        split(work)
        if os.path.exists(os.path.join(root, CORE, "tests/it/main.rs")):
            one_program(work)
        return git(work, "write-tree")
    finally:
        git(root, "worktree", "remove", "--force", work)


def scratch(root, name):
    base = os.environ.get("SPLIT_SCRATCH") or os.path.join(os.path.dirname(git(root, "rev-parse", "--path-format=absolute", "--git-common-dir")), "../sg-wt/.carry")
    return os.path.join(os.path.realpath(base), name.replace("/", "-"))


def carry(root, branch, go_on):
    """`branch`, made before the split, merged onto the split: its own files
    are cut as main's were, and what it changed since is merged on top."""
    name = branch.removeprefix("wt/").replace("/", "-")
    work, out = scratch(root, name), f"split/{name}"
    onto = git(root, "rev-parse", "HEAD")
    moved = git(root, "log", "--format=%H", f"--grep=^{MOVED}$", "-1")
    if not moved:
        raise SystemExit("HEAD here has no commit of the move: run this in a tree that has the split")
    before = git(root, "rev-parse", moved + "^")
    theirs = tried(root, "rev-parse", "--verify", "--quiet", branch + "^{commit}").stdout.strip()
    if not theirs:
        raise SystemExit(f"no branch {branch}")
    if go_on:
        if git(work, "status", "--porcelain"):
            raise SystemExit(f"{work} has changes that aren't committed")
    else:
        if os.path.exists(work):
            raise SystemExit(f"{work} is there from another try: git worktree remove --force it first")
        git(root, "worktree", "add", "--quiet", "--detach", work, theirs)
        # First with the small changes made before the move, as files were.
        r = tried(work, "-c", "merge.conflictStyle=diff3", "merge", "--no-edit", "--quiet", before)
        if r.returncode:
            # Main went on since the branch began: that's no matter of the split.
            main = git(root, "merge-base", before, "main")
            plain = tried(root, "merge-tree", "--write-tree", "--name-only", "--no-messages", theirs, main).stdout.split()[1:]
            clashes(work, branch, f"""Solve these in {work}, commit, and run this with --continue. Or in the branch's own worktree:
remove {work}, `git merge {before[:12]}` there (the last commit before the move), solve, commit, and carry it again.""", plain)
    whole = git(work, "rev-parse", "HEAD")
    say(f"{branch}: with the small changes, {whole[:8]}")
    # Then cut: what the two cut trees differ in is the branch's own work.
    mine = cut_tree(root, whole, name + "-cut")
    base = cut_tree(root, before, name + "-base")
    commit = lambda tree, about: git(root, "commit-tree", tree, "-m", about, "-p", before)
    git(work, "checkout", "--quiet", "-B", out, onto)
    r = tried(work, "-c", "merge.renameLimit=0", "-c", "merge.conflictStyle=diff3", "merge-recursive", "--find-renames=40", commit(base, "cut"), "--", "HEAD", commit(mine, branch))
    write(git(work, "rev-parse", "--path-format=absolute", "--git-path", "MERGE_HEAD"), theirs + "\n")
    write(git(work, "rev-parse", "--path-format=absolute", "--git-path", "MERGE_MSG"), f"Carry {branch} over the split of core\n")
    if r.returncode:
        clashes(work, branch, f"Solve these in {work} and commit: the merge is under way there, on {out}.")
    git(work, "add", "-A")
    git(work, "commit", "--quiet", "--no-edit")
    git(root, "worktree", "remove", "--force", work)
    print(f"{out} is {branch} on the split: {git(root, 'rev-parse', '--short', out)}")


def clashes(work, branch, then, plain=()):
    for line in git(work, "status", "--porcelain").splitlines():
        if line[:2] in ("DD", "AU", "UD", "UA", "DU", "AA", "UU"):
            how = {"UU": "both changed it", "AA": "both added it"}.get(line[:2], "one moved or removed it")
            print(f"clash: {line[3:]} ({how}{', with main itself' if line[3:] in plain else ''})")
    raise SystemExit(then)


def main():
    args = sys.argv[1:]
    root = git(os.getcwd(), "rev-parse", "--show-toplevel")
    if args[:1] == ["split"]:
        notes = split(root, "--dry" in args)
        if any(n.startswith("STUCK") for n in notes):
            sys.exit(1)
    elif args[:1] == ["tests"]:
        one_program(root)
    elif args[:1] == ["carry"] and len(args) > 1:
        carry(root, args[-1], "--continue" in args)
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main()
