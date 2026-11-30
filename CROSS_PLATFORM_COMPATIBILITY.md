# Cross-platform compatibility

One codebase (Tauri v2: Rust backend + React UI). Platform-specific code is
isolated behind `#[cfg(target_os = …)]` (audio host selection, output-window
creation, font registration, thread priority) and per-OS Tauri config overlays
(`tauri.macos.conf.json`, `tauri.windows.conf.json`). See also PORTAGE.md.

## Release targets

| Target | Build | Tested by this audit | Distribution |
|---|---|---|---|
| macOS universal (arm64 + x86_64), macOS 12+ | CI `macos-latest` (`universal-apple-darwin`) | **No** — no Mac available; CI builds it | Developer ID notarized `.dmg` |
| Windows x86_64, Windows 10 1809+ | CI `windows-latest` | **No** — no Windows available; CI builds it | Microsoft Store (MSIX) + signed installer |
| Windows ARM64 | **Not supported yet** | — | — |
| Linux x86_64 (.deb / AppImage) | CI `ubuntu-22.04` | **Compiled and unit/integration-tested on Ubuntu 24.04** | GitHub Releases |

Nothing here claims a platform works because another one compiled. The only
platform the audit could build and test is Linux; macOS and Windows depend on
the CI jobs and the manual checklist in RELEASE_CHECKLIST.md.

## Why no Windows ARM64 yet

- libmpv: the pinned shinchiro build is x86_64 only. An ARM64 libmpv must be
  sourced (or built) and pinned with a checksum like the x64 one.
- ASIO SDK bindings are x64-only in practice; an ARM64 build would ship
  without ASIO (`-NoAsio`).
- `build-msix.ps1 -Arch arm64` is wired up and refuses to run until
  `src-tauri/vendor/mpv/arm64/libmpv-2.dll` exists.
x64 Cued runs on Windows-on-ARM under emulation in the meantime.

## Platform notes

| Area | macOS | Windows | Linux |
|---|---|---|---|
| Audio | CoreAudio (cpal) | WASAPI, optional ASIO | PipeWire (native), ALSA fallback |
| Video | libmpv bundled (Resources) | libmpv-2.dll bundled | system libmpv |
| Config dir | `~/Library/Application Support/Cued` | `%APPDATA%\Cued` (virtualised per package under MSIX) | `~/.config/Cued` |
| Self-update | yes (direct build) | installer: yes · **Store: no** | AppImage/deb: yes |
| Sandbox | none (Developer ID) | MSIX full-trust | none |
| Permissions | prompts for local network / camera / mic / Apple Events | Windows privacy settings for camera / mic | — |
