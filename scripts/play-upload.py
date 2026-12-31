"""Google Play over its API (docs/release/google-play.md, Uploading):

    ./dev play check            can we sign in, and what each track has
    ./dev play upload [--draft] [--notes FILE] [--aab FILE]
                                the App Bundle to internal testing; --draft
                                leaves the last click to a person in the Console
    ./dev play listing [--dry-run]
                                the store page's words and pictures, from
                                docs/release/play-listing/ (play_listing.py);
                                --dry-run: what differs, and whether Play would
                                take it; nothing is published

Of the tracks, only internal testing, whatever the account is allowed: the
first public release is a step the owner is asked about.

No key file. An hour's pass for the service account comes from the gcloud
sign-in, through the configuration ~/.config/sigcord/play.json names:
{"configuration": "…", "service_account": "…"}. The default one isn't used.
"""
import argparse, json, os, re, shutil, subprocess, sys, urllib.error, urllib.request
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True  # no __pycache__ in the checkout
import play_listing  # noqa: E402

PACKAGE = "com.noblejury.sigcord"
TRACK = "internal"
HOST = "https://androidpublisher.googleapis.com"
APP = f"/androidpublisher/v3/applications/{PACKAGE}"
SCOPE = "https://www.googleapis.com/auth/androidpublisher"
ROOT = Path(__file__).resolve().parent.parent
SETTINGS = Path.home() / ".config/sigcord/play.json"


def stop(why):
    sys.exit(f"✗ {why}")


def sign_in():
    try:
        s = json.loads(SETTINGS.read_text())
        who, conf = s["service_account"], s["configuration"]
    except (OSError, ValueError, KeyError) as e:
        stop(f"{SETTINGS} is missing or incomplete ({e}): docs/release/google-play.md, Uploading")
    gcloud = ["gcloud"] if shutil.which("gcloud") else ["nix", "shell", "nixpkgs#google-cloud-sdk", "-c", "gcloud"]
    r = subprocess.run(
        [*gcloud, f"--configuration={conf}", "auth", "print-access-token", f"--impersonate-service-account={who}", f"--scopes={SCOPE}"],
        capture_output=True, text=True, env={**os.environ, "CLOUDSDK_CORE_DISABLE_PROMPTS": "1"})
    token = r.stdout.strip()
    if r.returncode or not token:
        stop(f"no pass from gcloud (sign in again: gcloud auth login --configuration={conf}):\n{r.stderr.strip()[-600:]}")
    return token


class Play:
    def __init__(self, token):
        self.token = token

    def ask(self, method, path, body=None, file=None, kind="application/octet-stream"):
        """One request. `file`: sent as it is, as `kind`; `body`: as JSON."""
        head = {"Authorization": f"Bearer {self.token}"}
        data = None
        if file:
            head |= {"Content-Type": kind, "Content-Length": str(file.stat().st_size)}
            data = file.open("rb")
        elif method != "GET":
            head["Content-Type"] = "application/json"
            data = json.dumps(body or {}).encode()
        try:
            with urllib.request.urlopen(urllib.request.Request(HOST + path, data, head, method=method), timeout=900) as r:
                return json.loads(r.read() or b"{}")
        except urllib.error.HTTPError as e:
            said = e.read().decode(errors="replace")
            try:
                said = json.loads(said)["error"]["message"]
            except (ValueError, KeyError, TypeError):
                said = said[:400]
            raise Refused(e.code, said) from None
        finally:
            if file:
                data.close()


def notes_in(text):
    """The Console's form, one tag a language, as the API's list."""
    return [{"language": m[1], "text": m[2].strip()} for m in re.finditer(r"<([\w-]+)>(.*?)</\1>", text, re.S)]


class Refused(Exception):
    def __init__(self, code, said):
        # Google keeps one open edit an account: opening another deletes it.
        if code == 400 and "edit has been deleted" in said.lower():
            super().__init__("something else opened a change to the app meanwhile, which ends ours (Google keeps one at a time):\n"
                             "  another ./dev play, here or in another worktree, or somebody in the Console.\n"
                             "  Nothing was published. Once that one is done, run this again.")
        else:
            super().__init__(f"Google Play says {code}: {said}")
        self.code = code


def show(play, edit):
    for t in play.ask("GET", f"{APP}/edits/{edit}/tracks").get("tracks", []):
        for r in t.get("releases", []) or [{}]:
            print(f"  {t['track']:<12} {r.get('status', 'nothing'):<12} {', '.join(r.get('versionCodes', []))}  {r.get('name', '')}".rstrip())


def main():
    p = argparse.ArgumentParser(prog="./dev play", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="what", required=True)
    sub.add_parser("check")
    u = sub.add_parser("upload")
    u.add_argument("--draft", action="store_true")
    u.add_argument("--aab", type=Path, default=ROOT / "build/out/sigcord-play.aab")
    u.add_argument("--notes", type=Path, default=ROOT / "docs/release/play-listing/release-notes.txt")
    l = sub.add_parser("listing")
    l.add_argument("--dry-run", action="store_true")
    l.add_argument("--from", dest="folder", type=Path, default=ROOT / "docs/release/play-listing")
    a = p.parse_args()

    notes = []
    if a.what == "listing":
        try:
            texts, pictures = play_listing.read(a.folder)
        except (OSError, ValueError) as e:
            stop(e)
    if a.what == "upload":
        if not a.aab.is_file():
            stop(f"no bundle at {a.aab}: ./dev aab")
        notes = notes_in(a.notes.read_text())
        if not notes or any(not 0 < len(n["text"]) <= 500 for n in notes):
            stop(f"{a.notes}: each language is <en-US>…</en-US> with 1 to 500 characters")

    play = Play(sign_in())
    edit = None
    try:
        edit = play.ask("POST", f"{APP}/edits")["id"]
        if a.what == "check":
            print("✓ signed in to Google Play")
            show(play, edit)
            return
        if a.what == "listing":
            if not play_listing.put(play, f"{APP}/edits/{edit}", texts, pictures):
                print("✓ the store page is this already")
                return
            play.ask("POST", f"{APP}/edits/{edit}:validate")
            if a.dry_run:
                print("✓ Play would take it; nothing was published")
                return
            play.ask("POST", f"{APP}/edits/{edit}:commit")
            edit = None
            print("✓ the store page is out (Play may review it first)")
            return
        print(f"uploading {a.aab.name} ({a.aab.stat().st_size / 1e6:.0f} MB)…", flush=True)
        code = play.ask("POST", f"/upload{APP}/edits/{edit}/bundles?uploadType=media", file=a.aab)["versionCode"]
        status = "draft" if a.draft else "completed"
        play.ask("PUT", f"{APP}/edits/{edit}/tracks/{TRACK}", {
            "track": TRACK,
            "releases": [{"versionCodes": [str(code)], "status": status, "releaseNotes": notes}],
        })
        play.ask("POST", f"{APP}/edits/{edit}:validate")
        play.ask("POST", f"{APP}/edits/{edit}:commit")
        edit = None  # A committed edit is gone.
        print(f"✓ {code} is in internal testing" + (" as a draft: roll it out in the Console" if a.draft else ""))
    except Refused as e:
        if a.what == "listing" and e.code == 403:
            stop(f"{e}\n  The account needs \"Manage store presence\" and, until the app is out of testing, \"Edit and delete draft apps\":\n"
                 "  Play Console › Users and permissions (docs/release/google-play.md, Uploading). Nothing was published.")
        stop(e)
    finally:
        # Nothing half done stays open: the Console and a second edit would
        # get in each other's way.
        if edit:
            try:
                play.ask("DELETE", f"{APP}/edits/{edit}")
            except Refused:
                pass


if __name__ == "__main__":
    main()
