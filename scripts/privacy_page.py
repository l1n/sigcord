"""docs/privacy.md as a page of its own, for the site the demo is on
(scripts/web.py puts it at privacy/). It's the policy Google Play's listing
points to, so it's made from the same file GitHub Pages would use: the
contact and the date come from docs/_config.yml, and anything here that
isn't understood stops the build instead of reaching the page.

  python3 -I scripts/privacy_page.py OUT.html
"""
import html
import re
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "https://github.com/l1n/sigcord"


def setting(config, name):
    found = re.search(rf'^{name}: "([^"]*)"$', config, re.M)
    if not found or not found[1]:
        raise SystemExit(f"docs/_config.yml has no {name}: the policy needs one")
    return found[1]


def filled(policy, contact, since):
    text = re.sub(r"\A---\n.*?\n---\n", "", policy, count=1, flags=re.S)
    text = re.sub(r"{% comment %}.*?{% endcomment %}\n?", "", text, flags=re.S)
    text = re.sub(r"{% capture contact %}.*?{% endcapture %}\n?", "", text, flags=re.S)
    text = text.replace("{{ contact }}", f"[{contact}](mailto:{contact})")
    text = re.sub(r"{{ site\.privacy_effective[^}]*}}", f"{since:%B} {since.day}, {since.year}", text)
    text = text.replace("{{ site.github.repository_url }}", REPO)
    if "{{" in text or "{%" in text:
        raise SystemExit("docs/privacy.md has a gap this doesn't fill")
    return text


def inline(text):
    text = html.escape(text, quote=False)
    text = re.sub(r"&lt;(https://[^\s&]+)&gt;", r'<a href="\1">\1</a>', text)
    text = re.sub(r"\[([^\]]+)\]\(((?:https://|mailto:)[^)\s]+)\)", r'<a href="\2">\1</a>', text)
    text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text, flags=re.S)
    return re.sub(r"(?<!\*)\*([^*]+)\*(?!\*)", r"<em>\1</em>", text)


def body(text):
    out = []
    for block in re.split(r"\n{2,}", text.strip()):
        if heading := re.fullmatch(r"(#{1,2}) (.+)", block):
            n = len(heading[1])
            out.append(f"<h{n}>{inline(heading[2])}</h{n}>")
        elif block.startswith("* "):
            items = re.split(r"\n(?=\* )", block)
            out.append("<ul>\n" + "\n".join(f"<li>{inline(i[2:])}</li>" for i in items) + "\n</ul>")
        elif block.startswith(("#", "-", "|", ">", "`")):
            raise SystemExit(f"docs/privacy.md: a kind of block this doesn't know: {block[:40]!r}")
        else:
            out.append(f"<p>{inline(block)}</p>")
    return "\n".join(out)


def page(policy, config):
    text = filled(policy, setting(config, "contact_email"), date.fromisoformat(setting(config, "privacy_effective")))
    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="color-scheme" content="light dark">
<title>sigcord privacy policy</title>
<style>
:root {{ --ground: #fff; --text: #23252b; --line: #dcdfe6; --link: #3b47c4; }}
@media (prefers-color-scheme: dark) {{ :root {{ --ground: #1e1f22; --text: #e6e8ec; --line: #3b3e45; --link: #a5b0ff; }} }}
body {{ margin: 0; background: var(--ground); color: var(--text); font: 17px/1.6 system-ui, sans-serif; }}
main {{ max-width: 680px; margin: 0 auto; padding: 48px 20px 64px; overflow-wrap: break-word; }}
h1 {{ font-size: 2rem; line-height: 1.2; }}
h2 {{ font-size: 1.3rem; margin-top: 2em; padding-top: 1em; border-top: 1px solid var(--line); }}
li {{ margin: 8px 0; }}
a {{ color: var(--link); }}
</style>
</head>
<body>
<main>
{body(text)}
</main>
</body>
</html>
"""


def made():
    docs = ROOT / "docs"
    return page((docs / "privacy.md").read_text(), (docs / "_config.yml").read_text())


if __name__ == "__main__":
    Path(sys.argv[1]).write_text(made())
