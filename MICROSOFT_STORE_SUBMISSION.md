# Microsoft Store submission — Cued (Windows)

Status: **technically prepared, not submitted.** Nothing here has been
uploaded to Partner Center, and the MSIX has **not yet been built or installed
on a Windows machine** (this work was done on Linux). Do the Windows test pass
in RELEASE_CHECKLIST.md before the first submission.

## Why MSIX

An MSIX upload is signed **by the Store** — no code-signing certificate needed.
(An MSI/EXE submission must be signed with your own CA-trusted certificate.)

## One-time Partner Center setup (you)

1. Microsoft Partner Center developer account (individual or company).
2. *Apps and games → New product → MSIX or PWA app*, reserve the name **Cued**
   (or the closest available).
3. *Product identity* page → copy **Package/Identity/Name**,
   **Package/Identity/Publisher** (`CN=…`) and **PublisherDisplayName**.

## Build the package

On Windows 10/11 with Rust (MSVC), Node 20+, pnpm 10, the Windows SDK
(for `makeappx`) and LLVM (for the ASIO bindings):

```powershell
# libmpv: the same pinned build the release workflow uses
#   -> src-tauri/vendor/mpv/libmpv-2.dll  (see .github/workflows/release.yml)
./scripts/windows/build-msix.ps1 `
  -IdentityName "<Package/Identity/Name>" `
  -Publisher "<Package/Identity/Publisher>" `
  -PublisherDisplayName "<PublisherDisplayName>"
# -> dist-msix/Cued_X.Y.Z.0_x64.msix   (unsigned — upload as is)
```

The `msix` job in `.github/workflows/release.yml` builds the same package in CI
when the `MSIX_IDENTITY_NAME`, `MSIX_PUBLISHER` and
`MSIX_PUBLISHER_DISPLAY_NAME` repository variables are set.

What the Store build changes vs. the direct download:

- **No self-updater** (`--features store` + `VITE_CUED_CHANNEL=store`). Store
  policy forbids apps updating themselves; the About box says updates come
  from the Store.
- The 7-segment timer font is declared as a package **shared font** instead of
  being copied into the user font folder (MSIX virtualises that write).
- Capabilities: **runFullTrust only** (Cued is a desktop app; see the manifest
  comment). Partner Center will ask why — answer: *"Desktop show-control
  application (Tauri/Win32). Needs standard desktop APIs for low-latency audio
  (WASAPI/ASIO), MIDI, video output windows and local-network show protocols
  (OSC, Art-Net, sACN)."*

## Store listing (draft — edit freely)

- **Name:** Cued
- **Category:** Music (alternative: Productivity → *Multimedia design*)
- **Pricing:** **Free**. No in-app purchases, no subscription, no trial.
- **Short description (≤ 100 chars):** Free show control for theatre and live
  events: audio, video, lighting, MIDI and OSC cues.
- **Description:**
  > Cued runs the playback side of a live show from a single cue list. Press GO
  > and it plays the sound, rolls the video, fades the lights or sends the
  > OSC/MIDI message at the playhead, then moves on.
  >
  > • Audio cues with fades, slices/vamps, per-output routing and ASIO support
  > • Video, image, text and camera cues as layers on any screen
  > • DMX lighting over Art-Net and sACN, with a fixture patch
  > • MIDI (notes, CC, MIDI Show Control, SysEx), OSC and raw UDP cues
  > • Timecode (MTC/LTC) generate and chase, MIDI and hotkey triggers
  > • Groups, playlists, Auto-Continue / Auto-Follow, cart mode
  > • Imports QLab 4/5 workspaces
  >
  > Cued is free and open-source software under the GNU GPL v3, a fork of the
  > Inkue project. Source code: https://github.com/allaccessstudio/cued
  > QLab is a trademark of Figure 53, LLC; Cued is not affiliated with Figure 53.
- **Keywords (max 7):** show control, cue list, theatre, QLab, sound design,
  live events, DMX
- **Privacy policy URL:** `https://allaccessstudio.github.io/cued/privacy.html`
  (published from PRIVACY.md by the *Website* workflow).
- **Website:** `https://allaccessstudio.github.io/cued/` · **Support:** `https://github.com/allaccessstudio/cued/issues`
- **Copyright:** © Inkue contributors and Cued contributors. GPL-3.0-or-later.
- **Licence terms:** select *custom* and link the GPL-3.0 (LICENSE) — the
  Store's standard terms must not be presented as the app's licence, see
  GPL3_COMPLIANCE_REPORT.md.
- **System requirements:** Windows 10 version 1809 or later, x64; WebView2
  runtime (built into Windows 11; present on current Windows 10).
- **Age rating:** complete the IARC questionnaire — no user-generated content
  sharing, no purchases, no violence → expected *Everyone / 3+*.

## Screenshots & art checklist

- [ ] At least 1 (up to 10) desktop screenshots, 1366×768 or larger (PNG):
      cue list + inspector, show mode, lighting patch, QLab import report
- [ ] Store logos / box art at the sizes Partner Center asks for on the Store
      listing page (source art: `src-tauri/icons/icon.png`, `docs/design/`)

## Certification checklist

- [ ] Fresh install from the MSIX on a clean Windows 10 1809+ and Windows 11 VM
- [ ] App starts, plays an audio cue, a video cue (libmpv loads), MIDI/OSC test
- [ ] No crash on launch with no audio device / no display attached
- [ ] Uninstall removes the app; upgrade (higher 4-part version) keeps settings
- [ ] Runs the Windows App Certification Kit (`appcert.exe`) — no failures
- [ ] Privacy policy URL live; source-code link live (GPL)
- [ ] Version in `tauri.conf.json` bumped (the Store rejects a repeated version)
