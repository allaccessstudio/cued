#!/usr/bin/env python3
"""Build the Cued website into ./_site.

Copies site/ and renders the repository's PRIVACY.md into privacy.html, so the
published privacy policy is always exactly the one in the repository (the
Microsoft Store listing links to it). Needs: pip install markdown
"""
import html
import pathlib
import shutil

import markdown

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "site"
OUT = ROOT / "_site"

PAGE = """<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title} — Cued</title>
  <link rel="icon" href="assets/favicon.svg" type="image/svg+xml" />
  <link rel="stylesheet" href="style.css" />
</head>
<body>
  <header class="top">
    <a class="brand" href="./"><img src="assets/icon.png" alt="" width="28" height="28" /> Cued</a>
    <nav><a href="./">Home</a><a href="./#download">Download</a><a href="https://github.com/allaccessstudio/cued">Source</a></nav>
  </header>
  <main class="doc">
{body}
  </main>
  <footer><p class="fine">Rendered from <a href="https://github.com/allaccessstudio/cued/blob/main/{source}">{source}</a> in the Cued repository.</p></footer>
</body>
</html>
"""


def render(md_name: str, out_name: str, title: str) -> None:
    text = (ROOT / md_name).read_text(encoding="utf-8")
    body = markdown.markdown(text, extensions=["tables", "fenced_code"])
    (OUT / out_name).write_text(
        PAGE.format(title=html.escape(title), body=body, source=md_name), encoding="utf-8"
    )


def main() -> None:
    if OUT.exists():
        shutil.rmtree(OUT)
    shutil.copytree(SRC, OUT)
    render("PRIVACY.md", "privacy.html", "Privacy")
    print(f"site built in {OUT}")


if __name__ == "__main__":
    main()
