# Installing Cued

Cued is free. There is no account, licence key or trial.

## Windows 10 (1809+) / 11 — x64
- **Microsoft Store:** search for *Cued* → Get. Updates arrive through the Store.
- **Installer:** download `Cued_X.Y.Z_x64-setup.exe` (or `.msi`) from the
  Releases page. libmpv is included. The installer fetches the WebView2
  runtime if it is missing.

## macOS 12+ (Apple silicon and Intel)
Download `Cued_X.Y.Z_universal.dmg`, open it, drag Cued to Applications. The
app is signed and notarized, so it opens without a Gatekeeper warning. macOS
asks before Cued first uses the local network, a camera or a microphone.

## Linux x86_64
- `.deb`: `sudo apt install ./Cued_X.Y.Z_amd64.deb` (pulls in libmpv)
- AppImage: install libmpv first (README.md → "Linux: libmpv"), then
  `chmod +x Cued_*.AppImage && ./Cued_*.AppImage`

## Uninstalling
Windows: Settings → Apps. macOS: delete Cued.app. Linux: `sudo apt remove cued`.
Settings and logs stay in the config folder listed in PRIVACY.md — delete it
for a clean removal (the Store version removes it automatically).
