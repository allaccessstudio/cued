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

Cued's own updater public key is in `tauri.conf.json` (`plugins.updater.pubkey`).
The private key and its password are kept off the repository; to sign
releases, add them as the repository secrets `TAURI_SIGNING_PRIVATE_KEY`
(the whole key file) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. When that
secret exists the release workflow turns on `bundle.createUpdaterArtifacts`
and `VITE_CUED_UPDATER=on` for the build, tauri-action signs the bundles and
uploads `latest.json`, and publishing waits until `latest.json` and the
signatures are attached. **Losing the private key means installed copies can
no longer be updated through the signed feed** — keep it backed up. To rotate
it, generate a new pair with `pnpm tauri signer generate`, ship a release
that carries the new public key (signed with the old key), then switch the
secrets.

A signed build checks `latest.json` first and falls back to the GitHub
release check below when the feed is missing or has no entry for how it was
installed (for example a `.deb` or `.rpm`).

Builds without the key (and the fallback above) update from GitHub releases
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
