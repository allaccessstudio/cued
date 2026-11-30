# macOS distribution — Developer ID, notarized, direct download

Decision (30 Nov 2026): **no Mac App Store listing.** Cued is distributed as a
notarized `.dmg` from your website / GitHub Releases, signed with your Apple
Developer ID. Reasons:

- The Mac App Store's terms are widely considered incompatible with GPL-3.0
  redistribution, and only *all* copyright holders could add an exception
  (GPL3_COMPLIANCE_REPORT.md, finding C2).
- Show control needs things the App Sandbox forbids or cripples: opening
  media anywhere on disk by relative path, running Script cues, driving other
  apps. Outside the store, no sandbox is needed and no feature is lost.

Status: **configured, not yet signed or notarized** — needs your Apple
Developer account and a Mac (or the CI macOS runner).

## What is configured

| Item | Where |
|---|---|
| Hardened runtime | `src-tauri/tauri.macos.conf.json` (`hardenedRuntime: true`) |
| Entitlements (camera, mic, Apple Events — no sandbox, no JIT, no library-validation bypass) | `src-tauri/macos/Cued.entitlements` |
| Usage descriptions (local network, camera, mic, Apple Events) | `src-tauri/Info.plist` |
| Universal binary (arm64 + x86_64), minimum macOS 12 | release workflow `universal-apple-darwin` |
| libmpv + dependencies signed with your identity before bundling | `scripts/macos_sign_dylibs.sh` (CI runs it when the secrets exist) |
| Signing + notarization in CI | `.github/workflows/release.yml` (macOS job) |

## One-time setup (you)

1. Apple Developer Program membership (US$99/yr).
2. Create a **Developer ID Application** certificate (Xcode → Settings →
   Accounts → Manage Certificates, or developer.apple.com). Export it as `.p12`.
3. Create an **app-specific password** at appleid.apple.com.
4. Repository secrets (Settings → Secrets and variables → Actions):
   `APPLE_CERTIFICATE` (base64 of the .p12), `APPLE_CERTIFICATE_PASSWORD`,
   `APPLE_SIGNING_IDENTITY` (`Developer ID Application: Name (TEAMID)`),
   `APPLE_ID`, `APPLE_PASSWORD` (app-specific), `APPLE_TEAM_ID`.
5. Push a tag `vX.Y.Z` → the release workflow signs every dylib, builds,
   signs and notarizes the app and staples the ticket.

## Verify a build (on a Mac)

```bash
codesign --verify --deep --strict --verbose=2 Cued.app
spctl --assess --type execute --verbose Cued.app      # "accepted, source=Notarized Developer ID"
xcrun stapler validate Cued.dmg
```

Then: open on a Mac that never ran Cued (no Gatekeeper warning), play audio,
video (libmpv), a Camera cue and a Mic cue (permission prompts appear), and an
OSC send (local-network prompt).

## Download page checklist

- [ ] Version, minimum macOS (12), "Universal (Apple silicon + Intel)"
- [ ] Link to source (GPL) and to SOURCE_OFFER.md
- [ ] SHA-256 of the .dmg
- [ ] Price: free
