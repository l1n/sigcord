#!/usr/bin/env python3
"""./dev ci: the full tests on GitHub's free runners (docs/design/ci.md).

  push [BRANCH]          checks the branch's last commit (default: this
                         checkout's branch) with scripts/public.py, then makes
                         its tree ci/NAME on GitHub, in place of the last one.
                         Everyone can read that branch
  status [BRANCH]        a line per group, as test-all prints them
  wait [BRANCH] [--min M]
                         waits for the run (default: at most 120 min), prints
                         the same and what failed, and takes ci/NAME off GitHub
  log [BRANCH] [GROUP]   the failed groups' output (or GROUP's), once more
  off [BRANCH]           takes ci/NAME off GitHub now: a push nobody waited for
  history                the private list, looked for in everything ever public:
                         run it before a release (public.py --history)

What's pushed is one commit on top of GitHub's main: the branch's tree, by
"l1n", with the message "Tests: BRANCH" and nothing else of our history. The
check runs in the same process on that same tree, just before the push, and
nothing skips it. It goes by main's rules: this checkout's check, the list of
what's allowed and the workflow must be main's, so a branch that changes them
is merged first.

status, wait and log exit 0 if every group passed, 1 if one failed, 2 if
there's no result (no run yet, cancelled, out of time). They only read from
GitHub (gh), but for `wait` taking the branch off at the end. Off doesn't
mean gone: whoever has the commit's id can still read it.

SG_CI_REMOTE, SG_CI_GH, SG_CI_PRIVATE and SG_CI_NAP are stand-ins for the
tests (scripts/test_ci.py), which never reach GitHub."""

import hashlib
import json
import os
import re
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import public  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SLUG = "l1n/sigcord"
REMOTE = os.environ.get("SG_CI_REMOTE", f"git@github.com:{SLUG}.git")
WHO, MAIL = "l1n", "1367322+l1n@users.noreply.github.com"
MAIN = "refs/heads/main"
PUBLIC = "refs/sigcord/public/heads/main"
WORKFLOW = ".github/workflows/tests.yml"
# What decides what may be public, and what runs with it: main's, always.
RULES = ["scripts/public.py", "scripts/public_pictures.py", "scripts/ci.py"]
# How often to ask GitHub, in seconds.
NAP = float(os.environ.get("SG_CI_NAP", "30"))


class Stop(Exception):
    """What to say, and the exit code."""

    def __init__(self, text, code=2):
        super().__init__(text)
        self.code = code


def git(*args, **more):
    env = {k: v for k, v in os.environ.items() if k not in ("DEVELOPER_DIR", "SDKROOT")}
    env.update(more.pop("env", {}))
    env["GIT_NO_REPLACE_OBJECTS"] = "1"
    r = subprocess.run(["git", "-C", ROOT, *args], env=env, capture_output=True, text=True, **more)
    if r.returncode:
        raise Stop(f"git {next(a for a in args if not a.startswith('-') and '=' not in a)}: {r.stderr.strip() or 'failed'}")
    return r.stdout.strip()


def gh(*args):
    """Reads from GitHub: what may be asked is here, and none of it writes."""
    if args[0] not in ("run", "api") or args[0] == "run" and args[1] not in ("list", "view") or args[0] == "api" and any(a.startswith("-") for a in args):
        raise Stop(f"gh {args[0]} isn't one of the calls that only read")
    for left in (3, 2, 1, 0):
        r = subprocess.run([os.environ.get("SG_CI_GH", "gh"), *args], capture_output=True, text=True, errors="replace")
        if r.returncode == 0:
            return r.stdout
        if left:
            time.sleep(min(NAP, 10))
    raise Stop(f"gh {args[0]} {args[1]}: {r.stderr.strip()[:300]}")


# --- names and records ---------------------------------------------------------

def branch_of(args):
    """The branch named, or this checkout's."""
    if args:
        return args[0]
    return git("symbolic-ref", "--short", "HEAD")


def name_of(branch):
    name = re.sub(r"^(?:wt|ci)/", "", branch)
    if not re.fullmatch(r"[a-z0-9][a-z0-9.-]{0,60}", name) or name.endswith((".", ".lock")) or ".." in name:
        raise Stop(f"{public.Private(private_list()).hide(branch)}: a branch's name is public too: small letters, digits, - and . only")
    return name


def private_list():
    return os.environ.get("SG_CI_PRIVATE", public.PRIVATE)


def record(name):
    """Where what was last pushed for a name is kept: in the repository's own
    folder, shared by its worktrees, never in a tree."""
    d = os.path.join(git("rev-parse", "--path-format=absolute", "--git-common-dir"), "sigcord-ci")
    os.makedirs(d, exist_ok=True)
    return os.path.join(d, name + ".json")


def load(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def save(path, what):
    new = f"{path}.{os.getpid()}"
    with open(new, "w", encoding="utf-8") as f:
        json.dump(what, f)
    os.replace(new, path)


# --- push ------------------------------------------------------------------------

def same_as_main():
    """This checkout's check is main's, and says which file isn't."""
    for path in RULES:
        with open(os.path.join(ROOT, path), "rb") as f:
            mine = f.read()
        try:
            theirs = public.git(ROOT, "show", f"{MAIN}:{path}")
        except public.Refused:
            raise Stop(f"main has no {path}: merge the branch that adds it first") from None
        if mine != theirs:
            raise Stop(f"{path} here isn't main's. Merge main into this branch, or run ./dev ci push BRANCH from the main checkout; a change to it is merged first")


def workflow_is_mains(commit):
    """A branch can't bring a workflow of its own: it'd run on GitHub as
    pushed."""
    def at(ref):
        return git("ls-tree", "-r", "--full-tree", ref, ".github")

    if not at(MAIN):
        raise Stop(f"main has no {WORKFLOW}")
    if at(commit) != at(MAIN):
        raise Stop("its .github isn't main's: merge main into the branch, or merge its change to the workflow first")


def rules_id():
    """What the whole tree was last found fit by: the check, the allow list
    and the private list."""
    h = hashlib.sha256()
    for path in (*RULES[:2], public.ALLOW):
        h.update(public.git(ROOT, "show", f"{MAIN}:{path}"))
    with open(private_list(), "rb") as f:
        h.update(f.read())
    return h.hexdigest()


def make_commit(tree, base, branch):
    """The commit people will see: that tree on GitHub's main, by l1n, now
    (in UTC, which says nothing about where), and nothing else in it."""
    message = f"Tests: {branch}"
    now = f"{int(time.time())} +0000"
    who = {"GIT_AUTHOR_NAME": WHO, "GIT_AUTHOR_EMAIL": MAIL, "GIT_AUTHOR_DATE": now, "GIT_COMMITTER_NAME": WHO, "GIT_COMMITTER_EMAIL": MAIL, "GIT_COMMITTER_DATE": now}
    commit = git("-c", "i18n.commitEncoding=UTF-8", "commit-tree", "--no-gpg-sign", tree, "-p", base, "-m", message, env=who)
    want = f"tree {tree}\nparent {base}\nauthor {WHO} <{MAIL}> {now}\ncommitter {WHO} <{MAIL}> {now}\n\n{message}\n"
    if public.git(ROOT, "cat-file", "commit", commit).decode() != want:
        raise Stop("the commit isn't as it should be: not pushed")
    return commit


def push(args):
    branch = branch_of(args)
    name = name_of(branch)
    same_as_main()
    commit = git("rev-parse", "--verify", f"refs/heads/{branch}^{{commit}}")
    if commit == git("rev-parse", "HEAD") and git("status", "--porcelain"):
        raise Stop("this checkout has changes that aren't committed, and only commits are tested: commit them first")
    workflow_is_mains(commit)
    git("fetch", "-q", "--no-tags", "--no-write-fetch-head", REMOTE, f"+{MAIN}:{PUBLIC}")
    base = git("rev-parse", PUBLIC)
    # The first time, and whenever the rules or the private list change, the
    # whole tree is looked at; else what isn't public already.
    passed = record(".checked")
    rules = rules_id()
    new = load(passed).get("rules") == rules
    # (Not the branch's name: it hasn't been looked at yet.)
    print(f"… looking through {'what is new in ' if new else 'all of '}the tree for what mustn't be public", flush=True)
    try:
        tree, n = public.check(ROOT, commit, base, MAIN, new=new, name=f"{branch} ci/{name}", message=f"Tests: {branch}", private=private_list())
    except public.Refused as e:
        raise Stop(f"not pushed. {e}", 1) from None
    except Exception as e:  # noqa: BLE001 - its text may hold a value
        raise Stop(f"not pushed: the check itself failed ({type(e).__name__})", 1) from None
    save(passed, {"rules": rules})
    ours = make_commit(tree, base, branch)
    git("-c", "push.gpgSign=false", "-c", "push.followTags=false", "push", "-q", "--no-verify", "--no-follow-tags", "--recurse-submodules=no", REMOTE, f"+{ours}:refs/heads/ci/{name}")
    save(record(name), {"commit": ours, "of": commit, "at": time.time()})
    print(f"✓ {branch} ({commit[:8]}, {n} files) is ci/{name} on GitHub\n  https://github.com/{SLUG}/actions?query=branch%3Aci%2F{name}\n  ./dev ci wait {branch}")
    return 0


# --- what GitHub says --------------------------------------------------------------

def find_run(name):
    """The run of what was last pushed: (its record, the run or None)."""
    mine = load(record(name))
    if not mine:
        raise Stop(f"nothing was pushed as ci/{name} from here")
    # Not by --workflow: GitHub knows it by its file only once it has run.
    runs = json.loads(gh("run", "list", "-R", SLUG, "--branch", f"ci/{name}", "--limit", "20", "--json", "databaseId,headSha,workflowName,status,conclusion,url"))
    return mine, next((r for r in runs if r["headSha"] == mine["commit"] and r["workflowName"] == "Tests"), None)


def jobs_of(run):
    """{group: its jobs}, a job being named "GROUP" or "GROUP part"."""
    groups = {}
    for j in json.loads(gh("run", "view", str(run["databaseId"]), "-R", SLUG, "--json", "jobs"))["jobs"]:
        groups.setdefault(j["name"].split()[0], []).append(j)
    return groups


# A log's time stamps and colours, and GitHub's own marks.
NOISE = re.compile(r"^\ufeff?\d{4}-\d\d-\d\dT[\d:.]+Z ?|\x1b\[[0-9;]*m", re.M)


def text_of(job):
    return NOISE.sub("", gh("api", f"repos/{SLUG}/actions/jobs/{job['databaseId']}/logs"))


def verdict(jobs):
    """✓ all passed, ✗ one failed, … some still going, – none of these."""
    ends = [j["conclusion"] if j["status"] == "completed" else None for j in jobs]
    if any(e in ("failure", "timed_out", "startup_failure") for e in ends):
        return "✗"
    if None in ends:
        return "…"
    return "✓" if all(e == "success" for e in ends) else "–"


def said(group, job):
    """test-all's own line for the group in a job's log, without its mark."""
    m = re.search(rf"^[✓✗] {re.escape(group)} +(\d+s  .*(?:\n    (?:flaky|leaky): .*)*)", text_of(job), re.M)
    return m[1] if m else None


def lines(groups):
    """A line per group, with test-all's words once a job is over."""
    for g, jobs in groups.items():
        parts = []
        for j in jobs:
            part = j["name"][len(g):].strip()
            if j["status"] != "completed":
                what = "waiting" if j["status"] in ("queued", "waiting", "pending") else "running"
            elif j["conclusion"] in ("success", "failure"):
                what = said(g, j) or ("passed" if j["conclusion"] == "success" else "failed before its tests: ./dev ci log")
            else:
                what = j["conclusion"].replace("_", " ")
            parts.append(f"{part}: {what}" if part else what)
        yield f"{verdict(jobs)} {g:<8} " + "\n           ".join(parts)


def failures(group, job):
    """What test-all printed of a failed group, or the end of the log when
    it never got that far."""
    text = text_of(job)
    m = re.search(rf"^━━━ {re.escape(group)}: failures.*?(?=^test-all: \d+s$|\Z)", text, re.M | re.S)
    if m:
        return m[0].rstrip()
    keep = [x for x in text.splitlines() if not x.startswith(("##[group]", "##[endgroup]", "##[debug]"))]
    errors = next((i for i, x in enumerate(keep) if x.startswith("##[error]")), len(keep))
    return f"━━━ {job['name']}: the end of its log\n" + "\n".join(keep[max(0, errors - 60):errors + 1])


def result(run, groups):
    """The exit code of a run that's over."""
    if run["conclusion"] == "success" and groups and all(verdict(j) == "✓" for j in groups.values()):
        return 0
    return 1 if any(verdict(j) == "✗" for j in groups.values()) or run["conclusion"] == "failure" else 2


def show(run, groups):
    for line in lines(groups):
        print(line)
    print(f"  {run['url']}")


def show_failures(groups, only=None):
    for g, jobs in groups.items():
        for j in jobs:
            if j["status"] == "completed" and (g == only or not only and verdict([j]) == "✗"):
                print("\n" + failures(g, j))


def status(args):
    name = name_of(branch_of(args))
    mine, run = find_run(name)
    if not run:
        raise Stop(f"ci/{name}: GitHub hasn't started on {mine['commit'][:8]} yet")
    groups = jobs_of(run)
    show(run, groups)
    if run["status"] != "completed":
        return 2
    return result(run, groups)


def take_off(name, commit):
    """Deletes ci/NAME on GitHub, if it's still the commit we pushed."""
    ref = f"refs/heads/ci/{name}"
    try:
        git("push", "-q", "--no-verify", "--no-follow-tags", f"--force-with-lease={ref}:{commit}", REMOTE, f":{ref}")
        print(f"  ci/{name} is off GitHub")
    except Stop:
        print(f"  ci/{name} on GitHub is another push's by now, or gone: left as it is")


def off(args):
    name = name_of(branch_of(args))
    mine = load(record(name))
    if not mine:
        raise Stop(f"nothing was pushed as ci/{name} from here")
    take_off(name, mine["commit"])
    return 0


def wait(args):
    most = 120
    if "--min" in args:
        i = args.index("--min")
        try:
            most = float(args[i + 1])
        except (IndexError, ValueError):
            raise Stop("--min needs a number of minutes") from None
        del args[i:i + 2]
    name = name_of(branch_of(args))
    until, told = time.monotonic() + most * 60, None
    while True:
        mine, run = find_run(name)
        if run and run["status"] == "completed":
            break
        if time.monotonic() > until:
            raise Stop(f"ci/{name}: no result after {most:g} min" + (f" ({run['url']})" if run else ": GitHub never started on it") + "; it's still on GitHub (./dev ci wait, or ./dev ci off)")
        now = f"{run['status'].replace('_', ' ')}: {run['url']}" if run else "GitHub hasn't started yet"
        if now != told:
            print(f"… ci/{name}: {now}", flush=True)
            told = now
        time.sleep(NAP)
    groups = jobs_of(run)
    show(run, groups)
    show_failures(groups)
    take_off(name, mine["commit"])
    code = result(run, groups)
    if code == 2:
        print(f"✗ no result: the run was {run['conclusion'].replace('_', ' ')}")
    return code


def log(args):
    groups = ("core", "desktop", "mobile", "flutter")
    only = args.pop() if args and args[-1] in groups else None
    name = name_of(branch_of(args))
    _, run = find_run(name)
    if not run:
        raise Stop(f"ci/{name}: no run yet")
    found = jobs_of(run)
    show_failures(found, only)
    return result(run, found) if run["status"] == "completed" else 2


def history(_):
    """Every branch and pull request GitHub shows, not main alone."""
    git("fetch", "-q", "--no-tags", "--no-write-fetch-head", "--prune", REMOTE, "+refs/heads/*:refs/sigcord/public/heads/*", "+refs/pull/*/head:refs/sigcord/public/pull/*", "+refs/tags/*:refs/sigcord/public/tags/*")
    refs = git("for-each-ref", "--format=%(refname)", "refs/sigcord/public/").split()
    try:
        allowed = public.Allowed(public.git(ROOT, "show", f"{MAIN}:{public.ALLOW}").decode())
        found, n = public.history(ROOT, refs, allowed.known, private_list())
    except public.Refused as e:
        raise Stop(f"not looked at: {e}") from None
    if found:
        print("\n".join([f"✗ {len(found)} found in {n} public objects", *("  " + f for f in found)]))
        return 1
    print(f"✓ nothing from the private list in {n} public objects ({len(refs)} refs)")
    return 0


def main(argv):
    commands = {"push": push, "status": status, "wait": wait, "log": log, "off": off, "history": history}
    if not argv or argv[0] not in commands or any(a.startswith("-") and a != "--min" for a in argv[1:]):
        print(__doc__.split("\n\n")[1])
        return 2
    try:
        return commands[argv[0]](argv[1:])
    except Stop as e:
        print(f"✗ {e}", file=sys.stderr)
        return e.code
    except public.Refused as e:
        print(f"✗ {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
