"""Which tests a change can affect (./dev test-changed).

Prints a line per group of ./dev test-all that needs running, "GROUP" for
all of it or "GROUP<tab>FILTER" with a nextest filter for the crates (or the
one test file) in it that can tell; on stderr, why. Nothing to run: no
lines.

What changed is git's: this branch since it left REF (default main), what
isn't committed, and new files. What a change reaches is read from the
sources each time, so nothing here goes out of date with them:

- crates by the path dependencies in their Cargo.toml, tests' and optional
  ones too (and [patch] paths, for the crates that name what's patched);
- files read across crates (a vector file, a Dart file, an asset), by the
  paths with "../" in the sources that lead to something that exists;
- a crate's own tests/NAME.rs reaches only that test binary, and
  tests/PROGRAM/NAME.rs (core's) only that module of it; the rest of its
  tests/ and examples/ only its own tests and whoever reads it.

When in doubt, more: a path nothing here knows runs everything. So does a
change to what runs the tests. It isn't the full suite, which still runs
before a merge (./dev test-all): a test can depend on what no source names.

  changed.py [--since REF] [FILE...]     FILEs instead of git's
  changed.py --mac                       what GitHub's Linux runners can't have
                                         tested, as lines of the same kind
"""

import argparse
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# The crates each group of scripts/test-all.sh tests (its -p's).
GROUPS = {
    "core": ["guild-tr", "guild-core", "guild-core-base", "guild-core-files", "guild-core-signal", "guild-core-screens", "guild-core-friends", "guild-core-calls", "guild-core-engine",
             "guild-admind", "guild-signalcli", "guild-video-reactions", "guild-log", "web-std", "web-crypto"],
    "desktop": ["guild-desktop", "guild-map", "guild-keystore"],
    "mobile": ["guild-presage", "guild-ffi"],
}
# Dart's tests load guild-ffi and call core through it (lib/pure.dart),
# with no session: Signal's side can't reach them.
FLUTTER_LIB, FLUTTER_NOT = "guild-ffi", {"guild-presage"}
# Built only with the `presage` feature, which the desktop's tests are not.
WITHOUT = {"guild-desktop": {"guild-presage", "guild-calls"}}
# What builds and runs the tests, or all of the crates.
EVERYTHING = re.compile(r"(Cargo\.toml|Cargo\.lock|rust-toolchain(\.toml)?|flake\.(nix|lock)|\.config/.*"
                        r"|scripts/(env|test-all)\.sh|scripts/changed\.py)$")
# A workspace's own settings and lockfile, and the groups built from it.
WORKSPACES = {"apps/desktop": ["desktop"], "mobile/rust": ["mobile", "flutter"]}
# No test reads these (one that does is found by its path first).
NOTHING = re.compile(r"(docs/.*|.*\.md|LICENSE|\.gitignore|\.dev\.local\.example|deploy/.*|fuzz/.*|dev|scripts/.*)$")
GATE_TESTS = re.compile(r"scripts/((gate|disk|release|store_check|play_listing|public|public_pictures|ci|ci_shots|shots_against|flutter_parts|test_gate|test_changed|test_release|test_store_check|test_play_listing|test_public|test_ci|test_shots_against|test_from_another|test_dev)\.py|public-allow\.toml|(ci-setup|ui|desktop-port|from-another)\.sh)$|dev$|\.github/.*")
SKIP_DIRS = {"target", "build", "out", ".dart_tool", ".git", "node_modules", "Pods"}
OUTWARD = re.compile(r"""["'](?:\{\})?(/?(?:[\w./-]*/)?\.\./[\w./-]+)["']""")


def read(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return f.read()


def walk(top, ext):
    for d, dirs, files in os.walk(top):
        dirs[:] = [x for x in dirs if x not in SKIP_DIRS and not x.startswith("target")]
        for f in files:
            if f.endswith(ext):
                yield os.path.join(d, f)


class Tree:
    """The repo's crates, what each is built from, and what it reads."""

    def __init__(self, root=ROOT):
        self.root = root
        self.dir = {}        # crate -> folder
        self.deps = {}       # crate -> crates by path
        self.reads = {}      # crate, or "flutter" -> paths outside it
        folders = [os.path.join(b, d) for b in ("crates", "mobile/rust") for d in sorted(self.ls(b))] + ["apps/desktop"]
        by_dir, texts, patches = {}, {}, {}
        for d in folders + ["mobile/rust"]:
            toml = os.path.join(root, d, "Cargo.toml")
            if not os.path.isfile(toml):
                continue
            text = read(toml)
            for dep, p in re.findall(r'^([\w-]+) = \{ path = "([^"]*third_party/[^"]+)"', text, re.M):
                patches[dep] = self.crate_at(d, p)
            name = re.search(r'^\[package\][^\[]*?^name = "([^"]+)"', text, re.M | re.S)
            if name:
                by_dir[d], self.dir[name[1]], texts[name[1]] = name[1], d, text.split("\n[patch.")[0]
        for name, text in texts.items():
            paths = {self.crate_at(self.dir[name], p) for p in re.findall(r'^[^#\n]*\bpath = "([^"]+)"', text, re.M)}
            self.deps[name] = {by_dir[p] for p in paths if p in by_dir} - WITHOUT.get(name, set())
            self.reads[name] = {p for dep, p in patches.items() if re.search(rf"^{re.escape(dep)} = [{{\"]", text, re.M)}
        for name, d in self.dir.items():
            self.reads[name] |= self.outward(d, ".rs", d)
        self.reads["flutter"] = self.outward("mobile/app/lib", ".dart", "mobile/app") | self.outward("mobile/app/test", ".dart", "mobile/app")

    def ls(self, d):
        try:
            return os.listdir(os.path.join(self.root, d))
        except OSError:
            return []

    @staticmethod
    def rel(base, path):
        return os.path.normpath(os.path.join(base, path.lstrip("/")))

    def crate_at(self, base, path):
        """Where a manifest's path leads, past the links in apps/desktop/repo."""
        return os.path.relpath(os.path.realpath(os.path.join(self.root, base, path)), os.path.realpath(self.root))

    def outward(self, top, ext, home):
        """Paths written with "../" under `top` that lead, from their file or
        from `home` (where its tests run), to something outside it."""
        out = set()
        for f in walk(os.path.join(self.root, top), ext):
            here = os.path.relpath(os.path.dirname(f), self.root)
            for p in OUTWARD.findall(read(f)):
                for base in (here, home):
                    r = self.rel(base, p)
                    if r != "." and not r.startswith("..") and not (r + "/").startswith(home + "/") \
                            and not (home + "/").startswith(r + "/") and os.path.exists(os.path.join(self.root, r)):
                        out.add(r)
        return out

    def users(self, crate, but=()):
        """The crate and all that are built from it."""
        seen, todo = set(), [crate]
        while todo:
            c = todo.pop()
            if c not in seen and c not in but:
                seen.add(c)
                todo += [u for u, ds in self.deps.items() if c in ds]
        return seen

    def readers(self, path):
        return {c for c, ps in self.reads.items() if any(path == p or path.startswith(p + "/") for p in ps)}


class Plan:
    def __init__(self, tree):
        self.tree = tree
        self.crates = {}      # crate -> None for all its tests, or a set of its test files: (program or None, file)
        self.flutter = False
        self.gate = False
        self.all = False
        self.whole = set()    # groups wanted whole
        self.why = []

    def crate(self, name):
        for c in self.tree.users(name):
            self.crates[c] = None
        self.flutter |= FLUTTER_LIB in self.tree.users(name, FLUTTER_NOT)

    def add(self, path):
        t = self.tree
        readers = t.readers(path)
        for r in sorted(readers):
            if r == "flutter":
                self.flutter = True
            else:
                self.crate(r)
        said = ["read by " + ", ".join(sorted(readers))] if readers else []
        home = next((c for c, d in t.dir.items() if path.startswith(d + "/")), None)
        if os.path.dirname(path) in WORKSPACES and EVERYTHING.match(os.path.basename(path)):
            self.whole |= set(WORKSPACES[os.path.dirname(path)])
            said.append(f"all of {' and '.join(WORKSPACES[os.path.dirname(path)])}")
        elif path.startswith("mobile/app/"):
            self.flutter = True
            said.append("the Flutter app")
        elif home:
            own = re.fullmatch(re.escape(t.dir[home]) + r"/tests/(?:([^/]+)/)?([^/]+)\.rs", path)
            program = own and own[1] and os.path.exists(os.path.join(t.root, t.dir[home], "tests", own[1], "main.rs"))
            if own and (program and own[2] != "main" or not own[1]) and os.path.exists(os.path.join(t.root, path)):
                if self.crates.get(home, 0) is not None:
                    self.crates.setdefault(home, set()).add((own[1], own[2]))
                said.append(f"{home}'s test {own[2]}")
            elif re.match(re.escape(t.dir[home]) + r"/(tests|examples|benches)/", path):
                self.crates[home] = None
                said.append(f"{home}'s tests")
            else:
                self.crate(home)
                said.append(home + (" and what uses it" if len(t.users(home)) > 1 else ""))
            if not any(home in g for g in GROUPS.values()):
                said.append(f"{home} itself is tested apart (./dev test-all's header says how)")
        elif GATE_TESTS.match(path):
            self.gate = True
            said.append("the scripts' own tests")
        elif EVERYTHING.match(path) or not (readers or NOTHING.match(path)):
            self.all = True
            said.append("everything")
        self.why.append(f"{path}: {'; '.join(said) or 'no test reads it'}")

    def lines(self):
        out = []
        for group, crates in GROUPS.items():
            hit = {c: self.crates[c] for c in crates if c in self.crates}
            if self.all or group in self.whole or (len(hit) == len(crates) and not any(v is not None for v in hit.values())):
                out.append(group)
            elif hit:
                out.append(group + "\t" + " + ".join(
                    f"package(={c})" if files is None else
                    " + ".join(f"(package(={c}) & binary(={p or f}){f' & test(/^{f}::/)' if p else ''})" for p, f in sorted(files, key=str))
                    for c, files in hit.items()))
            elif group == "core" and self.gate:
                out.append("core\tnone()")
        if self.all or self.flutter or "flutter" in self.whole:
            out.append("flutter")
        return out


ON_A_MAC = re.compile(r'target_(?:os = "macos"|vendor = "apple")')


def on_a_mac(tree):
    """What's left to test here when GitHub has passed all of it on Linux
    (./dev test-all --mac): the desktop app, which this Mac's is another of,
    and elsewhere the tests in the files where something is a Mac's alone."""
    out = []
    for group, crates in GROUPS.items():
        if group == "desktop":
            out.append(group)
            continue
        tests = []
        for c in crates:
            for folder in ("src", "tests"):
                top = os.path.join(tree.root, tree.dir[c], folder)
                for f in sorted(walk(top, ".rs")):
                    if ON_A_MAC.search(read(f)):
                        which = f"package(={c})"
                        at = os.path.relpath(f, top)[:-3].removesuffix("/mod").split("/")
                        # Of tests/, each file and each folder is a program.
                        if folder == "tests":
                            which += f" & binary(={at.pop(0)})"
                        if at and at not in (["lib"], ["main"]):
                            which += f" & test(/^{'::'.join(at)}::/)"
                        tests.append(f"({which})")
        out.append(f"{group}\t{' + '.join(tests) or 'none()'}")
    return out


def git(*args):
    env = {k: v for k, v in os.environ.items() if k not in ("DEVELOPER_DIR", "SDKROOT")}
    return subprocess.run(["/usr/bin/git", "-C", ROOT, *args], env=env, check=True, capture_output=True, text=True).stdout


def changed(since):
    base = git("merge-base", since, "HEAD").strip()
    # A renamed file's old place too: what read it there.
    names = git("diff", "--name-only", "--no-renames", "-z", base) + git("ls-files", "--others", "--exclude-standard", "-z")
    return sorted({f for f in names.split("\0") if f})


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--since", default="main")
    ap.add_argument("--mac", action="store_true")
    ap.add_argument("files", nargs="*")
    a = ap.parse_args()
    if a.mac:
        print("\n".join(on_a_mac(Tree())))
        return
    plan = Plan(Tree())
    for f in a.files or changed(a.since):
        plan.add(f)
    print("\n".join("  " + w for w in plan.why) or "  nothing changed", file=sys.stderr)
    for line in plan.lines():
        print(line)


if __name__ == "__main__":
    main()
