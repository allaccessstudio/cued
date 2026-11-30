# Security

## Reporting a vulnerability

Please report security issues **privately** through GitHub's
*Report a vulnerability* button on https://github.com/allaccessstudio/cued
(Security → Advisories), not in a public issue. Include the version, the OS
and steps to reproduce. You can expect an acknowledgement within 7 days.

Supported versions: the latest release only.

## Security model (what Cued trusts)

Cued is a local desktop application for show control. Its trust boundaries:

- **Workspace files are code-like.** A *Script cue* runs a program on your
  computer when it fires (QLab's AppleScript cues work the same way). When you
  open a workspace containing armed Script cues, Cued lists exactly which
  programs they run and asks before allowing them; declining disarms them.
  Approval is remembered per file *and* per set of commands, so a modified
  script asks again. Only open workspaces from people you trust with that.
- **QLab imports are untrusted input.** The importer bounds file size
  (256 MB), nesting depth, and total expansion (protects against
  "billion laughs" archives). Imported Script cues arrive disarmed and imported
  lighting has no DMX output enabled.
- **OSC remote control** (UDP, off by default) has no authentication — like
  QLab's OSC without a passcode, anyone who can reach the port can GO / Stop.
  Use the IP allow-list and an isolated show network. UDP source addresses can
  be spoofed on a hostile LAN; do not expose the port to the internet. Remote
  commands can only drive the transport (GO, stop, pause, select); they cannot
  edit the show, read files or run Script cues directly.
- **Outgoing show traffic** (OSC, UDP, Art-Net, sACN, MIDI) goes only where the
  workspace says. Art-Net/sACN and OSC are unauthenticated protocols by design.
- **The interface** runs in a WebView with a strict Content-Security-Policy
  (no remote scripts, no inline script injection, no remote connections) and
  loads no remote resources.
- **Updates** (direct-download builds) are verified against the updater public
  key embedded in the app before installation (minisign signature).

## Dependency auditing

`cargo audit` and `cargo deny` run in CI. Known, assessed advisories are
listed with their reachability analysis in PRODUCTION_READINESS_REPORT.md.
