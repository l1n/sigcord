"""Tests for ci.py and the workflow: python3 -I scripts/test_ci.py
(./dev test-all runs them in its core group).

"GitHub" is a bare repository in a temporary folder and a stand-in for gh
that answers from a file and writes down what it was asked."""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
AT = "@"
WHO = "l1n <1367322+l1n" + AT + "users.noreply.github.com>"
WORKFLOW = ".github/workflows/tests.yml"
SECRET = "Wilhelmina Quux"

GH = '''#!/usr/bin/env python3
import json, os, sys
d = os.path.dirname(os.path.abspath(__file__))
a = sys.argv[1:]
open(d + "/asked", "a").write(" ".join(a) + "\\n")
said = json.load(open(d + "/said.json"))
if a[:2] == ["run", "list"]:
    runs = said["runs"]
    if len(runs) > 1 and isinstance(runs[0], list):
        json.dump(said | {"runs": runs[1:]}, open(d + "/said.json", "w"))
    print(json.dumps(runs[0] if runs and isinstance(runs[0], list) else runs))
elif a[:2] == ["run", "view"]:
    print(json.dumps({"jobs": said["jobs"]}))
elif a[0] == "api":
    sys.stdout.write(said["logs"][a[1].split("/")[-2]])
else:
    sys.exit("not a call this stand-in knows")
'''


def stamped(text):
    """As GitHub gives a job's log: a time before every line."""
    return "".join(f"2026-12-27T07:00:00.1234567Z {x}\n" for x in text.splitlines())


CORE = stamped("""##[group]Run scripts/test-all.sh "$GROUP"
##[endgroup]
test-all: core in parallel (nextest); logs in /work/x/build/logs/
✓ core       61s  (tests 40.1s) 1855 tests run: 1855 passed, 4 skipped
test-all: 61s""")
PART = stamped("""test-all: desktop in parallel (nextest); logs in /work/x/build/logs/
✗ desktop   208s  (tests 200.0s) 199 tests run: 198 passed (1 flaky), 1 failed, 2 skipped
    flaky: guild-desktop app::a_flaky_one

━━━ desktop: failures (full log: /work/x/build/logs/test-desktop.log)
        FAIL [   1.2s] guild-desktop app::a_failing_one
    left: 1, right: 2
test-all: 208s
##[error]Process completed with exit code 1.
Post job cleanup.""")
BROKEN = stamped("""##[group]Run scripts/ci-setup.sh "$GROUP"
##[endgroup]
✗ https://example.org/tool isn't the file it was
##[error]Process completed with exit code 1.
Post job cleanup.""")


class Push(unittest.TestCase):
    def setUp(self):
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.dir = os.path.realpath(t.name)
        self.repo, self.hub = os.path.join(self.dir, "repo"), os.path.join(self.dir, "hub.git")
        self.list = os.path.join(self.dir, "private.txt")
        self.private(SECRET)
        # The local identity, which must never be seen on GitHub.
        with open(os.path.join(self.dir, ".gitconfig"), "w", encoding="utf-8") as f:
            f.write(f"[user]\n name = Local Name\n email = local{AT}example.org\n[init]\n defaultBranch = main\n[push]\n followTags = true\n")
        gh = os.path.join(self.dir, "gh")
        with open(gh, "w", encoding="utf-8") as f:
            f.write(GH)
        os.chmod(gh, 0o755)
        self.env = {"HOME": self.dir, "PATH": os.environ["PATH"], "GIT_CONFIG_NOSYSTEM": "1", "SG_CI_REMOTE": self.hub, "SG_CI_GH": gh, "SG_CI_PRIVATE": self.list, "SG_CI_NAP": "0.01"}
        self.git("init", "-q", "--bare", self.hub, at=self.dir)
        self.git("init", "-q", self.repo, at=self.dir)
        # GitHub's main, then ours: with the check, its list and the workflow.
        self.commit("README", "sigcord\n")
        self.git("push", "-q", self.hub, "main")
        self.base = self.git("rev-parse", "main")
        for p in ("scripts/public.py", "scripts/public_pictures.py", "scripts/ci.py", WORKFLOW):
            os.makedirs(os.path.dirname(os.path.join(self.repo, p)), exist_ok=True)
            shutil.copy(os.path.join(ROOT, p), os.path.join(self.repo, p))
        shutil.copy(os.path.join(ROOT, "scripts/public-allow.toml"), os.path.join(self.repo, "scripts/public-allow.toml"))
        self.commit("a.txt", "")
        self.git("checkout", "-qb", "wt/thing")
        self.commit("thing.txt", "one\n", "a message nobody should see")

    def git(self, *args, at=None):
        return subprocess.run(["git", "-C", at or self.repo, *args], env=self.env, check=True, capture_output=True, text=True).stdout.strip()

    def private(self, *values):
        with open(self.list, "w", encoding="utf-8") as f:
            f.write("\n".join(values) + "\n")
        os.chmod(self.list, 0o600)

    def commit(self, path, text, message="x"):
        p = os.path.join(self.repo, path)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)
        self.git("add", "-A")
        self.git("commit", "-qm", message)
        return self.git("rev-parse", "HEAD")

    def ci(self, *args, code=0, **env):
        r = subprocess.run([sys.executable, "-I", os.path.join(self.repo, "scripts/ci.py"), *args], env=self.env | env, capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, code, r.stdout + r.stderr)
        return r.stdout + r.stderr

    def on_hub(self):
        """GitHub's branches and tags, but for main."""
        refs = dict(x.split() for x in self.git("for-each-ref", "--format=%(refname) %(objectname)", at=self.hub).splitlines())
        self.assertEqual(refs.pop("refs/heads/main"), self.base)
        return refs

    def test_one_commit_by_l1n_and_none_of_our_history(self):
        self.git("tag", "v1")
        out = self.ci("push")
        self.assertIn("ci/thing on GitHub", out)
        (ref, commit), = self.on_hub().items()
        self.assertEqual(ref, "refs/heads/ci/thing")
        self.assertEqual(self.git("log", "-1", "--format=%P|%an <%ae>|%cn <%ce>|%B|%ai", commit, at=self.hub)[:-26].strip(), f"{self.base}|{WHO}|{WHO}|Tests: wt/thing")
        self.assertTrue(self.git("log", "-1", "--format=%ai", commit).endswith("+0000"))
        self.assertEqual(self.git("rev-parse", commit + "^{tree}"), self.git("rev-parse", "wt/thing^{tree}"))
        # Every object GitHub got: that commit's and main's, no other commit.
        kinds = self.git("cat-file", "--batch-all-objects", "--batch-check=%(objecttype) %(objectname)", at=self.hub).splitlines()
        self.assertEqual({k.split()[1] for k in kinds if k.startswith("commit")}, {self.base, commit})
        self.assertFalse([k for k in kinds if k.startswith("tag")])
        # The next push takes its place, whatever it was.
        self.commit("thing.txt", "two\n")
        self.ci("push")
        (ref, again), = self.on_hub().items()
        self.assertNotEqual(again, commit)
        self.assertEqual(self.git("rev-parse", again + "^"), self.base)

    def test_what_mustnt_be_public_isnt_pushed(self):
        self.commit("notes.txt", f"for {SECRET.lower()}\n")
        out = self.ci("push", code=1)
        self.assertIn("not pushed", out)
        self.assertIn("private list, line 1", out)
        self.assertIn("notes.txt", out)
        self.assertNotIn(SECRET.lower(), out.lower())
        self.assertEqual(self.on_hub(), {})
        # Nor by a branch's name, which is public too.
        self.git("checkout", "-q", "main")
        for name in ("wt/wilhelmina-quux", "wt/Wilhelmina"):
            self.git("branch", name)
        self.private(SECRET, "wilhelmina-quux")
        self.assertNotIn("wilhelmina", self.ci("push", "wt/wilhelmina-quux", code=1).lower())
        self.assertIn("small letters", self.ci("push", "wt/Wilhelmina", code=2))
        self.assertEqual(self.on_hub(), {})

    def test_no_private_list_no_push(self):
        os.unlink(self.list)
        self.ci("push", code=1)
        self.assertEqual(self.on_hub(), {})

    def test_goes_by_mains_rules(self):
        # Its own check, its own list of what's allowed, its own workflow.
        with open(os.path.join(self.repo, "scripts/public.py"), encoding="utf-8") as f:
            check = f.read()
        self.commit("scripts/public.py", check + "\n# looser\n")
        self.assertIn("isn't main's", self.ci("push", code=2))
        self.git("reset", "-q", "--hard", "HEAD~")
        self.commit(".github/workflows/more.yml", "on: push\n")
        self.assertIn(".github isn't main's", self.ci("push", code=2))
        self.git("reset", "-q", "--hard", "HEAD~")
        self.git("branch", "-f", "main", self.base)
        self.assertIn("main has no scripts/public.py", self.ci("push", code=2))
        self.assertEqual(self.on_hub(), {})

    def test_another_branch_from_mains_checkout(self):
        self.git("checkout", "-q", "main")
        self.ci("push", "wt/thing")
        self.assertEqual(self.git("rev-parse", self.on_hub()["refs/heads/ci/thing"] + "^{tree}"), self.git("rev-parse", "wt/thing^{tree}"))

    def test_only_whats_committed(self):
        with open(os.path.join(self.repo, "thing.txt"), "a", encoding="utf-8") as f:
            f.write("more\n")
        self.assertIn("aren't committed", self.ci("push", code=2))
        self.assertEqual(self.on_hub(), {})

    def test_the_whole_tree_again_when_the_rules_change(self):
        self.assertIn("all of the tree", self.ci("push"))
        self.assertIn("what is new in the tree", self.ci("push"))
        self.private(SECRET, "Somebody Else")
        self.assertIn("all of the tree", self.ci("push"))
        # A push that's refused counts for nothing.
        self.private(SECRET, "Third Person")
        self.commit("a.txt", "third person\n")
        self.ci("push", code=1)
        self.assertIn("all of the tree", self.ci("push", code=1))

    def test_history(self):
        self.assertIn("✓ nothing", self.ci("history"))
        # In a pull request, whose branch is gone, by its name alone.
        self.git("checkout", "-qb", "pr", self.base)
        self.commit("wilhelmina quux.txt", "hello\n")
        self.git("push", "-q", self.hub, "pr:refs/pull/3/head")
        self.git("checkout", "-q", "wt/thing")
        out = self.ci("history", code=1)
        self.assertIn("private list, line 1", out)
        self.assertNotIn("quux", out.lower())


class Run(Push):
    """What GitHub says of a run, after a push."""

    def setUp(self):
        super().setUp()
        self.ci("push")
        self.commit_ = self.on_hub()["refs/heads/ci/thing"]

    # Only this class's own tests: the parent's are run once.
    test_one_commit_by_l1n_and_none_of_our_history = test_what_mustnt_be_public_isnt_pushed = None
    test_no_private_list_no_push = test_goes_by_mains_rules = test_another_branch_from_mains_checkout = test_only_whats_committed = None
    test_the_whole_tree_again_when_the_rules_change = test_history = None

    def run_(self, status="completed", conclusion="success", sha=None):
        return {"databaseId": 7, "headSha": sha or self.commit_, "workflowName": "Tests", "status": status, "conclusion": conclusion, "url": "https://github.com/l1n/sigcord/actions/runs/7"}

    def github(self, runs, jobs=(), logs={}):
        with open(os.path.join(self.dir, "said.json"), "w", encoding="utf-8") as f:
            json.dump({"runs": runs, "jobs": [{"databaseId": i, "name": n, "status": "completed" if c else "in_progress", "conclusion": c} for i, (n, c) in enumerate(jobs)], "logs": {str(k): v for k, v in logs.items()}}, f)

    def asked(self):
        with open(os.path.join(self.dir, "asked"), encoding="utf-8") as f:
            return f.read().splitlines()

    def test_all_green(self):
        self.github([self.run_()], [("core", "success"), ("desktop build", "success"), ("desktop 1/3", "success")], {0: CORE, 1: CORE.replace("core   ", "desktop"), 2: ""})
        out = self.ci("wait")
        self.assertIn("✓ core     61s  (tests 40.1s) 1855 tests run: 1855 passed, 4 skipped\n", out)
        self.assertIn("✓ desktop  build: 61s", out)
        self.assertIn("1/3: passed", out)
        self.assertNotIn("━━━", out)
        # Over: off GitHub, and what was asked of it only reads.
        self.assertEqual(self.on_hub(), {})
        for a in self.asked():
            self.assertRegex(a, r"^(run list -R l1n/sigcord --branch ci/thing |run view 7 -R l1n/sigcord --json jobs$|api repos/l1n/sigcord/actions/jobs/\d+/logs$)")

    def test_only_what_failed(self):
        self.github([self.run_(conclusion="failure")], [("core", "success"), ("desktop 1/3", "failure"), ("flutter", "failure")], {0: CORE, 1: PART, 2: BROKEN})
        out = self.ci("wait", code=1)
        self.assertIn("✗ desktop  1/3: 208s  (tests 200.0s) 199 tests run: 198 passed (1 flaky), 1 failed, 2 skipped\n    flaky: guild-desktop app::a_flaky_one\n", out)
        self.assertIn("FAIL [   1.2s] guild-desktop app::a_failing_one\n    left: 1, right: 2\n", out)
        self.assertNotIn("Post job cleanup", out)
        self.assertIn("✗ flutter  failed before its tests", out)
        self.assertIn("isn't the file it was", out)
        self.assertNotIn("2026-12-27T", out)
        # Once more, after the branch is gone; and one group's.
        self.assertIn("a_failing_one", self.ci("log", code=1))
        only = self.ci("log", "wt/thing", "flutter", code=1)
        self.assertIn("isn't the file it was", only)
        self.assertNotIn("a_failing_one", only)

    def test_still_going(self):
        self.github([self.run_("in_progress", "")], [("core", "success"), ("mobile", None)], {0: CORE})
        out = self.ci("status", code=2)
        self.assertIn("… mobile   running", out)
        self.assertEqual(list(self.on_hub()), ["refs/heads/ci/thing"])

    def test_waits_for_the_run_of_this_push(self):
        # First the last push's run, then none, then ours.
        self.github([[self.run_(sha="0" * 40, conclusion="failure")], [], [self.run_("queued", "")], [self.run_()]], [("core", "success")], {0: CORE})
        out = self.ci("wait")
        self.assertLess(out.index("hasn't started yet"), out.index("queued"))
        self.assertIn("✓ core", out)

    def test_no_result(self):
        self.github([self.run_(conclusion="cancelled")], [("core", "success"), ("mobile", "cancelled")], {0: CORE})
        self.assertIn("the run was cancelled", self.ci("wait", code=2))
        self.github([])
        self.assertIn("GitHub never started on it", self.ci("wait", "--min", "0.001", code=2))

    def test_leaves_anothers_push(self):
        self.github([self.run_()], [("core", "success")], {0: CORE})
        other = self.git("commit-tree", "-m", "other", "-p", self.base, "main^{tree}")
        self.git("push", "-qf", self.hub, f"{other}:refs/heads/ci/thing")
        self.assertIn("left as it is", self.ci("wait"))
        self.assertEqual(self.on_hub(), {"refs/heads/ci/thing": other})

    def test_off(self):
        self.ci("off")
        self.assertEqual(self.on_hub(), {})
        self.assertIn("nothing was pushed", self.ci("off", "main", code=2))

    def test_gh_only_reads(self):
        sys.path.insert(0, os.path.join(ROOT, "scripts"))
        sys.dont_write_bytecode = True
        import ci
        for call in (["workflow", "run", "tests.yml"], ["run", "delete", "7"], ["run", "rerun", "7"], ["api", "-X", "DELETE", "repos/x"], ["api", "repos/x", "-f", "a=b"], ["repo", "edit"]):
            with self.assertRaises(ci.Stop, msg=call):
                ci.gh(*call)


CARGO = """#!/bin/sh
case "$1" in
  nextest) cat "$SAID/nextest"; grep -q ' 0 failed' "$SAID/nextest" ;;
  test) [ ! -f "$SAID/lib.so" ] || { echo '{"reason": "compiler-artifact", "target": {"name": "guild_ffi"}, "profile": {"test": false}, "filenames": ["'"$SAID"'/lib.so"]}'; exit 0; }
        printf 'error: failed to run custom build command for `a-crate`\\n\\n  --- stderr\\n  protoc binary not found\\n' >&2; exit 101 ;;
esac
"""
NEXTEST = """ Nextest run ID x
     Summary [   1.000s] 3 tests run: %s passed, %s failed
%s"""


class SaysWhy(unittest.TestCase):
    """test-all's own output is all that whoever waits for GitHub sees:
    a failed group's says what failed, and nothing that didn't. The builds
    are stand-ins."""

    def setUp(self):
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.dir = os.path.realpath(t.name)
        for d in ("scripts", ".config", "mobile/app", "mobile/rust", "bin"):
            os.makedirs(os.path.join(self.dir, d))
        for f in ("test-all.sh", "env.sh"):
            shutil.copy(os.path.join(ROOT, "scripts", f), os.path.join(self.dir, "scripts", f))
        with open(os.path.join(self.dir, "scripts/test-all.sh"), encoding="utf-8") as f:
            self.scripts = re.search(r"script_tests=\((.*)\)", f.read())[1].split()
        for t in self.scripts:
            self.write(f"scripts/{t}.py", f"print('{t} is fine')")
        self.write("bin/cargo", CARGO)
        self.write("bin/cargo-nextest", "#!/bin/sh\n")
        self.write("bin/flutter", "#!/bin/sh\n[ $1 = analyze ] && echo 'No issues found! (ran in 1.0s)' || { cat \"$SAID/flutter\"; exit 1; }\n")

    def write(self, path, text):
        with open(os.path.join(self.dir, path), "w", encoding="utf-8") as f:
            f.write(text)
        os.chmod(os.path.join(self.dir, path), 0o755)

    def run_all(self, group="core", code=1):
        env = {"HOME": self.dir, "PATH": os.path.join(self.dir, "bin") + os.pathsep + os.environ["PATH"], "SG_NO_NIX": "1", "SAID": self.dir}
        r = subprocess.run(["bash", os.path.join(self.dir, "scripts/test-all.sh"), group], env=env, capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, code, r.stdout + r.stderr)
        return r.stdout

    def test_guild_ffi_that_didnt_build(self):
        out = self.run_all("flutter")
        self.assertRegex(out, r"✗ flutter .*analyze: No issues found; test: not run, guild-ffi for the host didn't build\n")
        self.assertIn("error: failed to run custom build command", out)
        self.assertIn("protoc binary not found", out)

    def test_a_flutter_test_that_failed(self):
        self.write("lib.so", "")
        self.write("flutter", """00:01 +1: a_test.dart: this one is fine
══╡ EXCEPTION CAUGHT BY RENDERING LIBRARY ╞═════
A RenderFlex overflowed by 2.8 pixels on the right.
#0      somewhere (package:flutter/src/a.dart:1:1)
════════════════════════════════════════════════
00:02 +1 -1: a_test.dart: this one isn't [E]
  Test failed. See exception logs above.
00:02 +2 -1: a_test.dart: another that is fine
""")
        out = self.run_all("flutter")
        self.assertIn("test: 2 passed, 1 failed", out)
        self.assertIn("RENDERING LIBRARY ╞═════\nA RenderFlex overflowed by 2.8 pixels on the right.\n═", out)
        self.assertIn("this one isn't [E]\n  Test failed", out)
        for x in ("#0", "is fine"):
            self.assertNotIn(x, out)

    def test_a_script_that_failed(self):
        self.write("nextest", NEXTEST % (3, 0, ""))
        self.assertIn("✓ core", self.run_all(code=0))
        self.write("scripts/test_gate.py", "print('the gate is stuck'); raise SystemExit(1)")
        out = self.run_all()
        self.assertRegex(out, r"✗ core .* 3 tests run: 3 passed, 0 failed; scripts/test_gate.py failed\n")
        self.assertIn("the gate is stuck", out)
        self.assertNotIn("is fine", out)

    def test_a_test_that_failed(self):
        self.write("nextest", NEXTEST % (2, 1, "        FAIL [   0.1s] a::test\n    left: 1, right: 2\n"))
        out = self.run_all()
        self.assertIn("a::test\n    left: 1, right: 2\n", out)
        self.assertNotIn("scripts/", out.split("━━━")[1])


class Workflow(unittest.TestCase):
    """What the workflow may and mustn't do (docs/design/ci.md)."""

    def setUp(self):
        with open(os.path.join(ROOT, WORKFLOW), encoding="utf-8") as f:
            self.text = re.sub(r"^ *#.*\n", "", f.read(), flags=re.M)

    def test_when_and_with_what_rights(self):
        self.assertIn('\non:\n  push:\n    branches: ["ci/**"]\n  workflow_dispatch:\n\npermissions:\n  contents: read\n\n', self.text)
        self.assertEqual(len(re.findall("permissions", self.text)), 1)
        for word in ("pull_request", "secrets", "self-hosted", "github.token", "GITHUB_TOKEN", "write", "printenv", "toJ" + "SON"):
            self.assertNotIn(word, self.text, word)
        self.assertEqual(self.text.count("persist-credentials: false"), self.text.count("actions/checkout" + AT))
        self.assertEqual(self.text.count("timeout-minutes:"), self.text.count("runs-on:"))
        self.assertEqual(os.listdir(os.path.join(ROOT, ".github/workflows")), ["tests.yml"])

    def test_actions_by_commit(self):
        uses = re.findall(r"uses: (.*)", self.text)
        self.assertTrue(uses)
        for u in uses:
            self.assertRegex(u, r"^actions/[a-z/-]+@[0-9a-f]{40} # v\d+\.\d+\.\d+$")

    def test_every_group_and_only_known_names(self):
        with open(os.path.join(ROOT, "scripts/test-all.sh"), encoding="utf-8") as f:
            groups = re.search(r"groups=\((core [a-z ]+)\)", f.read())[1].split()
        matrix = re.findall(r"- \{ group: (\w+)", self.text)
        jobs = re.findall(r"^    name: (.*)$", self.text, re.M)
        self.assertEqual(jobs, ["${{ matrix.group }}", "desktop build", "desktop ${{ matrix.part }}/3"])
        self.assertEqual(sorted([*matrix, "desktop"]), sorted(groups))
        self.assertIn("part: [1, 2, 3]", self.text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
