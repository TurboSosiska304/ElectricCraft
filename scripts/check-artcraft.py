#!/usr/bin/env python3
"""Validate ElectricCraft ArtCraft/Crafting Hub submission metadata.

Run locally and in CI before opening the Crafting Hub / ArtCraft Launcher
community-app submission:

    python3 scripts/check-artcraft.py
"""

from __future__ import annotations

import json
import re
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def fail(message: str) -> None:
    raise SystemExit(f"check-artcraft: {message}")


def cargo_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(
        r'^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"',
        text,
        re.M | re.S,
    )
    if not m:
        fail("could not read workspace version from Cargo.toml")
    return m.group(1)


def check_png(path: Path, *, max_bytes: int, max_side: int) -> tuple[int, int]:
    data = path.read_bytes()
    if len(data) > max_bytes:
        fail(f"{path.relative_to(ROOT)} is {len(data)} bytes (max {max_bytes})")
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        fail(f"{path.relative_to(ROOT)} is not a PNG")
    width, height = struct.unpack(">II", data[16:24])
    if width == 0 or height == 0 or width > max_side or height > max_side:
        fail(
            f"{path.relative_to(ROOT)} is {width}x{height} (max {max_side}x{max_side})"
        )
    return width, height


def main() -> int:
    version = cargo_version()
    listing_path = ROOT / "artcraft" / "listing.json"
    try:
        listing = json.loads(listing_path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001 - report the parse error clearly
        fail(f"artcraft/listing.json is not valid JSON: {exc}")

    if listing.get("schema") != "electriccraft.listing.v1":
        fail("unexpected listing schema")
    if listing.get("id") != "electriccraft" or listing.get("name") != "ElectricCraft":
        fail("listing id/name mismatch")
    if listing.get("version") != version:
        fail(
            f"listing version {listing.get('version')!r} does not match Cargo.toml {version!r}"
        )
    if listing.get("kind") != "app" or listing.get("category") != "developer-tools":
        fail("unexpected kind/category")
    if listing.get("license", {}).get("spdx") != "MPL-2.0":
        fail("license must be MPL-2.0")
    publisher = listing.get("publisher", {})
    if publisher.get("name") != "TurboSosiska304":
        fail("publisher must be TurboSosiska304")
    if listing.get("source_url") != "https://github.com/TurboSosiska304/ElectricCraft":
        fail("unexpected source_url")
    if "ai" in listing.get("tags", []) or "openai" in listing.get("tags", []):
        fail("listing tags must not mention AI providers")

    icon_rel = listing.get("icon")
    if not isinstance(icon_rel, str):
        fail("missing icon path")
    icon_path = ROOT / icon_rel
    if not icon_path.is_file():
        fail(f"icon not found: {icon_rel}")
    check_png(icon_path, max_bytes=256 * 1024, max_side=512)
    icon_url = listing.get("icon_url", "")
    if not icon_url.endswith("/" + icon_rel):
        fail("icon_url does not point at the selected icon")

    screenshots = listing.get("screenshots", [])
    if not screenshots:
        fail("listing has no screenshots")
    for item in screenshots:
        alt = item.get("alt")
        url = item.get("url", "")
        marker = "/main/"
        if not isinstance(alt, str) or not alt.strip():
            fail("screenshot missing alt text")
        if "/docs/screenshots/" not in url or marker not in url:
            fail(f"unexpected screenshot URL: {url}")
        rel = url.split(marker, 1)[1]
        local = ROOT / rel
        if not local.is_file():
            fail(f"screenshot file not found: {rel}")
        if local.stat().st_size > 2 * 1024 * 1024:
            fail(f"screenshot over 2 MiB: {rel}")

    expected_assets = {
        "linux": {
            "archive": f"ElectricCraft-{version}-linux-x86_64.tar.gz",
            "deb": f"ElectricCraft-{version}-linux-x86_64.deb",
            "rpm": f"ElectricCraft-{version}-linux-x86_64.rpm",
        },
        "windows": {
            "archive": f"ElectricCraft-{version}-windows-x64-portable.zip",
            "msi": f"ElectricCraft-{version}-windows-x64.msi",
        },
        "macos": {
            "archive": f"ElectricCraft-{version}-macos-universal.tar.gz",
            "dmg": f"ElectricCraft-{version}-macos-universal.dmg",
        },
    }
    installers = listing.get("installers", {})
    for platform, assets in expected_assets.items():
        actual = installers.get(platform, {})
        for key, expected in assets.items():
            if actual.get(key) != expected:
                fail(f"installers.{platform}.{key} should be {expected!r}")
    macos = installers.get("macos", {})
    if macos.get("open_only") is not True:
        fail("macOS must be marked open_only: true")
    if "mac_team = None" not in macos.get("note", ""):
        fail("macOS note must state mac_team = None / open-only")

    artcraft = listing.get("artcraft", {})
    if artcraft.get("community_app") is not True:
        fail("artcraft.community_app must be true")
    if artcraft.get("launcher_kind") != "community":
        fail("launcher_kind must be community")
    if artcraft.get("mac_team") is not None:
        fail("artcraft.mac_team must be null (open-only on macOS)")
    if artcraft.get("mac_install_supported") is not False:
        fail("mac_install_supported must be false (open-only on macOS)")
    if artcraft.get("submission_status") != "ready-to-submit":
        fail("submission_status must be ready-to-submit")

    launcher_path = ROOT / "artcraft" / "launcher-entry.toml"
    launcher = launcher_path.read_text(encoding="utf-8")
    required_lines = [
        'id = "electriccraft"',
        'name = "ElectricCraft"',
        'kind = "community"',
        'publisher = "TurboSosiska304"',
        'repo = "TurboSosiska304/ElectricCraft"',
        'mac_bundle_name = "ElectricCraft"',
        'msi_publisher = "TurboSosiska304"',
        'bundle = "io.github.turbososka304.electriccraft"',
        'mac_team = ""',
    ]
    for line in required_lines:
        if line not in launcher:
            fail(f"launcher-entry.toml missing {line!r}")
    for doc in ("SUBMISSION.md", "SUBMISSION_ru.md"):
        text = (ROOT / "artcraft" / doc).read_text(encoding="utf-8")
        if f"v{version}" not in text:
            fail(f"artcraft/{doc} does not mention v{version}")
        if "open-only" not in text.lower():
            fail(f"artcraft/{doc} must document open-only macOS")

    print(
        f"ArtCraft metadata OK for v{version}: "
        f"{len(screenshots)} screenshots, 7 release assets, macOS open-only."
    )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except SystemExit:
        raise
    except Exception as exc:  # noqa: BLE001
        fail(str(exc))
