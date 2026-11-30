# Production readiness report — Cued

Date: 30 November 2026 · Repository: `allaccessstudio/cued` (`main`)
Audit environment: **Linux only** (Ubuntu 24.04 container, 2 CPU). No macOS
or Windows machine, Apple Developer account or Partner Center account was
available. Every result below says where it was actually run.

Severity scale: CRITICAL · HIGH · MEDIUM · LOW · INFORMATIONAL.

---

## 1. Overall project status

**NOT RELEASE READY** — the code and packaging are ready for the platform
test passes, but nothing may be published until:

- the libmpv/FFmpeg source is attached to the release (GPL C1). Cued's own
  source is now public, so that part is done;
- the Windows and macOS builds have been installed and smoke-tested on real
  machines (they have only been configured, and compiled in CI on push);
- the macOS build is signed and notarized with your Developer ID.

The Linux build was compiled, tested and run end to end in this audit.

## 2. Rust engineering

Architecture (unchanged, sound): Tauri v2 app in three layers —
`engine/` (lock-free real-time audio via cpal, libmpv video compositor, DMX,
MIDI, OSC, timecode), `cue/` (one type per cue behind a `Cue` trait, a
registry, JSON serialisation), `show/` (cue lists, playhead, transport, event
loop) — plus `qlab_import/` and a React/Zustand UI talking over `invoke`/events.
The real-time audio callback is allocation- and lock-free (ring buffers,
atomics, write-once `UnsafeCell`s set before a voice is submitted).

Changes made in this audit:

| Severity | Finding | Fix |
|---|---|---|
| **HIGH** | Intermittent **segfault** (~40% of runs of `media_decode_tests`): the libmpv decode fallback `dlclose`d libmpv while mpv's Lua script thread was still running. In the app: a crash when decoding a file symphonia can't read. | libmpv is loaded once per process and never unloaded (`MpvLib::shared`); the decode instance runs with no config, scripts or ytdl. 30/30 clean runs after. |
| MEDIUM | `CueList::get_mut_recursive` returned a reference from a raw pointer (`unsafe`). | Rewritten in safe Rust (index path, then mutable walk). |
| LOW | `chrono` (direct dependency) flagged unmaintained by RustSec. | Kept (no vulnerability); replace with `time`/`jiff` in a later refactor. |
| LOW | The inherited code was never rustfmt-formatted. | Reformatted in one mechanical commit (listed in `.git-blame-ignore-revs`); `cargo fmt --check` now runs in CI. Upstream Inkue fixes now need porting by hand rather than a clean merge. |
| INFO | 238 `unsafe` blocks remain, almost all FFI to libmpv / OpenGL / Win32 / CoreAudio with `SAFETY` comments; the rest are the documented write-before-submit voice fields. | Reviewed; no change needed. |

Earlier rounds (in this fork) added: Target cue, hotkey triggers, MSC/SysEx/
pitch-bend MIDI, UDP network messages, UI zoom, and a large set of QLab-import
fixes — see CHANGES-CUED.md.

## 3. Security

| Severity | Finding | Fix / status |
|---|---|---|
| **HIGH** | **Script cues run arbitrary programs**, and a workspace from someone else could contain them. | On open, Cued lists every armed Script cue's command and asks; declining disarms them. Approval is remembered per file *and* per exact command set. |
| **HIGH** | 17 RustSec advisories in dependencies (rustls, url, cookie, zip, quick-xml, tokio, ringbuf double-free, …). | `cargo update` + ringbuf 0.5 → **0 vulnerabilities**. ringbuf's bug wasn't reachable (Cued never calls `skip`/`clear`), but it's fixed anyway. |
| MEDIUM | QLab import of a hostile file could exhaust memory (keyed-archive "billion laughs"), or read an arbitrarily large file. | 256 MB file cap; expansion budget proportional to object count (hard cap 40M nodes); regression test runs in 2.4 s. |
| MEDIUM | No Content-Security-Policy on the WebView. | Strict CSP (no remote script/connect, no `eval`, `object-src 'none'`), **verified by running the app**. Dev mode is unchanged (`devCsp: null`). |
| MEDIUM | The UI loaded its font from **Google Fonts at every launch** (an IP leak to a third party, and it broke offline). | Font bundled (`@fontsource/space-grotesk`, OFL). |
| LOW | Collect & Save with a workspace named `..` wrote into the parent of the chosen folder. | Name sanitised. |
| LOW | OSC remote control had no authentication. | **Fixed:** optional QLab-style passcode (`/connect`), on top of the IP allow-list; still off by default. Plain UDP, so not encryption — documented. |
| LOW | A MIDI or timecode trigger arriving *during* the Script-cue trust dialog could fire a script before the operator answers. | **Fixed:** the engine blocks all Script cues from the moment a file is opened until the prompt is answered (`script_lock_tests`). |
| INFO | The updater public key is upstream Inkue's, so no update can currently install. | By design until you generate Cued's key (RELEASE.md). |

Not found: no telemetry, no hard-coded secrets, no shell invocation with
user strings (Script cue uses `Command::new` with an argument vector), no
network listener enabled by default, workspace JSON parsing is depth-limited
by serde_json.

## 4. Performance

| Finding | Status |
|---|---|
| The archive resolver cloned memoised objects on every reference without bound. | Budgeted (see Security). |
| Launch blocked on a remote font request when online, with a fallback-font flash offline. | Removed (bundled font). |
| Real-time audio path | Reviewed: still allocation- and lock-free. |
| Long audio held entirely in RAM (~1.4 GB/hour) — Inkue #20. | **Fixed:** decodes past 256 MB stream to a memory-mapped disk cache with a prefetch thread; 25-min file peaks at 261 MB RSS instead of > 549 MB. |

No further bottlenecks were measured. The upstream project already optimised
the UI repaint rate and event loop (see PROGRESS.md).

## 5. GPL-3.0 compliance

See **GPL3_COMPLIANCE_REPORT.md**. Verified: complete GPL-3.0 LICENSE, all 648
Rust crates and the npm runtime dependencies under compatible licences
(enforced by `cargo deny`), ASIO SDK used under its GPL-3.0 option, OFL fonts,
NOTICE / modification notices / About-box credit added, source offer written.

Unresolved:

- **C1 CRITICAL** — the repository is private, so recipients can't get the
  source. Bundled libmpv/FFmpeg source must also be mirrored per release.
- **M1** — the Microsoft Store listing must use a custom licence (GPL), not
  the Store's standard terms. **Legal review** recommended.
- **C2** — Mac App Store avoided by decision (Developer ID download instead).

## 6. macOS readiness

| Item | Result |
|---|---|
| Compilation on macOS | **Verified in CI** on GitHub's macOS runner (commit f876c4d): clippy `-D warnings` clean, 650 unit tests + all integration suites pass. Not yet bundled, launched or tested by a person. |
| Apple silicon + Intel | Configured as a universal binary (existing release job, merged universal libmpv). |
| Bundle / Info.plist / icons | Present: usage descriptions for local network, camera, mic, Apple Events. |
| Sandbox | **Not sandboxed (intentional)**: Developer ID distribution, no feature loss. |
| Hardened runtime + entitlements | Configured (`Cued.entitlements`, minimal: camera, audio-input, apple-events). |
| Signing / notarization | Configured in CI, gated on your secrets. **Not performed.** |
| Bundle generation | Not run locally. |

## 7. Apple App Store readiness

**Not applicable — by decision** (30 Nov 2026): no Mac App Store listing.
Rationale: GPL-3.0 conflict (C2) and the sandbox restrictions on core
features. See MACOS_DISTRIBUTION.md for the direct-download plan.

## 8. Windows readiness

| Item | Result |
|---|---|
| Compilation on Windows | **Verified in CI** on `windows-latest` (commit f876c4d): clippy `-D warnings` clean for the normal and Store builds, full test suite passes. Not yet installed or tested by a person. |
| x86_64 | Supported (existing release job: MSI/NSIS + ASIO). |
| ARM64 | **Not supported yet** — needs an ARM64 libmpv (CROSS_PLATFORM_COMPATIBILITY.md). |
| Installation / upgrade / uninstall testing | **Not performed.** |
| MSIX packaging | Script + manifest written; **not yet run.** |

## 9. Microsoft Store readiness

Completed: MSIX manifest (runFullTrust only, shared font, VCLibs dependency),
`build-msix.ps1`, CI job (gated on package-identity variables), Store build
without a self-updater (Store policy), draft listing, pricing **Free**,
category, keywords, screenshot and certification checklists
(MICROSOFT_STORE_SUBMISSION.md), privacy policy text (PRIVACY.md).

Outstanding: Partner Center account and name reservation, package identity
values, first MSIX build and Windows App Certification Kit pass, a public
privacy-policy URL, screenshots, the IARC rating questionnaire, custom
licence = GPL, and source availability (C1).

## 10. Free distribution

The app has no paid features, licence checks, trials, accounts, payments or
in-app purchases — nothing was added. Intended pricing is **Free** on the
Microsoft Store and the direct download. Store-account action outstanding:
choose *Free* in Partner Center → Pricing and availability.

## 11. Automated testing (commands actually run, Linux)

| Command | Result |
|---|---|
| `cargo test` (src-tauri) | **Pass** — 655 unit tests (incl. merged PR #17); integration: crossfade 18, cue_behavior 32, media_decode 17, qlab_import_synthetic 5, registry_contract 7, transport_go 22, workspace_persistence 15; 3 ignored (need a camera / a real QLab file). |
| `media_decode_tests` ×30 after the libmpv fix | 30/30 pass (crashed ~2 in 5 before) |
| `cargo clippy --all-targets -- -D warnings` | **Pass** (default and `--features store`) |
| `cargo audit` | **0 vulnerabilities**; 6 unmaintained + 1 unsound (glib, Linux GTK) notices — all transitive except `chrono` |
| `cargo deny check` | **Pass** — advisories, bans, licences, sources |
| `cargo fmt --all -- --check` | **Pass** — codebase reformatted (own commit, in `.git-blame-ignore-revs`); enforced in CI |
| `pnpm build` (tsc + vite), `pnpm test` | **Pass** — 89 Vitest tests in 11 files |
| `cargo build --release --bin cued` (Linux, LTO) | **Pass** — 12 min 59 s, no warnings, 24 MB binary; release binary launched under Xvfb, UI rendered, Audio cue added |
| App launched under Xvfb (Linux) | UI renders under the CSP; Target cue created and inspected; hotkey recorded and fired a cue; crash recovery restored the show; works with no audio or MIDI device |

Not run: anything on macOS or Windows, packaging, signing, installation,
`--all-features` (includes `asio-support`, Windows-only).

## 12. Outstanding issues (blocking release)

1. **C1** — attach the libmpv/FFmpeg source archives to the first release (the Cued source is public).
2. macOS and Windows manual test passes (RELEASE_CHECKLIST.md).
3. macOS signing + notarization (needs your Developer ID).
4. Microsoft Store: package identity, first MSIX build + WACK, listing assets.

Non-blocking: `chrono` replacement, a passcode for
OSC, Windows ARM64, Cued's own updater key.

## 13. Required developer actions

| Needs | Action |
|---|---|
| Apple Developer account | Developer ID Application certificate, app-specific password, six `APPLE_*` repository secrets (MACOS_DISTRIBUTION.md) |
| Microsoft Partner Center | Account, reserve "Cued", copy package identity into the `MSIX_*` repository variables, submission |
| Identity verification | Partner Center publisher verification (company accounts) |
| Signing credentials | Apple: as above. Windows Store: none (the Store signs). Updater: `pnpm tauri signer generate` (RELEASE.md) |
| Legal review | Store licence terms vs GPL (M1); confirm the source-offer approach (C1) |
| Store screenshots | 1366×768+ desktop screenshots; logos |
| Privacy policy publication | Host PRIVACY.md at a public URL |
| Human review | Run RELEASE_CHECKLIST.md on real Windows and Mac machines; import a real QLab workspace |

## 14. Final release decision

| Target | Decision |
|---|---|
| macOS application readiness | **NOT READY** — not built or tested on macOS in this audit; signing pending |
| Apple Mac App Store readiness | **NOT APPLICABLE** — not pursued (GPL conflict, by decision) |
| Windows application readiness | **NOT READY** — not built or tested on Windows in this audit |
| Microsoft Store readiness | **NOT READY** — package configured; account, build, certification and assets pending |
| GPL-3.0 compliance readiness | **READY WITH WARNINGS** — source public; attach the libmpv/FFmpeg source to each binary release |
| Linux (bonus) | **READY WITH WARNINGS** — compiled, all tests pass, app runs; publish once C1 is resolved |
