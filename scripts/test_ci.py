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
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# The scripts are imported here, and a checkout stays as it is.
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.join(ROOT, "scripts"))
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
elif a[0] == "api" and a[1].endswith("/actions/runs?event=push&per_page=100"):
    print(json.dumps({"workflow_runs": said.get("all", [])}))
elif a[0] == "api" and a[1].endswith("/artifacts"):
    print(json.dumps({"artifacts": said.get("artifacts", [])}))
elif a[0] == "api" and a[1].endswith("/zip"):
    sys.stdout.buffer.write(open(d + "/pictures.zip", "rb").read())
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
        # (build/ is where the pictures go: ignored, as it is in ours.)
        self.commit(".gitignore", "/build/\n")
        self.git("push", "-q", self.hub, "main")
        self.base = self.git("rev-parse", "main")
        for p in ("scripts/public.py", "scripts/public_pictures.py", "scripts/ci.py", "scripts/shots_against.py", WORKFLOW):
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

    def test_says_what_is_before_it(self):
        runs = [("ci/thing", "queued"), ("ci/other", "in_progress"), ("ci-shots/more", "queued"), ("ci/old", "completed")]
        with open(os.path.join(self.dir, "said.json"), "w", encoding="utf-8") as f:
            json.dump({"runs": [{"headBranch": b, "status": s} for b, s in runs]}, f)
        self.assertIn("2 before it: ci/other (in progress), ci-shots/more (queued). GitHub", self.ci("push"))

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

    def reach(self, says, code=0):
        """A stand-in for changed.py, that says which groups; in main, as
        the real one is."""
        self.git("checkout", "-q", "main")
        self.commit("scripts/changed.py", f"import sys\nopen({self.dir + '/told'!r}, 'w').write(' '.join(sys.argv[1:]))\nprint({says!r}, end='')\nsys.exit({code})\n")
        self.git("checkout", "-q", "wt/thing")
        self.git("rebase", "-q", "main")

    def message(self):
        return self.git("log", "-1", "--format=%B", "refs/heads/ci/thing", at=self.hub)

    def test_only_what_it_changes_reaches(self):
        self.reach("core\tpackage(=guild-tr)\nflutter\n")
        self.assertIn("only core, flutter", self.ci("push"))
        self.assertEqual(self.message(), "Tests: wt/thing\n\nonly: [core] [flutter]")
        # Asked of the branch's own changes, not main's.
        with open(os.path.join(self.dir, "told"), encoding="utf-8") as f:
            self.assertEqual(f.read(), "-- thing.txt")
        self.assertNotIn("only", self.ci("push", "--all"))
        self.assertEqual(self.message(), "Tests: wt/thing")

    def test_everything_when_in_doubt(self):
        self.reach("core\ndesktop\nmobile\nflutter\n")
        self.ci("push")
        self.assertEqual(self.message(), "Tests: wt/thing")
        self.reach("core\n", code=1)
        self.ci("push")
        self.assertEqual(self.message(), "Tests: wt/thing")
        # Not the commit that's here: changed.py would read other sources.
        self.reach("core\n")
        self.git("checkout", "-q", "main")
        self.ci("push", "wt/thing")
        self.assertEqual(self.message(), "Tests: wt/thing")

    def test_nothing_to_run(self):
        self.reach("")
        self.assertIn("not pushed", self.ci("push"))
        self.assertEqual(self.on_hub(), {})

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
    test_only_what_it_changes_reaches = test_everything_when_in_doubt = test_nothing_to_run = None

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
            self.assertRegex(a, r"^(run list -R l1n/sigcord (--branch ci/thing|--limit) |run view 7 -R l1n/sigcord --json jobs$|api repos/l1n/sigcord/actions/jobs/\d+/logs$)")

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

    def test_a_run_of_some_groups(self):
        """Passed is what was asked for; what GitHub skipped isn't a failure
        then, and it's said that it's not the whole suite."""
        self.reach("core\n")
        self.ci("push")
        self.commit_ = self.on_hub()["refs/heads/ci/thing"]
        jobs = [("core", "success"), ("mobile", "skipped"), ("flutter ${{ matrix.part }}/2", "skipped"), ("desktop build", "skipped"), ("desktop ${{ matrix.part }}/3", "skipped")]
        self.github([self.run_()], jobs, {0: CORE})
        out = self.ci("wait")
        self.assertIn("✓ core", out)
        self.assertIn("only core of test-all ran", out)
        self.assertNotIn("mobile", out)
        self.ci("passed", code=2)
        # One that was asked for and isn't there is no pass,
        self.reach("core\nmobile\n")
        self.ci("push")
        self.commit_ = self.on_hub()["refs/heads/ci/thing"]
        self.github([self.run_()], jobs, {0: CORE})
        self.ci("status", code=2)
        # nor is a skipped one of the whole suite.
        self.ci("push", "--all")
        self.commit_ = self.on_hub()["refs/heads/ci/thing"]
        self.github([self.run_()], jobs, {0: CORE})
        self.ci("status", code=2)

    def test_the_very_tree_that_passed(self):
        import ci
        whole = [(name, "success") for name in sorted(ci.JOBS)]
        says = lambda jobs, **run: self.github([self.run_(**run)], jobs, {i: CORE for i in range(8)})
        self.ci("passed", code=2)
        # Not with one failed, nor with a job missing.
        says([*whole[1:], ("core", "failure")], conclusion="failure")
        self.ci("status", code=1)
        says([j for j in whole if j[0] != "desktop 2/3"])
        self.ci("status")
        self.ci("passed", code=2)
        says(whole)
        self.ci("wait")
        self.assertIn("actions/runs/7", self.ci("passed"))
        # Merged, the commit is another and the tree the same; main's isn't.
        self.git("checkout", "-q", "--detach", "main")
        self.git("merge", "-q", "--no-ff", "-m", "Merge", "wt/thing")
        self.ci("passed")
        self.ci("passed", "main", code=2)
        # What isn't committed wasn't tested.
        with open(os.path.join(self.repo, "thing.txt"), "a", encoding="utf-8") as f:
            f.write("two")
        self.ci("passed", code=2)

    def test_a_run_nobody_waited_for(self):
        """Watched with gh, or from another checkout: GitHub is asked, by the
        tree, and all of the suite has to have passed."""
        import ci
        tree = self.git("rev-parse", "HEAD^{tree}")
        of_push = len(self.asked())
        whole = [(name, "success") for name in sorted(ci.JOBS)]

        def says(jobs=whole, **run):
            self.github([], jobs)
            with open(os.path.join(self.dir, "said.json"), encoding="utf-8") as f:
                said = json.load(f)
            said["all"] = [{"id": 9, "name": "Tests", "head_branch": "ci/thing", "status": "completed", "conclusion": "success", "updated_at": "2027-01-02T09:57:03Z",
                            "html_url": "https://github.com/l1n/sigcord/actions/runs/9", "head_commit": {"tree_id": tree}, **run}]
            with open(os.path.join(self.dir, "said.json"), "w", encoding="utf-8") as f:
                json.dump(said, f)

        for why, jobs, run in (
                ("none of its last runs has it", whole, {"head_commit": {"tree_id": "0" * 40}}),
                ("none of its last runs has it", whole, {"head_commit": None}),
                ("none of its last runs has it", whole, {"name": "Shots", "head_branch": "ci-shots/thing"}),
                ("none of its last runs has it", whole, {"head_branch": "main"}),
                ("still at it: https://github.com/l1n/sigcord/actions/runs/9", whole, {"status": "in_progress", "conclusion": None}),
                ("runs/9 failed", [*whole[1:], ("core", "failure")], {"conclusion": "failure"}),
                ("runs/9 never ended", [*whole[1:], ("core", "cancelled")], {"conclusion": "cancelled"}),
                # Some groups only: GitHub calls that a success.
                ("runs/9 ran only a part of it", [("core", "success"), *[(n, "skipped") for n, _ in whole if n != "core"]], {}),
                ("runs/9 ran only a part of it", [j for j in whole if j[0] != "flutter 2/2"], {})):
            says(jobs, **run)
            self.assertIn(why, self.ci("passed", code=2))
        says()
        self.assertRegex(self.ci("passed"), r"passed the whole suite for this tree on 2027-01-0\d at .*actions/runs/9")
        # Known from then on, without asking; and it was only asked.
        before = len(self.asked())
        self.ci("passed")
        self.assertEqual(len(self.asked()), before)
        for a in self.asked()[of_push:]:
            self.assertRegex(a, r"^(api repos/l1n/sigcord/actions/runs\?event=push&per_page=100|run view 9 -R l1n/sigcord --json jobs)$")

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
        import ci
        for call in (["workflow", "run", "tests.yml"], ["run", "delete", "7"], ["run", "rerun", "7"], ["api", "-X", "DELETE", "repos/x"], ["api", "repos/x", "-f", "a=b"], ["repo", "edit"]):
            with self.assertRaises(ci.Stop, msg=call):
                ci.gh(*call)


SHOTS = stamped("""##[group]Run python3 -I scripts/ci_shots.py "$RUNNER_TEMP/shots"
##[endgroup]
   Compiling guild-desktop v0.9.0
== shots: the demo built in 100s
… 3 states in 2 parts, 3 at once (4s to ask)
✓ main   2 of 2 (61s)
✗ 83*    0 of 1 (5s), exit 1
    not drawn: 83-friend-map
##[error]Process completed with exit code 1.
Post job cleanup.""")
PNG = b"\x89PNG\r\n\x1a\n and so on"


class Shots(Run):
    """./dev ci shots: asks in the commit's message, and brings the pictures
    back."""

    def setUp(self):
        Push.setUp(self)

    test_all_green = test_only_what_failed = test_still_going = test_waits_for_the_run_of_this_push = test_no_result = test_leaves_anothers_push = test_off = test_gh_only_reads = test_a_run_of_some_groups = test_the_very_tree_that_passed = test_a_run_nobody_waited_for = None

    def ask(self, *args, files, conclusion="success", code=0, expired=False, kind="Shots"):
        with zipfile.ZipFile(os.path.join(self.dir, "pictures.zip"), "w") as z:
            for name, data in files.items():
                z.writestr(name, data)
        # Its commit isn't known before the push: the stand-in says it's the
        # one a branch of the hub has.
        gh = os.path.join(self.dir, "gh")
        with open(gh, "w", encoding="utf-8") as f:
            f.write(GH.replace("json.load(open(d + \"/said.json\"))", """json.load(open(d + "/said.json"))
import subprocess
for r in said["runs"]: r["headSha"] = subprocess.run(["git", "-C", d + "/hub.git", "rev-parse", a[a.index("--branch") + 1]], capture_output=True, text=True).stdout.strip() if "--branch" in a else ""
"""))
        with open(os.path.join(self.dir, "said.json"), "w", encoding="utf-8") as f:
            json.dump({"runs": [self.run_(conclusion=conclusion, sha="x") | {"workflowName": kind}], "jobs": [{"databaseId": 0, "name": kind.lower(), "status": "completed", "conclusion": conclusion}],
                       "logs": {"0": SHOTS}, "artifacts": [{"id": 5, "name": kind.lower(), "expired": expired}]}, f)
        return self.ci(*args, code=code)

    def test_pictures_come_back(self):
        into = os.path.join(self.repo, "build/ci/thing/shots")
        os.makedirs(into)
        for f in ("01-old.png", "notes.md"):
            self.write(os.path.join(into, f), "")
        out = self.ask("shots", "wt/thing", "05-*,83*", "--lang", "en-XA", files={"05-a.png": PNG, "05-b.png": PNG}, conclusion="failure", code=1)
        self.assertIn("✓ main   2 of 2 (61s)\n✗ 83*    0 of 1", out)
        self.assertNotIn("Compiling", out)
        self.assertNotIn("##[error]", out)
        # The last run's are gone; what isn't a picture of ours stays.
        self.assertEqual(sorted(os.listdir(into)), ["05-a.png", "05-b.png", "notes.md"])
        self.assertIn(os.path.join(into, "05-a.png"), out)
        # Off GitHub, and it only read but for the branch.
        self.assertEqual(self.on_hub(), {})
        for a in self.asked():
            self.assertRegex(a, r"^(run list -R l1n/sigcord (--branch ci-shots/thing|--limit) |run view 7 -R l1n/sigcord --json jobs$|api repos/l1n/sigcord/actions/(jobs/0/logs|runs/7/artifacts|artifacts/5/zip)$)")

    def test_against_another_set(self):
        was = os.path.join(self.dir, "was")
        os.makedirs(was)
        with open(os.path.join(was, "05-a.png"), "wb") as f:
            f.write(PNG)
        out = self.ask("shots", "wt/thing", "05-*", "--against", was, files={"05-a.png": PNG, "05-b.png": PNG})
        self.assertIn("0 of 1 pictures changed\n  new: 05-b\n", out)
        self.assertIn("no folder", self.ci("shots", "wt/thing", "05-*", "--against", was + "/not", code=2))

    def test_whats_asked_is_in_the_message(self):
        self.ask("shots", "wt/thing", "05-*,83*", "--lang", "en-XA", files={}, code=0)
        with open(os.path.join(self.repo, ".git/sigcord-ci/shots/thing.json"), encoding="utf-8") as f:
            commit = json.load(f)["commit"]
        message = self.git("log", "-1", "--format=%B", commit)
        self.assertEqual(message, "Shots: wt/thing\n\nonly: 05-*,83*\nlang: en-XA")
        import ci_shots
        self.assertEqual(ci_shots.asked(message), {"only": "05-*,83*", "lang": "en-XA"})
        # The check reads it too.
        self.private(SECRET, "83-quux")
        self.assertIn("the commit's message", self.ci("shots", "wt/thing", "83-quux", code=1))
        for bad in (["wt/thing", "83*; rm -rf x"], ["wt/thing", "83*", "--lang", "x y"], ["wt/thing", "a", "b"], []):
            self.ci("shots", *bad, code=2)
        self.assertEqual(self.on_hub(), {})

    def test_the_phones(self):
        out = self.ask("shots", "--phone", "wt/thing", "members,call", "--lang", "en-XA", "--size", "small", "--text", "2", "--theme", "light", files={"members.png": PNG})
        # Apart from the desktop's.
        self.assertIn(os.path.join(self.repo, "build/ci/thing/phone/members.png"), out)
        self.assertFalse(os.path.exists(os.path.join(self.repo, "build/ci/thing/shots")))
        with open(os.path.join(self.repo, ".git/sigcord-ci/shots/thing.json"), encoding="utf-8") as f:
            message = self.git("log", "-1", "--format=%B", json.load(f)["commit"])
        self.assertEqual(message, "Shots: wt/thing\n\nphone: members,call\nlang: en-XA\nsize: small\ntext: 2\ntheme: light")
        import ci_shots
        self.assertEqual(ci_shots.asked(message), {"phone": "members,call", "lang": "en-XA", "size": "small", "text": "2", "theme": "light"})
        for bad in (["wt/thing", "83*"], ["wt/thing", "all", "--size", "big"], ["wt/thing", "--theme", "light"]):
            self.ci("shots", "--phone", *bad, code=2)
        # The desktop's have none of those.
        self.ci("shots", "wt/thing", "83*", "--size", "small", code=2)

    def test_the_job_that_had_nothing_to_do(self):
        # GitHub lists the other one of the two as skipped.
        self.ask("shots", "--phone", "wt/thing", "call", files={"call.png": PNG})
        with open(os.path.join(self.dir, "said.json"), encoding="utf-8") as f:
            said = json.load(f)
        said["jobs"] = [{"databaseId": 1, "name": "shots", "status": "completed", "conclusion": "skipped"}, said["jobs"][0] | {"name": "phone"}]
        with open(os.path.join(self.dir, "said.json"), "w", encoding="utf-8") as f:
            json.dump(said, f)
        self.ci("shots", "--phone", "wt/thing", "call")

    def test_only_pictures_are_taken(self):
        odd = {"../05-up.png": PNG, "a/05-in.png": PNG, "05-not.png": b"#!/bin/sh", "05-run.sh": b"#!/bin/sh", ".05-dot.png": PNG, "05-good.png": PNG}
        out = self.ask("shots", "wt/thing", "05-*", files=odd)
        self.assertEqual(os.listdir(os.path.join(self.repo, "build/ci/thing/shots")), ["05-good.png"])
        self.assertEqual(out.count("left out"), 5)
        self.assertFalse(os.path.exists(os.path.join(self.repo, "build/ci/thing/05-up.png")))

    def test_gone_after_a_day(self):
        self.assertIn("keeps them for a day", self.ask("shots", "wt/thing", "05-*", files={}, expired=True))

    def write(self, path, text):
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)


class OnTheRunner(unittest.TestCase):
    """scripts/ci_shots.py, where it needs no runner."""

    def setUp(self):
        import ci_shots
        self.shots = ci_shots

    def test_who_draws_what(self):
        # As shots.rs has them: a part kept apart draws on a demo of its own.
        apart, but = self.shots.apart()
        self.assertIn("83", apart)
        self.assertIn("14", apart)
        self.assertEqual(self.shots.parts(["05-a", "83-b", "15-c", "14-of-the-main-flow", "14a-f", "15rtl-d", "83a-e"], apart, but), [("", ["05-a", "15-c", "14-of-the-main-flow"]), ("14", ["14a-f"]), ("15rtl", ["15rtl-d"]), ("83", ["83-b", "83a-e"])])

    def test_room_and_sound(self):
        """Two things that went wrong only on a runner: a window bigger than
        its display can't be read back, and sound that takes no time ends a
        video as it begins."""
        with open(os.path.join(self.shots.DESK, "src/shots.rs"), encoding="utf-8") as f:
            sizes = re.findall(r"resize\(size\(px\((\d+)\.0?\), px\((\d+)\.0?\)\)\)", f.read())
        self.assertTrue(sizes)
        biggest = self.shots.SCREENS["83"]
        for size in sizes:
            for side, room, first in zip(size, biggest, self.shots.SCREEN):
                # It grows from where it stood, in the middle.
                self.assertLessEqual((room - first) // 2 + int(side), room)
        self.assertLessEqual(set(self.shots.SOUND), set(self.shots.apart()[0]))

    def test_says_what_went_wrong(self):
        log = "2027-01-01T00:00:00Z ERROR guild_desktop::shots: SGSHOT waited 30 s for the map: it never came\n2027-01-01T00:00:00Z ERROR guild_desktop::shots: SGSHOT not rendered, 83zz-map: no room\n2027-01-01T00:00:00Z ERROR guild_desktop::shots::tries: SGTRY FAIL 10: a key: nothing\n2027-01-01T00:00:00Z ERROR guild_desktop::shots: SGCUT 82-ring: Button \"Accept\" 20 px past the right\nINFO guild_desktop::shots: SGSHOT rendered all 3 state(s)"
        self.assertEqual(self.shots.WRONG.findall(log), ["SGSHOT waited 30 s for the map: it never came", "SGSHOT not rendered, 83zz-map: no room", "SGTRY FAIL 10: a key: nothing", 'SGCUT 82-ring: Button "Accept" 20 px past the right'])

    def test_builds_what_the_tests_do(self):
        # Other crates or features would build the cache's work again.
        with open(os.path.join(ROOT, "scripts/test-all.sh"), encoding="utf-8") as f:
            args = re.search(r"^desktop_args=\((.*)\)$", f.read(), re.M)[1].split()
        self.assertEqual(self.shots.BUILD[3:], args)

    def test_the_states_as_the_demo_reads_them(self):
        names = ["04-memes", "04a-quote-jump", "15md-post", "29-polls", "29a-polls-closed"]
        for only, got in {"04*": names[:2], "04-memes": names[:1], "04a": names[1:2], "29": names[3:], "polls,15md*": names[2:], "*": names, "nothing": []}.items():
            self.assertEqual(self.shots.pick(only, names), got, only)
        # shots.rs widens what has no * or ? in it, so to have none drawn
        # takes one that has, and that no name fits.
        self.assertIn(self.shots.NONE, ("?", "??"))
        self.assertEqual(self.shots.pick(self.shots.NONE, names), [])
        with open(os.path.join(self.shots.DESK, "src/shots.rs"), encoding="utf-8") as f:
            self.assertIn("match g.contains(['*', '?'])", f.read())

    def test_refuses_what_isnt_states(self):
        for message in ("only: $(id)", "only: 83*\nlang: a b", "only: ", "phone: a b", "phone: call\nsize: 1x1;id", "phone: call\ntheme: ../x"):
            with self.assertRaises(SystemExit, msg=message):
                self.shots.asked(message)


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
        # Two at once, as unittest prints them: why, of both, and not the
        # many that passed.
        many = "".join(f"print('test_{i} ... ok')\n" for i in range(300))
        for t in ("test_gate", "test_ci"):
            self.write(f"scripts/{t}.py", many + f"print('=' * 70 + '\\nFAIL: test_why\\n{t} is stuck'); raise SystemExit(1)")
        out = self.run_all()
        self.assertIn("test_gate is stuck", out)
        self.assertIn("test_ci is stuck", out)
        self.assertNotIn("... ok", out)

    def test_a_test_that_failed(self):
        self.write("nextest", NEXTEST % (2, 1, "        FAIL [   0.1s] a::test\n    left: 1, right: 2\n"))
        out = self.run_all()
        self.assertIn("a::test\n    left: 1, right: 2\n", out)
        self.assertNotIn("scripts/", out.split("━━━")[1])


class Workflow(unittest.TestCase):
    """What the workflows may and mustn't do (docs/design/ci.md)."""

    # Each file, and the branches ./dev ci makes that it runs on.
    ON = {"tests.yml": "ci/**", "shots.yml": "ci-shots/**"}

    def text(self, name):
        with open(os.path.join(ROOT, ".github/workflows", name), encoding="utf-8") as f:
            return re.sub(r"^ *#.*\n", "", f.read(), flags=re.M)

    def test_when_and_with_what_rights(self):
        self.assertEqual(sorted(os.listdir(os.path.join(ROOT, ".github/workflows"))), sorted(self.ON))
        self.assertEqual(os.listdir(os.path.join(ROOT, ".github")), ["workflows"])
        for name, branches in self.ON.items():
            text = self.text(name)
            # By hand too, the tests: on main, which fills the caches.
            by_hand = "  workflow_dispatch:\n" if name == "tests.yml" else ""
            self.assertIn(f'\non:\n  push:\n    branches: ["{branches}"]\n{by_hand}\npermissions:\n  contents: read\n\n', text)
            self.assertEqual(len(re.findall("permissions", text)), 1)
            for word in ("pull_request", "secrets", "self-hosted", "github.token", "GITHUB_TOKEN", "write", "printenv", "toJ" + "SON"):
                self.assertNotIn(word, text, f"{name}: {word}")
            self.assertEqual(text.count("persist-credentials: false"), text.count("actions/checkout" + AT))
            self.assertEqual(text.count("timeout-minutes:"), text.count("runs-on:"))
            # What a run hands back is kept for a day, no longer.
            self.assertEqual(text.count("retention-days: 1\n"), text.count("actions/upload-artifact" + AT))

    def test_actions_by_commit(self):
        for name in self.ON:
            uses = re.findall(r"uses: (.*)", self.text(name))
            self.assertTrue(uses)
            for u in uses:
                self.assertRegex(u, r"^actions/[a-z/-]+@[0-9a-f]{40} # v\d+\.\d+\.\d+$")

    def test_one_job_a_push_of_pictures(self):
        text = self.text("shots.yml")
        self.assertEqual(re.findall(r"^  (\w+):\n    if: (.*)$", text.split("\njobs:\n")[1], re.M),
                         [("shots", "${{ !contains(github.event.head_commit.message, 'phone:') }}"), ("phone", "${{ contains(github.event.head_commit.message, 'phone:') }}")])
        # A message anyone could have written is only ever compared.
        self.assertEqual(text.count("github.event"), 2)

    def test_ci_knows_them(self):
        import ci
        self.assertEqual(sorted((f"{ref}/**", title) for ref, title in ci.KINDS.values()),
                         sorted((on, re.search(r"^name: (.*)$", self.text(name), re.M)[1]) for name, on in self.ON.items()))
        # One env for all: a cache is found by it.
        env = [re.search(r"^env:\n((?:  .*\n)+)", self.text(name), re.M)[1] for name in self.ON]
        self.assertEqual(len(set(env)), 1)

    def test_every_group_and_only_known_names(self):
        text = self.text("tests.yml")
        with open(os.path.join(ROOT, "scripts/test-all.sh"), encoding="utf-8") as f:
            # Not `warm`'s, which are fewer.
            groups = max(re.findall(r"groups=\((core [a-z ]+)\)", f.read()), key=len).split()
        import ci
        self.assertEqual(sorted(groups), sorted(ci.GROUPS))
        jobs = {j.split("\n", 1)[0]: j for j in re.split(r"^  (?=[a-z-]+:\n)", text.split("\njobs:\n")[1], flags=re.M)[1:]}
        names = [re.search(r"^    name: (.*)$", j, re.M)[1] for j in jobs.values()]
        self.assertEqual(names, ["core", "mobile", "flutter ${{ matrix.part }}/2", "desktop build", "desktop ${{ matrix.part }}/3"])
        self.assertEqual(sorted({n.split()[0] for n in names}), sorted(groups))
        # The whole suite, by what ./dev ci passed looks for.
        parts = lambda n: [n.replace("${{ matrix.part }}", str(i + 1)) for i in range(int(n[-1]))] if "matrix" in n else [n]
        self.assertEqual({p for n in names for p in parts(n)}, ci.JOBS)
        # In parts: all of them, or some tests would run nowhere.
        for job, parts in (("flutter:", "[1, 2]"), ("desktop:", "[1, 2, 3]")):
            self.assertIn(f"part: {parts}\n", jobs[job])
            self.assertIn(f"SG_TEST_PART: ${{{{ matrix.part }}}}/{parts[-2]}\n", jobs[job])
        # Each runs without the line, and with its own name in it; the
        # desktop's parts go by what built them.
        for job, body in jobs.items():
            group = re.search(r"^    name: (\w+)", body, re.M)[1]
            when = re.findall(r"^    if: (.*)$", body, re.M)
            self.assertEqual(when, [] if job == "desktop:" else
                             ["${{ !contains(github.event.head_commit.message, 'only:') || contains(github.event.head_commit.message, '[%s]') }}" % group], job)
        self.assertIn("    needs: desktop-build\n", jobs["desktop:"])
        # A message anyone could have written is only ever compared.
        self.assertEqual(text.count("github.event"), 2 * 4)
        self.assertEqual(len(re.findall(r"^    if: .*github\.event", text, re.M)), 4)


class FlutterParts(unittest.TestCase):
    """scripts/flutter_parts.py: what each runner runs of Flutter's tests."""

    def part(self, which):
        r = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "scripts/flutter_parts.py"), which], capture_output=True, text=True, check=True)
        return r.stdout.split()

    def test_each_file_once(self):
        top = os.path.join(ROOT, "mobile/app")
        files = [os.path.relpath(os.path.join(d, f), top) for d, _, fs in os.walk(os.path.join(top, "test")) for f in fs if f.endswith("_test.dart")]
        self.assertGreater(len(files), 100)
        for parts in (["1/1"], ["1/2", "2/2"], ["1/3", "2/3", "3/3"]):
            self.assertEqual(sorted(f for p in parts for f in self.part(p)), sorted(files))

    def test_about_as_long_each(self):
        import flutter_parts
        one, two = (sum(map(flutter_parts.takes, self.part(p))) for p in ("1/2", "2/2"))
        self.assertLess(abs(one - two), 10)
        # A name that's gone takes time from no file.
        here = "".join(self.part("1/1"))
        self.assertEqual([n for n in flutter_parts.SLOW if f"/{n}_test.dart" not in here], [])


if __name__ == "__main__":
    unittest.main(verbosity=2)
