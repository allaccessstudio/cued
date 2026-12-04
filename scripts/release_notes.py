#!/usr/bin/env python3
"""Write the GitHub release notes for one version.

    python3 scripts/release_notes.py 1.5.1 > notes.md

The body is docs/release/header.md, then that version's section of
CHANGELOG.md (its own "## <version> (date)" heading removed), then
docs/release/footer.md. Fails if CHANGELOG.md has no section for the version,
so a release can never go out without notes.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def changelog_section(text: str, version: str) -> str:
    """The body of `## <version> ...` up to the next `## ` heading."""
    pat = re.compile(r"^## " + re.escape(version) + r"(?:\s|$).*$", re.M)
    m = pat.search(text)
    if not m:
        raise SystemExit(f"CHANGELOG.md has no '## {version}' section")
    rest = text[m.end():]
    nxt = re.search(r"^## ", rest, re.M)
    body = rest[: nxt.start()] if nxt else rest
    body = body.strip()
    if not body:
        raise SystemExit(f"CHANGELOG.md section for {version} is empty")
    # Demote the changelog's ### headings so they sit under "What's changed".
    return re.sub(r"^### ", "#### ", body, flags=re.M)


def notes(version: str) -> str:
    header = (ROOT / "docs/release/header.md").read_text().replace("{version}", version)
    footer = (ROOT / "docs/release/footer.md").read_text().replace("{version}", version)
    section = changelog_section((ROOT / "CHANGELOG.md").read_text(), version)
    return header + section + "\n" + footer


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: release_notes.py <version>")
    sys.stdout.write(notes(sys.argv[1].lstrip("v")))
