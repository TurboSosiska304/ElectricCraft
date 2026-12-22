#!/usr/bin/env python3
"""Generate ready-to-publish package-manager manifests for ElectricCraft.

Reads the release checksum file (SHA256SUMS.txt) plus repository metadata and
writes AUR PKGBUILD/.SRCINFO, Homebrew Cask, winget manifests and a Scoop
manifest into --out. These files are attached as release-workflow artifacts;
publishing them to AUR / a Homebrew tap / winget-pkgs / a Scoop bucket remains
an explicit maintainer action.

Usage:
    python3 scripts/gen-package-manifests.py --sums release-assets/SHA256SUMS.txt --out release-assets/manifests
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "TurboSosiska304/ElectricCraft"
PUBLISHER = "TurboSosiska304"
BUNDLE_ID = "io.github.turbososka304.electriccraft"
UPGRADE_CODE = "8D7A2F0E-5B8E-4A5C-9D3D-4E1C2B7A6F01"
SUMMARY = (
    "ElectricCraft is a native Rust schematic editor, mixed-mode circuit "
    "simulator and virtual instrument suite for legacy Electronics Workbench "
    "5.12 (.ewb) files, with an .ecsch project format and command-line tools."
)
SHORT = "Schematic editor and circuit simulator for EWB 5.12 files"


def cargo_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"', text, re.M | re.S)
    if not m:
        m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M)
    if not m:
        raise SystemExit("could not read version from Cargo.toml")
    return m.group(1)


def read_sums(path: Path) -> dict[str, str]:
    sums: dict[str, str] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        parts = line.split(None, 1)
        if len(parts) != 2:
            raise SystemExit(f"invalid checksum line: {line!r}")
        digest, name = parts
        sums[name.lstrip("*")] = digest
    return sums


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def need(sums: dict[str, str], name: str) -> str:
    try:
        return sums[name]
    except KeyError:
        raise SystemExit(f"missing {name} in SHA256SUMS.txt")


def render_aur(version: str, sums: dict[str, str]) -> tuple[str, str]:
    tar = f"ElectricCraft-{version}-linux-x86_64.tar.gz"
    desktop_hash = sha256_file(ROOT / "installer/linux/electriccraft.desktop")
    icon_hash = sha256_file(ROOT / "assets/icons/electriccraft.png")
    tar_hash = need(sums, tar)
    src_base = f"https://github.com/{REPO}/releases/download/v${{pkgver}}"
    raw_base = f"https://raw.githubusercontent.com/{REPO}/v${{pkgver}}"
    pkgbuild = f'''# Maintainer: {PUBLISHER} <cirillaizvengerberga@proton.me>
pkgname=electriccraft-bin
pkgver={version}
pkgrel=1
pkgdesc="{SHORT} (prebuilt release binary)"
arch=('x86_64')
url="https://github.com/{REPO}"
license=('MPL-2.0')
depends=('glibc' 'gcc-libs' 'libxkbcommon' 'wayland' 'libx11' 'libxcursor' 'libxi' 'libxrandr' 'libxinerama')
optdepends=('vulkan-icd-loader: Vulkan backend for wgpu'
            'mesa: software/basic Vulkan driver')
provides=('electriccraft')
conflicts=('electriccraft' 'electriccraft-git')
options=('!strip')
source=(
  "{tar}::${{pkgver}}/../../../../../../dev/null" # replaced below
)
'''
    # Build source entries with literal URLs (avoids accidental shell expansion confusion).
    source_entries = [
        f'"{tar}::{src_base}/{tar}"',
        f'"electriccraft.desktop::{raw_base}/installer/linux/electriccraft.desktop"',
        f'"electriccraft.png::{raw_base}/assets/icons/electriccraft.png"',
    ]
    pkgbuild = f'''# Maintainer: {PUBLISHER} <cirillaizvengerberga@proton.me>
pkgname=electriccraft-bin
pkgver={version}
pkgrel=1
pkgdesc="{SHORT} (prebuilt release binary)"
arch=('x86_64')
url="https://github.com/{REPO}"
license=('MPL-2.0')
depends=('glibc' 'gcc-libs' 'libxkbcommon' 'wayland' 'libx11' 'libxcursor' 'libxi' 'libxrandr' 'libxinerama')
optdepends=('vulkan-icd-loader: Vulkan backend for wgpu'
            'mesa: software/basic Vulkan driver')
provides=('electriccraft')
conflicts=('electriccraft' 'electriccraft-git')
options=('!strip')
source=(
  {source_entries[0]}
  {source_entries[1]}
  {source_entries[2]}
)
sha256sums=(
  '{tar_hash}'
  '{desktop_hash}'
  '{icon_hash}'
)

package() {{
  local dir="${{srcdir}}/ElectricCraft-${{pkgver}}-linux-x86_64"
  install -Dm755 "$dir/electriccraft" "$pkgdir/usr/bin/electriccraft"
  install -Dm755 "$dir/ec" "$pkgdir/usr/bin/ec"
  install -Dm644 "${{srcdir}}/electriccraft.desktop" "$pkgdir/usr/share/applications/electriccraft.desktop"
  install -Dm644 "${{srcdir}}/electriccraft.png" "$pkgdir/usr/share/icons/hicolor/512x512/apps/electriccraft.png"
  install -Dm644 "$dir/README.md" "$pkgdir/usr/share/doc/electriccraft/README.md"
  install -Dm644 "$dir/LICENSE" "$pkgdir/usr/share/doc/electriccraft/LICENSE"
  install -d "$pkgdir/usr/share/doc/electriccraft/samples"
  cp -r "$dir/samples/." "$pkgdir/usr/share/doc/electriccraft/samples/"
}}
'''
    srcinfo = f'''pkgbase = electriccraft-bin
\tpkgdesc = {SHORT} (prebuilt release binary)
\tpkgver = {version}
\tpkgrel = 1
\turl = https://github.com/{REPO}
\tarch = x86_64
\tlicense = MPL-2.0
\tdepends = glibc
\tdepends = gcc-libs
\tdepends = libxkbcommon
\tdepends = wayland
\tdepends = libx11
\tdepends = libxcursor
\tdepends = libxi
\tdepends = libxrandr
\tdepends = libxinerama
\toptdepends = vulkan-icd-loader: Vulkan backend for wgpu
\toptdepends = mesa: software/basic Vulkan driver
\tprovides = electriccraft
\tconflicts = electriccraft
\tconflicts = electriccraft-git
\toptions = !strip
\tsource = {tar}::https://github.com/{REPO}/releases/download/v{version}/{tar}
\tsource = electriccraft.desktop::https://raw.githubusercontent.com/{REPO}/v{version}/installer/linux/electriccraft.desktop
\tsource = electriccraft.png::https://raw.githubusercontent.com/{REPO}/v{version}/assets/icons/electriccraft.png
\tsha256sums = {tar_hash}
\tsha256sums = {desktop_hash}
\tsha256sums = {icon_hash}

pkgname = electriccraft-bin
'''
    return pkgbuild, srcinfo


def render_homebrew(version: str, sums: dict[str, str]) -> str:
    dmg = f"ElectricCraft-{version}-macos-universal.dmg"
    digest = need(sums, dmg)
    return f'''cask "electriccraft" do
  version "{version}"
  sha256 "{digest}"

  url "https://github.com/{REPO}/releases/download/v#{{version}}/ElectricCraft-#{{version}}-macos-universal.dmg"
  name "ElectricCraft"
  desc "{SHORT}"
  homepage "https://github.com/{REPO}"
  license "MPL-2.0"

  app "ElectricCraft.app"

  caveats <<~EOS
    ElectricCraft is currently open-only on macOS: the app is ad-hoc signed
    and not notarized by Apple. On first launch, right-click the app and choose
    Open, or remove the quarantine flag:
      xattr -dr com.apple.quarantine /Applications/ElectricCraft.app
  EOS
end
'''


def render_winget(version: str, sums: dict[str, str]) -> dict[str, str]:
    msi = f"ElectricCraft-{version}-windows-x64.msi"
    digest = need(sums, msi)
    url = f"https://github.com/{REPO}/releases/download/v{version}/{msi}"
    ident = f"{PUBLISHER}.ElectricCraft"
    base = f'''PackageIdentifier: {ident}
PackageVersion: {version}
'''
    version_yaml = f'''{base}DefaultLocale: en-US
ManifestType: version
ManifestVersion: 1.6.0
'''
    installer_yaml = f'''{base}InstallerLocale: en-US
Platform:
  - Windows.Desktop
MinimumOSVersion: 10.0.17763.0
InstallerType: wix
Scope: user
InstallModes:
  - interactive
  - silent
  - silentWithProgress
UpgradeBehavior: install
AppsAndFeaturesEntries:
  - DisplayName: ElectricCraft
    Publisher: {PUBLISHER}
    UpgradeCode: {UPGRADE_CODE}
Installers:
  - Architecture: x64
    InstallerUrl: {url}
    InstallerSha256: {digest}
    InstallerType: wix
    Scope: user
ManifestType: installer
ManifestVersion: 1.6.0
'''
    locale_yaml = f'''{base}PackageLocale: en-US
Publisher: {PUBLISHER}
PublisherUrl: https://github.com/{PUBLISHER}
PublisherSupportUrl: https://github.com/{REPO}/issues
Author: {PUBLISHER}
PackageName: ElectricCraft
PackageUrl: https://github.com/{REPO}
License: MPL-2.0
LicenseUrl: https://github.com/{REPO}/blob/main/LICENSE
Copyright: Copyright (c) 2026 {PUBLISHER}
ShortDescription: {SHORT}
Description: {SUMMARY}
Moniker: electriccraft
Tags:
  - electronics
  - schematic-editor
  - circuit-simulator
  - ewb
  - rust
ReleaseNotesUrl: https://github.com/{REPO}/releases/tag/v{version}
ManifestType: defaultLocale
ManifestVersion: 1.6.0
'''
    return {
        f"manifests/t/{PUBLISHER}/ElectricCraft/{version}/{ident}.yaml": version_yaml,
        f"manifests/t/{PUBLISHER}/ElectricCraft/{version}/{ident}.installer.yaml": installer_yaml,
        f"manifests/t/{PUBLISHER}/ElectricCraft/{version}/{ident}.locale.en-US.yaml": locale_yaml,
    }


def render_scoop(version: str, sums: dict[str, str]) -> str:
    zip_name = f"ElectricCraft-{version}-windows-x64-portable.zip"
    digest = need(sums, zip_name)
    data = {
        "version": version,
        "description": SHORT,
        "homepage": f"https://github.com/{REPO}",
        "license": "MPL-2.0",
        "architecture": {
            "64bit": {
                "url": f"https://github.com/{REPO}/releases/download/v{version}/{zip_name}",
                "hash": digest,
                "extract_dir": f"ElectricCraft-{version}-windows-x64",
            }
        },
        "bin": ["ec.exe"],
        "shortcuts": [["electriccraft.exe", "ElectricCraft"]],
        "checkver": {"github": f"https://github.com/{REPO}"},
        "autoupdate": {
            "architecture": {
                "64bit": {
                    "url": f"https://github.com/{REPO}/releases/download/v$version/ElectricCraft-$version-windows-x64-portable.zip",
                    "extract_dir": "ElectricCraft-$version-windows-x64",
                }
            }
        },
    }
    return json.dumps(data, indent=2, ensure_ascii=False) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--sums", required=True, help="path to release SHA256SUMS.txt")
    ap.add_argument("--out", required=True, help="output directory for generated manifests")
    ap.add_argument("--version", default=None, help="release version (defaults to Cargo.toml)")
    args = ap.parse_args()
    version = args.version or cargo_version()
    sums = read_sums(Path(args.sums))
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    pkgbuild, srcinfo = render_aur(version, sums)
    aur = out / "aur"
    aur.mkdir(parents=True, exist_ok=True)
    (aur / "PKGBUILD").write_text(pkgbuild, encoding="utf-8")
    (aur / ".SRCINFO").write_text(srcinfo, encoding="utf-8")

    homebrew = out / "homebrew" / "Casks"
    homebrew.mkdir(parents=True, exist_ok=True)
    (homebrew / "electriccraft.rb").write_text(render_homebrew(version, sums), encoding="utf-8")

    for rel, content in render_winget(version, sums).items():
        path = out / "winget" / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    scoop = out / "scoop"
    scoop.mkdir(parents=True, exist_ok=True)
    (scoop / "electriccraft.json").write_text(render_scoop(version, sums), encoding="utf-8")

    print(f"Generated package-manager manifests for {version} in {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
