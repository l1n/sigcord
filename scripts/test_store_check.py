"""Tests for store_check.py, on made-up builds: python3 -I scripts/test_store_check.py
(./dev test-all runs them in its core group)."""

import json
import os
import plistlib
import sys
import tempfile
import unittest
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import store_check as sc  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PUBLISHER = "0f9a3b5c-1d2e-4f60-8a7b-9c0d1e2f3a4b"
DEVELOPER = "1a2b3c4d-0000-4000-8000-000000000001"
LINK = "https://signal.group/#CjQKIAmadeupmadeupmadeup"
FULL = {"invite_link": LINK, "publishers": [PUBLISHER, DEVELOPER], "developer": DEVELOPER}


class StoreCheckTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def app(self, files, mac=False):
        """An .app holding `files` {path: text}."""
        app = os.path.join(self.tmp.name, "sigcord.app")
        if mac:
            files = {"Contents/Info.plist": plistlib.dumps({"CFBundleIdentifier": "app.example"}).decode(), **files}
        for path, text in files.items():
            p = os.path.join(app, path)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w", encoding="utf-8") as f:
                f.write(text)
        return app

    CONFIG = "Frameworks/App.framework/" + sc.CONFIG

    def test_blank_keeps_the_developer(self):
        j = json.loads(sc.blank(json.dumps(FULL)))
        self.assertEqual(j, {"invite_link": "", "publishers": [], "developer": DEVELOPER})
        with self.assertRaises(ValueError):
            sc.blank("[]")

    def test_a_blanked_phone_build_passes(self):
        app = self.app({self.CONFIG: sc.blank(json.dumps(FULL)), "Runner": "\0https://signal.group/\0signal.group/#\0"})
        self.assertEqual(sc.problems(app, FULL), [])

    def test_a_forgotten_config_a_link_and_a_publisher_fail(self):
        said = sc.problems(self.app({self.CONFIG: json.dumps(FULL), "Runner": f"\0{LINK}\0"}), FULL)
        self.assertIn(f"{self.CONFIG} still names the update group", said)
        self.assertIn(f"{self.CONFIG} names an update publisher", said)
        self.assertIn("Runner carries a Signal group's invite link", said)

    def test_a_build_without_the_config_fails(self):
        """A moved file isn't let through unchecked."""
        self.assertIn("there's no", sc.problems(self.app({"Runner": "x"}))[0])

    def test_archives_are_read_too(self):
        ipa = os.path.join(self.tmp.name, "a.ipa")
        for config, ok in [(sc.blank(json.dumps(FULL)), True), (json.dumps(FULL), False)]:
            with zipfile.ZipFile(ipa, "w", zipfile.ZIP_DEFLATED) as z:
                z.writestr("Payload/Runner.app/" + self.CONFIG, config)
            self.assertEqual(sc.problems(ipa) == [], ok)
            self.assertEqual(sc.main(["check", ipa]), 0 if ok else 1)

    def test_the_mac_app_has_no_updater(self):
        binary = "Contents/MacOS/guild-desktop"
        self.assertEqual(sc.problems(self.app({binary: json.dumps({"developer": DEVELOPER})}, mac=True), FULL), [])
        self.assertEqual(len(sc.problems(self.app({binary: "\0Restart to update\0"}, mac=True))), 1)

    def test_an_iphone_app_gives_its_reasons(self):
        """Apple mails about, then refuses, an app that uses these without one."""
        info = plistlib.dumps({"CFBundleExecutable": "X"}).decode()
        reasons = lambda *kinds: plistlib.dumps(  # noqa: E731
            {"NSPrivacyAccessedAPITypes": [{"NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategory" + k, "NSPrivacyAccessedAPITypeReasons": ["1"]} for k in kinds]}
        ).decode()
        app = self.app({
            "Info.plist": info, "X": "\0_stat\0_fstatfs\0_mystat\0", "PrivacyInfo.xcprivacy": reasons("FileTimestamp"),
            "PlugIns/A.appex/Info.plist": info, "PlugIns/A.appex/X": "\0_OBJC_CLASS_$_NSUserDefaults\0",
            "PlugIns/B.appex/Info.plist": info, "PlugIns/B.appex/X": "\0systemUptimes\0", "PlugIns/B.appex/PrivacyInfo.xcprivacy": reasons(),
        })  # fmt: skip
        said = sc.unexplained(app)
        self.assertEqual(len(said), 2, said)
        self.assertIn("sigcord.app uses fstatfs", said[0])
        self.assertIn("A.appex has no PrivacyInfo", said[1])
        self.app({"PrivacyInfo.xcprivacy": reasons("FileTimestamp", "DiskSpace"), "PlugIns/A.appex/PrivacyInfo.xcprivacy": reasons("UserDefaults")})
        self.assertEqual(sc.unexplained(app), [])

    def test_the_iphone_says_sigcord(self):
        """Not its old name, wherever a person or Apple reads it: the names, the
        permission texts. (Bundle ids and folders keep theirs.)"""
        ios = os.path.join(ROOT, "mobile/app/ios")
        for t in ["Runner", "Share", "ScreenShare", "MapWidget"]:
            with open(os.path.join(ios, t, "Info.plist"), "rb") as f:
                p = plistlib.load(f)
            self.assertEqual(p["CFBundleDisplayName"], "sigcord", t)
            for k, v in p.items():
                if k == "CFBundleName" or k.endswith("UsageDescription"):
                    self.assertNotRegex(v.lower(), r"signal.?guilds", f"{t}: {k}")

    def test_the_app_store_listing_fits(self):
        """Apple's limits, no other app's name where it allows none, and the
        same last word on whose app it is as on Google Play."""
        release = os.path.join(ROOT, "docs/release")

        def text(name, store="app-store-listing"):
            with open(os.path.join(release, store, name), encoding="utf-8") as f:
                return f.read().rstrip("\n")

        for name, most in [("name", 30), ("subtitle", 30), ("promotional-text", 170), ("description", 4000), ("whats-new", 4000)]:
            self.assertLessEqual(len(text(name + ".txt")), most, name)
        for name, most in [("keywords", 100), ("review-notes", 4000)]:
            self.assertLessEqual(len(text(name + ".txt").encode()), most, name)
        for name in ["name", "subtitle", "keywords"]:
            self.assertNotIn("signal", text(name + ".txt").lower(), name)
        for word in ["Android", "Google"]:
            self.assertNotIn(word, text("description.txt"))
        last = lambda t: t.split("\n\n")[-1]  # noqa: E731
        self.assertEqual(last(text("description.txt")), last(text("full-description.txt", "play-listing")))

    def test_the_updaters_words_are_still_its(self):
        """Each is in the updater's source, and nowhere else in the app: or the
        check above would pass a build with it, or fail one without."""
        src = os.path.join(ROOT, "apps/desktop/src")
        # What the phones' updaters say too is core's: only the updater here
        # may ask for it.
        with open(os.path.join(ROOT, "crates/guild-core-screens/src/update_words.rs"), "rb") as f:
            inside, outside = f.read(), b""
        for at, _, names in os.walk(src):
            for n in names:
                if not n.endswith(".rs") or "test" in n:
                    continue
                with open(os.path.join(at, n), "rb") as f:
                    code = b"\n".join(l for l in f.read().split(b"\n") if not l.lstrip().startswith(b"//"))
                if os.path.relpath(at, src).split(os.sep)[0] == "updates":
                    inside += code
                elif n != "shots.rs":
                    outside += code
        for w in sc.UPDATER:
            self.assertIn(w, inside)
            self.assertNotIn(w, outside)
        self.assertNotIn(b"update_words", outside)
        # The phones' rows, which have one for their updater.
        self.assertNotIn(b"settings_words::words()", outside)


if __name__ == "__main__":
    unittest.main()
