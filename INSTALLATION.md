# Installing Cued

Cued is free. There is no account, licence key or trial.

## Windows 10 (1809+) / 11 — x64
- **Installer:** download `Cued_X.Y.Z_x64-setup.exe` (or `.msi`) from the
  [Releases page](https://github.com/allaccessstudio/cued/releases/latest).
  libmpv is included. The installer fetches the WebView2 runtime if it is
  missing. The installers aren't code-signed yet, so SmartScreen asks you to
  confirm: *More info → Run anyway*.
- **Microsoft Store:** not listed yet.

## macOS 12+ (Apple silicon and Intel)
There is no macOS download yet: it will be published as a signed, notarised
`Cued_X.Y.Z_universal.dmg` once Apple signing is set up. Until then, build
Cued from source (BUILDING.md). macOS asks before Cued first uses the local
network, a camera or a microphone.

## Linux x86_64
- `.deb`: `sudo apt install ./Cued_X.Y.Z_amd64.deb` (pulls in libmpv)
- `.rpm` (Fedora, openSUSE): install libmpv first (`sudo dnf install mpv-libs`
  on Fedora), then `sudo dnf install ./Cued-X.Y.Z-1.x86_64.rpm`
- AppImage: install libmpv first (README.md → "Linux: libmpv"), then
  `chmod +x Cued_*.AppImage && ./Cued_*.AppImage`

## Uninstalling
Windows: Settings → Apps. macOS: delete Cued.app. Linux: `sudo apt remove cued` (or `sudo dnf remove cued`).
Settings and logs stay in the config folder listed in PRIVACY.md — delete it
for a clean removal (the Store version removes it automatically).
