#!/usr/bin/env bash
# macos_sign_dylibs.sh — sign every bundled dylib with a Developer ID identity,
# hardened runtime and a secure timestamp, as Apple notarization requires.
#
# Usage: APPLE_SIGNING_IDENTITY="Developer ID Application: Name (TEAMID)" \
#          scripts/macos_sign_dylibs.sh src-tauri/vendor/mpv/macos
#
# Run after merge_universal_macos_libs.sh and before `tauri build`: Tauri signs
# the app and its main binary, but the libmpv bundle ships as Resources, which
# it does not sign — and notarization rejects any ad-hoc-signed Mach-O.
# Without APPLE_SIGNING_IDENTITY the dylibs keep their ad-hoc signature (fine
# for development; such a build cannot be notarized).

set -euo pipefail
DIR="${1:?usage: $0 <dylib-dir>}"
IDENTITY="${APPLE_SIGNING_IDENTITY:-}"

if [[ -z "$IDENTITY" ]]; then
  echo "APPLE_SIGNING_IDENTITY not set — leaving ad-hoc signatures (not notarizable)."
  exit 0
fi

shopt -s nullglob
count=0
for dylib in "$DIR"/*.dylib; do
  codesign --force --options runtime --timestamp --sign "$IDENTITY" "$dylib"
  codesign --verify --strict "$dylib"
  count=$((count + 1))
done
echo "Signed $count dylib(s) with: $IDENTITY"
