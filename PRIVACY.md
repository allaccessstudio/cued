# Privacy

**Cued collects no personal data.** There is no account, no telemetry, no
analytics, no crash reporting service and no advertising. This document lists
every way Cued uses the network or stores data, so you can verify that.

## Network connections Cued makes

| When | To | What is sent |
|---|---|---|
| **Update check** (direct-download builds only; ~5 s after launch and when you click *Check for Updates*) | `github.com` (this project's Releases) | A standard HTTPS request — your IP address and the app's user agent reach GitHub. The **Microsoft Store build has no updater**; the Store handles updates. |
| Network / OSC cues, OSC feedback, Art-Net / sACN lighting, Timecode | Only the hosts **you configure** in the workspace or Preferences | The show-control messages you programmed. |
| Backup machine sync (off by default) | Main: listens on a TCP port you choose. Backup: connects to the main address you enter | Only between your two computers, after the shared passcode: the show file, transport actions (GO, Stop, playhead) and the media files the show uses. Not encrypted — use it on your own show network. Nothing goes to anyone else. |
| OSC remote control (off by default) | Listens on the UDP port you choose | Nothing is sent; incoming commands are accepted from the allow-list you set (empty = anyone on the network) and, if you set one, only after the passcode. |
| Links in About / Help | Opened in your browser | Whatever your browser sends. |

Cued's interface font is **bundled** with the app; no font or other resource
is fetched from Google or any other third party at runtime.

## Data stored on your computer

| What | Where |
|---|---|
| Workspaces (`.cued`) | Wherever you save them |
| Preferences, device and MIDI-trigger settings | Windows `%APPDATA%\Cued`, macOS `~/Library/Application Support/Cued`, Linux `~/.config/Cued` |
| Logs (rotated, for troubleshooting) | the `logs` folder inside the directory above |
| Crash-recovery snapshot of the open show | the same directory |
| Backup machine: copies of the main's media | `Cued/Backup media` in the same config directory (backup computer only) |
| Decoded audio of very long files (temporary) | your system temp folder (`cued-pcm`); deleted automatically when no longer used, even after a crash |
| UI preferences (theme, zoom, trusted Script-cue workspaces) | the app's WebView storage |

Logs record what the app did (cue names, file paths, device names, errors) so
you can diagnose a show. They never leave your computer unless you send them.
Uninstalling the Microsoft Store build removes its data; other builds leave
the folders above for you to delete.

## Camera, microphone, local network

macOS and Windows ask your permission the first time a Camera Cue, Mic Cue or
network send needs it. Captured audio and video go only to your outputs; they
are never recorded or transmitted by Cued.

## Contact

Questions: open an issue at https://github.com/allaccessstudio/cued/issues.
Security or privacy problems you'd rather not post publicly:
https://github.com/allaccessstudio/cued/security/advisories/new
