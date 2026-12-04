**Cued {version}** — show control for theatre, concerts and live events. Free and open source (GPL-3.0).

> ⚠️ Rehearse before using any new version for a show. Report problems on the [issue tracker](https://github.com/allaccessstudio/cued/issues).

## Downloads

| Platform | File | Notes |
|---|---|---|
| Windows 10 / 11 (x64) | `Cued_{version}_x64-setup.exe` or `Cued_{version}_x64_en-US.msi` | **Not code-signed yet**, so Windows SmartScreen will warn. Choose *More info → Run anyway*. libmpv is included. |
| Linux (x86-64) | `Cued_{version}_amd64.deb`, `Cued-{version}-1.x86_64.rpm` or `Cued_{version}_amd64.AppImage` | The `.deb` installs libmpv for you. For the `.rpm` and the AppImage, install your distro's mpv library first (`mpv-libs` on Fedora, `libmpv2` on Debian/Ubuntu). |
| macOS | not included | Cued can't be signed and notarised for macOS yet, and macOS blocks unsigned apps. Build from source for now ([BUILDING.md](https://github.com/allaccessstudio/cued/blob/main/BUILDING.md)). |

Check your download against `SHA256SUMS.txt`. Every machine using sync must run the same Cued version.

## What's changed

