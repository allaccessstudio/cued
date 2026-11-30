# Building Cued

## Prerequisites (all platforms)

- Rust stable (MSVC toolchain on Windows), Node.js 20+, pnpm 10
- libmpv (video/image cues):
  - Windows: `src-tauri/vendor/mpv/libmpv-2.dll` — the pinned build in
    `.github/workflows/release.yml` (URL + SHA-256)
  - macOS: `brew install mpv`, then `bash scripts/bundle_macos_libs.sh`
  - Linux: `libmpv-dev` (Debian/Ubuntu) or your distro's mpv package
- Linux system packages: see the `check-linux` job in `.github/workflows/ci.yml`
- Windows ASIO: LLVM (`LIBCLANG_PATH`) — the SDK is vendored

## Develop

```bash
pnpm install
pnpm tauri dev                 # pnpm tauri:dev on Windows for ASIO
```

## Test (what CI runs)

```bash
pnpm build && pnpm test                         # TypeScript + Vitest
cd src-tauri
cargo test                                      # unit + integration
cargo clippy --all-targets -- -D warnings
cargo audit && cargo deny check                 # dependency advisories / licences
```

## Release builds

| Output | Command |
|---|---|
| Direct-download installers (dmg / msi + nsis / deb + AppImage) | `pnpm tauri build` (`pnpm tauri:build` on Windows for ASIO) |
| Microsoft Store MSIX | `./scripts/windows/build-msix.ps1 -IdentityName … -Publisher … -PublisherDisplayName …` |
| macOS signed + notarized | set the `APPLE_*` variables (MACOS_DISTRIBUTION.md), run `scripts/macos_sign_dylibs.sh src-tauri/vendor/mpv/macos`, then `pnpm tauri build --target universal-apple-darwin` |

### Sideload-testing an MSIX locally

```powershell
# self-signed cert whose subject matches -Publisher (test only)
$cert = New-SelfSignedCertificate -Type Custom -Subject "CN=CuedTest" `
  -KeyUsage DigitalSignature -CertStoreLocation Cert:\CurrentUser\My `
  -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
Export-PfxCertificate -Cert $cert -FilePath cuedtest.pfx -Password (ConvertTo-SecureString test -AsPlainText -Force)
# trust it: import cuedtest.pfx into LocalMachine\TrustedPeople (admin)
./scripts/windows/build-msix.ps1 -IdentityName CuedTest -Publisher "CN=CuedTest" `
  -PublisherDisplayName Test -CertificatePath cuedtest.pfx -CertificatePassword test
Add-AppxPackage dist-msix\Cued_*_x64.msix
```
