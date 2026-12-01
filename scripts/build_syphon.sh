#!/usr/bin/env bash
# Build Syphon.framework (BSD licence) from a pinned upstream commit, universal
# (arm64 + x86_64), unsigned — the release job signs it with the app.
# usage: scripts/build_syphon.sh <output dir>   → <output dir>/Syphon.framework
set -euo pipefail
OUT="${1:?output dir}"
COMMIT=f4761677a45b8034a3c2069ec0f3d2553da81fba
SRC="$(mktemp -d)/Syphon-Framework"
git init -q "$SRC"
git -C "$SRC" remote add origin https://github.com/Syphon/Syphon-Framework
git -C "$SRC" fetch -q --depth 1 origin "$COMMIT"
git -C "$SRC" checkout -q FETCH_HEAD
xcodebuild -quiet -project "$SRC/Syphon.xcodeproj" -scheme Syphon -configuration Release \
  ARCHS="arm64 x86_64" ONLY_ACTIVE_ARCH=NO MACOSX_DEPLOYMENT_TARGET=12.0 \
  CODE_SIGNING_ALLOWED=NO CONFIGURATION_BUILD_DIR="$SRC/build" build
mkdir -p "$OUT"
rm -rf "$OUT/Syphon.framework"
cp -R "$SRC/build/Syphon.framework" "$OUT/"
cp "$SRC/License.txt" "$OUT/Syphon-License.txt"
echo "Syphon.framework → $OUT"
