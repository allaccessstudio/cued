# Corresponding source (GPL-3.0 §6)

Every Cued binary — the Windows installer, the Microsoft Store (MSIX) package,
the macOS disk image and the Linux packages — is object code of a GPL-3.0
work. This file says where the complete corresponding source is.

## Cued itself

The source for release `vX.Y.Z` is the git tag `vX.Y.Z` of
**https://github.com/allaccessstudio/cued**, and the "Source code" archives
attached to that GitHub release. That includes the build scripts and
configuration used to produce every package (`.github/workflows/release.yml`,
`scripts/`, `src-tauri/tauri*.conf.json`, the MSIX manifest template).

The repository is public (since 1 December 2026), so this part of the offer
is satisfied for every tagged release.

## libmpv and its libraries (bundled with the Windows and macOS builds)

Cued loads libmpv at runtime as an unmodified shared library. The bundled
binaries are third-party builds; their licences are GPL-2.0-or-later /
LGPL-2.1-or-later (mpv, FFmpeg built with GPL components, libass, …), which
are compatible with distribution alongside a GPL-3.0 work, but **you must
still provide their source when you distribute them**:

| Platform | Binary | Exact source |
|---|---|---|
| Windows x64 (1.5.14 and later) | `libmpv-2.dll` from `mpv-dev-x86_64-20261108-git-55d3feb45c.7z` (SHA-256 `7c147cb7…7994`, pinned in `release.yml`) | mpv commit `55d3feb45c`, FFmpeg commit `1ddef7d76d` (the version the DLL reports), plus the build recipe and every dependency source used by the shinchiro build: https://github.com/shinchiro/mpv-winbuild-cmake (commit matching 2026-11-08). Attached to each release as `THIRD_PARTY_SOURCES.txt` and the source archives it lists. |
| Windows x64 (up to 1.5.13) | `libmpv-2.dll` from `mpv-dev-x86_64-20260412-git-062f4bf.7z` (SHA-256 `f66f0407…7806`) | mpv commit `062f4bf`, FFmpeg commit `c29465bcb6` (the version the DLL reports), plus https://github.com/shinchiro/mpv-winbuild-cmake (commit matching 2026-04-12). The archives attached to those releases name FFmpeg by build date; `c29465bcb6` is the exact commit. |
| macOS (universal) | `libmpv.dylib` and the Homebrew libraries `scripts/bundle_macos_libs.sh` copies | The Homebrew formulae versions recorded in the release build log (`brew info --json=v2 mpv` and its dependency tree); each formula links its upstream source tarball |

> **Maintainer obligation:** mirror these source archives (the shinchiro
> source package for the pinned date, and the Homebrew source tarballs for the
> recorded versions) as assets of each GitHub release, so the source stays
> available for three years from the last binary distribution as §6(b)/(d)
> require — upstream download sites may delete old builds.

## Written offer

For three years after the last distribution of a given binary, the
maintainers will provide the complete corresponding source for that binary, on
request, for no more than the cost of physically performing the transfer.
Contact: see SECURITY.md (maintainer contact).
