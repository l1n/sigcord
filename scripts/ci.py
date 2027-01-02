#!/usr/bin/env python3
"""./dev ci: the full tests on GitHub's free runners (docs/design/ci.md).

  push [BRANCH] [--all]  checks the branch's last commit (default: this
                         checkout's branch) with scripts/public.py, then makes
                         its tree ci/NAME on GitHub, in place of the last one.
                         Everyone can read that branch. What runs is the groups
                         the branch's changes can reach (scripts/changed.py);
                         --all: the whole suite, which a merge needs:
                         the last push before you report is push --all
  status [BRANCH]        a line per group, as test-all prints them
  wait [BRANCH] [--min M]
                         waits for the run (default: at most 120 min), prints
                         the same and what failed, and takes ci/NAME off GitHub
  log [BRANCH] [GROUP]   the failed groups' output (or GROUP's), once more
  passed [REF]           whether the whole suite passed there for exactly REF's
                         tree (default: this commit's), as `wait` saw it or, if
                         nobody waited, as GitHub says now; which run, and when
  off [BRANCH]           takes ci/NAME off GitHub now: a push nobody waited for
  shots BRANCH ['GLOB,...'] [--lang CODE] [--min M] [--against DIR]
                         the desktop's pictures (./dev shots' states) drawn on a
                         Linux runner, into build/ci/NAME/shots: pushes the
                         branch's last commit as push does, waits (default: at
                         most 60 min) and fetches. With no GLOB: waits for the
                         last ones asked for, and fetches them (again)
  shots --phone BRANCH ['NAME,...'] [--lang CODE] [--size WxH|small] [--text N]
        [--theme NAME] [--min M] [--against DIR]
                         the same with the phone app's (./dev shot --phone's
                         states, or `all`), into build/ci/NAME/phone
  history                the private list, looked for in everything ever public:
                         run it before a release (public.py --history)

What's pushed is one commit on top of GitHub's main: the branch's tree, by
"l1n", with the message "Tests: BRANCH" (and which groups to run, when they
aren't all; for pictures which ones) and nothing else of our history. The
check runs in the same process on that same tree, just before the push, and
nothing skips it. It goes by main's rules: this checkout's check, the list of
what's allowed and the workflow must be main's, so a branch that changes them
is merged first.

status, wait, log and shots exit 0 if all of it passed, 1 if not, 2 if
there's no result (no run yet, cancelled, out of time). They only read from
GitHub (gh), but for `wait` taking the branch off at the end. Off doesn't
mean gone: whoever has the commit's id can still read it.

SG_CI_REMOTE, SG_CI_GH, SG_CI_PRIVATE and SG_CI_NAP are stand-ins for the
tests (scripts/test_ci.py), which never reach GitHub."""

import hashlib
import io
import json
import os
import re
import subprocess
import sys
import time
import zipfile
from datetime import datetime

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
# The groups of scripts/test-all.sh, a job or more each.
GROUPS = ["core", "desktop", "mobile", "flutter"]
# And those jobs, in parts: the whole suite is all of them.
JOBS = {"core", "mobile", "flutter 1/2", "flutter 2/2", "desktop build", "desktop 1/3", "desktop 2/3", "desktop 3/3"}
# What can be run: the branches it goes by there, and its workflow's name.
KINDS = {"tests": ("ci", "Tests"), "shots": ("ci-shots", "Shots")}
# How often to ask GitHub, in seconds.
NAP = float(os.environ.get("SG_CI_NAP", "15"))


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


def gh(*args, raw=False):
    """Reads from GitHub: what may be asked is here, and none of it writes.
    Text, or the bytes as they came (`raw`)."""
    if args[0] not in ("run", "api") or args[0] == "run" and args[1] not in ("list", "view") or args[0] == "api" and any(a.startswith("-") for a in args):
        raise Stop(f"gh {args[0]} isn't one of the calls that only read")
    for left in (3, 2, 1, 0):
        r = subprocess.run([os.environ.get("SG_CI_GH", "gh"), *args], capture_output=True)
        if r.returncode == 0:
            return r.stdout if raw else r.stdout.decode(errors="replace").replace("\r\n", "\n")
        if left:
            time.sleep(min(NAP, 10))
    raise Stop(f"gh {args[0]} {args[1]}: {r.stderr.decode(errors='replace').strip()[:300]}")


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


def record(name, kind="tests"):
    """Where what was last pushed for a name is kept: in the repository's own
    folder, shared by its worktrees, never in a tree."""
    d = os.path.join(git("rev-parse", "--path-format=absolute", "--git-common-dir"), "sigcord-ci", *([] if kind == "tests" else [kind]))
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


def make_commit(tree, base, message):
    """The commit people will see: that tree on GitHub's main, by l1n, now
    (in UTC, which says nothing about where), and nothing else in it."""
    now = f"{int(time.time())} +0000"
    who = {"GIT_AUTHOR_NAME": WHO, "GIT_AUTHOR_EMAIL": MAIL, "GIT_AUTHOR_DATE": now, "GIT_COMMITTER_NAME": WHO, "GIT_COMMITTER_EMAIL": MAIL, "GIT_COMMITTER_DATE": now}
    commit = git("-c", "i18n.commitEncoding=UTF-8", "commit-tree", "--no-gpg-sign", tree, "-p", base, "-m", message, env=who)
    want = f"tree {tree}\nparent {base}\nauthor {WHO} <{MAIL}> {now}\ncommitter {WHO} <{MAIL}> {now}\n\n{message}\n"
    if public.git(ROOT, "cat-file", "commit", commit).decode() != want:
        raise Stop("the commit isn't as it should be: not pushed")
    return commit


def reached(commit):
    """The groups of test-all that the branch's changes can reach, by
    scripts/changed.py: a list, or None for all of them, as when in doubt.
    It reads this checkout's sources, so only for the commit that's here."""
    script = os.path.join(ROOT, "scripts/changed.py")
    if commit != git("rev-parse", "HEAD") or not os.path.exists(script):
        return None
    files = git("diff", "--name-only", "--no-renames", "-z", git("merge-base", MAIN, commit), commit).split("\0")
    files = [f for f in files if f]
    if not files:
        return None
    r = subprocess.run([sys.executable, "-I", script, "--", *files], capture_output=True, text=True)
    if r.returncode:
        return None
    groups = list(dict.fromkeys(line.split("\t")[0] for line in r.stdout.splitlines()))
    return None if set(GROUPS) <= set(groups) else groups


def push(args):
    whole = "--all" in args
    branch = branch_of([a for a in args if a != "--all"])
    only = None if whole else reached(git("rev-parse", "--verify", f"refs/heads/{branch}^{{commit}}"))
    if only == []:
        print(f"nothing that {public.Private(private_list()).hide(branch)} changes is read by a test: not pushed (--all runs them all the same)")
        return 0
    send(branch, "tests", f"only: {' '.join(f'[{g}]' for g in only)}" if only else "", only=only)
    print(f"  ./dev ci wait {branch}")
    if only:
        print(f"  only {', '.join(only)} of test-all: what it changes reaches no more. GitHub will call that a success too;"
              "\n  ./dev ci status says what ran. The last push before you report is the whole suite: ./dev ci push --all")
    return 0


def send(branch, kind, asked="", **more):
    """Checks the branch's last commit and makes it the kind's branch on
    GitHub, which starts its run. What's `asked` of the run is in the
    commit's message, since a run has nothing else from here to go by; its
    workflow reads it there."""
    name = name_of(branch)
    ref, title = KINDS[kind]
    ref, message = f"{ref}/{name}", f"{title}: {branch}" + (f"\n\n{asked}" if asked else "")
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
        tree, n = public.check(ROOT, commit, base, MAIN, new=new, name=f"{branch} {ref}", message=message, private=private_list())
    except public.Refused as e:
        raise Stop(f"not pushed. {e}", 1) from None
    except Exception as e:  # noqa: BLE001 - its text may hold a value
        raise Stop(f"not pushed: the check itself failed ({type(e).__name__})", 1) from None
    save(passed, {"rules": rules})
    ours = make_commit(tree, base, message)
    git("-c", "push.gpgSign=false", "-c", "push.followTags=false", "push", "-q", "--no-verify", "--no-follow-tags", "--recurse-submodules=no", REMOTE, f"+{ours}:refs/heads/{ref}")
    save(record(name, kind), {"commit": ours, "of": commit, "tree": tree, "at": time.time(), **more})
    print(f"✓ {branch} ({commit[:8]}, {n} files) is {ref} on GitHub\n  https://github.com/{SLUG}/actions?query=branch%3A{ref.replace('/', '%2F')}", flush=True)
    in_line(ref)


def in_line(ref):
    """Says what of ours GitHub has in hand already: it runs only so many jobs
    at once, and a release once waited behind four branches that could."""
    try:
        runs = json.loads(gh("run", "list", "-R", SLUG, "--limit", "30", "--json", "headBranch,status"))
    except Stop:
        return  # it's pushed all the same
    ahead = [f"{r['headBranch']} ({r['status'].replace('_', ' ')})" for r in runs if r["status"] != "completed" and r["headBranch"] != ref]
    if ahead:
        print(f"  {len(ahead)} before it: {', '.join(ahead)}. GitHub runs only so many of our jobs at once", flush=True)


# --- what GitHub says --------------------------------------------------------------

def find_run(name, kind="tests"):
    """The run of what was last pushed: (its record, the run or None)."""
    ref, title = KINDS[kind]
    mine = load(record(name, kind))
    if not mine:
        raise Stop(f"nothing was pushed as {ref}/{name} from here")
    # Not by --workflow: GitHub knows it by its file only once it has run.
    runs = json.loads(gh("run", "list", "-R", SLUG, "--branch", f"{ref}/{name}", "--limit", "20", "--json", "databaseId,headSha,workflowName,status,conclusion,url"))
    return mine, next((r for r in runs if r["headSha"] == mine["commit"] and r["workflowName"] == title), None)


def jobs_of(run, only=None):
    """{group: its jobs}, a job being named "GROUP" or "GROUP part". Of a
    run of `only` some groups, those: GitHub lists the rest as skipped."""
    groups = {}
    for j in json.loads(gh("run", "view", str(run["databaseId"]), "-R", SLUG, "--json", "jobs"))["jobs"]:
        groups.setdefault(j["name"].split()[0], []).append(j)
    return {g: groups.get(g, []) for g in only} if only else groups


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
    return "✓" if ends and all(e == "success" for e in ends) else "–"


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


def whole(run, groups):
    """Whether all of test-all passed in it: no job missing or skipped."""
    return result(run, groups) == 0 and {j["name"] for jobs in groups.values() for j in jobs} >= JOBS


def know(tree, url, at):
    """Keeps that the whole suite passed for a tree, for `passed`."""
    known = load(record(".passed"))
    known[tree] = {"url": url, "at": at}
    save(record(".passed"), dict(sorted(known.items(), key=lambda x: -x[1]["at"])[:50]))
    return known[tree]


def keep(mine, run, groups):
    """The exit code of a run that's over; and its tree is kept, when the
    whole suite passed for it."""
    if not mine.get("only") and mine.get("tree") and whole(run, groups):
        know(mine["tree"], run["url"], time.time())
    return result(run, groups)


def asked_github(tree):
    """The same of a run nobody waited for, from GitHub, which has each run's
    tree. Nothing it says of a branch or a commit is gone by. Without such a
    run it's said what there is instead."""
    ref, title = KINDS["tests"]
    runs = [r for r in json.loads(gh("api", f"repos/{SLUG}/actions/runs?event=push&per_page=100"))["workflow_runs"]
            if r["name"] == title and r["head_branch"].startswith(f"{ref}/") and (r["head_commit"] or {}).get("tree_id") == tree]
    there = []
    for r in runs:
        if r["status"] != "completed":
            there.append(f"it's still at it: {r['html_url']}")
            continue
        groups = jobs_of({"databaseId": r["id"]})
        if whole(r, groups):
            return know(tree, r["html_url"], datetime.fromisoformat(r["updated_at"].replace("Z", "+00:00")).timestamp())
        code = result(r, groups)
        there.append(f"{r['html_url']} " + ("ran only a part of it" if code == 0 or r["conclusion"] == "success" else "failed" if code == 1 else "never ended"))
    waits = any(t.startswith("it's still") for t in there)
    raise Stop(f"GitHub hasn't passed the whole suite for this tree ({'; '.join(there) or 'none of its last runs has it'}): "
               + ("./dev ci wait" if waits else "./dev ci push --all, then ./dev ci wait"))


def passed(args):
    """A name or a time proves nothing: it's by the tree's own id, so what
    was tested there is what's here, to the byte."""
    ref = args[0] if args else "HEAD"
    if not args and git("status", "--porcelain"):
        raise Stop("this checkout has changes that aren't committed, and only commits are tested")
    tree = git("rev-parse", "--verify", f"{ref}^{{tree}}")
    run = load(record(".passed")).get(tree) or asked_github(tree)
    print(f"✓ GitHub passed the whole suite for this tree on {time.strftime('%Y-%m-%d at %H:%M', time.localtime(run['at']))}: {run['url']}")
    return 0


def show(mine, run, groups):
    for line in lines(groups):
        print(line)
    if mine.get("only"):
        print(f"  only {', '.join(mine['only'])} of test-all ran, what the branch's changes reach. Before you report, and before a merge, the whole of it: ./dev ci push --all")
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
    groups = jobs_of(run, mine.get("only"))
    show(mine, run, groups)
    if run["status"] != "completed":
        return 2
    return keep(mine, run, groups)


def take_off(name, commit, kind="tests"):
    """Deletes ci/NAME on GitHub, if it's still the commit we pushed."""
    at = f"{KINDS[kind][0]}/{name}"
    ref = f"refs/heads/{at}"
    try:
        git("push", "-q", "--no-verify", "--no-follow-tags", f"--force-with-lease={ref}:{commit}", REMOTE, f":{ref}")
        print(f"  {at} is off GitHub")
    except Stop:
        print(f"  {at} on GitHub is another push's by now, or gone: left as it is")


def off(args):
    name = name_of(branch_of(args))
    mine = load(record(name))
    if not mine:
        raise Stop(f"nothing was pushed as ci/{name} from here")
    take_off(name, mine["commit"])
    return 0


def option(args, name, shape, what, default=None):
    """Takes `name VALUE` out of the arguments."""
    if name not in args:
        return default
    i = args.index(name)
    if not re.fullmatch(shape, "".join(args[i + 1:i + 2])):
        raise Stop(f"{name} needs {what}")
    value = args[i + 1]
    del args[i:i + 2]
    return value


def over(name, kind, most):
    """Waits for the run to be over: (its record, the run)."""
    at, until, told = f"{KINDS[kind][0]}/{name}", time.monotonic() + most * 60, None
    while True:
        mine, run = find_run(name, kind)
        if run and run["status"] == "completed":
            return mine, run
        if time.monotonic() > until:
            raise Stop(f"{at}: no result after {most:g} min" + (f" ({run['url']})" if run else ": GitHub never started on it") + "; it's still on GitHub (./dev ci wait, or ./dev ci off)")
        now = f"{run['status'].replace('_', ' ')}: {run['url']}" if run else "GitHub hasn't started yet"
        if now != told:
            print(f"… {at}: {now}", flush=True)
            told = now
        time.sleep(NAP)


def minutes(args, default):
    return float(option(args, "--min", r"\d+(\.\d+)?|\.\d+", "a number of minutes", default))


def wait(args):
    most = minutes(args, 120)
    name = name_of(branch_of(args))
    mine, run = over(name, "tests", most)
    groups = jobs_of(run, mine.get("only"))
    show(mine, run, groups)
    show_failures(groups)
    take_off(name, mine["commit"])
    code = keep(mine, run, groups)
    if code == 2:
        print(f"✗ no result: the run was {run['conclusion'].replace('_', ' ')}")
    return code


# --- pictures ------------------------------------------------------------------------

# What a run may hand back: nothing with a folder in its name, and each what
# its name says it is.
FILES = {".png": b"\x89PNG\r\n\x1a\n", ".txt": b""}
# Of one file, and of all of them.
MOST_FILE, MOST_ALL = 50 << 20, 2000 << 20


def fetch(run, artifact, into):
    """A run's pictures, in place of those there: their names."""
    have = json.loads(gh("api", f"repos/{SLUG}/actions/runs/{run['databaseId']}/artifacts"))["artifacts"]
    one = next((a for a in have if a["name"] == artifact), None)
    if not one or one["expired"]:
        print(f"  no {artifact} to fetch" + (": GitHub keeps them for a day" if one else ""))
        return []
    os.makedirs(into, exist_ok=True)
    for f in os.listdir(into):
        if os.path.splitext(f)[1] in FILES:
            os.unlink(os.path.join(into, f))
    names, total = [], 0
    with zipfile.ZipFile(io.BytesIO(gh("api", f"repos/{SLUG}/actions/artifacts/{one['id']}/zip", raw=True))) as z:
        for i in z.infolist():
            start = FILES.get(os.path.splitext(i.filename)[1])
            total += i.file_size
            if start is None or not re.fullmatch(r"[A-Za-z0-9][\w.-]*", i.filename) or i.file_size > MOST_FILE or total > MOST_ALL:
                print(f"  left out, not a picture of ours: {i.filename[:80]!r}")
                continue
            data = z.read(i)
            if not data.startswith(start):
                print(f"  left out, not a {i.filename[-3:]}: {i.filename}")
                continue
            with open(os.path.join(into, i.filename), "wb") as f:
                f.write(data)
            names.append(i.filename)
    return sorted(names)


def report(job):
    """What the runner's own script said in a job's log (from its "== " line
    on), or the log's end when it never got there."""
    text = text_of(job)
    m = re.search(r"^== (?:shots|phone)\b.*?(?=^##\[|^Post job cleanup|\Z)", text, re.M | re.S)
    return m[0].rstrip() if m else failures(job["name"], job)


# How a phone's pictures can look, as ./dev shot --phone takes it.
LOOKS = {"size": (r"\d{3,4}x\d{3,4}|small", "WIDTHxHEIGHT, or small"), "text": (r"\d(\.\d+)?", "a number: 2 is twice as big"), "theme": (r"[a-z]+", "a theme's name")}


def shots(args):
    phone = "--phone" in args
    args = [a for a in args if a != "--phone"]
    lang = option(args, "--lang", r"[A-Za-z]{2,3}(-[A-Za-z]{2,4})?", "a language's code")
    look = {k: v for k, (shape, what) in LOOKS.items() if phone and (v := option(args, f"--{k}", shape, what))}
    most = minutes(args, 60)
    was = option(args, "--against", r"(?s).+", "a folder of pictures")
    if was and not os.path.isdir(was):
        raise Stop(f"--against: no folder {was}")
    if len(args) not in (1, 2) or (lang or look) and len(args) == 1:
        raise Stop("usage: ./dev ci shots BRANCH ['GLOB[,GLOB...]'] [--lang CODE] [--min M] [--against DIR]\n"
                   "       ./dev ci shots --phone BRANCH ['NAME[,NAME...]'] [--lang CODE] [--size WxH] [--text N] [--theme NAME] [--min M] [--against DIR]")
    name = name_of(args[0])
    if len(args) == 2:
        if phone and not re.fullmatch(r"[a-z0-9-]+(,[a-z0-9-]+)*", args[1]):
            raise Stop("the states as ./dev shot --phone takes them: 'members,call', or all")
        if not phone and not re.fullmatch(r"[a-z0-9*?-]+(,[a-z0-9*?-]+)*", args[1]):
            raise Stop("the states as ./dev shots --only takes them: '83*,05-create-channel-dialog'")
        asked = {"phone" if phone else "only": args[1], "lang": lang, **look}
        send(args[0], "shots", "\n".join(f"{k}: {v}" for k, v in asked.items() if v), phone=phone)
    return pictures(name, "shots", most, was)


def pictures(name, kind, most, was=None):
    """Waits for a run that takes pictures, and brings them here; and which
    of them aren't as in the folder `was`."""
    mine, run = over(name, kind, most)
    # (The other of its two jobs, the desktop's and the phone's, is skipped.)
    groups = {g: jobs for g, jobs in jobs_of(run).items() if any(j["conclusion"] != "skipped" for j in jobs)}
    for jobs in groups.values():
        for j in jobs:
            if j["conclusion"] in ("success", "failure"):
                print(report(j))
    into = os.path.join(ROOT, "build/ci", name, "phone" if mine.get("phone") else kind)
    got = fetch(run, kind, into)
    print("\n".join(f"  {os.path.join(into, f)}" for f in got if f.endswith(".png")))
    if was and got:
        sys.stdout.flush()
        # (A process of its own: nothing but the check runs in the push's.)
        subprocess.run([sys.executable, "-I", os.path.join(ROOT, "scripts/shots_against.py"), was, into, *got], check=False)
    print(f"  {run['url']}")
    take_off(name, mine["commit"], kind)
    return result(run, groups)


def log(args):
    only = args.pop() if args and args[-1] in GROUPS else None
    name = name_of(branch_of(args))
    mine, run = find_run(name)
    if not run:
        raise Stop(f"ci/{name}: no run yet")
    found = jobs_of(run, mine.get("only"))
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
    commands = {"push": push, "status": status, "wait": wait, "log": log, "passed": passed, "off": off, "history": history, "shots": shots}
    options = {"push": ["--all"], "wait": ["--min"], "shots": ["--min", "--lang", "--against", "--phone", *(f"--{k}" for k in LOOKS)]}
    if not argv or argv[0] not in commands or any(a.startswith("-") and a not in options.get(argv[0], []) for a in argv[1:]):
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
