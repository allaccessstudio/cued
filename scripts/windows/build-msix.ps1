<#
.SYNOPSIS
  Build the Microsoft Store (MSIX) package of Cued.

.DESCRIPTION
  1. Builds the app with the Store channel: frontend VITE_CUED_CHANNEL=store,
     Rust feature `store` (self-updater compiled out — the Store updates it).
  2. Lays out the package: cued.exe, libmpv-2.dll, the shared font, logos,
     licences (GPL + third-party notices + source offer).
  3. Fills src-tauri/windows/msix/AppxManifest.xml.in with the identity
     Partner Center assigned, and packs it with makeappx.

  The resulting .msix is UNSIGNED, which is what Partner Center expects: the
  Store signs it. To sideload-test locally, pass -CertificatePath with a
  self-signed .pfx whose subject equals -Publisher (see BUILDING.md).

.EXAMPLE
  ./scripts/windows/build-msix.ps1 `
    -IdentityName "12345YourOrg.Cued" `
    -Publisher "CN=00000000-1111-2222-3333-444444444444" `
    -PublisherDisplayName "All Access Studio"
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)] [string] $IdentityName,
  [Parameter(Mandatory = $true)] [string] $Publisher,
  [Parameter(Mandatory = $true)] [string] $PublisherDisplayName,
  [ValidateSet("x64", "arm64")] [string] $Arch = "x64",
  [switch] $NoAsio,
  [string] $CertificatePath,
  [string] $CertificatePassword,
  [string] $OutDir = "dist-msix"
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$Root = Resolve-Path (Join-Path $PSScriptRoot "../..")
Set-Location $Root

# --- Version: X.Y.Z from tauri.conf.json → X.Y.Z.0 (the Store reserves the 4th part)
$conf = Get-Content "src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json
if ($conf.version -notmatch '^\d+\.\d+\.\d+$') { throw "tauri.conf.json version '$($conf.version)' is not X.Y.Z" }
$Version = "$($conf.version).0"

$Target = if ($Arch -eq "arm64") { "aarch64-pc-windows-msvc" } else { "x86_64-pc-windows-msvc" }
if ($Arch -eq "arm64" -and -not (Test-Path "src-tauri/vendor/mpv/arm64/libmpv-2.dll")) {
  throw "ARM64 needs an ARM64 libmpv-2.dll in src-tauri/vendor/mpv/arm64/ (none is pinned yet — see CROSS_PLATFORM_COMPATIBILITY.md)."
}
$features = @("store")
if (-not $NoAsio -and $Arch -eq "x64") { $features += "asio-support" }

# --- 1. Build (no installer bundle: MSIX is assembled below)
$env:VITE_CUED_CHANNEL = "store"
pnpm install --frozen-lockfile
pnpm tauri build --no-bundle --target $Target --features ($features -join ",")
if ($LASTEXITCODE -ne 0) { throw "tauri build failed" }

$Bin = "src-tauri/target/$Target/release"
$Dll = if ($Arch -eq "arm64") { "src-tauri/vendor/mpv/arm64/libmpv-2.dll" } else { "src-tauri/vendor/mpv/libmpv-2.dll" }
foreach ($f in @("$Bin/cued.exe", $Dll)) { if (-not (Test-Path $f)) { throw "missing $f" } }

# --- 2. Layout
$Layout = Join-Path $OutDir "layout-$Arch"
if (Test-Path $Layout) { Remove-Item -Recurse -Force $Layout }
New-Item -ItemType Directory -Force "$Layout/Assets", "$Layout/Fonts", "$Layout/licenses" | Out-Null
Copy-Item "$Bin/cued.exe" $Layout
Copy-Item $Dll "$Layout/libmpv-2.dll"
Copy-Item "vendor/fonts/DSEG7Classic-Regular.ttf" "$Layout/Fonts/"
foreach ($logo in "StoreLogo", "Square44x44Logo", "Square71x71Logo", "Square150x150Logo", "Square310x310Logo") {
  Copy-Item "src-tauri/icons/$logo.png" "$Layout/Assets/$logo.png"
}
# GPL §4/§6: licence text, notices and the source offer travel with the binary.
Copy-Item "LICENSE" "$Layout/licenses/LICENSE.txt"
foreach ($f in "NOTICE", "THIRD_PARTY_NOTICES.md", "SOURCE_OFFER.md") {
  if (Test-Path $f) { Copy-Item $f "$Layout/licenses/" }
}
Copy-Item "vendor/fonts/DSEG-LICENSE.txt" "$Layout/licenses/"

# --- 3. Manifest
$manifest = Get-Content "src-tauri/windows/msix/AppxManifest.xml.in" -Raw
$esc = { param($s) [System.Security.SecurityElement]::Escape($s) }
$manifest = $manifest.Replace("@IDENTITY_NAME@", (& $esc $IdentityName)).
  Replace("@PUBLISHER@", (& $esc $Publisher)).
  Replace("@PUBLISHER_DISPLAY_NAME@", (& $esc $PublisherDisplayName)).
  Replace("@VERSION@", $Version).
  Replace("@ARCH@", $Arch)
Set-Content -Path "$Layout/AppxManifest.xml" -Value $manifest -Encoding UTF8

# --- 4. Pack with the newest Windows SDK makeappx
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
  Sort-Object FullName -Descending | Select-Object -First 1
if (-not $sdk) { throw "makeappx.exe not found — install the Windows 10/11 SDK" }
$Msix = Join-Path $OutDir "Cued_${Version}_$Arch.msix"
& $sdk.FullName pack /o /d $Layout /p $Msix
if ($LASTEXITCODE -ne 0) { throw "makeappx failed" }

# --- 5. Optional local signing (sideload testing only; the Store signs uploads)
if ($CertificatePath) {
  $signtool = Join-Path $sdk.DirectoryName "signtool.exe"
  $signArgs = @("sign", "/fd", "SHA256", "/f", $CertificatePath)
  if ($CertificatePassword) { $signArgs += @("/p", $CertificatePassword) }
  & $signtool @signArgs $Msix
  if ($LASTEXITCODE -ne 0) { throw "signtool failed" }
  Write-Host "Signed with a local test certificate for sideloading. For the Store, rebuild without -CertificatePath and upload that (the Store signs it)."
}

Write-Host "MSIX ready: $Msix"
