# Releasing Cued

Releases are automatic. To ship a new version:

1. In the pull request with the finished work, bump `version` in
   `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and
   the `cued` entry in `src-tauri/Cargo.lock` (CI checks they match), and give
   CHANGELOG.md a `## X.Y.Z (date)` section — it becomes the release notes.
   Use `X.Y.Z-beta.N` for a pre-release.
2. Merge it. The *Release* workflow sees the new version on main and:
   builds Windows, Linux and macOS; attaches the installers, the GPL
   corresponding sources and `SHA256SUMS.txt` to a draft; checks every
   expected installer is attached and its checksum matches; then publishes
   the release with notes from `scripts/release_notes.py` (header and footer
   in `docs/release/`). If any step fails, the release stays a draft and
   nothing goes live.
3. macOS is built and attached only when the `APPLE_*` signing secrets
   exist; until then releases skip macOS (an unsigned build is never shipped,
   and waiting for a macOS runner would only delay Windows and Linux).
4. Upload the `.msix` (when the MSIX variables are configured) to Partner
   Center as a new submission (MICROSOFT_STORE_SUBMISSION.md).

A merge that doesn't change the version releases nothing. The workflow can
also be run by hand from the Actions tab with a tag, or by pushing a `v*` tag.
RELEASE_CHECKLIST.md lists the hands-on checks worth doing on real machines;
they are no longer a gate, so do them on the published build and fix forward.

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
`VITE_CUED_UPDATER: "on"` in the release workflow's build env.

Until then Cued updates from GitHub releases instead
(`src-tauri/src/commands/update_cmds.rs`): it asks the GitHub API for the
latest published release, downloads the file matching how it was installed
(AppImage, .deb, .rpm, Windows setup .exe) to Downloads, checks it against
the release's `SHA256SUMS.txt`, and installs it — the AppImage is swapped in
place and restarted, the Windows installer is started and Cued quits, and
.deb/.rpm open in the system installer. **Releases must keep publishing
`SHA256SUMS.txt`**: without a checksum for a file Cued won't install it and
only offers the release page. The checksum comes from the same release, so it
catches broken or tampered downloads in transit but is not a signature — the
signed updater above is the stronger option.
