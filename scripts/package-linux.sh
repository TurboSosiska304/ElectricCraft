#!/usr/bin/env bash
# Build Linux .deb and .rpm installers with nFPM.
# Usage: scripts/package-linux.sh <bin-dir> [out-dir]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${1:?usage: package-linux.sh <bin-dir> [out-dir]}"
OUT_DIR="${2:-$ROOT/dist/release}"
NFPM_BIN="${NFPM_BIN:-nfpm}"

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

if ! command -v "$NFPM_BIN" >/dev/null 2>&1 && [ ! -x "$NFPM_BIN" ]; then
  echo "nfpm not found (set NFPM_BIN or install nfpm)" >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

cat > "$TMP/nfpm.yaml" <<YAML
name: electriccraft
arch: amd64
platform: linux
version: "${VERSION}"
release: "1"
section: electronics
priority: optional
maintainer: "TurboSosiska304 <cirillaizvengerberga@proton.me>"
description: |
  ElectricCraft — native Rust schematic editor, mixed simulator and virtual
  instruments compatible with Electronics Workbench 5.12 (.ewb) files.
vendor: TurboSosiska304
homepage: https://github.com/TurboSosiska304/ElectricCraft
license: MPL-2.0
overrides:
  deb:
    depends:
      - libc6
  rpm:
    depends:
      - glibc
contents:
  - src: "${BIN_DIR}/electriccraft"
    dst: /usr/bin/electriccraft
    file_info:
      mode: 0755
  - src: "${BIN_DIR}/ec"
    dst: /usr/bin/ec
    file_info:
      mode: 0755
  - src: "${ROOT}/assets/icons/electriccraft.png"
    dst: /usr/share/icons/hicolor/512x512/apps/electriccraft.png
    file_info:
      mode: 0644
  - src: "${ROOT}/installer/linux/electriccraft.desktop"
    dst: /usr/share/applications/electriccraft.desktop
    file_info:
      mode: 0644
  - src: "${ROOT}/README.md"
    dst: /usr/share/doc/electriccraft/README.md
    file_info:
      mode: 0644
  - src: "${ROOT}/LICENSE"
    dst: /usr/share/doc/electriccraft/LICENSE
    file_info:
      mode: 0644
  - src: "${ROOT}/samples"
    dst: /usr/share/doc/electriccraft/samples
    type: tree
    file_info:
      mode: 0644
YAML

"$NFPM_BIN" package --config "$TMP/nfpm.yaml" --packager deb \
  --target "$OUT_DIR/ElectricCraft-${VERSION}-linux-x86_64.deb"
"$NFPM_BIN" package --config "$TMP/nfpm.yaml" --packager rpm \
  --target "$OUT_DIR/ElectricCraft-${VERSION}-linux-x86_64.rpm"
ls -l "$OUT_DIR/ElectricCraft-${VERSION}-linux-x86_64.deb" "$OUT_DIR/ElectricCraft-${VERSION}-linux-x86_64.rpm"
