"""Tests for changed.py, on this repo's own sources: python3 -I scripts/test_changed.py
(./dev test-all runs them in its core group)."""

import os
import re
import sys
import tempfile
import types
import unittest
import unittest.mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import changed  # noqa: E402

TREE = changed.Tree()


def reached(*files):
    plan = changed.Plan(TREE)
    for f in files:
        plan.add(f)
    return dict((line.split("\t") + [None])[:2] for line in plan.lines())


class ChangedTest(unittest.TestCase):
    def test_the_groups_are_test_alls(self):
        """The crates listed here are the ones scripts/test-all.sh tests."""
        text = changed.read(os.path.join(changed.ROOT, "scripts/test-all.sh"))
        for group, crates in changed.GROUPS.items():
            line = next(l for l in text.splitlines() if l.strip().startswith(f"{group}_args="))
            self.assertEqual(re.findall(r"-p ([\w-]+)", line), crates)

    def test_every_crate_has_a_group_or_says_so(self):
        """A new crate is tested by some group, or is known not to be."""
        self.assertEqual(set(TREE.dir) - {c for g in changed.GROUPS.values() for c in g}, {"guild-calls", "web-tokio", "web-tests"})

    def test_core_reaches_everything_on_it(self):
        r = reached("crates/guild-core/src/client.rs")
        self.assertEqual(set(r), {"core", "desktop", "mobile", "flutter"})
        self.assertNotIn("guild-log", r["core"])

    def test_a_piece_of_core_reaches_what_is_built_on_it(self):
        r = reached("crates/guild-core-friends/src/friend_map/gates.rs")
        self.assertEqual(set(r), {"core", "desktop", "mobile", "flutter"})
        self.assertIn("package(=guild-core-friends)", r["core"])
        self.assertIn("package(=guild-core)", r["core"])
        for other in ("base", "screens", "engine"):
            self.assertNotIn(f"package(=guild-core-{other})", r["core"])
        self.assertIn("package(=guild-core-friends)", reached("crates/guild-core-base/src/ids.rs")["core"])

    def test_an_app_reaches_itself(self):
        self.assertEqual(reached("apps/desktop/src/main.rs"), {"desktop": "package(=guild-desktop)"})
        self.assertEqual(reached("mobile/rust/guild-presage/src/lib.rs"), {"mobile": None})
        self.assertEqual(reached("third_party/presage/presage/src/lib.rs"), {"mobile": None})

    def test_one_test_file(self):
        self.assertEqual(reached("crates/guild-core/tests/it/stories.rs"),
                         {"core": "(package(=guild-core) & binary(=it) & test(/^stories::/))"})
        # A crate's test that is a program of its own.
        self.assertEqual(reached("crates/guild-signalcli/tests/joining.rs"),
                         {"core": "(package(=guild-signalcli) & binary(=joining))"})
        self.assertEqual(reached("crates/guild-core/tests/stages.rs"),
                         {"core": "(package(=guild-core) & binary(=stages))"})
        # What they all share: all of them.
        for shared in ("support/mod.rs", "it/main.rs"):
            self.assertIn("package(=guild-core)", reached(f"crates/guild-core/tests/{shared}")["core"].split(" + "))
        # With its crate changed too, all of it.
        self.assertIn("package(=guild-core) +", reached("crates/guild-core/tests/it/stories.rs", "crates/guild-core/src/lib.rs")["core"])
        self.assertIn("package(=guild-core) +", reached("crates/guild-core/src/lib.rs", "crates/guild-core/tests/it/stories.rs")["core"])

    def test_files_read_across_crates(self):
        # core's vectors, by the desktop, guild-ffi and Dart.
        self.assertEqual(set(reached("crates/guild-core/tests/vectors/initials.json")), {"core", "desktop", "mobile", "flutter"})
        # Dart's sources, by guild-ffi's lint, the desktop's theme test and
        # core's, which tries wallpapers in every theme.
        self.assertEqual(set(reached("mobile/app/lib/home.dart")), {"mobile", "flutter"})
        self.assertEqual(set(reached("mobile/app/lib/theme.dart")), {"core", "desktop", "mobile", "flutter"})

    def test_what_only_a_mac_tests(self):
        """Found in the sources: a new one is in it by itself."""
        r = dict((line.split("\t") + [None])[:2] for line in changed.on_a_mac(TREE))
        self.assertEqual(list(r), ["core", "desktop", "mobile"])
        self.assertIsNone(r["desktop"])
        # afinfo, which reads back what we wrote; the Mac's version; where
        # the key for what's stored is.
        for test in ("(package(=guild-core-files) & test(/^voice_m4a::/))", "(package(=guild-core-files) & test(/^voice_play::tests::/))",
                     "(package(=guild-log) & test(/^device::/))"):
            self.assertIn(test, r["core"].split(" + "))
        self.assertIn("(package(=guild-ffi) & test(/^at_rest::/))", r["mobile"])
        self.assertNotIn("guild-presage", r["mobile"])

    def test_what_only_a_mac_tests_wherever_it_is(self):
        """None is in a tests/ today: the first isn't to be missed."""
        files = {"src/lib.rs": "", "src/main.rs": "MAC", "src/a/mod.rs": "MAC", "src/a/b.rs": "MAC", "src/c.rs": "no",
                 "tests/stages.rs": "MAC", "tests/it/main.rs": "MAC", "tests/it/x.rs": "MAC", "tests/it/y/z.rs": "MAC", "tests/plain.rs": "no"}
        with tempfile.TemporaryDirectory() as root:
            for name, text in files.items():
                os.makedirs(os.path.dirname(os.path.join(root, "one", name)), exist_ok=True)
                with open(os.path.join(root, "one", name), "w", encoding="utf-8") as f:
                    f.write(text.replace("MAC", '#[cfg(target_os = "macos")]'))
            tree = types.SimpleNamespace(root=root, dir={"one": "one"})
            with unittest.mock.patch.object(changed, "GROUPS", {"core": ["one"]}):
                line, = changed.on_a_mac(tree)
        self.assertEqual(set(line.split("\t")[1].split(" + ")), {
            "(package(=one))", "(package(=one) & test(/^a::/))", "(package(=one) & test(/^a::b::/))",
            "(package(=one) & binary(=stages))", "(package(=one) & binary(=it))",
            "(package(=one) & binary(=it) & test(/^x::/))", "(package(=one) & binary(=it) & test(/^y::z::/))"})

    def test_what_nobody_tests_and_what_nobody_knows(self):
        self.assertEqual(reached("docs/design/build-disk.md", "scripts/emu.sh"), {})
        self.assertEqual(reached("scripts/gate.py"), {"core": "none()"})
        self.assertEqual(reached("scripts/public-allow.toml", ".github/workflows/tests.yml"), {"core": "none()"})
        for f in ("Cargo.lock", ".config/nextest.toml", "scripts/test-all.sh", "something/new.txt"):
            self.assertEqual(reached(f), dict.fromkeys(("core", "desktop", "mobile", "flutter")), f)
        self.assertEqual(reached("apps/desktop/Cargo.lock"), {"desktop": None})
        self.assertEqual(reached("mobile/rust/rust-toolchain"), {"mobile": None, "flutter": None})


if __name__ == "__main__":
    unittest.main(verbosity=2)
