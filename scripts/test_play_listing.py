"""play_listing.py, and `./dev play listing` whole, against stand-ins for
Google Play's API. Nothing here signs in or leaves this computer."""
import contextlib, hashlib, http.server, importlib.util, io, json, os, struct, sys, tempfile, threading, unittest, zlib
from pathlib import Path
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import play_listing  # noqa: E402

EDIT = "/app/edits/1"


def png(w, h, alpha=False, mark=b""):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6 if alpha else 2, 0, 0, 0)) + chunk(b"tEXt", b"n\0" + mark) + chunk(b"IEND", b"")


class Play:
    def __init__(self):
        self.page, self.pictures, self.said = {"language": "en-US", "title": "old", "video": "v"}, {}, []

    def ask(self, method, path, body=None, file=None, kind=None):
        if method != "GET":
            self.said.append((method, path.split("?")[0].rsplit("/", 1)[-1]))
        if path == f"{EDIT}/details":
            return {"defaultLanguage": "en-US"}
        if path == f"{EDIT}/listings":
            return {"listings": [self.page]}
        if method == "PUT":
            self.page = body
            return body
        what = path.split("?")[0].rsplit("/", 1)[-1]
        if method == "DELETE":
            self.pictures[what] = []
        if method == "POST":
            assert path == f"/upload{EDIT}/listings/en-US/{what}?uploadType=media" and kind == "image/png"
            self.pictures.setdefault(what, []).append({"sha256": hashlib.sha256(file.read_bytes()).hexdigest()})
        return {"images": self.pictures.get(what, [])}


class Server(http.server.BaseHTTPRequestHandler):
    """Play over HTTP, on 127.0.0.1: one edit, `play` behind it."""
    def do(self):
        s = self.server
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        path = self.path.replace("/androidpublisher/v3/applications/com.noblejury.sigcord", "/app", 1)
        s.asked.append((self.command, path.split("?")[0]))
        code, answer = 200, {}
        assert self.headers["Authorization"] == "Bearer a-test"
        if s.gone and "/edits/1" in path:
            code, answer = 400, {"error": {"code": 400, "message": "This Edit has been deleted."}}
        elif s.refused and path.endswith((":validate", ":commit")):
            code, answer = 403, {"error": {"code": 403, "message": "The caller does not have permission"}}
        elif path == "/app/edits":
            answer = {"id": "1"}
        elif "/listings" in path or path.endswith("/details"):
            sent = None
            if self.headers["Content-Type"] == "image/png":
                sent = Path(s.folder) / "sent.png"
                sent.write_bytes(body)
            answer = s.play.ask(self.command, path, json.loads(body) if self.command == "PUT" else None, sent, self.headers["Content-Type"])
        said = json.dumps(answer).encode()
        self.send_response(code)
        self.send_header("Content-Length", str(len(said)))
        self.end_headers()
        self.wfile.write(said)

    do_GET = do_POST = do_PUT = do_DELETE = do

    def log_message(self, *_):
        pass


class Listing(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        (self.dir / "screenshots").mkdir()
        for name, text in (("title.txt", "sigcord\n"), ("short-description.txt", "short"), ("full-description.txt", "full")):
            (self.dir / name).write_text(text)
        (self.dir / "icon-512.png").write_bytes(png(512, 512, alpha=True))
        (self.dir / "feature-graphic.png").write_bytes(png(1024, 500))
        for i in "123":
            (self.dir / f"screenshots/{i}.png").write_bytes(png(1080, 1920, mark=i.encode()))

    def tearDown(self):
        self.tmp.cleanup()

    def put(self, play):
        play.said = []
        return play_listing.put(play, EDIT, *play_listing.read(self.dir), say=lambda _: None)

    def test_sends_all_then_nothing_then_what_changed(self):
        play = Play()
        self.assertTrue(self.put(play))
        self.assertEqual(play.page, {"language": "en-US", "video": "v", "title": "sigcord", "shortDescription": "short", "fullDescription": "full"})
        self.assertEqual({k: len(v) for k, v in play.pictures.items()}, {"icon": 1, "featureGraphic": 1, "phoneScreenshots": 3})
        self.assertEqual(self.put(play), [])
        self.assertEqual(play.said, [])
        # Another order is another page: all of them again, the old ones first out.
        (self.dir / "screenshots/1.png").rename(self.dir / "screenshots/9.png")
        self.assertTrue(self.put(play))
        self.assertEqual(play.said, [("DELETE", "phoneScreenshots")] + [("POST", "phoneScreenshots")] * 3)

    def test_says_all_that_play_would_refuse(self):
        (self.dir / "short-description.txt").write_text("x" * 81)
        (self.dir / "feature-graphic.png").write_bytes(png(1024, 500, alpha=True))
        (self.dir / "screenshots/2.png").write_bytes(png(1080, 1900))
        with self.assertRaises(ValueError) as e:
            play_listing.read(self.dir)
        said = str(e.exception)
        for part in ("81 characters", "feature-graphic.png: see-through", "2.png: not a PNG of 1080×1920"):
            self.assertIn(part, said)

    def run_command(self, *args, gone=False, refused=False):
        """`./dev play listing ARGS` against [Server]: (its exit, what it
        said, what Play was asked)."""
        spec = importlib.util.spec_from_file_location("play_upload", Path(__file__).with_name("play-upload.py"))
        command = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(command)
        server = http.server.HTTPServer(("127.0.0.1", 0), Server)
        server.play, server.asked, server.gone, server.refused, server.folder = self.play, [], gone, refused, self.tmp.name
        threading.Thread(target=server.serve_forever, daemon=True).start()
        said, stopped = io.StringIO(), None
        try:
            with mock.patch.object(command, "HOST", f"http://127.0.0.1:{server.server_port}"), mock.patch.object(command, "sign_in", lambda: "a-test"), \
                    mock.patch.object(sys, "argv", ["play", "listing", "--from", str(self.dir), *args]), contextlib.redirect_stdout(said):
                command.main()
        except SystemExit as e:
            stopped = str(e.code)
        finally:
            server.shutdown()
            server.server_close()
        return stopped, said.getvalue(), server.asked

    def test_the_command(self):
        self.play = Play()
        stopped, said, asked = self.run_command("--dry-run")
        self.assertIsNone(stopped)
        self.assertRegex(said, r"title +differs[^$]+phoneScreenshots +differs: 0 there, 3 here[^$]+nothing was published")
        self.assertNotIn(("POST", "/app/edits/1:commit"), asked)
        self.assertEqual(asked[-2:], [("POST", "/app/edits/1:validate"), ("DELETE", "/app/edits/1")])
        self.play = Play()
        stopped, said, asked = self.run_command()
        self.assertIsNone(stopped)
        self.assertEqual(asked[-2:], [("POST", "/app/edits/1:validate"), ("POST", "/app/edits/1:commit")])
        self.assertEqual(self.play.page["fullDescription"], "full")
        stopped, said, asked = self.run_command()
        self.assertIn("this already", said)
        self.assertNotIn(("POST", "/app/edits/1:commit"), asked)

    def test_says_what_the_account_needs(self):
        self.play = Play()
        stopped, _, asked = self.run_command(refused=True)
        for part in ("Manage store presence", "Edit and delete draft apps", "Nothing was published"):
            self.assertIn(part, stopped)
        self.assertEqual(asked[-1], ("DELETE", "/app/edits/1"))

    def test_says_who_ended_the_edit(self):
        self.play = Play()
        stopped, _, asked = self.run_command(gone=True)
        self.assertIn("something else opened a change", stopped)
        self.assertIn("Nothing was published", stopped)
        self.assertNotIn("400", stopped)
        self.assertNotIn(("POST", "/app/edits/1:commit"), asked)

    def test_no_command_reaches_the_public(self):
        """The account may; these scripts mustn't, not even by an argument."""
        here = Path(__file__).parent
        for name in ("play-upload.py", "play_listing.py"):
            said = (here / name).read_text().lower()
            for track in ("production", "alpha", "beta", "--track"):
                self.assertNotIn(track, said, name)
        self.assertIn('\nTRACK = "internal"\n', (here / "play-upload.py").read_text())

    def test_the_page_in_the_repo(self):
        folder = Path(__file__).resolve().parent.parent / "docs/release/play-listing"
        texts, _ = play_listing.read(folder)
        self.assertNotIn("signal", texts["title"].lower())
        self.assertIn("isn't affiliated with, endorsed by or sponsored by Signal", texts["fullDescription"])
        self.assertIn("works with Signal", texts["fullDescription"])


if __name__ == "__main__":
    unittest.main()
