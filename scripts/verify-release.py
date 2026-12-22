#!/usr/bin/env python3
"""Verify ElectricCraft release assets, checksums and archive contents.

Usage:
    python3 scripts/verify-release.py --version 0.0.7 --dir release-assets
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import tarfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

PLATFORMS = {
    "linux-x86_64": (
        ("archive", "tar.gz"),
        ("deb", "deb"),
        ("rpm", "rpm"),
    ),
    "windows-x64": (
        ("archive", "portable.zip"),
        ("msi", "msi"),
    ),
    "macos-universal": (
        ("archive", "tar.gz"),
        ("dmg", "dmg"),
    ),
}

ELF_OR_MACHO_EXECUTABLES = ("electriccraft", "ec")
ZIP_EXECUTABLES = ("electriccraft.exe", "ec.exe")
COMMON_DOCS = (
    "README.md",
    "LICENSE",
    "TESTING.md",
    "AGENTS.md",
    "docs/format-notes.md",
)


def fail(message: str) -> None:
    raise SystemExit(f"verify-release: {message}")


def cargo_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"', text, re.M | re.S)
    if not m:
        fail("could not read workspace version from Cargo.toml")
    return m.group(1)


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def asset_filename(version: str, platform: str, ext: str) -> str:
    if platform == "windows-x64" and ext == "portable.zip":
        return f"ElectricCraft-{version}-{platform}-portable.zip"
    return f"ElectricCraft-{version}-{platform}.{ext}"


def expected_assets(version: str) -> list[str]:
    names: list[str] = []
    for platform, entries in PLATFORMS.items():
        for _, ext in entries:
            names.append(asset_filename(version, platform, ext))
    return names


def check_archive_members(archive: Path, version: str, platform: str) -> None:
    stem = f"ElectricCraft-{version}-{platform}"
    expected = [f"{stem}/{name}" for name in COMMON_DOCS]
    if platform.startswith("windows"):
        expected += [f"{stem}/{name}" for name in ZIP_EXECUTABLES]
        with zipfile.ZipFile(archive) as zf:
            names = set(zf.namelist())
            for required in expected:
                if required not in names:
                    fail(f"{archive.name}: missing {required}")
                info = zf.getinfo(required)
                if info.file_size == 0:
                    fail(f"{archive.name}: empty member {required}")
            for name in names:
                if not name.startswith(f"{stem}/") or ".." in name.split("/"):
                    fail(f"{archive.name}: unsafe member path {name!r}")
            if not any(n.startswith(f"{stem}/samples/") for n in names):
                fail(f"{archive.name}: samples/ is missing")
    else:
        expected += [f"{stem}/{name}" for name in ELF_OR_MACHO_EXECUTABLES]
        expected += [f"{stem}/run-electriccraft.sh"]
        with tarfile.open(archive, "r:gz") as tf:
            members = {m.name: m for m in tf.getmembers()}
            for required in expected:
                if required not in members:
                    fail(f"{archive.name}: missing {required}")
                member = members[required]
                if not member.isfile():
                    fail(f"{archive.name}: {required} is not a regular file")
                if member.size == 0:
                    fail(f"{archive.name}: empty member {required}")
                executable = required.endswith(("electriccraft", "/ec", "run-electriccraft.sh"))
                if executable and (member.mode & 0o111) == 0:
                    fail(f"{archive.name}: {required} is not executable (mode {member.mode:o})")
            if not any(n.startswith(f"{stem}/samples/") for n in members):
                fail(f"{archive.name}: samples/ is missing")


def check_magic(path: Path, ext: str) -> None:
    with path.open("rb") as fh:
        head = fh.read(16)
    if ext == "tar.gz" and head[:2] != b"\x1f\x8b":
        fail(f"{path.name}: not a gzip archive")
    if ext == "zip" and head[:4] != b"PK\x03\x04":
        fail(f"{path.name}: not a zip archive")
    if ext == "deb" and head[:8] != b"!<arch>\n":
        fail(f"{path.name}: not an ar/.deb archive")
    if ext == "rpm" and head[:4] != b"\xed\xab\xee\xdb":
        fail(f"{path.name}: not an rpm package")
    if ext == "msi" and head[:8] != b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1":
        fail(f"{path.name}: not an OLE/MSI container")
    if ext == "dmg":
        size = path.stat().st_size
        with path.open("rb") as fh:
            fh.seek(max(0, size - 512))
            tail = fh.read(512)
        if b"koly" not in tail:
            fail(f"{path.name}: missing DMG koly trailer")


def check_listing(version: str) -> None:
    listing_path = ROOT / "artcraft" / "listing.json"
    if not listing_path.is_file():
        return
    listing = json.loads(listing_path.read_text(encoding="utf-8"))
    if listing.get("version") != version:
        fail(
            f"artcraft/listing.json version {listing.get('version')!r} "
            f"does not match release version {version!r}"
        )
    installers = listing.get("installers", {})
    for platform, entries in PLATFORMS.items():
        key = platform.split("-", 1)[0]
        installers_platform = installers.get(key, {})
        for kind, ext in entries:
            expected = asset_filename(version, platform, ext)
            actual = installers_platform.get(kind)
            if actual != expected:
                fail(
                    f"artcraft/listing.json {key}.{kind} is {actual!r}, expected {expected!r}"
                )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default=None, help="version (defaults to Cargo.toml)")
    parser.add_argument("--dir", default="release-assets", help="directory with release assets")
    args = parser.parse_args()

    version = (args.version or cargo_version()).lstrip("v")
    out_dir = Path(args.dir)
    if not out_dir.is_absolute():
        out_dir = (Path.cwd() / out_dir).resolve()
    if not out_dir.is_dir():
        fail(f"release directory not found: {out_dir}")

    assets = expected_assets(version)
    sums_path = out_dir / "SHA256SUMS.txt"
    required = assets + ["SHA256SUMS.txt"]
    for name in required:
        path = out_dir / name
        if not path.is_file():
            fail(f"missing release asset: {name}")
        if path.stat().st_size == 0:
            fail(f"empty release asset: {name}")

    sums: dict[str, str] = {}
    for line in sums_path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        parts = line.split(None, 1)
        if len(parts) != 2:
            fail(f"invalid SHA256SUMS.txt line: {line!r}")
        digest, name = parts
        sums[name.lstrip("*")] = digest
    if set(sums) != set(assets):
        fail(
            "SHA256SUMS.txt asset set mismatch: "
            f"missing={sorted(set(assets) - set(sums))} extra={sorted(set(sums) - set(assets))}"
        )

    for name in assets:
        path = out_dir / name
        actual = sha256(path)
        if actual != sums[name]:
            fail(f"{name}: SHA256 mismatch ({actual} != {sums[name]})")
        ext = name.rsplit(".", 1)[-1]
        if name.endswith(".tar.gz"):
            ext = "tar.gz"
        check_magic(path, ext)
        platform = next(
            p
            for p in PLATFORMS
            if f"-{p}." in name or f"-{p}-" in name
        )
        if ext in ("tar.gz", "zip"):
            check_archive_members(path, version, platform)

    check_listing(version)
    print(
        f"Release v{version} verified: {len(assets)} assets, SHA256SUMS.txt, "
        "archive contents and metadata OK."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
