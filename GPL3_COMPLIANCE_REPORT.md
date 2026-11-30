# GPL-3.0 compliance report — Cued

Date: 30 November 2026 · Scope: repository `allaccessstudio/cued` at the
commit containing this file · Author: automated engineering audit (not legal
advice — items marked **LEGAL REVIEW** need a qualified lawyer).

## Summary

| Area | Status |
|---|---|
| Licence of the project | GPL-3.0-or-later, unchanged from upstream Inkue |
| LICENSE file | Complete, unmodified GPL v3 text (674 lines, FSF wording) |
| Copyright / modification notices (§5a) | **Added**: NOTICE, README fork notice, CHANGES-CUED.md, About dialog credit, git history |
| Third-party licences | All Rust and npm dependencies GPL-3.0-compatible; enforced by `cargo deny` in CI |
| Bundled binaries (libmpv/FFmpeg) | Compatible licences, but **source must be supplied** — see C1 |
| Corresponding source (§6) | Cued source: **satisfied** (repository public since 1 Dec 2026). Bundled libmpv/FFmpeg source: to mirror per release — see C1 |
| Microsoft Store | Workable for GPL apps — see M1 |
| Mac App Store | **Not used** (decision 30 Nov 2026) — see C2 |
| Installation Information (§6, "User Products") | Assessed — see M2 |

## Findings

### C1 — HIGH (was CRITICAL) — bundled libmpv/FFmpeg source must accompany releases

**Update 1 Dec 2026:** the repository is now public, so Cued's own source is
available for every tagged release. What remains is the third-party part below.

GPL-3.0 §6 requires that anyone who receives object code (an installer, an
MSIX, a .dmg) can obtain the complete corresponding source, including the
scripts used to build and install it. Today:

- `allaccessstudio/cued` is a **private** repository. Its source offer
  (SOURCE_OFFER.md) points there, so recipients could not use it.
- The Windows and macOS builds **bundle third-party GPL/LGPL binaries**
  (libmpv, FFmpeg and Homebrew dependencies). Distributing those binaries
  carries the same §6 duty for *their* source. The Windows build is pinned
  (`mpv-dev-x86_64-20260412-git-062f4bf.7z`, SHA-256 in `release.yml`), which
  makes the matching source identifiable; the macOS set comes from whatever
  Homebrew ships on the build day and must be recorded per release.

**Required before the first public binary:** either make the repository
public, or attach the source archive of the tagged commit to every download
location and the Store listing. Also mirror the libmpv/FFmpeg (shinchiro
build) and Homebrew source archives as release assets, and keep them for three
years after the last binary distribution (§6(b)/(d)). RELEASE_CHECKLIST.md
lists this as a release gate.

### C2 — CRITICAL (resolved by decision) — Mac App Store

Apple's App Store terms impose usage rules on distributed apps that are widely
considered incompatible with GPL-3.0 §10 ("no further restrictions"); VLC was
withdrawn from the App Store in 2011 over this. The only remedy is an
additional permission (§7) granted by **every** copyright holder. Cued is a
fork: most of the code belongs to the Inkue contributors, so the Cued
maintainers cannot grant it alone.

Resolution: Cued is **not** submitted to the Mac App Store. macOS users get a
Developer ID–signed, notarized direct download, which raises no GPL issue.
Revisiting this would need written §7 permission from all upstream
contributors (**LEGAL REVIEW**).

### M1 — MEDIUM — Microsoft Store terms (LEGAL REVIEW recommended)

- Microsoft's current policy allows open-source apps when they are listed by
  the creator or by a party holding an appropriate licence. GPL-3.0 gives any
  recipient that licence; the listing should still name the upstream project
  and link the source (the draft listing in MICROSOFT_STORE_SUBMISSION.md does).
- The Microsoft Store's Standard Application License Terms restrict copying
  and reverse engineering, which conflicts with GPL freedoms. Microsoft's App
  Developer Agreement lets the publisher supply **its own licence terms**
  instead of the standard ones. **Select a custom licence in Partner Center
  and link the GPL-3.0**, so the Store's standard terms are never the app's
  licence. A lawyer should confirm the current Agreement wording before the
  first submission.
- MSIX is unsigned on upload and signed by Microsoft. That is a distribution
  mechanism, not a restriction on running modified versions: users can still
  install modified builds of Cued through the direct installer (see M2).

### M2 — MEDIUM — "Installation Information" (§6, User Products)

§6 requires Installation Information when object code is conveyed in a "User
Product" (consumer hardware) and the conveyor can install modified software
on it. Cued is distributed for general-purpose PCs and Macs, not locked
devices. Users can build and run modified versions (BUILDING.md), install the
Windows installer or a self-signed MSIX (BUILDING.md → *Sideload-testing*),
and run unsigned or self-signed macOS builds (right-click → Open). No
Installation Information beyond the build documentation is required. The
signing keys (Apple Developer ID, the updater key) do not have to be
disclosed, because no device refuses to run modified code.

### L1 — LOW — per-file licence headers

Source files carry no per-file copyright/SPDX header (inherited from Inkue).
GPL-3.0 recommends but does not require them. The top-level LICENSE, NOTICE
and README make the licence unambiguous. Optional: add
`// SPDX-License-Identifier: GPL-3.0-or-later` headers in a dedicated commit.

### L2 — LOW — upstream attribution in the UI

Done: the About dialog credits Inkue and links upstream. The trademark
disclaimers (QLab / Figure 53, ASIO / Steinberg) are kept.

## Third-party inventory

### Rust crates (648 packages, `cargo deny list`)

Licence families present, all compatible with distribution under GPL-3.0:
MIT, Apache-2.0 (including the LLVM exception), BSD-2/3-Clause, ISC, Zlib,
0BSD, MIT-0, Unicode-3.0, Unlicense, CC0-1.0, CDLA-Permissive-2.0
(webpki-root-certs data), **MPL-2.0** (symphonia audio decoders, cssparser,
selectors — GPL-compatible via MPL §3.3; MPL files stay under MPL and their
source is available from crates.io), and LGPL-2.1-or-later (the r-efi option,
multi-licensed). `deny.toml` enforces this list in CI.

### npm (runtime)

React, react-dom, scheduler, zustand, loose-envify, js-tokens (MIT);
@tauri-apps/* (MIT OR Apache-2.0); **@fontsource/space-grotesk (SIL OFL 1.1)**,
the UI font, now bundled instead of loaded from Google.

### Vendored / bundled

| Component | Licence | Note |
|---|---|---|
| Steinberg ASIO SDK (`vendor/asiosdk`) | Dual: proprietary **or GPL-3.0** | Used under the GPL-3.0 option (Windows ASIO builds). Keep `LICENSE.txt` |
| DSEG7 Classic font | SIL OFL 1.1 | `vendor/fonts/DSEG-LICENSE.txt` ships with the MSIX |
| libmpv + FFmpeg (Windows, macOS) | GPL-2.0+/LGPL-2.1+ (as built) | Loaded at runtime; source obligation — C1 |
| WebView2 (Windows) / WebKit (macOS, Linux) | OS components | System libraries — not part of the corresponding source (§1) |

## Distribution checklist (every release)

- [ ] Repository public **or** source archive attached to each download and the Store listing
- [ ] libmpv / FFmpeg / Homebrew source archives attached to the release
- [ ] LICENSE, NOTICE, THIRD_PARTY notices inside every package (the MSIX
      layout copies them into `licenses/`; the Tauri bundles include LICENSE via
      `bundle.licenseFile`)
- [ ] Store listing: custom licence = GPL-3.0, link to the source
- [ ] No additional restrictions added in EULAs, store terms or the app
