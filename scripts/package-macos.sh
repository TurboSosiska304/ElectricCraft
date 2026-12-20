#!/usr/bin/env bash
# Build the unsigned/open-only macOS .app bundle and DMG.
# The bundle is ad-hoc signed only; it is not Developer ID signed or notarized.
# Usage: scripts/package-macos.sh <bin-dir> [out-dir]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${1:?usage: package-macos.sh <bin-dir> [out-dir]}"
OUT_DIR="${2:-$ROOT/dist/release}"
if [ ! -d "$BIN_DIR" ]; then
  echo "bin directory not found: $BIN_DIR" >&2
  exit 1
fi
BIN_DIR="$(cd "$BIN_DIR" && pwd)"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)}"

for b in electriccraft ec; do
  if [ ! -x "$BIN_DIR/$b" ]; then
    echo "missing executable: $BIN_DIR/$b" >&2
    exit 1
  fi
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
APP="$WORK/dmg/ElectricCraft.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$WORK/icon.iconset"

cp "$BIN_DIR/electriccraft" "$APP/Contents/MacOS/electriccraft"
cp "$BIN_DIR/ec" "$APP/Contents/MacOS/ec"
chmod 755 "$APP/Contents/MacOS/electriccraft" "$APP/Contents/MacOS/ec"
cp "$ROOT/README.md" "$APP/Contents/Resources/README.md"
cp "$ROOT/LICENSE" "$APP/Contents/Resources/LICENSE"
cp "$ROOT/assets/icons/electriccraft-1024.png" "$WORK/icon-source.png"

# Build .icns from the 1024px PNG using the standard macOS tools.
for spec in "16 icon_16x16.png" "32 icon_16x16@2x.png" "32 icon_32x32.png" \
            "64 icon_32x32@2x.png" "128 icon_128x128.png" "256 icon_128x128@2x.png" \
            "256 icon_256x256.png" "512 icon_256x256@2x.png" "512 icon_512x512.png" \
            "1024 icon_512x512@2x.png"; do
  set -- $spec
  sips -z "$1" "$1" "$WORK/icon-source.png" --out "$WORK/icon.iconset/$2" >/dev/null
done
iconutil -c icns "$WORK/icon.iconset" -o "$APP/Contents/Resources/electriccraft.icns"

sed "s/@VERSION@/${VERSION}/g" "$ROOT/installer/macos/Info.plist.in" > "$APP/Contents/Info.plist"
# Ad-hoc signature lets macOS inspect a valid bundle; it is not a Developer ID.
codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true

ln -s /Applications "$WORK/dmg/Applications"
hdiutil create -volname "ElectricCraft ${VERSION}" -srcfolder "$WORK/dmg" -ov -format UDZO \
  "$OUT_DIR/ElectricCraft-${VERSION}-macos-universal.dmg" >/dev/null
ls -l "$OUT_DIR/ElectricCraft-${VERSION}-macos-universal.dmg"
