# Releasing Cued

1. Update `version` in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json` (CI checks they match), and CHANGELOG.md.
2. Work through RELEASE_CHECKLIST.md.
3. `git tag vX.Y.Z && git push origin vX.Y.Z`.
4. The *Release* workflow builds every platform into a **draft** GitHub
   release, plus the MSIX artifact when the MSIX variables are configured, and
   attaches `SHA256SUMS.txt`. macOS is signed + notarized only when the
   `APPLE_*` secrets exist; otherwise the build is unsigned and must not be
   published as a release.
5. Attach the corresponding-source archives (SOURCE_OFFER.md) to the draft.
6. Publish the draft → direct-download users get the update (once the updater
   key is set up, see below). Upload the `.msix` to Partner Center as a new
   submission (MICROSOFT_STORE_SUBMISSION.md).

## Self-update key (direct-download builds)

The updater public key in `tauri.conf.json` is still **upstream Inkue's**, so
no Cued release can currently be installed through the in-app updater (by
design: nobody but the key holder can sign updates). To enable it:

```bash
pnpm tauri signer generate -w ~/.tauri/cued.key   # keep the private key secret
```
Put the printed public key in `plugins.updater.pubkey`, set
`bundle.createUpdaterArtifacts` to `true`, add the secrets
`TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and set
`VITE_CUED_UPDATER: "on"` in the release workflow's build env. Until then the
app's About box has a **Download Updates** button that opens the Releases page
instead of checking a feed that doesn't exist.
